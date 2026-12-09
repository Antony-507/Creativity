//! Simulación de partículas (creativity-particles).

use crate::render_cpu::write_png;
use anyhow::{anyhow, Result};
use clap::Subcommand;
use creativity_particles::{capture_particles, capture_smoke, composite_over, Flipbook, FlipbookLayout, FlipbookSettings, OrthoCamera, ParticleCamera, SmokeCamera, SmokeGrid, ViewAxis, Emitter, Force, ForceField, SimConfig, Simulation, Vec3, VariantSweep};
use serde_json::json;
use std::path::{Path, PathBuf};

#[derive(Subcommand)]
pub enum ParticulasCmd {
    /// Escribe una configuración de ejemplo y un barrido de variantes de ejemplo.
    Ejemplo { carpeta: PathBuf },
    /// Simula una configuración JSON y escribe estado.json y eventos.json.
    Simular {
        config: PathBuf,
        salida: PathBuf,
        #[arg(long, default_value_t = 60)]
        pasos: u64,
    },
    /// Ejecuta un barrido de variantes (semillas × vientos × densidades): resultados.json y miniaturas PNG.
    Variantes { barrido: PathBuf, salida: PathBuf },
    /// Captura la simulación en un atlas de cuadros (flipbook) para ParticleEmitter de Roblox.
    Flipbook {
        config: PathBuf,
        /// PNG del atlas.
        salida: PathBuf,
        /// 2x2, 4x4 u 8x8.
        #[arg(long, default_value = "4x4")]
        rejilla: String,
        /// Lado del atlas en píxeles (potencia de dos, como mucho 1024).
        #[arg(long, default_value_t = 512)]
        tam: u32,
        /// Pasos de simulación entre cuadros.
        #[arg(long, default_value_t = 2)]
        pasos_por_cuadro: u64,
        /// Mitad del ancho visible en unidades del mundo.
        #[arg(long, default_value_t = 4.0)]
        extension: f32,
        /// Añade humo volumétrico bajo las partículas.
        #[arg(long)]
        humo: bool,
    },
}

fn layout(s: &str) -> Result<FlipbookLayout> {
    match s.trim().to_lowercase().as_str() {
        "2x2" => Ok(FlipbookLayout::Grid2x2),
        "4x4" => Ok(FlipbookLayout::Grid4x4),
        "8x8" => Ok(FlipbookLayout::Grid8x8),
        _ => Err(anyhow!("rejilla «{s}» no admitida: usa 2x2, 4x4 u 8x8")),
    }
}

pub fn example_config() -> SimConfig {
    let mut c = SimConfig::new(7, 1.0 / 30.0).with_field(ForceField::new(vec![Force::Gravity(Vec3::new(0.0, -9.8, 0.0)), Force::Drag(0.2)]));
    let mut e = Emitter::point(Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0), 60.0);
    e.speed = 5.0;
    e.spread = 0.3;
    e.life = 2.0;
    c.emitters.push(e);
    c.max_particles = 2_000;
    c
}

fn example_sweep() -> VariantSweep {
    VariantSweep {
        base: example_config(),
        seeds: vec![1, 2],
        winds: vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)],
        density_scales: vec![1.0, 0.5],
        steps: 30,
        thumb_size: 32,
        view_min: Vec3::new(-4.0, -4.0, 0.0),
        view_max: Vec3::new(4.0, 4.0, 0.0),
    }
}

fn read<T: serde::de::DeserializeOwned>(p: &Path, what: &str) -> Result<T> {
    let s = std::fs::read_to_string(p).map_err(|e| anyhow!("no se pudo leer {}: {e}", p.display()))?;
    serde_json::from_str(&s).map_err(|e| anyhow!("{what} no válida: {e}"))
}

