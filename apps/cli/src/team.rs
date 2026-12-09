//! Team work over a shared folder.

use crate::writable;
use anyhow::{anyhow, bail, Result};
use clap::Subcommand;
use creativity_core::NodeId;
use creativity_document::Project;
use creativity_team::Team;
use std::collections::BTreeSet;
use std::path::PathBuf;

#[derive(Subcommand)]
pub enum TeamCmd {
    /// Share a project in an empty folder (network drive, OneDrive…), or join one made from it.
    Init {
        dir: PathBuf,
        hub: PathBuf,
        #[arg(long = "as")]
        member: String,
    },
    /// Make a new copy of a shared project.
    Clone {
        hub: PathBuf,
        dir: PathBuf,
        #[arg(long = "as")]
        member: String,
    },
    /// What changed here and what others published.
    Status { dir: PathBuf },
    /// Bring others' changes in, merged property by property (one undo step per document).
    Pull {
        dir: PathBuf,
        /// In conflicts, take the shared value instead of yours.
        #[arg(long)]
        theirs: bool,
    },
    /// Publish what changed here.
    Publish {
        dir: PathBuf,
        #[arg(short, long, default_value = "")]
        message: String,
    },
    /// Who published what.
    Log { dir: PathBuf },
    /// Claim an object (by name) of the interface so nobody else publishes changes to it.
    Lock { dir: PathBuf, node: String },
    /// Release your locks (one object, or all).
    Unlock { dir: PathBuf, node: Option<String> },
    /// Locks of the team.
    Locks { dir: PathBuf },
    /// Comment on an object of the interface (or on the document).
    Comment {
        dir: PathBuf,
        text: String,
        #[arg(long)]
        on: Option<String>,
    },
    /// Comments of the team.
    Comments { dir: PathBuf },
    /// Mark a comment resolved.
    Resolve { dir: PathBuf, id: String },
}

fn node(d: &creativity_document::Document, name: &str) -> Result<NodeId> {
    d.find_by_name(name).map(|n| n.id.clone()).ok_or_else(|| anyhow!("no hay ningún objeto llamado «{name}»"))
}

