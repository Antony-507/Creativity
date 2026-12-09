//! Propuestas (creativity-proposals): reducir coste (C07) y pruebas de semillas (C08).

use crate::particulas::example_config;
use crate::render_cpu::write_png;
use anyhow::{anyhow, Result};
use clap::{Subcommand, ValueEnum};
use creativity_proposals::{
    default_reductions, reduce_cost, BurstRequest, MarkerFxManifest, RigSockets, run_seed_trials, EffectSpec, OperatorRegistry, OperatorSpec, ParamSpec, ParamType, ParamValue, Params,
    PriorityTrait, SeedTrialRequest,
};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, ValueEnum)]
pub enum Prioridad {
    /// Segundos con alguna partícula viva.
    Destello,
    /// Anchura media de la nube.
    Silueta,
}

#[derive(Subcommand)]
pub enum PropuestasCmd {
    /// Escribe efecto.json (para `reducir`) y semillas.json (para `semillas`) de ejemplo.
    Ejemplo { carpeta: PathBuf },
    /// Busca la variante más barata que conserva el rasgo prioritario dentro de la tolerancia.
    Reducir {
        efecto: PathBuf,
        #[arg(long, value_enum, default_value = "destello")]
        prioridad: Prioridad,
        #[arg(long, default_value_t = 0.1)]
        tolerancia: f32,
        /// Escribe el informe JSON aquí.
        #[arg(long)]
        informe: Option<PathBuf>,
    },
    /// Prueba un operador con varias semillas y propone el cambio más barato (operadores: densidad).
    Semillas {
        peticion: PathBuf,
        /// Carpeta para la respuesta JSON y las vistas previas PNG.
        salida: PathBuf,
    },
    /// Ata una ráfaga de partículas a una marca de un clip: manifiesto JSON, controlador Luau e informe.
    Marcas {
        /// Carpeta del proyecto.
        proyecto: PathBuf,
        /// Animación, por nombre o id.
        #[arg(long)]
        clip: String,
        #[arg(long)]
        marca: String,
        /// Hueso o Attachment del rig.
        #[arg(long)]
        socket: String,
        #[arg(long)]
        emisor: String,
        #[arg(long, default_value_t = 20)]
        cantidad: u32,
        /// Configuración de partículas (JSON) cuyo primer emisor da los parámetros; por defecto, el de ejemplo.
        #[arg(long)]
        config: Option<PathBuf>,
        /// Carpeta de salida.
        salida: PathBuf,
    },
}

/// Adds the burst to `existing` (a manifest JSON) when given, so repeated
/// calls on one folder accumulate bursts instead of overwriting them.
fn marker_fx(proyecto: &Path, clip: &str, req: &BurstRequest, existing: Option<&str>) -> Result<MarkerFxManifest> {
    use creativity_animation::flow;
    let p = creativity_document::Project::open(proyecto).map_err(|e| anyhow!("no se pudo abrir el proyecto {}: {e}", proyecto.display()))?;
    let d = flow::load(&p, clip).map_err(|e| anyhow!(e))?;
    let scene = flow::scene_of(&p, &d).map_err(|e| anyhow!(e))?;
    let c = creativity_animation::Clip::read(&d).map_err(|e| anyhow!(e))?;
    let rig = creativity_scene::rig::read(&scene, &c.rig).map_err(|e| anyhow!("rig del clip: {e}"))?;
    let sockets = RigSockets::from_rig(&rig, |id| scene.get(id).map(|n| n.name.clone()));
    MarkerFxManifest::merge_burst(existing, &c, &sockets, req).map_err(|e| anyhow!("{e}"))
}

fn registry() -> Result<OperatorRegistry> {
    let mut r = OperatorRegistry::default();
    r.register(
        OperatorSpec {
            id: "densidad".into(),
            plugin: "creativity-cli".into(),
            description: "Multiplica la densidad de todos los emisores".into(),
            params: vec![ParamSpec { name: "factor".into(), ty: ParamType::Float, default: Some(ParamValue::Float(1.0)) }],
        },
        |p: &Params, cfg| {
            let k = p.get("factor").and_then(ParamValue::as_f64).unwrap_or(1.0) as f32;
            cfg.emitters.iter_mut().for_each(|e| e.density *= k);
        },
    )
    .map_err(|e| anyhow!("{e}"))?;
    Ok(r)
}