pub fn run(cmd: ParticulasCmd) -> Result<()> {
    match cmd {
        ParticulasCmd::Ejemplo { carpeta } => {
            std::fs::create_dir_all(&carpeta)?;
            std::fs::write(carpeta.join("config.json"), serde_json::to_string_pretty(&example_config())?)?;
            std::fs::write(carpeta.join("barrido.json"), serde_json::to_string_pretty(&example_sweep())?)?;
            println!("Ejemplos escritos en {} (config.json, barrido.json)", carpeta.display());
            Ok(())
        }
        ParticulasCmd::Simular { config, salida, pasos } => {
            let cfg: SimConfig = read(&config, "configuración")?;
            let mut sim = Simulation::new(cfg);
            sim.run(pasos);
            std::fs::create_dir_all(&salida)?;
            std::fs::write(salida.join("estado.json"), serde_json::to_string_pretty(&sim.state)?)?;
            std::fs::write(salida.join("eventos.json"), serde_json::to_string_pretty(&sim.event_log)?)?;
            println!(
                "{pasos} pasos ({:.2} s): {} partículas vivas, {} colisiones, coste {} partícula-pasos → {}",
                sim.time(),
                sim.state.particles.len(),
                sim.event_log.len(),
                sim.state.particle_steps,
                salida.display()
            );
            Ok(())
        }
        ParticulasCmd::Flipbook { config, salida, rejilla, tam, pasos_por_cuadro, extension, humo } => {
            let lay = layout(&rejilla)?;
            let cfg: SimConfig = read(&config, "configuración")?;
            let frames = lay.cells();
            let cell = (tam / lay.columns()).max(1);
            let cam = ParticleCamera { axis: ViewAxis::Front, center: Vec3::new(0.0, extension * 0.5, 0.0), half_extent: extension, width: cell, height: cell };
            let mut sim = Simulation::new(cfg);
            let mut imgs = capture_particles(&mut sim, frames, pasos_por_cuadro.max(1), &cam);
            if humo {
                let mut g = SmokeGrid::new([16, 24, 16], extension * 2.0 / 16.0, Vec3::new(-extension, 0.0, -extension));
                g.add_source([6, 1, 6], [10, 4, 10], 4.0, 2.0, Vec3::ZERO);
                let scam = SmokeCamera::Ortho(OrthoCamera { axis: ViewAxis::Front, width: cell, height: cell, opacity: 2.0 });
                let smoke = capture_smoke(&mut g, 1.0 / 30.0, frames, pasos_por_cuadro.max(1) as usize, &scam);
                imgs = smoke.iter().zip(&imgs).map(|(s, p)| composite_over(s, p)).collect();
            }
            let fb = Flipbook::build(&imgs, FlipbookSettings { layout: lay, atlas_size: tam, ..Default::default() }).map_err(|e| anyhow!("{e}"))?;
            if let Some(d) = salida.parent() {
                if !d.as_os_str().is_empty() {
                    std::fs::create_dir_all(d)?;
                }
            }
            fb.write_png(&salida).map_err(|e| anyhow!("no se pudo escribir {}: {e}", salida.display()))?;
            for w in &fb.warnings {
                println!("aviso: cuadro {}: {} (alfa máx. {})", w.cell, w.message, w.max_alpha);
            }
            println!("Flipbook {} ({} cuadros, {tam}x{tam}{}) → {}  FlipbookLayout = Enum.ParticleFlipbookLayout.{}", rejilla, fb.frame_count, if humo { ", con humo" } else { "" }, salida.display(), lay.studio_name());
            Ok(())
        }
        ParticulasCmd::Variantes { barrido, salida } => {
            let sweep: VariantSweep = read(&barrido, "descripción del barrido")?;
            let res = sweep.run();
            std::fs::create_dir_all(&salida)?;
            let mut resumen = vec![];
            for r in &res {
                let f = format!("variante_{}.png", r.index);
                write_png(&salida.join(&f), r.thumbnail.width, r.thumbnail.height, &r.thumbnail.pixels)?;
                println!(
                    "#{}  semilla {}  viento ({:.1},{:.1},{:.1})  densidad ×{}  {} partículas  ~{:.1} ms",
                    r.index, r.params.seed, r.params.wind.x, r.params.wind.y, r.params.wind.z, r.params.density_scale, r.cost.final_particles, r.cost.estimated_ms
                );
                resumen.push(json!({ "indice": r.index, "parametros": r.params, "coste": r.cost, "miniatura": f }));
            }
            std::fs::write(salida.join("resultados.json"), serde_json::to_string_pretty(&resumen)?)?;
            println!("{} variantes → {}", res.len(), salida.display());
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particulas_de_punta_a_punta() {
        let dir = std::env::temp_dir().join(format!("cc-part-{}", std::process::id()));
        run(ParticulasCmd::Ejemplo { carpeta: dir.clone() }).unwrap();
        run(ParticulasCmd::Simular { config: dir.join("config.json"), salida: dir.join("sim"), pasos: 20 }).unwrap();
        assert!(dir.join("sim/estado.json").exists() && dir.join("sim/eventos.json").exists());
        run(ParticulasCmd::Variantes { barrido: dir.join("barrido.json"), salida: dir.join("var") }).unwrap();
        assert!(dir.join("var/resultados.json").exists() && dir.join("var/variante_0.png").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn flipbook_con_y_sin_humo() {
        let dir = std::env::temp_dir().join(format!("cc-part-fb-{}", std::process::id()));
        run(ParticulasCmd::Ejemplo { carpeta: dir.clone() }).unwrap();
        let fb = |salida: &str, rejilla: &str, tam: u32, humo: bool| {
            run(ParticulasCmd::Flipbook { config: dir.join("config.json"), salida: dir.join(salida), rejilla: rejilla.into(), tam, pasos_por_cuadro: 2, extension: 4.0, humo })
        };
        fb("a.png", "2x2", 64, false).unwrap();
        fb("b.png", "4x4", 128, true).unwrap();
        for f in ["a.png", "b.png"] {
            assert!(std::fs::read(dir.join(f)).unwrap().starts_with(b"\x89PNG"), "{f}");
        }
        assert!(fb("c.png", "3x3", 64, false).is_err());
        assert!(fb("d.png", "2x2", 100, false).is_err(), "el atlas debe ser potencia de dos");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
