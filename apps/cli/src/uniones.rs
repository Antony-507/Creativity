//! Uniones entre objetos (creativity-relations).
//!
//! Archivo JSON: `{ "bodies": [Body...], "relations": Relations }`.

use anyhow::{anyhow, bail, Result};
use clap::Subcommand;
use creativity_relations::{export_roblox, Assistant, Body, Preset, Relations, Socket};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize)]
struct Escena {
    bodies: Vec<Body>,
    #[serde(default)]
    relations: Relations,
}

#[derive(Subcommand)]
pub enum UnionesCmd {
    /// Escribe un archivo de ejemplo (marco y puerta con bisagra).
    Ejemplo { archivo: PathBuf },
    /// Valida las uniones: errores, avisos, ciclos y ensamblajes.
    Validar { archivo: PathBuf },
    /// Sugiere uniones para un objeto; con --aceptar guarda la mejor.
    Sugerir {
        archivo: PathBuf,
        objeto: String,
        #[arg(long)]
        aceptar: bool,
    },
    /// Exporta a restricciones de Roblox (JSON) con informe de lo que no viaja.
    Roblox { archivo: PathBuf, salida: PathBuf },
}

fn socket(name: &str, position: [f32; 3], normal: [f32; 3]) -> Socket {
    Socket { name: name.into(), position, normal, accepts: vec![] }
}

fn example() -> Escena {
    let marco = Body { id: "Marco".into(), position: [0.0, 0.0, 0.0], anchored: true, sockets: vec![socket("bisagra", [0.5, 1.0, 0.0], [1.0, 0.0, 0.0])], group: None };
    let puerta = Body { id: "Puerta".into(), position: [0.55, 0.0, 0.0], anchored: false, sockets: vec![socket("canto", [-0.05, 1.0, 0.0], [-1.0, 0.0, 0.0])], group: None };
    let caja = Body { id: "Caja".into(), position: [3.0, 0.0, 0.0], anchored: false, sockets: vec![socket("base", [0.0, -0.5, 0.0], [0.0, -1.0, 0.0])], group: None };
    let mut relations = Relations::default();
    relations.joints.push(Preset::Door.joint("bisagra_puerta", ("Marco", "bisagra"), ("Puerta", "canto")));
    Escena { bodies: vec![marco, puerta, caja], relations }
}

fn read(p: &Path) -> Result<Escena> {
    let s = std::fs::read_to_string(p).map_err(|e| anyhow!("no se pudo leer {}: {e}", p.display()))?;
    serde_json::from_str(&s).map_err(|e| anyhow!("archivo de uniones no válido: {e}"))
}

pub fn run(cmd: UnionesCmd) -> Result<()> {
    match cmd {
        UnionesCmd::Ejemplo { archivo } => {
            std::fs::write(&archivo, serde_json::to_string_pretty(&example())?)?;
            println!("Ejemplo escrito en {}", archivo.display());
            Ok(())
        }
        UnionesCmd::Validar { archivo } => {
            let e = read(&archivo)?;
            let issues = e.relations.validate(&e.bodies);
            for i in &issues {
                println!("{} {}{}", if i.error { "error:" } else { "aviso:" }, i.joint.as_deref().map(|j| format!("{j}: ")).unwrap_or_default(), i.message);
            }
            for c in e.relations.cycles() {
                println!("ciclo: {}", c.join(" → "));
            }
            for a in e.relations.assemblies() {
                println!("ensamblaje: {}", a.into_iter().collect::<Vec<_>>().join(", "));
            }
            let errores = issues.iter().filter(|i| i.error).count();
            println!("{} uniones, {errores} errores, {} avisos", e.relations.joints.len(), issues.len() - errores);
            if errores > 0 {
                bail!("las uniones tienen {errores} errores");
            }
            Ok(())
        }
        UnionesCmd::Sugerir { archivo, objeto, aceptar } => {
            let mut e = read(&archivo)?;
            let moving = e.bodies.iter().find(|b| b.id == objeto).cloned().ok_or_else(|| anyhow!("no hay objeto «{objeto}»"))?;
            let asis = Assistant::default();
            let sug = asis.suggest(&moving, &e.bodies, &e.relations);
            if sug.is_empty() {
                println!("No hay uniones que sugerir para «{objeto}»");
            }
            for s in &sug {
                println!("{} {} ↔ {}  distancia {:.3}  alineación {:.2}  puntuación {:.2}: {}", s.joint.kind.label(), s.joint.a.0, s.joint.b.0, s.distance, s.alignment, s.score, s.reason);
            }
            if aceptar {
                if let Some(best) = sug.first() {
                    asis.accept(best, &e.bodies, &mut e.relations).map_err(|is| anyhow!("no se puede aceptar: {}", is.iter().map(|i| i.message.clone()).collect::<Vec<_>>().join("; ")))?;
                    std::fs::write(&archivo, serde_json::to_string_pretty(&e)?)?;
                    println!("Aceptada «{}» y guardada", best.joint.id);
                }
            }
            Ok(())
        }
        UnionesCmd::Roblox { archivo, salida } => {
            let e = read(&archivo)?;
            let r = export_roblox(&e.relations);
            std::fs::write(&salida, serde_json::to_string_pretty(&r)?)?;
            for j in &r.joints {
                println!("{} → {}", j.joint, j.class);
            }
            for l in &r.lost {
                println!("no viaja: {l}");
            }
            println!("{} uniones exportadas → {}", r.joints.len(), salida.display());
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniones_de_punta_a_punta() {
        let dir = std::env::temp_dir().join(format!("cc-uni-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("u.json");
        run(UnionesCmd::Ejemplo { archivo: f.clone() }).unwrap();
        run(UnionesCmd::Validar { archivo: f.clone() }).unwrap();
        run(UnionesCmd::Sugerir { archivo: f.clone(), objeto: "Caja".into(), aceptar: false }).unwrap();
        run(UnionesCmd::Roblox { archivo: f, salida: dir.join("roblox.json") }).unwrap();
        assert!(std::fs::read_to_string(dir.join("roblox.json")).unwrap().contains("HingeConstraint"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
