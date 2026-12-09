//! Phase 7 extensions (plan §15: «extensiones fuera de proceso con RPC
//! versionado»).
//!
//! An extension is a separate program in `extensions/<folder>/` of the project,
//! described by `extension.json`. It speaks MCP on stdio, like Studio's server,
//! so it can be written in any language. Creativity sends it the document and
//! it answers with typed commands; it never touches files itself.
//!
//! Nothing runs until the user grants it. A grant is kept in the user's own
//! folder, not in the project (a downloaded project brings no permissions),
//! and is tied to the extension's version and to the hash of its program: if
//! either changes, it has to be granted again. A read-only grant refuses any
//! command the extension returns.

use crate::client::Client;
use creativity_commands::Command;
use creativity_document::{write_atomic, Document, Project};
use creativity_session::EditSession;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const MANIFEST: &str = "extension.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// May read the document and answer, never change it.
    Read,
    /// May return commands that change the document (one undo step).
    Edit,
}

impl Permission {
    pub fn label(self) -> &'static str {
        match self {
            Permission::Read => "solo lectura",
            Permission::Edit => "edición",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    /// Program to start, relative to the extension's folder.
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// What it asks for.
    pub permission: Permission,
}

#[derive(Clone, Debug)]
pub struct Extension {
    pub dir: PathBuf,
    pub manifest: Manifest,
}

impl Extension {
    pub fn program(&self) -> PathBuf {
        self.dir.join(&self.manifest.command)
    }
    /// SHA-256 of the program, so a replaced program needs a new grant.
    pub fn hash(&self) -> Result<String, String> {
        let bytes = std::fs::read(self.program()).map_err(|e| format!("{}: no se puede leer {}: {e}", self.manifest.name, self.manifest.command))?;
        Ok(creativity_assets::sha256_hex(&bytes))
    }
}

/// Extensions of a project. Folders without a valid manifest are skipped.
pub fn list(project: &Project) -> Vec<Extension> {
    let Ok(rd) = std::fs::read_dir(project.root.join("extensions")) else { return Vec::new() };
    let mut out: Vec<Extension> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let dir = e.path();
            let manifest: Manifest = serde_json::from_slice(&std::fs::read(dir.join(MANIFEST)).ok()?).ok()?;
            // The program must stay inside its folder.
            let inside = Path::new(&manifest.command).components().all(|c| matches!(c, std::path::Component::Normal(_)));
            inside.then_some(Extension { dir, manifest })
        })
        .collect();
    out.sort_by(|a, b| a.manifest.name.cmp(&b.manifest.name));
    out
}

