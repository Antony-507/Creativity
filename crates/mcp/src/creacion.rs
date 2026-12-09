#![allow(clippy::type_complexity)]
//! Herramientas de los crates de creación: texturas, partículas, render por
//! CPU, interfaz web, relaciones y propuestas (C07, C08).
//!
//! Los cálculos son puros; las escrituras de archivos van solo a `exports/`
//! del proyecto y los cambios del documento pasan por [`EditSession`] como un
//! paso deshacible que devuelve su inverso, igual que `document_apply_commands`.

use super::{bounded, text, Server, ToolSpec};
use creativity_native::render as cpu;
use creativity_particles::{SimConfig, Simulation, VariantSweep};
use creativity_proposals::{self as proposals, OperatorRegistry, OperatorSpec, ParamSpec, ParamType, ParamValue};
use creativity_relations::{self as relations, Assistant, Body, Relations};
use creativity_session::EditSession;
use creativity_particles::{Flipbook, FlipbookLayout, FlipbookSettings, ParticleCamera};
use creativity_proposals::{BurstRequest, MarkerFxManifest, RigSockets};
use creativity_texturing::{bake_recipe, export_recipe, BakeSettings, ExportPreset, Mesh, PaintStroke, Recipe};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

const MAX_STEPS: u64 = 10_000;

fn obj(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required, "additionalProperties": false })
}

