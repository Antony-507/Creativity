//! Interfaz como web (creativity-webui): exportar e importar como un paso deshacible.

use crate::writable;
use anyhow::{anyhow, bail, Result};
use clap::{Subcommand, ValueEnum};
use creativity_webui::{export_html, export_tsx, import_html, import_tsx, Import};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, ValueEnum)]
pub enum Formato {
    Html,
    Tsx,
}

#[derive(Subcommand)]
pub enum WebCmd {
    /// Exporta la interfaz del proyecto a una carpeta (index.html + styles.css, o un .tsx por pantalla) con informe de fidelidad.
    Exportar {
        dir: PathBuf,
        carpeta: PathBuf,
        #[arg(long, value_enum, default_value = "html")]
        formato: Formato,
    },
    /// Importa los cambios hechos en el código y los aplica como un solo paso deshacible.
    Importar {
        dir: PathBuf,
        carpeta: PathBuf,
        #[arg(long, value_enum, default_value = "html")]
        formato: Formato,
        /// Solo muestra los cambios, sin aplicarlos.
        #[arg(long)]
        simular: bool,
    },
}

fn read(p: &Path) -> Result<String> {
    std::fs::read_to_string(p).map_err(|e| anyhow!("no se pudo leer {}: {e}", p.display()))
}

pub fn run(cmd: WebCmd) -> Result<()> {
    match cmd {
        WebCmd::Exportar { dir, carpeta, formato } => {
            let s = creativity_session::EditSession::open_read_only(&dir)?;
            std::fs::create_dir_all(&carpeta)?;
            let report = match formato {
                Formato::Html => {
                    let e = export_html(&s.doc, "styles.css");
                    std::fs::write(carpeta.join("index.html"), &e.html)?;
                    std::fs::write(carpeta.join("styles.css"), &e.css)?;
                    e.report
                }
                Formato::Tsx => {
                    let e = export_tsx(&s.doc);
                    for sc in &e.screens {
                        std::fs::write(carpeta.join(&sc.file_name), &sc.source)?;
                    }
                    println!("{} pantallas", e.screens.len());
                    e.report
                }
            };
            let mut text = format!("{}\n", report.summary());
            for l in report.details().iter().chain(report.warnings.iter()) {
                text.push_str(&format!("- {l}\n"));
            }
            std::fs::write(carpeta.join("fidelidad.txt"), &text)?;
            print!("{text}");
            println!("Exportado a {}", carpeta.display());
            Ok(())
        }
        WebCmd::Importar { dir, carpeta, formato, simular } => {
            let mut s = writable(&dir)?;
            let imp: Import = match formato {
                Formato::Html => import_html(&s.doc, &read(&carpeta.join("index.html"))?, &read(&carpeta.join("styles.css"))?),
                Formato::Tsx => {
                    let mut srcs = vec![];
                    for e in std::fs::read_dir(&carpeta)? {
                        let p = e?.path();
                        if p.extension().is_some_and(|x| x == "tsx") {
                            srcs.push(read(&p)?);
                        }
                    }
                    if srcs.is_empty() {
                        bail!("no hay archivos .tsx en {}", carpeta.display());
                    }
                    let refs: Vec<&str> = srcs.iter().map(String::as_str).collect();
                    import_tsx(&s.doc, &refs)
                }
            }
            .map_err(|e| anyhow!(e))?;
            for c in &imp.changes {
                println!("{}.{}: {:?} → {:?}", c.name, c.property, c.from, c.to);
            }
            for u in &imp.unreflected {
                println!("no se refleja: {u}");
            }
            match imp.command {
                None => println!("Sin cambios"),
                Some(_) if simular => println!("{} cambios (sin aplicar)", imp.changes.len()),
                Some(cmd) => {
                    s.execute(cmd, None, "cli")?;
                    s.save()?;
                    println!("{} cambios aplicados en un paso (rev {}){}", imp.changes.len(), s.doc.revision, if imp.verified { "" } else { "; la verificación no fue exacta" });
                }
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_exportar_e_importar() {
        let dir = std::env::temp_dir().join(format!("cc-web-{}", uuid::Uuid::new_v4()));
        crate::new_project(&dir, "Web").unwrap();
        let out = dir.join("web");
        run(WebCmd::Exportar { dir: dir.clone(), carpeta: out.clone(), formato: Formato::Html }).unwrap();
        assert!(out.join("index.html").exists() && out.join("styles.css").exists());
        run(WebCmd::Importar { dir: dir.clone(), carpeta: out.clone(), formato: Formato::Html, simular: false }).unwrap();
        let tsx = dir.join("tsx");
        run(WebCmd::Exportar { dir: dir.clone(), carpeta: tsx.clone(), formato: Formato::Tsx }).unwrap();
        run(WebCmd::Importar { dir: dir.clone(), carpeta: tsx, formato: Formato::Tsx, simular: true }).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