pub fn find(project: &Project, name: &str) -> Result<Extension, String> {
    list(project).into_iter().find(|e| e.manifest.name == name).ok_or_else(|| format!("no hay ninguna extensión «{name}» en extensions/"))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grant {
    pub name: String,
    pub version: String,
    pub hash: String,
    pub permission: Permission,
    pub granted_at: u64,
}

/// File with the user's grants: `%APPDATA%\Creativity\extensiones.json`, or
/// `CREATIVITY_CONFIG` when set (tests and portable installs).
pub fn grants_file() -> PathBuf {
    let base = std::env::var_os("CREATIVITY_CONFIG").map(PathBuf::from).unwrap_or_else(|| {
        let root = std::env::var_os("APPDATA").or_else(|| std::env::var_os("XDG_CONFIG_HOME")).map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        root.join("Creativity")
    });
    base.join("extensiones.json")
}

pub fn grants() -> Vec<Grant> {
    std::fs::read(grants_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_grants(g: &[Grant]) -> Result<(), String> {
    write_atomic(&grants_file(), &serde_json::to_vec_pretty(g).unwrap()).map_err(|e| e.to_string())
}

/// What the extension may do now: `None` if it was never granted, or if its
/// version or program changed since.
pub fn granted(e: &Extension) -> Option<Permission> {
    let hash = e.hash().ok()?;
    grants().into_iter().find(|g| g.name == e.manifest.name && g.version == e.manifest.version && g.hash == hash).map(|g| g.permission)
}

/// Grant what the manifest asks for, or less (`Read` instead of `Edit`).
pub fn grant(e: &Extension, permission: Permission) -> Result<Grant, String> {
    if permission == Permission::Edit && e.manifest.permission == Permission::Read {
        return Err(format!("{} solo pide lectura", e.manifest.name));
    }
    let g = Grant {
        name: e.manifest.name.clone(),
        version: e.manifest.version.clone(),
        hash: e.hash()?,
        permission,
        granted_at: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
    };
    let mut all = grants();
    all.retain(|x| x.name != g.name);
    all.push(g.clone());
    save_grants(&all)?;
    Ok(g)
}

pub fn revoke(name: &str) -> Result<bool, String> {
    let mut all = grants();
    let before = all.len();
    all.retain(|g| g.name != name);
    save_grants(&all)?;
    Ok(all.len() != before)
}

/// Start the extension and list its tools.
pub fn tools(e: &Extension) -> Result<Vec<String>, String> {
    let c = start(e)?;
    Ok(c.tools.clone())
}

fn start(e: &Extension) -> Result<Client, String> {
    let program = e.program();
    Client::spawn(&program.to_string_lossy(), &e.manifest.args).map_err(|err| format!("{}: {err}", e.manifest.name))
}

/// Ask the extension what a tool would do to the document. Nothing changes:
/// the caller applies the returned commands (see [`run`]).
pub fn ask(e: &Extension, tool: &str, args: Value, doc: &Document) -> Result<(Vec<Command>, Value), String> {
    let permission = granted(e).ok_or_else(|| format!("{} {} no tiene permiso (o cambió desde que se concedió). Concédelo con: creativity-cli ext grant <proyecto> \"{}\"", e.manifest.name, e.manifest.version, e.manifest.name))?;
    let mut c = start(e)?;
    if !c.tools.iter().any(|t| t == tool) {
        return Err(format!("{} no tiene la herramienta «{tool}» (tiene: {})", e.manifest.name, c.tools.join(", ")));
    }
    let r = c.call(tool, json!({ "document": doc, "args": args }))?;
    let out = r.get("structuredContent").cloned().unwrap_or(Value::Null);
    let commands: Vec<Command> = serde_json::from_value(out.get("commands").cloned().unwrap_or(json!([]))).map_err(|err| format!("{} devolvió comandos inválidos: {err}", e.manifest.name))?;
    if !commands.is_empty() && permission == Permission::Read {
        return Err(format!("{} tiene permiso de solo lectura y quiso cambiar el documento; no se cambió nada", e.manifest.name));
    }
    if commands.len() > 5000 {
        return Err(format!("{} devolvió demasiados comandos", e.manifest.name));
    }
    Ok((commands, out))
}

/// The commands as one step, checked on a copy of the document first.
pub fn as_step(e: &Extension, tool: &str, doc: &Document, commands: Vec<Command>) -> Result<Option<Command>, String> {
    if commands.is_empty() {
        return Ok(None);
    }
    let step = Command::Group { label: format!("{}: {tool}", e.manifest.name), commands };
    step.clone().apply(&mut doc.clone()).map_err(|err| format!("{}: {err}; no se cambió nada", e.manifest.name))?;
    Ok(Some(step))
}

/// Ask and apply in an edit session, as one undoable step recorded with the
/// extension as its origin. Returns what the extension answered.
pub fn run(e: &Extension, tool: &str, args: Value, s: &mut EditSession) -> Result<Value, String> {
    let (commands, out) = ask(e, tool, args, &s.doc)?;
    if let Some(step) = as_step(e, tool, &s.doc, commands)? {
        s.execute(step, None, &format!("ext:{}", e.manifest.name)).map_err(|err| err.to_string())?;
    }
    Ok(out)
}
