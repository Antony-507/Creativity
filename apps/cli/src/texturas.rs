//! Texturizado por capas PBR (creativity-texturing).

use crate::render_cpu::write_png;
use anyhow::{anyhow, Result};
use clap::{Subcommand, ValueEnum};
use creativity_texturing::{
    bake_recipe, export_recipe, render_thumbnail, BakeSettings, ExportPreset, PaintStroke, ChannelOpacity, Layer, MaterialEntry, MaterialLibrary, Mesh, Origin, Provenance, Recipe,
    Surface,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, ValueEnum)]
pub enum Preajuste {
    /// SurfaceAppearance de Roblox Studio (ColorMap, NormalMap, RoughnessMap, MetalnessMap).
    Studio,
    /// Empaquetado ORM (oclusión, rugosidad, metal) con normales OpenGL.
    Orm,
    /// Empaquetado ORM con normales DirectX.
    Unreal,
}

#[derive(Subcommand)]
pub enum TexturasCmd {
    /// Añade un trazo de pintura (JSON) a la receta; se guarda en la receta y se puede rehacer.
    Pintar {
        receta: PathBuf,
        /// Trazo JSON: pincel, canales y puntos (uv, presión).
        #[arg(long)]
        trazo: PathBuf,
        /// Receta de salida; por defecto se sobrescribe la de entrada.
        #[arg(long)]
        salida: Option<PathBuf>,
    },
    /// Hornea y exporta la receta con un preajuste (Studio, ORM o Unreal).
    Exportar {
        receta: PathBuf,
        salida: PathBuf,
        #[arg(long, value_enum, default_value = "studio")]
        preset: Preajuste,
        #[arg(long, default_value_t = 1024)]
        tam: u32,
        #[arg(long)]
        obj: Option<PathBuf>,
    },
    /// Escribe una receta de ejemplo (JSON) para editarla.
    Ejemplo { receta: PathBuf },
    /// Hornea una receta a PNG (color, rugosidad, metal, altura, normal) sobre un plano o un OBJ con UV.
    Hornear {
        receta: PathBuf,
        /// Carpeta de salida.
        salida: PathBuf,
        #[arg(long)]
        obj: Option<PathBuf>,
        #[arg(long, default_value_t = 256)]
        tam: u32,
        /// Margen de dilatación en texeles.
        #[arg(long, default_value_t = 4)]
        margen: u32,
    },
    /// Guarda una receta en una biblioteca de materiales (con miniatura).
    Guardar {
        biblioteca: PathBuf,
        receta: PathBuf,
        #[arg(long)]
        id: String,
        #[arg(long, default_value = "cli")]
        autor: String,
    },
    /// Lista los materiales de una biblioteca.
    Listar { biblioteca: PathBuf },
}

fn example() -> Recipe {
    let mut r = Recipe::new("Metal oxidado");
    r.push(Layer::new("Metal", Surface { base_color: [0.7, 0.7, 0.72], roughness: 0.25, metallic: 1.0, height: 0.5, normal: [0.0, 0.0, 1.0] }));
    let mut oxido = Layer::new("Óxido", Surface { base_color: [0.55, 0.25, 0.1], roughness: 0.9, metallic: 0.0, height: 0.6, normal: [0.0, 0.0, 1.0] });
    oxido.opacity = ChannelOpacity::uniform(0.4);
    r.push(oxido);
    r
}

fn read_recipe(p: &Path) -> Result<Recipe> {
    let s = std::fs::read_to_string(p).map_err(|e| anyhow!("no se pudo leer {}: {e}", p.display()))?;
    serde_json::from_str(&s).map_err(|e| anyhow!("receta no válida: {e}"))
}

fn plane() -> Mesh {
    let mut m = Mesh {
        positions: vec![[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0]],
        uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        indices: vec![0, 1, 2, 0, 2, 3],
        ..Default::default()
    };
    m.compute_normals();
    m
}

