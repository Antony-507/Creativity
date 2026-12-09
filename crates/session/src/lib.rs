//! The one way to edit a document (plan §11, Phase 1 gate: "guardar/reabrir y
//! recuperar una edición interrumpida").
//!
//! An [`EditSession`] owns the project lock, the document, the undo history
//! and a write-ahead journal. Every command applied to the document is
//! appended to `journal/edits-<document>.jsonl` *before* it is considered
//! done; saving writes the document atomically and resets the journal. If the
//! app dies between the two, reopening finds the journal and offers to replay
//! it on top of the last saved document.
//!
//! The desktop app, the CLI and the MCP server all use this type.

mod lock;

pub use lock::{LockError, ProjectLock};

use creativity_commands::{Command, History};
use creativity_core::{DocumentId, Error, Result, Revision};
use creativity_document::{Document, DocumentKind, Project};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
enum JournalLine {
    /// First line: the saved revision the following entries apply to.
    Header {
        document_id: DocumentId,
        base_revision: Revision,
    },
    Applied {
        seq: u64,
        origin: String,
        command: Command,
    },
}

/// Edits found in the journal of an interrupted session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recovery {
    pub entries: usize,
    pub base_revision: Revision,
}

pub struct EditSession {
    pub project: Project,
    pub doc: Document,
    pub history: History,
    pub saved_revision: Revision,
    journal_path: PathBuf,
    journal: Option<File>,
    seq: u64,
    pending: Option<Vec<Command>>,
    /// `None` when opened read-only.
    _lock: Option<Arc<ProjectLock>>,
}

fn journal_path(project: &Project, id: &DocumentId) -> PathBuf {
    project
        .root
        .join("journal")
        .join(format!("edits-{id}.jsonl"))
}

fn read_journal(path: &Path, doc: &Document) -> Result<Option<Vec<Command>>> {
    let Ok(f) = File::open(path) else {
        return Ok(None);
    };
    let mut lines = BufReader::new(f).lines();
    let header = match lines.next() {
        Some(Ok(l)) => serde_json::from_str::<JournalLine>(&l).ok(),
        _ => None,
    };
    match header {
        Some(JournalLine::Header {
            document_id,
            base_revision,
        }) if document_id == doc.document_id && base_revision == doc.revision => {}
        Some(_) => {
            // Journal for another revision (e.g. the document was saved by a
            // newer process): keep it aside, never replay it blindly.
            let aside = path.with_extension("stale.jsonl");
            let _ = fs::rename(path, aside);
            return Ok(None);
        }
        None => return Ok(None),
    }
    let mut cmds = Vec::new();
    for l in lines {
        let Ok(l) = l else { break };
        // A torn last line (crash mid-write) ends the journal.
        match serde_json::from_str::<JournalLine>(&l) {
            Ok(JournalLine::Applied { command, .. }) => cmds.push(command),
            _ => break,
        }
    }
    Ok(if cmds.is_empty() { None } else { Some(cmds) })
}

impl EditSession {
    /// Open the project's first document for editing, taking the project
    /// lock. Returns the pending recovery, if the last session was cut off.
    pub fn open(dir: &Path) -> std::result::Result<(Self, Option<Recovery>), LockError> {
        let lock = ProjectLock::acquire(dir)?;
        let project = Project::open(dir).map_err(LockError::Io)?;
        let doc = project.first_document().map_err(LockError::Io)?;
        Self::start(project, doc, Some(Arc::new(lock))).map_err(LockError::Io)
    }

    /// Another document of the same project, sharing this session's lock (or
    /// its absence). It has its own history and journal.
    pub fn open_document(&self, id: &DocumentId) -> Result<(Self, Option<Recovery>)> {
        let project = Project {
            root: self.project.root.clone(),
            manifest: self.project.manifest.clone(),
        };
        let doc = project.load_document(id)?;
        Self::start(project, doc, self._lock.clone())
    }

    fn start(
        project: Project,
        doc: Document,
        lock: Option<Arc<ProjectLock>>,
    ) -> Result<(Self, Option<Recovery>)> {
        let jp = journal_path(&project, &doc.document_id);
        // Without the lock the journal belongs to someone else.
        let pending = if lock.is_some() {
            read_journal(&jp, &doc)?
        } else {
            None
        };
        let recovery = pending.as_ref().map(|c| Recovery {
            entries: c.len(),
            base_revision: doc.revision,
        });
        let saved = doc.revision;
        let s = Self {
            project,
            doc,
            history: History::new(),
            saved_revision: saved,
            journal_path: jp,
            journal: None,
            seq: 0,
            pending,
            _lock: lock,
        };
        Ok((s, recovery))
    }

    /// Open without the lock. Mutations are refused.
    pub fn open_read_only(dir: &Path) -> Result<Self> {
        let project = Project::open(dir)?;
        let doc = project.first_document()?;
        let jp = journal_path(&project, &doc.document_id);
        let saved = doc.revision;
        Ok(Self {
            project,
            doc,
            history: History::new(),
            saved_revision: saved,
            journal_path: jp,
            journal: None,
            seq: 0,
            pending: None,
            _lock: None,
        })
    }