pub(crate) const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "texture_bake",
        description: "Hornea una receta de texturizado por capas (PBR) sobre una malla con UV y escribe color base, rugosidad, metalicidad, altura y normal como PNG en exports/textures/. Sin malla usa un plano unitario.",
        read_only: false,
        schema: || obj(json!({
            "recipe": { "type": "object", "description": "Receta de creativity-texturing (name, layers, projection, isolated, height_normal_strength)" },
            "mesh": { "type": "object", "description": "Malla: positions, normals, uvs, indices, face_materials" },
            "width": { "type": "integer", "minimum": 1, "maximum": 2048 },
            "height": { "type": "integer", "minimum": 1, "maximum": 2048 },
            "margin": { "type": "integer", "minimum": 0, "maximum": 64 },
            "name": { "type": "string", "description": "Prefijo de los archivos" }
        }), &["recipe"]),
    },
    ToolSpec {
        name: "particles_simulate",
        description: "Simula partículas de forma determinista en la CPU y resume el resultado: partículas vivas, coste (partícula-pasos), colisiones y límites.",
        read_only: true,
        schema: || obj(json!({
            "config": { "type": "object", "description": "SimConfig de creativity-particles" },
            "steps": { "type": "integer", "minimum": 0, "maximum": MAX_STEPS }
        }), &["config", "steps"]),
    },
    ToolSpec {
        name: "particles_variants",
        description: "Barre variantes de una simulación (semillas, viento, densidad) con coste de cada una y la más barata. Máximo 64 combinaciones.",
        read_only: true,
        schema: || obj(json!({ "sweep": { "type": "object", "description": "VariantSweep de creativity-particles" } }), &["sweep"]),
    },
    ToolSpec {
        name: "render_cpu",
        description: "Renderiza por CPU (trazado de rayos) y guarda el PNG en exports/render/. Con `document` renderiza una escena del proyecto (nombre o id; usa su cámara y luz de Render si las tiene); si no, las mallas, luces y cámara dadas. `bounces` añade luz indirecta y `denoise` aplica el filtro bilateral.",
        read_only: false,
        schema: || {
            let v3 = json!({ "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 });
            obj(json!({
                "name": { "type": "string" },
                "meshes": { "type": "array", "minItems": 1, "maxItems": 64, "items": { "type": "object", "properties": {
                    "positions": { "type": "array", "items": v3 }, "triangles": { "type": "array", "items": { "type": "array", "items": { "type": "integer" }, "minItems": 3, "maxItems": 3 } },
                    "color": v3, "metallic": { "type": "number" }, "roughness": { "type": "number" }, "emission": v3
                }, "required": ["positions", "triangles"] } },
                "lights": { "type": "array", "maxItems": 16, "items": { "type": "object", "properties": {
                    "kind": { "type": "string", "enum": ["directional", "point"] }, "direction": v3, "position": v3, "color": v3, "intensity": { "type": "number" }
                }, "required": ["kind"] } },
                "camera": { "type": "object", "properties": { "position": v3, "target": v3, "fov": { "type": "number" } }, "required": ["position", "target"] },
                "ambient": v3, "background": v3,
                "width": { "type": "integer", "minimum": 1, "maximum": 2048 },
                "height": { "type": "integer", "minimum": 1, "maximum": 2048 },
                "samples": { "type": "integer", "minimum": 1, "maximum": 64 },
                "seed": { "type": "integer", "minimum": 0 },
                "document": { "type": "string", "description": "Escena del proyecto (nombre o id) en lugar de mallas" },
                "bounces": { "type": "integer", "minimum": 0, "maximum": 16 },
                "denoise": { "type": "boolean" }
            }), &[])
        },
    },
    ToolSpec {
        name: "webui_export",
        description: "Exporta la interfaz del documento a HTML/CSS o a componentes TSX en exports/web/, con el informe de fidelidad por propiedad.",
        read_only: false,
        schema: || obj(json!({ "format": { "type": "string", "enum": ["html", "tsx"] } }), &["format"]),
    },
    ToolSpec {
        name: "webui_import",
        description: "Lee HTML/CSS o TSX editado fuera y lo convierte en un cambio del documento. Con `check` solo dice qué cambiaría; si no, lo aplica como un paso deshacible y devuelve el inverso. Falla si el proyecto está abierto en la app de escritorio.",
        read_only: false,
        schema: || obj(json!({
            "html": { "type": "string" }, "css": { "type": "string" },
            "tsx": { "type": "array", "items": { "type": "string" }, "maxItems": 64 },
            "check": { "type": "boolean" }
        }), &[]),
    },
    ToolSpec {
        name: "relations_check",
        description: "Valida uniones entre modelos (errores, avisos, ciclos y conjuntos), sugiere uniones para un objeto que se mueve y calcula la exportación a Roblox con sus pérdidas.",
        read_only: true,
        schema: || obj(json!({
            "bodies": { "type": "array", "maxItems": 2000, "items": { "type": "object" }, "description": "Body: id, position, anchored, sockets, group" },
            "relations": { "type": "object", "description": "Relations: joints, collisions" },
            "moving": { "type": "string", "description": "Id del objeto para el que sugerir uniones" },
            "reach": { "type": "number" }
        }), &["bodies"]),
    },
    ToolSpec {
        name: "effect_reduce",
        description: "Genera variantes más baratas de un efecto (menos partículas, atlas menor, menos emisores), mide su coste y elige la más barata que conserva el rasgo prioritario dentro de la tolerancia.",
        read_only: true,
        schema: || obj(json!({
            "spec": { "type": "object", "description": "EffectSpec: config, atlas_size, steps" },
            "priority": { "type": "string", "enum": ["FlashDuration", "Silhouette"] },
            "tolerance": { "type": "number", "minimum": 0 },
            "reductions": { "type": "array", "maxItems": 64, "items": { "type": "object" } }
        }), &["spec", "priority"]),
    },
    ToolSpec {
        name: "seed_trials",
        description: "Prueba un operador sobre varias semillas y devuelve miniaturas, costes y el cambio aplicable (el más barato no vacío). Operadores: densidad, velocidad, vida (parámetro `factor`).",
        read_only: true,
        schema: || obj(json!({
            "operator": { "type": "string", "enum": ["densidad", "velocidad", "vida"] },
            "params": { "type": "object" },
            "base": { "type": "object", "description": "SimConfig de partida" },
            "seeds": { "type": "array", "items": { "type": "integer", "minimum": 0 }, "minItems": 1, "maxItems": 32 },
            "steps": { "type": "integer", "minimum": 0, "maximum": MAX_STEPS },
            "thumbnail_size": { "type": "integer", "minimum": 1, "maximum": 128 }
        }), &["operator", "base", "seeds", "steps"]),
    },
    ToolSpec {
        name: "texture_paint",
        description: "Aplica trazos de pintura reproducibles (pincel, canales y puntos UV con presión) a una receta de texturizado y devuelve la receta resultante. No escribe archivos.",
        read_only: true,
        schema: || obj(json!({
            "recipe": { "type": "object", "description": "Receta de creativity-texturing" },
            "strokes": { "type": "array", "minItems": 1, "maxItems": 256, "items": { "type": "object", "description": "PaintStroke: brush, channels, points [{uv, pressure}]" } }
        }), &["recipe", "strokes"]),
    },
    ToolSpec {
        name: "texture_export",
        description: "Hornea una receta con un preajuste de exportación (studio, orm o unreal) y escribe los mapas PNG en exports/textures/. Sin malla usa un plano unitario.",
        read_only: false,
        schema: || obj(json!({
            "recipe": { "type": "object" },
            "preset": { "type": "string", "enum": ["studio", "orm", "unreal"] },
            "size": { "type": "integer", "minimum": 1, "maximum": 2048 },
            "mesh": { "type": "object" },
            "name": { "type": "string", "description": "Prefijo de los archivos" }
        }), &["recipe", "preset"]),
    },
    ToolSpec {
        name: "particles_flipbook",
        description: "Simula partículas, captura fotogramas y los empaqueta en un atlas de flipbook para ParticleEmitter (Grid2x2/4x4/8x8). Escribe el PNG en exports/flipbooks/ y devuelve la disposición y los avisos de borde.",
        read_only: false,
        schema: || obj(json!({
            "config": { "type": "object", "description": "SimConfig de creativity-particles" },
            "frames": { "type": "integer", "minimum": 1, "maximum": 64 },
            "steps_per_frame": { "type": "integer", "minimum": 1, "maximum": 100 },
            "camera": { "type": "object", "description": "ParticleCamera: axis, center, half_extent, width, height" },
            "layout": { "type": "string", "enum": ["Grid2x2", "Grid4x4", "Grid8x8"] },
            "atlas_size": { "type": "integer", "minimum": 1, "maximum": 1024 },
            "padding": { "type": "integer", "minimum": 0, "maximum": 64 },
            "name": { "type": "string" }
        }), &["config", "frames"]),
    },
    ToolSpec {
        name: "marker_fx",
        description: "Ata ráfagas de partículas a marcadores de un clip del proyecto (con los huesos de su rig) o regenera desde un manifiesto JSON. Devuelve el manifiesto, el controlador Luau y el informe de lo que no viaja a Roblox, y los escribe en exports/fx/.",
        read_only: false,
        schema: || obj(json!({
            "animation": { "type": "string", "description": "Clip del proyecto (nombre o id)" },
            "bursts": { "type": "array", "maxItems": 64, "items": { "type": "object", "description": "BurstRequest: marker, socket, emitter_name, count, emitter" } },
            "attachments": { "type": "array", "maxItems": 64, "items": { "type": "array", "items": { "type": "string" }, "minItems": 2, "maxItems": 2 }, "description": "Pares [attachment, hueso]" },
            "manifest": { "type": "object", "description": "MarkerFxManifest ya hecho, en lugar de animation" },
            "name": { "type": "string" }
        }), &[]),
    },
];

/// Operadores incluidos para C08: escalan un campo de cada emisor.
pub(crate) fn registry() -> OperatorRegistry {
    let mut reg = OperatorRegistry::default();
    let ops: [(&str, &str, fn(&mut creativity_particles::Emitter, f32)); 3] = [
        ("densidad", "Multiplica la densidad de emisión", |e, f| e.density *= f),
        ("velocidad", "Multiplica la velocidad inicial", |e, f| e.speed *= f),
        ("vida", "Multiplica la vida de las partículas", |e, f| e.life *= f),
    ];
    for (id, description, f) in ops {
        let spec = OperatorSpec { id: id.into(), plugin: "creativity".into(), description: description.into(), params: vec![ParamSpec { name: "factor".into(), ty: ParamType::Float, default: Some(ParamValue::Float(1.0)) }] };
        let _ = reg.register(spec, move |p, cfg: &mut SimConfig| {
            let k = p.get("factor").and_then(ParamValue::as_f64).unwrap_or(1.0).clamp(0.0, 100.0) as f32;
            cfg.emitters.iter_mut().for_each(|e| f(e, k));
        });
    }
    reg
}

fn parse<T: serde::de::DeserializeOwned>(args: &Value, key: &str, what: &str) -> Result<T, String> {
    serde_json::from_value(args.get(key).cloned().ok_or_else(|| format!("falta {key}"))?).map_err(|e| format!("{what} no válido: {e}"))
}

fn uint(args: &Value, key: &str, default: u64, min: u64, max: u64) -> Result<u64, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v.as_u64().filter(|n| (min..=max).contains(n)).ok_or_else(|| format!("{key} debe ser un entero entre {min} y {max}")),
    }
}

