//! Rig animations from the terminal (plan §7).

use crate::{open, read_commands, writable};
use anyhow::{anyhow, bail, Context, Result};
use clap::Subcommand;
use creativity_animation::{clip, diagnose, export, flow, ops, template, Bound};
use creativity_commands::Command;
use creativity_core::DocumentId;
use creativity_document::{Document, Project};
use creativity_session::EditSession;
use std::path::{Path, PathBuf};

#[derive(Subcommand)]
pub enum AnimCmd {
    /// Animations of the project and what keeps them from being exported.
    List { dir: PathBuf },
    /// New animation over a model of a scene, or over a template rig (the scene is created if missing).
    New {
        dir: PathBuf,
        name: String,
        #[arg(long)]
        scene: String,
        /// Model with Motor6D, by name or id.
        #[arg(long, required_unless_present = "template")]
        model: Option<String>,
        /// R15 or R6.
        #[arg(long, conflicts_with = "model")]
        template: Option<String>,
        #[arg(long, default_value_t = 30.0)]
        fps: f64,
        #[arg(long, default_value_t = 2.0)]
        seconds: f64,
    },
    /// The clip as JSON: rig, tracks, keys and markers.
    Inspect { dir: PathBuf, anim: String },
    /// Poses as JSON at some seconds.
    Sample {
        dir: PathBuf,
        anim: String,
        #[arg(required = true)]
        times: Vec<f64>,
    },
    /// Set keys from a JSON array (file or `-`): part, frame, position, rotation in degrees, ease, direction.
    Keys { dir: PathBuf, anim: String, file: String },
    /// Apply a JSON array of commands (file path or `-` for stdin) to an animation.
    Apply { dir: PathBuf, anim: String, file: String },
    /// Layers, constraints, used clips, actors and cues: a JSON array of edits (file or `-`), each one with its `do`.
    Edit { dir: PathBuf, anim: String, file: String },
    /// Feet that slide, parts inside others, goals out of reach and bake errors, as JSON.
    Diagnose { dir: PathBuf, anim: String },
    /// A new animation for another rig, from this one.
    Retarget {
        dir: PathBuf,
        anim: String,
        name: String,
        /// Model of the target, by name or id.
        #[arg(long)]
        model: String,
        /// Its scene, when it is another.
        #[arg(long, default_value = "")]
        scene: String,
        /// Part of the source=part of the target; nothing after `=` leaves it out.
        #[arg(long)]
        pair: Vec<String>,
    },
    /// Say what exporting changes; exits with 1 if a joint is out of tolerance.
    Bake { dir: PathBuf, anim: String },
    /// Write the editable sequence (and its controller) to exports/.
    Export { dir: PathBuf, anim: String },
    /// Accept the rig as it is now, or move the clip to another model of its scene.
    Relink {
        dir: PathBuf,
        anim: String,
        #[arg(long)]
        model: Option<String>,
    },
    /// Note the AnimationId Studio gave after publishing by hand.
    Published { dir: PathBuf, anim: String, id: String },
}

fn load(p: &Project, name: &str) -> Result<(Document, Document)> {
    let d = flow::load(p, name).map_err(|e| anyhow!(e))?;
    let s = flow::scene_of(p, &d).map_err(|e| anyhow!(e))?;
    Ok((d, s))
}

fn scene_id(p: &Project, name: &str) -> Result<DocumentId> {
    p.scenes().find(|s| s.name == name || s.document_id.to_string() == name).map(|s| s.document_id.clone()).ok_or_else(|| anyhow!("no hay ninguna escena «{name}»"))
}

/// A clip with its scene and the clips it may use.
fn load_all(p: &Project, name: &str) -> Result<(Document, Document, Vec<Document>)> {
    let (d, s) = load(p, name)?;
    Ok((d, s, flow::library(p)))
}

fn text(file: &str) -> Result<String> {
    Ok(if file == "-" { std::io::read_to_string(std::io::stdin())? } else { std::fs::read_to_string(file)? })
}

/// Change a document and save it. The session keeps the project's lock.
fn execute(s: &EditSession, id: &DocumentId, c: Command) -> Result<u64> {
    let mut e = match s.open_document(id)? {
        (e, None) => e,
        (_, Some(r)) => bail!("hay {} cambios de una sesión interrumpida: ábrelo en Creativity", r.entries),
    };
    e.execute(c, None, "cli")?;
    e.save()?;
    Ok(e.doc.revision)
}