    pub fn read_only(&self) -> bool {
        self._lock.is_none()
    }

    /// Replay the interrupted session's edits. They become one undo step and
    /// stay unsaved (and journaled) until the next save.
    pub fn recover(&mut self) -> Result<usize> {
        let Some(cmds) = self.pending.take() else {
            return Ok(0);
        };
        let n = cmds.len();
        // Journaled commands were already expanded.
        self.execute_raw(
            Command::Group {
                label: format!("Recuperar {n} cambios"),
                commands: cmds,
            },
            None,
            "recovery",
        )?;
        Ok(n)
    }

    /// Drop the interrupted session's edits; the journal is moved aside
    /// (`.discarded.jsonl`) rather than deleted.
    pub fn discard_recovery(&mut self) {
        if self.pending.take().is_some() {
            let _ = fs::rename(
                &self.journal_path,
                self.journal_path.with_extension("discarded.jsonl"),
            );
        }
    }

    pub fn has_pending_recovery(&self) -> bool {
        self.pending.is_some()
    }

    pub fn dirty(&self) -> bool {
        self.doc.revision != self.saved_revision
    }

    fn append(&mut self, origin: &str, command: &Command) -> Result<()> {
        if self.journal.is_none() {
            if self.pending.is_some() {
                // Never overwrite an unresolved journal.
                return Err(Error::Validation(
                    "hay cambios recuperables pendientes: recupéralos o descártalos primero".into(),
                ));
            }
            fs::create_dir_all(self.journal_path.parent().unwrap())?;
            let mut f = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&self.journal_path)?;
            let header = JournalLine::Header {
                document_id: self.doc.document_id.clone(),
                base_revision: self.saved_revision,
            };
            writeln!(f, "{}", serde_json::to_string(&header)?)?;
            self.journal = Some(f);
        }
        self.seq += 1;
        let line = JournalLine::Applied {
            seq: self.seq,
            origin: origin.to_string(),
            command: command.clone(),
        };
        let f = self.journal.as_mut().unwrap();
        writeln!(f, "{}", serde_json::to_string(&line)?)?;
        f.flush()?;
        Ok(())
    }

    fn check_writable(&self) -> Result<()> {
        if self.read_only() {
            return Err(Error::Validation(
                "el proyecto está abierto en otra ventana de Creativity (solo lectura)".into(),
            ));
        }
        Ok(())
    }

    /// Apply a command (optionally coalescing with the previous one) and
    /// journal it. `origin` records who asked: "ui", "cli", "mcp", ...
    /// Changes to a component main reach its instances here, for every caller.
    pub fn execute(&mut self, cmd: Command, coalesce: Option<&str>, origin: &str) -> Result<()> {
        // Graphics and clips have no components.
        let cmd = if matches!(self.doc.kind, DocumentKind::Ui | DocumentKind::Scene) {
            creativity_commands::expand(&self.doc, cmd)?
        } else {
            cmd
        };
        self.execute_raw(cmd, coalesce, origin)
    }

    fn execute_raw(&mut self, cmd: Command, coalesce: Option<&str>, origin: &str) -> Result<()> {
        self.check_writable()?;
        if self.pending.is_some() {
            return Err(Error::Validation(
                "hay cambios recuperables pendientes: recupéralos o descártalos primero".into(),
            ));
        }
        let journaled = cmd.clone();
        self.history
            .execute_coalesced(&mut self.doc, cmd, coalesce)?;
        if let Err(e) = self.append(origin, &journaled) {
            // Could not journal: roll the change back so state and journal agree.
            let _ = self.history.undo(&mut self.doc);
            return Err(e);
        }
        Ok(())
    }

    pub fn undo(&mut self, origin: &str) -> Result<Option<String>> {
        self.check_writable()?;
        match self.history.undo_applied(&mut self.doc)? {
            Some((label, applied)) => {
                self.append(origin, &applied)?;
                Ok(Some(label))
            }
            None => Ok(None),
        }
    }

    pub fn redo(&mut self, origin: &str) -> Result<Option<String>> {
        self.check_writable()?;
        match self.history.redo_applied(&mut self.doc)? {
            Some((label, applied)) => {
                self.append(origin, &applied)?;
                Ok(Some(label))
            }
            None => Ok(None),
        }
    }

    /// Atomic save, then reset the journal.
    pub fn save(&mut self) -> Result<()> {
        self.check_writable()?;
        if self.pending.is_some() {
            return Err(Error::Validation(
                "resuelve primero los cambios recuperables".into(),
            ));
        }
        self.project.save_document(&self.doc)?;
        self.saved_revision = self.doc.revision;
        self.journal = None;
        self.seq = 0;
        let _ = fs::remove_file(&self.journal_path);
        Ok(())
    }

    pub fn journal_file(&self) -> &Path {
        &self.journal_path
    }
}

#[cfg(test)]
mod tests;
