//! Phase 7 from the terminal: extensions (grant, list, run) and macros.

use crate::{read_commands, writable};
use anyhow::{anyhow, bail, Result};
use clap::Subcommand;
use creativity_commands::macros::{self, Macro, Param};
use creativity_mcp::ext::{self, Permission};
use creativity_session::EditSession;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Subcommand)]
pub enum ExtCmd {
    /// Extensions of the project, what they ask for and what you granted.
    List { dir: PathBuf },
    /// Grant an extension what it asks for (or only reading). Tied to its version and program.
    Grant {
        dir: PathBuf,
        name: String,
        #[arg(long)]
        read_only: bool,
    },
    /// Take a grant back.
    Revoke { name: String },
    /// Run a tool of an extension on the interface, as one undo step.
    Run {
        dir: PathBuf,
        name: String,
        tool: String,
        /// JSON arguments for the tool.
        #[arg(long, default_value = "{}")]
        args: String,
    },
}

#[derive(Subcommand)]
pub enum MacroCmd {
    /// Macros of the project with their version and parameters.
    List { dir: PathBuf },
    /// Save a macro from a JSON array of commands (file or `-`). Text in `{{name}}` becomes a parameter.
    Save {
        dir: PathBuf,
        name: String,
        file: String,
        /// `name=default` for each parameter.
        #[arg(long = "param")]
        params: Vec<String>,
    },
    /// Play a macro on the interface. It stops, and changes nothing, if a step does not fit.
    Run {
        dir: PathBuf,
        name: String,
        /// `name=value` for each parameter.
        #[arg(long = "set")]
        set: Vec<String>,
    },
    /// Print a macro's steps.
    Show { dir: PathBuf, name: String },
}

fn pairs(v: &[String]) -> Result<BTreeMap<String, String>> {
    v.iter().map(|p| p.split_once('=').map(|(k, v)| (k.trim().to_string(), v.to_string())).ok_or_else(|| anyhow!("«{p}» debe ser nombre=valor"))).collect()
}

fn read_only(dir: &std::path::Path) -> Result<EditSession> {
    Ok(EditSession::open_read_only(dir)?)
}

pub fn run_ext(cmd: ExtCmd) -> Result<()> {
    match cmd {
        ExtCmd::List { dir } => {
            let s = read_only(&dir)?;
            let list = ext::list(&s.project);
            if list.is_empty() {
                println!("No hay extensiones en {}", s.project.root.join("extensions").display());
            }
            for e in list {
                let g = ext::granted(&e).map_or("sin permiso".to_string(), |p| format!("concedido: {}", p.label()));
                println!("{} {}  pide {}  ({g})  {}", e.manifest.name, e.manifest.version, e.manifest.permission.label(), e.manifest.description);
                match ext::tools(&e) {
                    Ok(t) => println!("  herramientas: {}", t.join(", ")),
                    Err(err) => println!("  no arranca: {err}"),
                }
            }
            Ok(())
        }
        ExtCmd::Grant { dir, name, read_only: ro } => {
            let s = read_only(&dir)?;
            let e = ext::find(&s.project, &name).map_err(|e| anyhow!(e))?;
            let g = ext::grant(&e, if ro { Permission::Read } else { e.manifest.permission }).map_err(|e| anyhow!(e))?;
            println!("{} {}: permiso de {} concedido (guardado en {}, no en el proyecto)", g.name, g.version, g.permission.label(), ext::grants_file().display());
            Ok(())
        }
        ExtCmd::Revoke { name } => {
            if ext::revoke(&name).map_err(|e| anyhow!(e))? {
                println!("Permiso de {name} retirado");
            } else {
                println!("{name} no tenía permiso");
            }
            Ok(())
        }
        ExtCmd::Run { dir, name, tool, args } => {
            let mut s = writable(&dir)?;
            let e = ext::find(&s.project, &name).map_err(|e| anyhow!(e))?;
            let args: serde_json::Value = serde_json::from_str(&args)?;
            let before = s.doc.revision;
            let out = ext::run(&e, &tool, args, &mut s).map_err(|e| anyhow!(e))?;
            if s.doc.revision != before {
                s.save()?;
                println!("{}: {tool} aplicado como un solo paso (rev {})", e.manifest.name, s.doc.revision);
            }
            println!("{}", serde_json::to_string_pretty(&out)?);
            Ok(())
        }
    }
}

pub fn run_macro(cmd: MacroCmd) -> Result<()> {
    match cmd {
        MacroCmd::List { dir } => {
            let s = read_only(&dir)?;
            let list = macros::list(&s.project);
            if list.is_empty() {
                println!("No hay macros");
            }
            for m in list {
                let params: Vec<String> = m.params.iter().map(|p| format!("{}={}", p.name, p.default)).collect();
                println!("{}  v{}  {} pasos  {}", m.name, m.version, m.steps.len(), params.join(" "));
            }
            Ok(())
        }
        MacroCmd::Save { dir, name, file, params } => {
            let s = read_only(&dir)?;
            let steps = read_commands(&file)?;
            if steps.is_empty() {
                bail!("la macro no tiene pasos");
            }
            let params = pairs(&params)?.into_iter().map(|(name, default)| Param { name, default, summary: String::new() }).collect();
            let m = macros::save(&s.project, &Macro { format: macros::MACRO_FORMAT, name: name.clone(), version: 1, params, steps })?;
            println!("Macro «{}» guardada (versión {}, {} pasos)", m.name, m.version, m.steps.len());
            Ok(())
        }
        MacroCmd::Run { dir, name, set } => {
            let mut s = writable(&dir)?;
            let m = macros::load(&s.project, &name).map_err(|e| anyhow!("no hay ninguna macro «{name}»: {e}"))?;
            let c = macros::plan(&s.doc, &m, &pairs(&set)?).map_err(|e| anyhow!("{e}"))?;
            creativity_mcp::bounded(&s.doc, &c).map_err(|e| anyhow!(e))?;
            s.execute(c, None, "cli")?;
            s.save()?;
            println!("Macro «{}» v{} aplicada como un solo paso (rev {})", m.name, m.version, s.doc.revision);
            Ok(())
        }
        MacroCmd::Show { dir, name } => {
            let s = read_only(&dir)?;
            let m = macros::load(&s.project, &name)?;
            println!("{}", serde_json::to_string_pretty(&m)?);
            Ok(())
        }
    }
}