pub(crate) fn change(dir: &Path, name: &str, f: impl FnOnce(&Project, &Document) -> Result<Command>) -> Result<u64> {
    let s = writable(dir)?;
    let d = flow::load(&s.project, name).map_err(|e| anyhow!(e))?;
    let c = f(&s.project, &d)?;
    clip::accept(&d, &c).map_err(|e| anyhow!(e))?;
    execute(&s, &d.document_id, c)
}

pub fn run(cmd: AnimCmd) -> Result<()> {
    match cmd {
        AnimCmd::List { dir } => {
            let (p, _) = open(&dir)?;
            let lib = flow::library(&p);
            let lib: Vec<&Document> = lib.iter().collect();
            for r in p.animations() {
                let d = p.load_document(&r.document_id)?;
                match flow::scene_of(&p, &d).and_then(|s| flow::inspect(&d, &s, &lib)) {
                    Ok(i) => {
                        println!("{} (rev {})  {} s, {} pistas, {} marcadores", d.name, d.revision, i["seconds"], i["tracks"].as_array().map_or(0, Vec::len), i["markers"].as_array().map_or(0, Vec::len));
                        if let Some(e) = i["problem"].as_str() {
                            println!("  aviso: {e}");
                        }
                    }
                    Err(e) => println!("{} (rev {})\n  aviso: {e}", d.name, d.revision),
                }
            }
            Ok(())
        }
        AnimCmd::New { dir, name, scene, model, template, fps, seconds } => {
            let mut s = writable(&dir)?;
            if s.project.animations().any(|a| a.name == name) {
                bail!("ya hay una animación «{name}»");
            }
            let rig = template.map(|t| template::rig(&t)).transpose().map_err(|e| anyhow!(e))?;
            let (mut doc, fresh) = match scene_id(&s.project, &scene) {
                Ok(id) => (s.project.load_document(&id)?, false),
                Err(_) if rig.is_some() => (Document::new_scene(s.project.manifest.project_id.clone(), &scene), true),
                Err(e) => return Err(e),
            };
            let (id, model, command) = match (rig, model) {
                (Some((m, c)), _) => (doc.document_id.clone(), m, Some(c)),
                (None, Some(m)) => (doc.document_id.clone(), creativity_scene::flow::find(&doc, &m).map_err(|e| anyhow!(e))?, None),
                (None, None) => bail!("indica --model o --template"),
            };
            let empty = doc.clone();
            if let Some(c) = &command {
                c.clone().apply(&mut doc)?;
            }
            // The clip is valid before anything is written.
            let d = ops::new_clip(&doc, &model, &name, fps, seconds).map_err(|e| anyhow!(e))?;
            if fresh {
                s.project.add_document(&empty)?;
            }
            if let Some(c) = command {
                execute(&s, &id, c)?;
            }
            s.project.add_document(&d)?;
            println!("Animación «{name}» creada ({})", d.document_id);
            Ok(())
        }
        AnimCmd::Inspect { dir, anim } => {
            let (d, s, l) = load_all(&open(&dir)?.0, &anim)?;
            println!("{}", serde_json::to_string_pretty(&flow::inspect(&d, &s, &l.iter().collect::<Vec<_>>()).map_err(|e| anyhow!(e))?)?);
            Ok(())
        }
        AnimCmd::Sample { dir, anim, times } => {
            let (d, s, l) = load_all(&open(&dir)?.0, &anim)?;
            println!("{}", serde_json::to_string_pretty(&flow::sample(&d, &s, &l.iter().collect::<Vec<_>>(), &times).map_err(|e| anyhow!(e))?)?);
            Ok(())
        }
        AnimCmd::Keys { dir, anim, file } => {
            let specs: Vec<flow::KeySpec> = serde_json::from_str(&text(&file)?).context("se esperaba un arreglo JSON de claves")?;
            let rev = change(&dir, &anim, |p, d| flow::scene_of(p, d).and_then(|s| flow::keys(d, &s, &specs)).map_err(|e| anyhow!(e)))?;
            println!("{} claves (rev {rev})", specs.len());
            Ok(())
        }
        AnimCmd::Apply { dir, anim, file } => {
            let commands = read_commands(&file)?;
            let n = commands.len();
            let rev = change(&dir, &anim, |_, _| Ok(Command::Group { label: format!("CLI: {n} comandos"), commands }))?;
            println!("{n} comandos aplicados (rev {rev})");
            Ok(())
        }
        AnimCmd::Edit { dir, anim, file } => {
            let list: Vec<flow::Edit> = serde_json::from_str(&text(&file)?).context("se esperaba un arreglo JSON de cambios")?;
            let rev = change(&dir, &anim, |p, d| {
                let (s, l) = (flow::scene_of(p, d).map_err(|e| anyhow!(e))?, flow::library(p));
                flow::edits(d, &s, &l.iter().collect::<Vec<_>>(), &list).map_err(|e| anyhow!(e))
            })?;
            println!("{} cambios (rev {rev})", list.len());
            Ok(())
        }
        AnimCmd::Diagnose { dir, anim } => {
            let (d, s, l) = load_all(&open(&dir)?.0, &anim)?;
            let b = Bound::open(&d, &s, &l.iter().collect::<Vec<_>>()).map_err(|e| anyhow!(e))?;
            println!("{}", serde_json::to_string_pretty(&diagnose::diagnose(&d, &b))?);
            Ok(())
        }
        AnimCmd::Retarget { dir, anim, name, model, scene, pair } => {
            let mut s = writable(&dir)?;
            let pairs: Vec<(String, String)> =
                pair.iter().map(|p| p.split_once('=').map(|(a, b)| (a.trim().to_string(), b.trim().to_string())).ok_or_else(|| anyhow!("«{p}» no es origen=destino"))).collect::<Result<_>>()?;
            let (d, map) = flow::adapt(&s.project, &anim, &scene, &model, &name, &pairs).map_err(|e| anyhow!(e))?;
            s.project.add_document(&d)?;
            println!("{}", serde_json::to_string_pretty(&map)?);
            Ok(())
        }
        AnimCmd::Bake { dir, anim } => {
            let (d, s, l) = load_all(&open(&dir)?.0, &anim)?;
            let all = Bound::strict(&d, &s, &l.iter().collect::<Vec<_>>()).and_then(|b| export::bake_all(&d, &b)).map_err(|e| anyhow!(e))?;
            for k in &all {
                println!("{}", serde_json::to_string_pretty(&flow::report(k))?);
            }
            if all.iter().any(|k| !k.out_of_tolerance().is_empty()) {
                std::process::exit(1);
            }
            Ok(())
        }
        AnimCmd::Export { dir, anim } => {
            let (p, _) = open(&dir)?;
            let (d, s, l) = load_all(&p, &anim)?;
            let (all, files) = Bound::strict(&d, &s, &l.iter().collect::<Vec<_>>()).and_then(|b| export::save(&p, &d, &b)).map_err(|e| anyhow!(e))?;
            files.iter().for_each(|f| println!("{}", f.display()));
            for k in &all {
                k.notes.iter().for_each(|n| println!("aviso: {n}"));
                k.out_of_tolerance().iter().for_each(|e| println!("aviso: {} ({}) se desvía {:.3} studs y {:.2}°", e.part, k.rig.model, e.studs, e.degrees));
            }
            Ok(())
        }
        AnimCmd::Relink { dir, anim, model } => {
            let mut summary = Vec::new();
            let rev = change(&dir, &anim, |p, d| {
                let s = flow::scene_of(p, d).map_err(|e| anyhow!(e))?;
                let m = match &model {
                    Some(m) => creativity_scene::flow::find(&s, m).map_err(|e| anyhow!(e))?,
                    None => clip::Clip::read(d).map_err(|e| anyhow!(e))?.rig,
                };
                let r = ops::relink(d, &s, &m).map_err(|e| anyhow!(e))?;
                summary = r.summary;
                Ok(r.command)
            })?;
            summary.iter().for_each(|l| println!("{l}"));
            println!("rev {rev}");
            Ok(())
        }
        AnimCmd::Published { dir, anim, id } => {
            let rev = change(&dir, &anim, |_, d| ops::record_published(d, &id).map_err(|e| anyhow!(e)))?;
            println!("rev {rev}");
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clip_is_made_posed_and_exported_without_the_app() {
        let dir = std::env::temp_dir().join(format!("crt-anim-{}", uuid::Uuid::new_v4()));
        crate::new_project(&dir, "P").unwrap();
        let new = |name: &str, seconds: f64, template: Option<&str>, model: Option<&str>| {
            run(AnimCmd::New { dir: dir.clone(), name: name.into(), scene: "Rigs".into(), model: model.map(str::to_string), template: template.map(str::to_string), fps: 30.0, seconds })
        };
        assert!(new("Mal", 1.0, Some("R99"), None).is_err() && new("Mal", 1.0, None, Some("R15")).is_err() && new("Mal", 9e9, Some("R15"), None).is_err());
        assert_eq!(Project::open(&dir).unwrap().scenes().count(), 0, "nothing is left behind");
        new("Saludo", 1.0, Some("R15"), None).unwrap();
        assert!(new("Saludo", 1.0, Some("R15"), None).is_err(), "taken");
        let file = dir.join("claves.json");
        let keys = |text: &str| {
            std::fs::write(&file, text).unwrap();
            run(AnimCmd::Keys { dir: dir.clone(), anim: "Saludo".into(), file: file.display().to_string() })
        };
        keys(r#"[{"part":"RightUpperArm","frame":0,"ease":"Cubic"},{"part":"RightUpperArm","frame":20,"rotation":[0,0,120]}]"#).unwrap();
        assert!(keys(r#"[{"part":"Cola","frame":0}]"#).is_err());
        let p = Project::open(&dir).unwrap();
        let (d, s) = load(&p, "Saludo").unwrap();
        assert!(flow::inspect(&d, &s, &[]).unwrap()["problem"].is_null());
        run(AnimCmd::Bake { dir: dir.clone(), anim: "Saludo".into() }).unwrap();
        run(AnimCmd::Export { dir: dir.clone(), anim: "Saludo".into() }).unwrap();
        let exported = std::fs::read_dir(dir.join("exports")).unwrap().flatten().any(|f| f.file_name().to_string_lossy().contains("Saludo"));
        assert!(exported);
        run(AnimCmd::Sample { dir: dir.clone(), anim: "Saludo".into(), times: vec![0.0, 0.5] }).unwrap();
        run(AnimCmd::Published { dir: dir.clone(), anim: "Saludo".into(), id: "rbxassetid://42".into() }).unwrap();
        assert!(run(AnimCmd::Published { dir: dir.clone(), anim: "Saludo".into(), id: "nada".into() }).is_err());
        run(AnimCmd::Relink { dir: dir.clone(), anim: "Saludo".into(), model: None }).unwrap();
        // Layers, a lock, another rig and the same clip on it.
        std::fs::write(&file, r#"[{"do":"layer","name":"Capa"},{"do":"lock","part":"LeftFoot","from":5,"to":20}]"#).unwrap();
        let f = file.display().to_string();
        run(AnimCmd::Edit { dir: dir.clone(), anim: "Saludo".into(), file: f.clone() }).unwrap();
        std::fs::write(&file, r#"[{"do":"lock","part":"Cola","from":5,"to":20}]"#).unwrap();
        assert!(run(AnimCmd::Edit { dir: dir.clone(), anim: "Saludo".into(), file: f }).is_err());
        run(AnimCmd::Diagnose { dir: dir.clone(), anim: "Saludo".into() }).unwrap();
        new("Base R6", 1.0, Some("R6"), None).unwrap();
        let adapt = |name: &str, model: &str, pair: &[&str]| {
            run(AnimCmd::Retarget { dir: dir.clone(), anim: "Saludo".into(), name: name.into(), model: model.into(), scene: String::new(), pair: pair.iter().map(|p| p.to_string()).collect() })
        };
        adapt("Saludo R6", "R6", &[]).unwrap();
        assert!(adapt("Saludo R6", "R6", &[]).is_err(), "taken");
        assert!(adapt("Otra", "R6", &["RightUpperArm"]).is_err() && adapt("Otra", "Nadie", &[]).is_err());
        run(AnimCmd::Bake { dir: dir.clone(), anim: "Saludo R6".into() }).unwrap();
        run(AnimCmd::Export { dir: dir.clone(), anim: "Saludo".into() }).unwrap();
        run(AnimCmd::List { dir: dir.clone() }).unwrap();
        assert!(run(AnimCmd::Inspect { dir: dir.clone(), anim: "Nada".into() }).is_err());
        std::fs::remove_dir_all(dir).ok();
    }
}
