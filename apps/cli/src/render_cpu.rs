//! Render por CPU (creativity-native) a PNG.

use anyhow::{anyhow, Result};
use clap::Args;
use creativity_native::render::{render, render_with, scene_from_creativity, TraceOptions, Camera, Light, Material, RenderImage, RenderSettings, Scene, V3};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

#[derive(Args)]
pub struct RenderArgs {
    /// PNG de salida.
    pub out: PathBuf,
    /// Modelo OBJ que renderizar; sin él se usa una escena de ejemplo.
    #[arg(long)]
    pub obj: Option<PathBuf>,
    #[arg(long, default_value_t = 320)]
    pub ancho: u32,
    #[arg(long, default_value_t = 240)]
    pub alto: u32,
    /// Muestras por píxel.
    #[arg(long, default_value_t = 4)]
    pub muestras: u32,
    #[arg(long, default_value_t = 1)]
    pub semilla: u64,
    /// Hilos (0 = todos los núcleos).
    #[arg(long, default_value_t = 0)]
    pub hilos: usize,
    /// Carpeta de un proyecto: renderiza su escena (la primera, o la de `--documento`).
    #[arg(long, conflicts_with = "obj")]
    pub proyecto: Option<PathBuf>,
    /// Escena del proyecto, por nombre o id.
    #[arg(long, requires = "proyecto")]
    pub documento: Option<String>,
    /// Rebotes de luz indirecta (0 = solo luz directa).
    #[arg(long)]
    pub rebotes: Option<u32>,
    /// Aplica el filtro bilateral de reducción de ruido.
    #[arg(long)]
    pub sin_ruido: bool,
}

/// Escribe RGBA8 en sRGB como PNG (usa el codificador del núcleo nativo).
pub fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<()> {
    let mut lin: Vec<f32> = rgba.iter().map(|&b| b as f32 / 255.0).collect();
    let alpha: Vec<f32> = lin.iter().skip(3).step_by(4).copied().collect();
    creativity_native::srgb_to_linear(&mut lin);
    for (i, a) in alpha.into_iter().enumerate() {
        lin[i * 4 + 3] = a;
    }
    if let Some(d) = path.parent() {
        if !d.as_os_str().is_empty() {
            std::fs::create_dir_all(d)?;
        }
    }
    RenderImage { width, height, rgba: lin }.save_png(path).map_err(|e| anyhow!("no se pudo escribir {}: {e}", path.display()))
}

fn add_box(scene: &mut Scene, lo: [f32; 3], hi: [f32; 3], mat: u32) {
    let p = |x: usize, y: usize, z: usize| [if x == 0 { lo[0] } else { hi[0] }, if y == 0 { lo[1] } else { hi[1] }, if z == 0 { lo[2] } else { hi[2] }];
    let v: Vec<[f32; 3]> = (0..8).map(|i| p(i & 1, (i >> 1) & 1, (i >> 2) & 1)).collect();
    let t = [[0, 2, 3], [0, 3, 1], [4, 5, 7], [4, 7, 6], [0, 1, 5], [0, 5, 4], [2, 6, 7], [2, 7, 3], [0, 4, 6], [0, 6, 2], [1, 3, 7], [1, 7, 5]];
    scene.add_mesh(&v, &t, mat);
}

fn example_scene() -> (Scene, Camera) {
    let mut s = Scene::default();
    s.ambient = V3(0.05, 0.05, 0.06);
    s.background = V3(0.4, 0.55, 0.8);
    let suelo = s.add_material(Material { base_color: V3(0.6, 0.6, 0.6), ..Default::default() });
    let rojo = s.add_material(Material { base_color: V3(0.8, 0.1, 0.1), roughness: 0.3, ..Default::default() });
    let metal = s.add_material(Material { base_color: V3(0.9, 0.8, 0.5), metallic: 1.0, roughness: 0.2, ..Default::default() });
    s.add_mesh(&[[-5.0, 0.0, -5.0], [5.0, 0.0, -5.0], [5.0, 0.0, 5.0], [-5.0, 0.0, 5.0]], &[[0, 2, 1], [0, 3, 2]], suelo);
    add_box(&mut s, [-1.5, 0.0, -0.5], [-0.5, 1.0, 0.5], rojo);
    add_box(&mut s, [0.5, 0.0, -0.5], [1.5, 1.5, 0.5], metal);
    s.lights.push(Light::Directional { dir: V3(-0.4, -1.0, -0.3), color: V3(1.0, 1.0, 1.0), intensity: 3.0 });
    (s, Camera { pos: V3(0.0, 2.5, 6.0), target: V3(0.0, 0.6, 0.0), up: V3(0.0, 1.0, 0.0), fov_y_deg: 45.0 })
}