pub fn run(cmd: TeamCmd) -> Result<()> {
    let e = |e: String| anyhow!(e);
    match cmd {
        TeamCmd::Init { dir, hub, member } => {
            let t = Team::init(&Project::open(&dir)?, &hub, &member).map_err(e)?;
            println!("Proyecto compartido en {} como «{}»", t.hub.display(), t.member);
        }
        TeamCmd::Clone { hub, dir, member } => {
            let t = Team::clone_into(&hub, &dir, &member).map_err(e)?;
            println!("Copia creada en {} como «{}»", t.root.display(), t.member);
        }
        TeamCmd::Status { dir } => {
            let t = Team::open(&dir).map_err(e)?;
            println!("Equipo: {} · tú: {}", t.hub.display(), t.member);
            for s in t.status(&Project::open(&dir)?).map_err(e)? {
                let mut what = vec![];
                if s.changed_here {
                    what.push("cambios tuyos sin publicar".to_string());
                }
                if s.behind > 0 {
                    what.push(format!("{} publicaciones nuevas", s.behind));
                }
                if s.only_here {
                    what.push("solo aquí".into());
                }
                if s.only_there {
                    what.push("solo en el equipo".into());
                }
                println!("  {}: {}", s.name, if what.is_empty() { "al día".into() } else { what.join(", ") });
            }
            for l in t.locks().map_err(e)? {
                println!("  bloqueado: «{}» por {}", l.name, l.author);
            }
        }
        TeamCmd::Pull { dir, theirs } => {
            let mut t = Team::open(&dir).map_err(e)?;
            let mut s = writable(&dir)?;
            let plan = t.plan_pull(&s.project, &BTreeSet::new()).map_err(e)?;
            if plan.is_empty() {
                println!("Ya estás al día");
            }
            for pl in plan {
                let mut m = pl.merge;
                if theirs && !m.conflicts.is_empty() {
                    let all = m.conflicts.iter().map(|c| (c.node.clone(), c.key.clone())).collect();
                    m = t.plan_pull(&s.project, &all).map_err(e)?.into_iter().find(|x| x.id == pl.id).map(|x| x.merge).unwrap_or(m);
                }
                if let Some(d) = &pl.added {
                    creativity_team::add_document(&mut s.project, d).map_err(e)?;
                    println!("{}: nuevo documento del equipo", pl.name);
                } else {
                    for c in &m.conflicts {
                        println!("{}: conflicto en «{}» {}: tuyo {} · equipo {} ({})", pl.name, c.name, c.key, c.mine, c.theirs, if theirs { "se usa el del equipo" } else { "se conserva el tuyo" });
                    }
                    if let Some(c) = m.command {
                        let (mut ds, rec) = s.open_document(&pl.id)?;
                        if rec.is_some() {
                            bail!("«{}» tiene cambios de una sesión interrumpida: recupéralos primero", pl.name);
                        }
                        ds.execute(c, None, "team")?;
                        ds.save()?;
                    }
                    println!("{}: {} cambios traídos (rev {})", pl.name, m.incoming, pl.revision);
                }
                t.pulled(&pl.id).map_err(e)?;
            }
        }
        TeamCmd::Publish { dir, message } => {
            let mut t = Team::open(&dir).map_err(e)?;
            let s = writable(&dir)?;
            let done = t.publish(&s.project, &message).map_err(e)?;
            if done.is_empty() {
                println!("No hay cambios que publicar");
            }
            for (n, r) in done {
                println!("Publicado «{n}» (rev {r})");
            }
        }
        TeamCmd::Log { dir } => {
            for l in Team::open(&dir).map_err(e)?.log().map_err(e)? {
                let docs: Vec<String> = l.documents.iter().map(|(n, r)| format!("{n} rev {r}")).collect();
                println!("{}  {}  {}  [{}]", l.time, l.author, l.message, docs.join(", "));
            }
        }
        TeamCmd::Lock { dir, node: name } => {
            let t = Team::open(&dir).map_err(e)?;
            let d = Project::open(&dir)?.first_document()?;
            let l = t.lock(&d, &node(&d, &name)?).map_err(e)?;
            println!("«{}» bloqueado por ti", l.name);
        }
        TeamCmd::Unlock { dir, node: name } => {
            let t = Team::open(&dir).map_err(e)?;
            let id = match name {
                Some(n) => Some(node(&Project::open(&dir)?.first_document()?, &n)?),
                None => None,
            };
            println!("{} bloqueos liberados", t.unlock(id.as_ref()).map_err(e)?);
        }
        TeamCmd::Locks { dir } => {
            for l in Team::open(&dir).map_err(e)?.locks().map_err(e)? {
                println!("«{}» por {} desde {}", l.name, l.author, l.since);
            }
        }
        TeamCmd::Comment { dir, text, on } => {
            let t = Team::open(&dir).map_err(e)?;
            let d = Project::open(&dir)?.first_document()?;
            let id = on.map(|n| node(&d, &n)).transpose()?;
            let c = t.comment(&d, id.as_ref(), &text).map_err(e)?;
            println!("Comentario {} publicado", c.id);
        }
        TeamCmd::Comments { dir } => {
            let t = Team::open(&dir).map_err(e)?;
            let d = Project::open(&dir)?.first_document()?;
            for c in t.comments().map_err(e)? {
                let on = c.node.as_ref().and_then(|n| d.get(n)).map_or("el documento".to_string(), |n| format!("«{}»", n.name));
                println!("{} {} {} sobre {}: {}", c.id, if c.resolved { "✓" } else { "·" }, c.author, on, c.text);
            }
        }
        TeamCmd::Resolve { dir, id } => {
            Team::open(&dir).map_err(e)?.resolve(&id).map_err(e)?;
            println!("Comentario {id} resuelto");
        }
    }
    Ok(())
}