fn read<T: serde::de::DeserializeOwned>(p: &Path) -> Result<T> {
    let s = std::fs::read_to_string(p).map_err(|e| anyhow!("no se pudo leer {}: {e}", p.display()))?;
    serde_json::from_str(&s).map_err(|e| anyhow!("{} no válido: {e}", p.display()))
}

pub fn run(cmd: PropuestasCmd) -> Result<()> {
    match cmd {
        PropuestasCmd::Ejemplo { carpeta } => {
            std::fs::create_dir_all(&carpeta)?;
            let efecto = EffectSpec { config: example_config(), atlas_size: 256, steps: 45 };
            let mut params = Params::new();
            params.insert("factor".into(), ParamValue::Float(0.5));
            let pet = SeedTrialRequest { operator: "densidad".into(), params, base: example_config(), seeds: vec![1, 2, 3], steps: 30, thumbnail_size: 32 };
            std::fs::write(carpeta.join("efecto.json"), serde_json::to_string_pretty(&efecto)?)?;
            std::fs::write(carpeta.join("semillas.json"), serde_json::to_string_pretty(&pet)?)?;
            println!("Ejemplos escritos en {} (efecto.json, semillas.json)", carpeta.display());
            Ok(())
        }
        PropuestasCmd::Reducir { efecto, prioridad, tolerancia, informe } => {
            let spec: EffectSpec = read(&efecto)?;
            let pr = match prioridad {
                Prioridad::Destello => PriorityTrait::FlashDuration,
                Prioridad::Silueta => PriorityTrait::Silhouette,
            };
            let rep = reduce_cost(&spec, &default_reductions(&spec), pr, tolerancia);
            println!("original: coste {:.0}, rasgo {:.3}", rep.baseline.cost, rep.baseline.trait_value);
            for v in &rep.variants {
                println!("{}  coste {:.0}  rasgo {:.3}  {}", v.name, v.cost, v.trait_value, if v.kept { "conserva" } else { "pierde" });
            }
            println!("Elegida: {}", rep.chosen);
            if let Some(f) = informe {
                std::fs::write(&f, serde_json::to_string_pretty(&rep)?)?;
                println!("Informe → {}", f.display());
            }
            Ok(())
        }
        PropuestasCmd::Marcas { proyecto, clip, marca, socket, emisor, cantidad, config, salida } => {
            let base = match &config {
                Some(f) => read::<creativity_particles::SimConfig>(f)?,
                None => example_config(),
            };
            let emitter = base.emitters.into_iter().next().ok_or_else(|| anyhow!("la configuración no tiene emisores"))?;
            let req = BurstRequest { marker: marca, socket, emitter_name: emisor, count: cantidad, emitter };
            let previo = std::fs::read_to_string(salida.join("manifiesto.json")).ok();
            let m = marker_fx(&proyecto, &clip, &req, previo.as_deref())?;
            std::fs::create_dir_all(&salida)?;
            std::fs::write(salida.join("manifiesto.json"), m.to_json())?;
            // The controller creates any missing Attachment/ParticleEmitter;
            // the model can be inserted in Studio instead.
            std::fs::write(salida.join("controlador.lua"), m.luau_with(&creativity_proposals::LuauOptions { create_missing: true }))?;
            std::fs::write(salida.join("emisores.rbxmx"), m.rbxmx())?;
            let informe = m.report();
            std::fs::write(salida.join("informe.txt"), informe.join("
") + "
")?;
            for b in &m.bindings {
                println!("«{}» en la marca «{}» (cuadro {}, {:.2} s) → {}/{}  {} partículas", b.emitter, b.marker, b.frame, b.time, b.bone, b.attachment, b.count);
            }
            for l in &informe {
                println!("no viaja: {l}");
            }
            println!("Manifiesto, controlador e informe → {}", salida.display());
            Ok(())
        }
        PropuestasCmd::Semillas { peticion, salida } => {
            let req: SeedTrialRequest = read(&peticion)?;
            let resp = run_seed_trials(&registry()?, &req).map_err(|e| anyhow!("{e}"))?;
            std::fs::create_dir_all(&salida)?;
            for t in &resp.trials {
                let rgba: Vec<u8> = t.preview.pixels.iter().flat_map(|&g| [g, g, g, 255]).collect();
                write_png(&salida.join(format!("semilla_{}.png", t.seed)), t.preview.width, t.preview.height, &rgba)?;
                println!("semilla {}  {} partículas  coste {}", t.seed, t.particles, t.cost);
            }
            std::fs::write(salida.join("respuesta.json"), serde_json::to_string_pretty(&resp)?)?;
            println!("Cambio propuesto: {} con semilla {} → {}", resp.change.operator, resp.change.seed, salida.display());
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn propuestas_de_punta_a_punta() {
        let dir = std::env::temp_dir().join(format!("cc-prop-{}", std::process::id()));
        run(PropuestasCmd::Ejemplo { carpeta: dir.clone() }).unwrap();
        run(PropuestasCmd::Reducir { efecto: dir.join("efecto.json"), prioridad: Prioridad::Destello, tolerancia: 0.2, informe: Some(dir.join("inf.json")) }).unwrap();
        assert!(dir.join("inf.json").exists());
        run(PropuestasCmd::Semillas { peticion: dir.join("semillas.json"), salida: dir.join("s") }).unwrap();
        assert!(dir.join("s/respuesta.json").exists() && dir.join("s/semilla_1.png").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn marcas_de_un_clip_del_proyecto() {
        use creativity_animation::ops;
        let dir = std::env::temp_dir().join(format!("cc-marcas-{}", uuid::Uuid::new_v4()));
        crate::new_project(&dir, "P").unwrap();
        crate::anim::run(crate::anim::AnimCmd::New { dir: dir.clone(), name: "Golpe".into(), scene: "Rigs".into(), model: None, template: Some("R15".into()), fps: 30.0, seconds: 1.0 }).unwrap();
        crate::anim::change(&dir, "Golpe", |_, d| Ok(ops::add_marker(d, 12.0, "Impacto", "").map_err(|e| anyhow!(e))?.1)).unwrap();
        let marcas = |marca: &str, socket: &str, out: &str| {
            run(PropuestasCmd::Marcas { proyecto: dir.clone(), clip: "Golpe".into(), marca: marca.into(), socket: socket.into(), emisor: "Chispas".into(), cantidad: 15, config: None, salida: dir.join(out) })
        };
        marcas("Impacto", "RightHand", "fx").unwrap();
        for f in ["manifiesto.json", "controlador.lua", "informe.txt", "emisores.rbxmx"] {
            assert!(dir.join("fx").join(f).exists(), "{f}");
        }
        let m = MarkerFxManifest::from_json(&std::fs::read_to_string(dir.join("fx/manifiesto.json")).unwrap()).unwrap();
        assert_eq!((m.bindings.len(), m.bindings[0].count, m.bindings[0].bone.as_str()), (1, 15, "RightHand"));
        assert!(std::fs::read_to_string(dir.join("fx/controlador.lua")).unwrap().contains("Impacto"));
        // A second burst on the same folder is added, not overwritten.
        run(PropuestasCmd::Marcas { proyecto: dir.clone(), clip: "Golpe".into(), marca: "Impacto".into(), socket: "LeftHand".into(), emisor: "Polvo".into(), cantidad: 5, config: None, salida: dir.join("fx") }).unwrap();
        let m = MarkerFxManifest::from_json(&std::fs::read_to_string(dir.join("fx/manifiesto.json")).unwrap()).unwrap();
        assert_eq!(m.bindings.len(), 2);
        assert!(std::fs::read_to_string(dir.join("fx/controlador.lua")).unwrap().contains("Instance.new(\"ParticleEmitter\")"));
        assert!(marcas("Nada", "RightHand", "x").is_err(), "marca inexistente");
        assert!(marcas("Impacto", "Cola", "y").is_err(), "hueso inexistente");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