fn obj_scene(path: &Path) -> Result<(Scene, Camera)> {
    let text = std::fs::read_to_string(path).map_err(|e| anyhow!("no se pudo leer {}: {e}", path.display()))?;
    let meshes = creativity_scene::mesh::parse_obj(&text).map_err(|e| anyhow!(e))?;
    let mut s = Scene::default();
    s.ambient = V3(0.08, 0.08, 0.08);
    s.background = V3(0.2, 0.2, 0.22);
    let mat = s.add_material(Material::default());
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for m in &meshes {
        for p in &m.positions {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        s.add_mesh(&m.positions, &m.triangles, mat);
    }
    if s.triangle_count() == 0 {
        return Err(anyhow!("el OBJ no tiene triángulos"));
    }
    s.lights.push(Light::Directional { dir: V3(-0.4, -1.0, -0.5), color: V3(1.0, 1.0, 1.0), intensity: 3.0 });
    let c = V3((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0);
    let r = (V3(hi[0], hi[1], hi[2]) - V3(lo[0], lo[1], lo[2])).len().max(0.01);
    Ok((s, Camera { pos: c + V3(r * 0.6, r * 0.5, r * 1.4), target: c, up: V3(0.0, 1.0, 0.0), fov_y_deg: 45.0 }))
}

fn project_scene(dir: &Path, documento: Option<&str>) -> Result<(Scene, Camera)> {
    let p = creativity_document::Project::open(dir).map_err(|e| anyhow!("no se pudo abrir el proyecto {}: {e}", dir.display()))?;
    let id = match documento {
        Some(d) => crate::scene::id_of(&p, d)?,
        None => p.scenes().next().map(|s| s.document_id.clone()).ok_or_else(|| anyhow!("el proyecto no tiene escenas"))?,
    };
    let doc = p.load_document(&id)?;
    let caches = crate::scene::Caches::default();
    let cs = scene_from_creativity(&doc, &caches.ctx(&p), &[]);
    if cs.parts == 0 {
        return Err(anyhow!("la escena «{}» no tiene piezas visibles", doc.name));
    }
    println!("Escena «{}»: {} piezas{}", doc.name, cs.parts, if cs.camera_from_document { ", cámara del documento" } else { "" });
    Ok((cs.scene, cs.camera))
}

pub fn run(a: RenderArgs) -> Result<()> {
    let (scene, cam) = match (&a.proyecto, &a.obj) {
        (Some(d), _) => project_scene(d, a.documento.as_deref())?,
        (None, Some(p)) => obj_scene(p)?,
        (None, None) => example_scene(),
    };
    let settings = RenderSettings { width: a.ancho, height: a.alto, samples: a.muestras, seed: a.semilla, threads: a.hilos, ..Default::default() };
    let cancel = AtomicBool::new(false);
    let img = if a.rebotes.is_some() || a.sin_ruido {
        let base = if a.rebotes.is_some() { TraceOptions::default() } else { TraceOptions::direct() };
        let o = TraceOptions { bounces: a.rebotes.unwrap_or(base.bounces), denoise: a.sin_ruido, ..base };
        render_with(&scene, &cam, &settings, &o, &cancel, &|_, _| {})
    } else {
        render(&scene, &cam, &settings, &cancel, &|_, _| {})
    }
    .map_err(|e| anyhow!("render fallido: {e}"))?;
    if let Some(d) = a.out.parent() {
        if !d.as_os_str().is_empty() {
            std::fs::create_dir_all(d)?;
        }
    }
    img.save_png(&a.out).map_err(|e| anyhow!("{e}"))?;
    println!("Render {}x{} ({} muestras, semilla {}, {} triángulos) → {}", a.ancho, a.alto, a.muestras, a.semilla, scene.triangle_count(), a.out.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_ejemplo_y_obj() {
        let dir = std::env::temp_dir().join(format!("cc-render-{}", std::process::id()));
        let out = dir.join("a.png");
        run(RenderArgs { out: out.clone(), obj: None, ancho: 32, alto: 24, muestras: 1, semilla: 3, hilos: 2, proyecto: None, documento: None, rebotes: None, sin_ruido: false }).unwrap();
        assert!(std::fs::read(&out).unwrap().starts_with(b"\x89PNG"));
        let obj = dir.join("t.obj");
        std::fs::write(&obj, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
        run(RenderArgs { out: dir.join("b.png"), obj: Some(obj), ancho: 16, alto: 16, muestras: 1, semilla: 1, hilos: 1, proyecto: None, documento: None, rebotes: Some(1), sin_ruido: true }).unwrap();
        assert!(dir.join("b.png").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn render_de_la_escena_de_un_proyecto() {
        let dir = std::env::temp_dir().join(format!("cc-render-proy-{}", uuid::Uuid::new_v4()));
        crate::new_project(&dir, "P").unwrap();
        let args = |documento: Option<&str>, out: &str| RenderArgs {
            out: dir.join(out), obj: None, ancho: 16, alto: 12, muestras: 1, semilla: 1, hilos: 1,
            proyecto: Some(dir.clone()), documento: documento.map(str::to_string), rebotes: Some(1), sin_ruido: true,
        };
        assert!(run(args(None, "vacio.png")).is_err(), "sin escenas no hay render");
        let obj = dir.join("caja.obj");
        std::fs::write(&obj, "o Caja
v 0 0 0
v 2 0 0
v 0 2 0
v 0 0 2
f 1 3 2
f 1 2 4
f 1 4 3
f 2 3 4
").unwrap();
        crate::scene::run(crate::scene::SceneCmd::Import { dir: dir.clone(), scene: "Props".into(), file: obj, onto: None, scale: None, check: false, force: true }).unwrap();
        run(args(None, "a.png")).unwrap();
        run(args(Some("Props"), "b.png")).unwrap();
        assert!(std::fs::read(dir.join("b.png")).unwrap().starts_with(b"\x89PNG"));
        assert!(run(args(Some("Nada"), "c.png")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