fn obj_mesh(p: &Path) -> Result<Mesh> {
    let text = std::fs::read_to_string(p).map_err(|e| anyhow!("no se pudo leer {}: {e}", p.display()))?;
    let mut out = Mesh::default();
    for m in creativity_scene::mesh::parse_obj(&text).map_err(|e| anyhow!(e))? {
        if m.uvs.len() != m.positions.len() {
            return Err(anyhow!("la malla «{}» no tiene coordenadas UV", m.name));
        }
        let base = out.positions.len() as u32;
        out.positions.extend(&m.positions);
        // OBJ en la escena: V crece hacia abajo; el horneado espera V hacia arriba.
        out.uvs.extend(m.uvs.iter().map(|uv| [uv[0], 1.0 - uv[1]]));
        out.indices.extend(m.triangles.iter().flatten().map(|i| i + base));
    }
    out.compute_normals();
    Ok(out)
}

fn to8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn gray(m: &creativity_texturing::Map<f32>) -> Vec<u8> {
    m.data.iter().flat_map(|&v| [to8(v), to8(v), to8(v), 255]).collect()
}

pub fn run(cmd: TexturasCmd) -> Result<()> {
    match cmd {
        TexturasCmd::Ejemplo { receta } => {
            std::fs::write(&receta, serde_json::to_string_pretty(&example())?)?;
            println!("Receta de ejemplo escrita en {}", receta.display());
            Ok(())
        }
        TexturasCmd::Hornear { receta, salida, obj, tam, margen } => {
            let r = read_recipe(&receta)?;
            let mesh = match &obj {
                Some(p) => obj_mesh(p)?,
                None => plane(),
            };
            let curv = mesh.vertex_curvature();
            let b = bake_recipe(&r, &mesh, Some(&curv), None, &BakeSettings { width: tam, height: tam, margin: margen }).map_err(|e| anyhow!("{e}"))?;
            std::fs::create_dir_all(&salida)?;
            let color: Vec<u8> = b.base_color.data.iter().flat_map(|c| [to8(c[0]), to8(c[1]), to8(c[2]), 255]).collect();
            let normal: Vec<u8> = b.normal.data.iter().flat_map(|n| [to8(n[0] * 0.5 + 0.5), to8(n[1] * 0.5 + 0.5), to8(n[2] * 0.5 + 0.5), 255]).collect();
            write_png(&salida.join("color.png"), tam, tam, &color)?;
            write_png(&salida.join("rugosidad.png"), tam, tam, &gray(&b.roughness))?;
            write_png(&salida.join("metal.png"), tam, tam, &gray(&b.metallic))?;
            write_png(&salida.join("altura.png"), tam, tam, &gray(&b.height))?;
            write_png(&salida.join("normal.png"), tam, tam, &normal)?;
            println!("«{}» horneada a {tam}x{tam} sobre {} triángulos → {}", r.name, mesh.triangle_count(), salida.display());
            Ok(())
        }
        TexturasCmd::Pintar { receta, trazo, salida } => {
            let mut r = read_recipe(&receta)?;
            let t = std::fs::read_to_string(&trazo).map_err(|e| anyhow!("no se pudo leer {}: {e}", trazo.display()))?;
            let stroke: PaintStroke = serde_json::from_str(&t).map_err(|e| anyhow!("trazo no válido: {e}"))?;
            if stroke.points.is_empty() {
                return Err(anyhow!("el trazo no tiene puntos"));
            }
            let dabs = stroke.dabs().len();
            r.paint_stroke(stroke);
            let out = salida.unwrap_or(receta);
            std::fs::write(&out, serde_json::to_string_pretty(&r)?)?;
            println!("Trazo añadido a «{}» ({dabs} toques, {} trazos en total) → {}", r.name, r.paint.strokes.len(), out.display());
            Ok(())
        }
        TexturasCmd::Exportar { receta, salida, preset, tam, obj } => {
            let mut r = read_recipe(&receta)?;
            r.export = Some(match preset {
                Preajuste::Studio => ExportPreset::studio(tam),
                Preajuste::Orm => ExportPreset::orm(tam),
                Preajuste::Unreal => ExportPreset::unreal(tam),
            });
            let mesh = match &obj {
                Some(p) => obj_mesh(p)?,
                None => plane(),
            };
            let files = export_recipe(&r, &mesh, None, &salida).map_err(|e| anyhow!("{e}"))?;
            for f in &files {
                println!("  {}", f.display());
            }
            println!("«{}» exportada con el preajuste {} a {tam}x{tam}: {} mapas → {}", r.name, r.export.as_ref().map_or("", |p| p.name.as_str()), files.len(), salida.display());
            Ok(())
        }
        TexturasCmd::Guardar { biblioteca, receta, id, autor } => {
            let r = read_recipe(&receta)?;
            let lib = MaterialLibrary::open(&biblioteca).map_err(|e| anyhow!("{e}"))?;
            let entry = MaterialEntry {
                id: id.clone(),
                name: r.name.clone(),
                recipe: r.clone(),
                parameters: BTreeMap::new(),
                provenance: Provenance { author: autor, origin: Origin::Own, created: String::new() },
                required_files: vec![],
            };
            let dir = lib.save(&entry, &render_thumbnail(&r, 64)).map_err(|e| anyhow!("{e}"))?;
            println!("Material «{id}» guardado en {}", dir.display());
            Ok(())
        }
        TexturasCmd::Listar { biblioteca } => {
            let lib = MaterialLibrary::open(&biblioteca).map_err(|e| anyhow!("{e}"))?;
            let ids = lib.list().map_err(|e| anyhow!("{e}"))?;
            if ids.is_empty() {
                println!("La biblioteca está vacía");
            }
            for id in ids {
                let e = lib.load(&id).map_err(|e| anyhow!("{e}"))?;
                let falta = lib.missing_files(&id).map_err(|e| anyhow!("{e}"))?;
                println!("{id}  «{}»  {} capas  autor: {}{}", e.name, e.recipe.layers.len(), e.provenance.author, if falta.is_empty() { String::new() } else { format!("  faltan: {}", falta.join(", ")) });
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texturas_de_punta_a_punta() {
        let dir = std::env::temp_dir().join(format!("cc-tex-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rec = dir.join("r.json");
        run(TexturasCmd::Ejemplo { receta: rec.clone() }).unwrap();
        run(TexturasCmd::Hornear { receta: rec.clone(), salida: dir.join("out"), obj: None, tam: 16, margen: 2 }).unwrap();
        for f in ["color", "rugosidad", "metal", "altura", "normal"] {
            assert!(dir.join("out").join(format!("{f}.png")).exists(), "{f}");
        }
        let lib = dir.join("lib");
        run(TexturasCmd::Guardar { biblioteca: lib.clone(), receta: rec, id: "oxido".into(), autor: "prueba".into() }).unwrap();
        run(TexturasCmd::Listar { biblioteca: lib.clone() }).unwrap();
        assert_eq!(MaterialLibrary::open(&lib).unwrap().list().unwrap(), vec!["oxido".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pintar_y_exportar_con_preajustes() {
        let dir = std::env::temp_dir().join(format!("cc-tex-pint-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rec = dir.join("r.json");
        run(TexturasCmd::Ejemplo { receta: rec.clone() }).unwrap();
        let trazo = dir.join("trazo.json");
        let stroke = PaintStroke::new(
            creativity_texturing::Brush::default(),
            creativity_texturing::PaintChannels { base_color: Some([1.0, 0.0, 0.0]), ..Default::default() },
            vec![creativity_texturing::StrokePoint { uv: [0.2, 0.5], pressure: 1.0 }, creativity_texturing::StrokePoint { uv: [0.8, 0.5], pressure: 0.5 }],
        );
        std::fs::write(&trazo, serde_json::to_string(&stroke).unwrap()).unwrap();
        let pintada = dir.join("pintada.json");
        run(TexturasCmd::Pintar { receta: rec.clone(), trazo: trazo.clone(), salida: Some(pintada.clone()) }).unwrap();
        assert_eq!(read_recipe(&pintada).unwrap().paint.strokes.len(), 1);
        assert!(read_recipe(&rec).unwrap().paint.strokes.is_empty(), "la entrada no cambia con --salida");
        std::fs::write(&trazo, "{}").unwrap();
        assert!(run(TexturasCmd::Pintar { receta: rec.clone(), trazo, salida: None }).is_err());
        for (p, nombre, esperado) in [(Preajuste::Studio, "studio", "ColorMap"), (Preajuste::Orm, "orm", "ORM"), (Preajuste::Unreal, "unreal", "ORM")] {
            let out = dir.join(nombre);
            run(TexturasCmd::Exportar { receta: pintada.clone(), salida: out.clone(), preset: p, tam: 16, obj: None }).unwrap();
            let files: Vec<String> = std::fs::read_dir(&out).unwrap().flatten().map(|f| f.file_name().to_string_lossy().into_owned()).collect();
            assert!(files.iter().any(|f| f.contains(esperado)), "{nombre}: {files:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
