//! Optional local assistance (ONNX): models, the opt-in switch and
//! traceable suggestions.

use crate::writable;
use anyhow::{anyhow, bail, Result};
use clap::Subcommand;
use creativity_inference::{accept_command, write_sample_package, Registry, Status, Suggestions, Task, SAMPLE_ID};
use std::path::PathBuf;

#[derive(Subcommand)]
pub enum AiCmd {
    /// Installed models, the switch and the runtime.
    Models,
    /// Verify (checksum, licence, schema), load and install a model package folder.
    Install { dir: PathBuf },
    /// Write the validated test model package (green-screen removal) to a folder.
    Sample { out: PathBuf },
    /// Load a model and report opset, operators and device.
    Validate { id: String },
    /// Turn local assistance on (nothing runs or downloads until then).
    Enable,
    /// Turn it off; every manual tool keeps working.
    Disable,
    /// Remove an installed model.
    Remove { id: String },
    /// Propose an image without background for a node (by name). Nothing changes until accepted.
    RemoveBackground {
        dir: PathBuf,
        node: String,
        #[arg(long)]
        model: Option<String>,
        /// Apply it right away (one undo step).
        #[arg(long)]
        accept: bool,
    },
    /// Suggestions of the project and where they came from.
    Suggestions { dir: PathBuf },
    /// Apply a suggestion (one undo step).
    Accept { dir: PathBuf, id: String },
    /// Reject a suggestion; the document is not touched.
    Reject { dir: PathBuf, id: String },
}

pub fn run(cmd: AiCmd) -> Result<()> {
    let reg = Registry::open_default();
    match cmd {
        AiCmd::Models => {
            println!("Asistencia local: {}  ·  {}  ·  {}", if reg.settings().enabled { "activada" } else { "desactivada" }, creativity_inference::RUNTIME, reg.dir.display());
            let all = reg.list();
            if all.is_empty() {
                println!("No hay modelos instalados. Prueba: creativity-cli ai sample <carpeta> && creativity-cli ai install <carpeta>");
            }
            for p in all {
                match p {
                    Ok(p) => {
                        let m = &p.manifest;
                        println!("{}  {} {}  [{}]  licencia: {}  origen: {}", m.id, m.name, m.version, m.task.label(), m.license, m.source);
                    }
                    Err((dir, e)) => println!("{dir}  NO VÁLIDO: {e}"),
                }
            }
            Ok(())
        }
        AiCmd::Install { dir } => {
            let (p, r) = reg.install(&dir).map_err(|e| anyhow!(e))?;
            println!("Instalado «{}» ({}): opset {}, operadores {}, {}", p.manifest.name, p.manifest.id, r.opset, r.operators.join(", "), r.device);
            if !reg.settings().enabled {
                println!("La asistencia sigue desactivada: actívala con `creativity-cli ai enable`");
            }
            Ok(())
        }
        AiCmd::Sample { out } => {
            write_sample_package(&out).map_err(|e| anyhow!(e))?;
            println!("Paquete de prueba «{SAMPLE_ID}» escrito en {}", out.display());
            Ok(())
        }
        AiCmd::Validate { id } => {
            let r = reg.get(&id).and_then(|p| p.validate()).map_err(|e| anyhow!(e))?;
            println!("{}", serde_json::to_string_pretty(&r)?);
            Ok(())
        }
        AiCmd::Enable | AiCmd::Disable => {
            let on = matches!(cmd, AiCmd::Enable);
            reg.set_enabled(on).map_err(|e| anyhow!(e))?;
            println!("Asistencia local {}", if on { "activada" } else { "desactivada" });
            Ok(())
        }
        AiCmd::Remove { id } => {
            reg.remove(&id).map_err(|e| anyhow!(e))?;
            println!("Modelo «{id}» eliminado");
            Ok(())
        }
        AiCmd::RemoveBackground { dir, node, model, accept } => {
            reg.require_enabled().map_err(|e| anyhow!(e))?;
            let pkg = match model {
                Some(id) => reg.get(&id).map_err(|e| anyhow!(e))?,
                None => reg.for_task(Task::Segmentation).ok_or_else(|| anyhow!("no hay ningún modelo de segmentación instalado"))?,
            };
            let mut s = writable(&dir)?;
            let Some(n) = s.doc.find_by_name(&node) else { bail!("no hay ningún objeto llamado «{node}»") };
            let Some(src) = n.meta.local_image.clone() else { bail!("«{node}» no tiene una imagen local") };
            let root = s.project.root.clone();
            let sug = Suggestions::segment(&root, &src, &pkg, &mut |f| {
                eprint!("\r{:>3} %", (f * 100.0) as u32);
                Ok(())
            })
            .map_err(|e| anyhow!(e))?;
            eprintln!();
            println!("Sugerencia {}: {} → {} (modelo {} {})", sug.id, sug.source, sug.output, sug.model_id, sug.model_version);
            if accept {
                apply(&mut s, &root, &sug.id)?;
            }
            Ok(())
        }
        AiCmd::Suggestions { dir } => {
            for s in Suggestions::load(&dir).items {
                println!("{}  {:?}  {} → {}  modelo {} {} ({})", s.id, s.status, s.source, s.output, s.model_id, s.model_version, &s.model_sha256[..12]);
            }
            Ok(())
        }
        AiCmd::Accept { dir, id } => {
            let mut s = writable(&dir)?;
            let root = s.project.root.clone();
            apply(&mut s, &root, &id)
        }
        AiCmd::Reject { dir, id } => {
            Suggestions::set_status(&dir, &id, Status::Rejected).map_err(|e| anyhow!(e))?;
            println!("Sugerencia {id} rechazada; el documento no cambia");
            Ok(())
        }
    }
}

fn apply(s: &mut creativity_session::EditSession, root: &std::path::Path, id: &str) -> Result<()> {
    let sug = Suggestions::load(root).get(id).cloned().ok_or_else(|| anyhow!("no existe la sugerencia {id}"))?;
    let Some(c) = accept_command(&s.doc, &sug) else { bail!("ninguna imagen usa ya {}", sug.source) };
    s.execute(c, None, "cli")?;
    s.save()?;
    Suggestions::set_status(root, id, Status::Accepted).map_err(|e| anyhow!(e))?;
    println!("Aplicada: las imágenes usan {} (súbela antes de enviar a Studio). Se deshace con Ctrl+Z.", sug.output);
    Ok(())
}