fn clean(raw: &str, fallback: &str) -> String {
    let c: String = raw.trim().chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).take(60).collect();
    if c.is_empty() { fallback.into() } else { c }
}

/// Carpeta dentro de exports/, la única donde escriben estas herramientas.
fn exports(s: &EditSession, sub: &str) -> Result<PathBuf, String> {
    let dir = s.project.root.join("exports").join(sub);
    std::fs::create_dir_all(&dir).map_err(|e| format!("no se pudo crear exports/{sub}: {e}"))?;
    Ok(dir)
}

fn write(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    creativity_document::write_atomic(path, bytes).map_err(|e| e.to_string())
}

/// PNG de valores ya codificados (sin corrección de gamma): se pasan a lineal
/// para que `save_png` los devuelva tal cual.
fn png(path: &std::path::Path, w: u32, h: u32, rgb: impl Iterator<Item = [f32; 3]>) -> Result<(), String> {
    let mut rgba: Vec<f32> = rgb.flat_map(|c| [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0), 1.0]).collect();
    let mut colour: Vec<f32> = rgba.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    creativity_native::srgb_to_linear(&mut colour);
    for (i, p) in rgba.chunks_mut(4).enumerate() {
        p[..3].copy_from_slice(&colour[i * 3..i * 3 + 3]);
    }
    cpu::RenderImage { width: w, height: h, rgba }.save_png(path).map_err(|e| e.to_string())
}

fn plane() -> Mesh {
    Mesh {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
        normals: vec![],
        uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        indices: vec![0, 1, 2, 0, 2, 3],
        face_materials: vec![],
    }
}

fn v3(v: &Value, default: [f32; 3]) -> Result<cpu::V3, String> {
    if v.is_null() {
        return Ok(default.into());
    }
    let a: [f32; 3] = serde_json::from_value(v.clone()).map_err(|_| "se esperaba un vector de 3 números".to_string())?;
    if a.iter().any(|x| !x.is_finite()) {
        return Err("vector con valores no finitos".into());
    }
    Ok(a.into())
}

fn camera(c: &Value) -> Result<cpu::Camera, String> {
    Ok(cpu::Camera { pos: v3(&c["position"], [0.0, 0.0, 5.0])?, target: v3(&c["target"], [0.0; 3])?, up: cpu::V3(0.0, 1.0, 0.0), fov_y_deg: c["fov"].as_f64().unwrap_or(50.0).clamp(1.0, 170.0) as f32 })
}

fn summary(sim: &Simulation) -> Value {
    let ps = &sim.state.particles;
    let bounds = (!ps.is_empty()).then(|| {
        let (mut lo, mut hi) = (ps[0].position, ps[0].position);
        for p in ps {
            lo = lo.min(p.position);
            hi = hi.max(p.position);
        }
        json!({ "min": lo, "max": hi })
    });
    json!({ "step": sim.state.step, "time": sim.time(), "particles": ps.len(), "particle_steps": sim.state.particle_steps, "collisions": sim.event_log.len(), "bounds": bounds })
}

impl Server {
    /// `None` si la herramienta no es de este módulo.
    pub(crate) fn call_creacion(&mut self, name: &str, args: &Value) -> Option<Result<Value, String>> {
        Some(match name {
            "texture_bake" => self.texture_bake(args),
            "particles_simulate" => (|| {
                let cfg: SimConfig = parse(args, "config", "config")?;
                let steps = uint(args, "steps", 0, 0, MAX_STEPS)?;
                let mut sim = Simulation::new(cfg);
                sim.run(steps);
                Ok(summary(&sim))
            })(),
            "particles_variants" => (|| {
                let sweep: VariantSweep = parse(args, "sweep", "barrido")?;
                if sweep.steps > MAX_STEPS || sweep.thumb_size > 256 {
                    return Err(format!("máximo {MAX_STEPS} pasos y miniaturas de 256"));
                }
                let n = sweep.combinations().len();
                if n > 64 {
                    return Err(format!("demasiadas combinaciones ({n}); máximo 64"));
                }
                let results = sweep.run();
                let cheapest = results.iter().filter(|r| r.cost.final_particles > 0).min_by_key(|r| (r.cost.particle_steps, r.index)).map(|r| r.index);
                let list: Vec<Value> = results.iter().map(|r| json!({ "index": r.index, "params": r.params, "cost": r.cost, "thumbnail": { "width": r.thumbnail.width, "height": r.thumbnail.height } })).collect();
                let chosen = cheapest.and_then(|i| results.iter().find(|r| r.index == i)).map(|r| sweep.choose(r));
                Ok(json!({ "variants": list, "cheapest": cheapest, "chosen": chosen }))
            })(),
            "render_cpu" => self.render_cpu(args),
            "texture_paint" => (|| {
                let mut recipe: Recipe = parse(args, "recipe", "receta")?;
                let strokes: Vec<PaintStroke> = parse(args, "strokes", "lista de trazos")?;
                if strokes.is_empty() || strokes.len() > 256 {
                    return Err("entre 1 y 256 trazos".into());
                }
                for (i, st) in strokes.iter().enumerate() {
                    if st.points.is_empty() || st.points.len() > 10_000 {
                        return Err(format!("trazo {i}: entre 1 y 10 000 puntos"));
                    }
                    if !(st.brush.radius.is_finite() && st.brush.radius > 0.0 && st.brush.radius <= 1.0) {
                        return Err(format!("trazo {i}: el radio del pincel debe estar entre 0 y 1"));
                    }
                    if st.points.iter().any(|p| !p.uv[0].is_finite() || !p.uv[1].is_finite() || !p.pressure.is_finite()) {
                        return Err(format!("trazo {i}: puntos con valores no finitos"));
                    }
                }
                let n = strokes.len();
                for st in strokes {
                    recipe.paint_stroke(st);
                }
                Ok(json!({ "recipe": recipe, "strokes_added": n }))
            })(),
            "texture_export" => self.texture_export(args),
            "particles_flipbook" => self.particles_flipbook(args),
            "marker_fx" => self.marker_fx(args),
            "webui_export" => self.webui_export(args),
            "webui_import" => self.webui_import(args),
            "relations_check" => (|| {
                let bodies: Vec<Body> = parse(args, "bodies", "lista de objetos")?;
                let rel: Relations = match args.get("relations") {
                    None | Some(Value::Null) => Relations::default(),
                    Some(_) => parse(args, "relations", "relaciones")?,
                };
                let mut assistant = Assistant::default();
                if let Some(r) = args.get("reach").and_then(Value::as_f64) {
                    assistant.reach = (r as f32).clamp(0.0, 1000.0);
                }
                let moving = text(args, "moving");
                let suggestions = if moving.is_empty() {
                    vec![]
                } else {
                    let b = bodies.iter().find(|b| b.id == moving).ok_or_else(|| format!("no hay ningún objeto «{moving}»"))?;
                    assistant.suggest(b, &bodies, &rel)
                };
                let issues = rel.validate(&bodies);
                Ok(json!({
                    "valid": !issues.iter().any(|i| i.error),
                    "issues": issues,
                    "cycles": rel.cycles(),
                    "roots": rel.roots(&bodies),
                    "assemblies": rel.assemblies(),
                    "suggestions": suggestions,
                    "roblox": relations::export_roblox(&rel)
                }))
            })(),
            "effect_reduce" => (|| {
                let spec: proposals::EffectSpec = parse(args, "spec", "efecto")?;
                if spec.steps > MAX_STEPS || spec.atlas_size > 8192 {
                    return Err(format!("máximo {MAX_STEPS} pasos y atlas de 8192"));
                }
                let priority: proposals::PriorityTrait = parse(args, "priority", "rasgo prioritario")?;
                let tolerance = args.get("tolerance").and_then(Value::as_f64).unwrap_or(0.1) as f32;
                let reductions: Vec<proposals::Reduction> = match args.get("reductions") {
                    None | Some(Value::Null) => proposals::default_reductions(&spec),
                    Some(_) => parse(args, "reductions", "reducciones")?,
                };
                Ok(serde_json::to_value(proposals::reduce_cost(&spec, &reductions, priority, tolerance)).unwrap_or_default())
            })(),
            "seed_trials" => (|| {
                let steps = uint(args, "steps", 0, 0, MAX_STEPS)?;
                let size = uint(args, "thumbnail_size", 32, 1, 128)?;
                let seeds = args.get("seeds").and_then(Value::as_array).map_or(0, Vec::len);
                if seeds == 0 || seeds > 32 {
                    return Err("entre 1 y 32 semillas".into());
                }
                let req = json!({ "operator": args.get("operator"), "params": args.get("params").cloned().unwrap_or(json!({})), "base": args.get("base"), "seeds": args.get("seeds"), "steps": steps, "thumbnail_size": size });
                let out = proposals::handle_mcp(&registry(), &req.to_string())?;
                serde_json::from_str(&out).map_err(|e| e.to_string())
            })(),
            _ => return None,
        })
    }

    fn texture_bake(&self, args: &Value) -> Result<Value, String> {
        let recipe: Recipe = parse(args, "recipe", "receta")?;
        let mesh: Mesh = match args.get("mesh") {
            None | Some(Value::Null) => plane(),
            Some(_) => parse(args, "mesh", "malla")?,
        };
        if mesh.positions.len() > 1_000_000 {
            return Err("malla demasiado grande (máximo 1 000 000 vértices)".into());
        }
        let w = uint(args, "width", 256, 1, 2048)? as u32;
        let h = uint(args, "height", 256, 1, 2048)? as u32;
        let margin = uint(args, "margin", 4, 0, 64)? as u32;
        let baked = bake_recipe(&recipe, &mesh, None, None, &BakeSettings { width: w, height: h, margin }).map_err(|e| e.to_string())?;
        let s = self.read()?;
        let dir = exports(&s, "textures")?;
        let base = clean(text(args, "name"), &clean(&recipe.name, "textura"));
        let mut files = Vec::new();
        let mut put = |suffix: &str, data: Vec<[f32; 3]>| -> Result<(), String> {
            let p = dir.join(format!("{base}_{suffix}.png"));
            if suffix == "basecolor" {
                // Color base lineal: save_png lo pasa a sRGB.
                let rgba = data.iter().flat_map(|c| [c[0], c[1], c[2], 1.0]).collect();
                cpu::RenderImage { width: w, height: h, rgba }.save_png(&p).map_err(|e| e.to_string())?;
            } else {
                png(&p, w, h, data.into_iter())?;
            }
            files.push(p);
            Ok(())
        };
        put("basecolor", baked.base_color.data.clone())?;
        put("roughness", baked.roughness.data.iter().map(|&v| [v; 3]).collect())?;
        put("metallic", baked.metallic.data.iter().map(|&v| [v; 3]).collect())?;
        put("height", baked.height.data.iter().map(|&v| [v; 3]).collect())?;
        put("normal", baked.normal.data.iter().map(|n| [n[0] * 0.5 + 0.5, n[1] * 0.5 + 0.5, n[2] * 0.5 + 0.5]).collect())?;
        let covered = baked.coverage.data.iter().filter(|&&c| c).count();
        Ok(json!({ "recipe": recipe.name, "width": w, "height": h, "files": files, "coverage": covered as f64 / (w as f64 * h as f64) }))
    }

    fn render_cpu(&self, args: &Value) -> Result<Value, String> {
        let settings = cpu::RenderSettings {
            width: uint(args, "width", 320, 1, 2048)? as u32,
            height: uint(args, "height", 240, 1, 2048)? as u32,
            samples: uint(args, "samples", 4, 1, 64)? as u32,
            seed: uint(args, "seed", 1, 0, u64::MAX)?,
            ..Default::default()
        };
        let bounces = uint(args, "bounces", 0, 0, 16)? as u32;
        let denoise = args.get("denoise").and_then(Value::as_bool).unwrap_or(false);
        let opts = if bounces == 0 { cpu::TraceOptions { denoise, ..cpu::TraceOptions::direct() } } else { cpu::TraceOptions { bounces, denoise, ..Default::default() } };
        let s = self.read()?;
        let document = text(args, "document");
        let (scene, cam, from_doc, parts) = if !document.is_empty() {
            if args.get("meshes").is_some() {
                return Err("indica document o meshes, no ambos".into());
            }
            let r = s.project.scenes().find(|g| g.name == document || g.document_id.to_string() == document).ok_or_else(|| format!("no hay ninguna escena «{document}»"))?;
            let doc = s.project.load_document(&r.document_id).map_err(|e| e.to_string())?;
            let caches = super::Caches::default();
            let cs = creativity_native::render::scene_from_creativity(&doc, &caches.ctx(&s), &[]);
            let cam = match args.get("camera") {
                None | Some(Value::Null) => cs.camera,
                Some(c) => camera(c)?,
            };
            (cs.scene, cam, Some(cs.camera_from_document), Some(cs.parts))
        } else {
            let mut scene = cpu::Scene::default();
            let meshes = args.get("meshes").and_then(Value::as_array).filter(|m| !m.is_empty() && m.len() <= 64).ok_or("hacen falta entre 1 y 64 mallas (o document)")?;
            for (i, m) in meshes.iter().enumerate() {
                let pos: Vec<[f32; 3]> = serde_json::from_value(m.get("positions").cloned().unwrap_or_default()).map_err(|e| format!("malla {i}: posiciones no válidas: {e}"))?;
                let tris: Vec<[u32; 3]> = serde_json::from_value(m.get("triangles").cloned().unwrap_or_default()).map_err(|e| format!("malla {i}: triángulos no válidos: {e}"))?;
                if tris.iter().flatten().any(|&t| t as usize >= pos.len()) {
                    return Err(format!("malla {i}: un triángulo apunta a un vértice que no existe"));
                }
                if tris.len() > 2_000_000 {
                    return Err(format!("malla {i}: demasiados triángulos"));
                }
                let mat = cpu::Material {
                    base_color: v3(&m["color"], [0.8, 0.8, 0.8])?,
                    metallic: m["metallic"].as_f64().unwrap_or(0.0).clamp(0.0, 1.0) as f32,
                    roughness: m["roughness"].as_f64().unwrap_or(0.5).clamp(0.0, 1.0) as f32,
                    emission: v3(&m["emission"], [0.0; 3])?,
                };
                let id = scene.add_material(mat);
                scene.add_mesh(&pos, &tris, id);
            }
            for l in args.get("lights").and_then(Value::as_array).into_iter().flatten() {
                let color = v3(&l["color"], [1.0; 3])?;
                let intensity = l["intensity"].as_f64().unwrap_or(1.0) as f32;
                scene.lights.push(match l["kind"].as_str() {
                    Some("directional") => cpu::Light::Directional { dir: v3(&l["direction"], [0.0, -1.0, 0.0])?, color, intensity },
                    Some("point") => cpu::Light::Point { pos: v3(&l["position"], [0.0, 5.0, 0.0])?, color, intensity },
                    _ => return Err("cada luz necesita kind: directional o point".into()),
                });
            }
            if scene.lights.is_empty() {
                scene.lights.push(cpu::Light::Directional { dir: cpu::V3(-0.4, -1.0, -0.3), color: cpu::V3(1.0, 1.0, 1.0), intensity: 2.0 });
            }
            scene.ambient = v3(&args["ambient"], [0.05; 3])?;
            scene.background = v3(&args["background"], [0.1, 0.1, 0.12])?;
            let cam = camera(args.get("camera").ok_or("falta camera")?)?;
            (scene, cam, None, None)
        };
        let img = cpu::render_with(&scene, &cam, &settings, &opts, &AtomicBool::new(false), &|_, _| {}).map_err(|e| e.to_string())?;
        let fallback = if document.is_empty() { "render".to_string() } else { clean(document, "render") };
        let path = exports(&s, "render")?.join(format!("{}.png", clean(text(args, "name"), &fallback)));
        img.save_png(&path).map_err(|e| e.to_string())?;
        Ok(json!({ "path": path, "width": img.width, "height": img.height, "triangles": scene.triangle_count(), "samples": settings.samples, "bounces": bounces, "denoised": denoise, "parts": parts, "camera_from_document": from_doc }))
    }

    fn texture_export(&self, args: &Value) -> Result<Value, String> {
        let mut recipe: Recipe = parse(args, "recipe", "receta")?;
        let mesh: Mesh = match args.get("mesh") {
            None | Some(Value::Null) => plane(),
            Some(_) => parse(args, "mesh", "malla")?,
        };
        if mesh.positions.len() > 1_000_000 {
            return Err("malla demasiado grande (máximo 1 000 000 vértices)".into());
        }
        let size = uint(args, "size", 512, 1, 2048)? as u32;
        let preset = match text(args, "preset") {
            "studio" => ExportPreset::studio(size),
            "orm" => ExportPreset::orm(size),
            "unreal" => ExportPreset::unreal(size),
            other => return Err(format!("preajuste desconocido «{other}»: usa studio, orm o unreal")),
        };
        let preset_name = preset.name.clone();
        recipe.export = Some(preset);
        recipe.name = clean(text(args, "name"), &clean(&recipe.name, "textura"));
        let s = self.read()?;
        let dir = exports(&s, "textures")?;
        let files = export_recipe(&recipe, &mesh, None, &dir).map_err(|e| format!("no se pudo exportar la receta: {e}"))?;
        if files.iter().any(|f| !f.starts_with(&dir)) {
            return Err("la exportación intentó escribir fuera de exports/textures/".into());
        }
        Ok(json!({ "recipe": recipe.name, "preset": preset_name, "size": size, "files": files }))
    }

    fn particles_flipbook(&self, args: &Value) -> Result<Value, String> {
        let cfg: SimConfig = parse(args, "config", "config")?;
        let frames = uint(args, "frames", 16, 1, 64)? as usize;
        let spf = uint(args, "steps_per_frame", 2, 1, 100)?;
        let atlas_size = uint(args, "atlas_size", 512, 1, 1024)? as u32;
        let padding = uint(args, "padding", 2, 0, 64)? as u32;
        let layout: FlipbookLayout = match args.get("layout") {
            None | Some(Value::Null) => FlipbookLayout::for_frames(frames).ok_or("más de 64 fotogramas")?,
            Some(_) => parse(args, "layout", "disposición")?,
        };
        let cell = (atlas_size / layout.columns()).max(1);
        let cam: ParticleCamera = match args.get("camera") {
            None | Some(Value::Null) => ParticleCamera { axis: creativity_particles::ViewAxis::Front, center: creativity_particles::Vec3::new(0.0, 0.0, 0.0), half_extent: 5.0, width: cell, height: cell },
            Some(_) => parse(args, "camera", "cámara")?,
        };
        if cam.width == 0 || cam.height == 0 || cam.width > 1024 || cam.height > 1024 || !(cam.half_extent.is_finite() && cam.half_extent > 0.0) {
            return Err("la cámara necesita tamaño entre 1 y 1024 y half_extent positivo".into());
        }
        let mut sim = Simulation::new(cfg);
        let imgs = creativity_particles::capture_particles(&mut sim, frames, spf, &cam);
        let fb = Flipbook::build(&imgs, FlipbookSettings { layout, atlas_size, padding, ..Default::default() }).map_err(|e| e.to_string())?;
        let s = self.read()?;
        let path = exports(&s, "flipbooks")?.join(format!("{}.png", clean(text(args, "name"), "flipbook")));
        write(&path, &fb.to_png())?;
        Ok(json!({ "path": path, "layout": layout.studio_name(), "columns": layout.columns(), "atlas_size": atlas_size, "cell_inner": fb.cell_inner, "frames": fb.frame_count, "warnings": fb.warnings, "particles": sim.state.particles.len() }))
    }

    fn marker_fx(&self, args: &Value) -> Result<Value, String> {
        let s = self.read()?;
        let animation = text(args, "animation");
        let manifest = match (animation.is_empty(), args.get("manifest").filter(|m| !m.is_null())) {
            (false, None) => {
                let bursts: Vec<BurstRequest> = parse(args, "bursts", "lista de ráfagas")?;
                if bursts.is_empty() || bursts.len() > 64 {
                    return Err("entre 1 y 64 ráfagas".into());
                }
                let d = creativity_animation::flow::load(&s.project, animation)?;
                let clip = creativity_animation::clip::Clip::read(&d)?;
                let scene = creativity_animation::flow::scene_of(&s.project, &d)?;
                let rig = creativity_scene::rig::read(&scene, &clip.rig)?;
                let mut sockets = RigSockets::from_rig(&rig, |id| scene.get(id).map(|n| n.name.clone()));
                let pairs: Vec<(String, String)> = match args.get("attachments") {
                    None | Some(Value::Null) => vec![],
                    Some(_) => parse(args, "attachments", "lista de attachments")?,
                };
                for (a, b) in pairs {
                    if !sockets.bones.contains(&b) {
                        return Err(format!("el attachment «{a}» apunta a un hueso que no está en el rig: «{b}»"));
                    }
                    sockets = sockets.with_attachment(&a, &b);
                }
                let mut m = MarkerFxManifest::new(&clip, &sockets);
                for b in &bursts {
                    m.place(&clip, &sockets, b).map_err(|e| e.to_string())?;
                }
                m
            }
            (true, Some(v)) => MarkerFxManifest::from_json(&v.to_string()).map_err(|e| format!("manifiesto no válido: {e}"))?,
            _ => return Err("indica animation (con bursts) o manifest, no ambos".into()),
        };
        let dir = exports(&s, "fx")?;
        let base = clean(text(args, "name"), &clean(&manifest.clip, "fx"));
        let report = manifest.report();
        let luau = manifest.luau();
        let files = [(format!("{base}.fx.json"), manifest.to_json()), (format!("{base}.lua"), luau.clone()), (format!("{base}_informe.txt"), report.join("\n"))];
        let mut paths = Vec::new();
        for (f, body) in files {
            let p = dir.join(f);
            write(&p, body.as_bytes())?;
            paths.push(p);
        }
        Ok(json!({ "manifest": manifest, "luau": luau, "report": report, "files": paths }))
    }

    fn webui_export(&self, args: &Value) -> Result<Value, String> {
        let s = self.read()?;
        let dir = exports(&s, "web")?;
        let base = clean(&s.doc.name, "interfaz");
        let (files, report) = match text(args, "format") {
            "html" => {
                let css_name = format!("{base}.css");
                let e = creativity_webui::export_html(&s.doc, &css_name);
                let (h, c) = (dir.join(format!("{base}.html")), dir.join(&css_name));
                write(&h, e.html.as_bytes())?;
                write(&c, e.css.as_bytes())?;
                (vec![h, c], e.report)
            }
            "tsx" => {
                let e = creativity_webui::export_tsx(&s.doc);
                let mut files = Vec::new();
                for sc in &e.screens {
                    let p = dir.join(clean(sc.file_name.trim_end_matches(".tsx"), "Pantalla") + ".tsx");
                    write(&p, sc.source.as_bytes())?;
                    files.push(p);
                }
                (files, e.report)
            }
            other => return Err(format!("formato desconocido «{other}»: usa html o tsx")),
        };
        Ok(json!({ "files": files, "summary": report.summary(), "details": report.details() }))
    }

    fn webui_import(&self, args: &Value) -> Result<Value, String> {
        let tsx: Vec<String> = match args.get("tsx") {
            None | Some(Value::Null) => vec![],
            Some(_) => parse(args, "tsx", "lista de TSX")?,
        };
        let html = args.get("html").and_then(Value::as_str);
        let check = args.get("check").and_then(Value::as_bool).unwrap_or(false);
        let import = |doc: &creativity_document::Document| match (html, tsx.is_empty()) {
            (Some(h), true) => creativity_webui::import_html(doc, h, args.get("css").and_then(Value::as_str).unwrap_or("")),
            (None, false) => creativity_webui::import_tsx(doc, &tsx.iter().map(String::as_str).collect::<Vec<_>>()),
            _ => Err("indica html (y css) o tsx, no ambos".into()),
        };
        if check {
            let s = self.read()?;
            let imp = import(&s.doc)?;
            return Ok(json!({ "applied": false, "changes": imp.changes, "unreflected": imp.unreflected, "verified": imp.verified }));
        }
        let mut s = self.write()?;
        let imp = import(&s.doc)?;
        let Some(cmd) = imp.command.clone() else {
            return Ok(json!({ "applied": false, "changes": [], "unreflected": imp.unreflected, "message": "el código coincide con el documento; no hay nada que cambiar" }));
        };
        bounded(&s.doc, &cmd)?;
        s.execute(cmd, None, "mcp").map_err(|e| e.to_string())?;
        let inverse = s.history.last_inverse().cloned();
        s.save().map_err(|e| e.to_string())?;
        Ok(json!({ "applied": true, "revision": s.doc.revision, "inverse": inverse, "changes": imp.changes, "unreflected": imp.unreflected, "verified": imp.verified }))
    }
}
