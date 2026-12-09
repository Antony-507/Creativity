//! Creativity's own MCP server (plan §13, backlog C011), stdio transport.
//!
//! It exposes the same command layer as the UI and CLI. Reads use the saved
//! document; writes take the project lock through [`EditSession`], so they
//! are refused while the desktop app has the project open (one writer).
//! Every call is recorded in `journal/mcp.log` (tool, filtered arguments,
//! result) without secrets.

use creativity_animation::{
    clip, diagnose, export, flow as anim, ops as anim_ops, template, Bound,
};
use creativity_commands::{Command, REGISTRY};
use creativity_document::Document;
use creativity_graphics::{derive, presets, render};
use creativity_jobs::{JobState, Jobs};
use creativity_scene::contract::{self, Level};
use creativity_scene::scene::{self, Ctx, Meshes};
use creativity_scene::{flow, link, studio};
use creativity_session::{EditSession, LockError};
use creativity_sync::{Snapshot, SyncState};
use creativity_timeline::{
    deliver, export as video_export, flow as video, media, seq, time, Rate, Stage,
};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub mod client;
mod creacion;
pub mod ext;

pub const PROTOCOL_VERSION: &str = "2025-06-18";

pub struct Server {
    dir: PathBuf,
    jobs: Jobs,
}

struct ToolSpec {
    name: &'static str,
    description: &'static str,
    read_only: bool,
    schema: fn() -> Value,
}

fn empty() -> Value {
    json!({ "type": "object", "properties": {}, "additionalProperties": false })
}

fn scene_schema() -> Value {
    json!({ "type": "object", "properties": { "scene": { "type": "string", "description": "Nombre o id" } }, "required": ["scene"], "additionalProperties": false })
}

fn video_schema() -> Value {
    json!({ "type": "object", "properties": { "video": { "type": "string", "description": "Nombre o id" } }, "required": ["video"], "additionalProperties": false })
}

fn anim_schema() -> Value {
    json!({ "type": "object", "properties": { "animation": { "type": "string", "description": "Nombre o id" } }, "required": ["animation"], "additionalProperties": false })
}

const TOOLS: &[ToolSpec] = &[
    ToolSpec { name: "project_inspect", description: "Estructura del proyecto: manifiesto, árbol del documento UI, revisión y comandos disponibles.", read_only: true, schema: empty },
    ToolSpec {
        name: "assets_search",
        description: "Busca imágenes del catálogo del proyecto por nombre o ruta, con sus usos y enlaces publicados.",
        read_only: true,
        schema: || json!({ "type": "object", "properties": { "query": { "type": "string" } }, "additionalProperties": false }),
    },
    ToolSpec {
        name: "document_apply_commands",
        description: "Aplica comandos tipados (create_node, set_property, rename, reparent, delete_node, set_meta, set_design, group) como un solo paso deshacible. Devuelve el comando inverso para revertir. Falla si el proyecto está abierto en la app de escritorio.",
        read_only: false,
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "label": { "type": "string" },
                    "commands": { "type": "array", "items": { "type": "object" }, "description": "Formato JSON de creativity-commands, p. ej. {\"command\":\"set_property\",\"id\":\"node-…\",\"property\":\"Text\",\"value\":{\"type\":\"string\",\"value\":\"Hola\"}}" }
                },
                "required": ["commands"],
                "additionalProperties": false
            })
        },
    },
    ToolSpec { name: "export_preview", description: "Calcula la exportación a Roblox sin publicar nada: propiedades editables, avisos y pérdidas.", read_only: true, schema: empty },
    ToolSpec {
        name: "export_run",
        description: "Exporta el documento como .rbxmx a la carpeta exports/ del proyecto (única carpeta autorizada).",
        read_only: false,
        schema: || json!({ "type": "object", "properties": { "name": { "type": "string", "description": "Nombre del archivo sin extensión" } }, "additionalProperties": false }),
    },
    ToolSpec { name: "compatibility_report", description: "Explica cada pérdida de exportación por nodo y propiedad (mapa de fidelidad Roblox).", read_only: true, schema: empty },
    ToolSpec { name: "roblox_diff", description: "Operaciones que se enviarían a cada place de Studio sincronizado antes, comparando con el último estado confirmado. Solo lectura.", read_only: true, schema: empty },
    ToolSpec { name: "ui_rehearse", description: "Ensaya la interfaz en cinco pantallas, cada estado simulado y con texto un 40 % más largo: fuera de pantalla, texto cortado, contraste, botones superpuestos o pequeños.", read_only: true, schema: empty },
    ToolSpec {
        name: "ui_insert_template",
        description: "Inserta una plantilla editable en el primer ScreenGui.",
        read_only: false,
        schema: || json!({ "type": "object", "properties": { "id": { "type": "string", "enum": creativity_ui_editor::templates::TEMPLATES.iter().map(|t| t.id).collect::<Vec<_>>() } }, "required": ["id"], "additionalProperties": false }),
    },
    ToolSpec { name: "code_read", description: "La interfaz como Luau declarativo (UI.Clase({ id, Name, propiedades }, { hijos })), tal como está en code/ui.luau con sus comentarios, puesta al día con el documento.", read_only: true, schema: empty },
    ToolSpec {
        name: "code_patch",
        description: "Aplica un Luau declarativo completo al documento como un solo paso deshacible y lo guarda en code/ui.luau. Los objetos sin id reciben uno. Con un error no cambia nada y dice la línea.",
        read_only: false,
        schema: || json!({ "type": "object", "properties": { "source": { "type": "string" } }, "required": ["source"], "additionalProperties": false }),
    },
    ToolSpec { name: "luau_export", description: "Escribe los módulos Luau tipados de los componentes en exports/luau. No toca los archivos del usuario.", read_only: false, schema: empty },
    ToolSpec { name: "graphics_list", description: "Gráficos del proyecto: capas, salidas, estados y qué imágenes de la interfaz los muestran y si están al día.", read_only: true, schema: empty },
    ToolSpec {
        name: "graphic_new",
        description: "Crea un gráfico a partir de una plantilla.",
        read_only: false,
        schema: || json!({ "type": "object", "properties": { "preset": { "type": "string", "enum": presets::PRESETS.iter().map(|p| p.id).collect::<Vec<_>>() }, "name": { "type": "string" } }, "required": ["preset"], "additionalProperties": false }),
    },
    ToolSpec {
        name: "graphic_apply_commands",
        description: "Aplica comandos tipados a un gráfico como un solo paso. Devuelve el comando inverso. La interfaz no cambia hasta graphics_update.",
        read_only: false,
        schema: || json!({ "type": "object", "properties": { "graphic": { "type": "string", "description": "Nombre o id" }, "label": { "type": "string" }, "commands": { "type": "array", "items": { "type": "object" } } }, "required": ["graphic", "commands"], "additionalProperties": false }),
    },
    ToolSpec {
        name: "graphic_export",
        description: "Escribe todas las salidas y atlas de un gráfico en exports/ con su manifiesto (única carpeta autorizada).",
        read_only: false,
        schema: || json!({ "type": "object", "properties": { "graphic": { "type": "string" } }, "required": ["graphic"], "additionalProperties": false }),
    },
    ToolSpec { name: "graphics_update", description: "Actualiza las imágenes de la interfaz que muestran gráficos que cambiaron, como un paso deshacible y con traza. No sube ni publica nada.", read_only: false, schema: empty },
    ToolSpec { name: "scenes_list", description: "Escenas 3D: árbol, coste por perfil de cada modelo, cámaras y sus usos, y qué está desactualizado.", read_only: true, schema: empty },
    ToolSpec {
        name: "scene_new",
        description: "Crea una escena 3D vacía.",
        read_only: false,
        schema: || json!({ "type": "object", "properties": { "name": { "type": "string" } }, "required": ["name"], "additionalProperties": false }),
    },
    ToolSpec {
        name: "scene_import",
        description: "Importa un modelo (glb, gltf, obj; fbx y blend con Blender) que esté en la carpeta inbox/ del proyecto, única autorizada. Con `onto` actualiza un modelo ya importado conservando lo editado aquí. Con `check` solo dice qué cambiaría. No importa si rompe el contrato de assets.",
        read_only: false,
        schema: || json!({ "type": "object", "properties": { "scene": { "type": "string" }, "file": { "type": "string", "description": "Nombre de archivo dentro de inbox/" }, "onto": { "type": "string", "description": "Nombre o id" }, "scale": { "type": "number" }, "check": { "type": "boolean" } }, "required": ["scene", "file"], "additionalProperties": false }),
    },
    ToolSpec {
        name: "scene_apply_commands",
        description: "Aplica comandos tipados a una escena como un solo paso. Rechaza los que la dejen mal formada. Devuelve el comando inverso. Studio no cambia hasta que el usuario envía.",
        read_only: false,
        schema: || json!({ "type": "object", "properties": { "scene": { "type": "string", "description": "Nombre o id" }, "label": { "type": "string" }, "commands": { "type": "array", "items": { "type": "object" } } }, "required": ["scene", "commands"], "additionalProperties": false }),
    },
    ToolSpec { name: "scene_check", description: "Contrato de assets de una escena: cada problema con su pieza, regla y caras, y qué se verá distinto en Studio.", read_only: true, schema: scene_schema },
    ToolSpec {
        name: "scene_export",
        description: "Escribe una escena, o un modelo suyo, como .glb u .obj en exports/ (única carpeta autorizada).",
        read_only: false,
        schema: || json!({ "type": "object", "properties": { "scene": { "type": "string" }, "of": { "type": "string" }, "format": { "type": "string", "enum": ["glb", "obj"] } }, "required": ["scene"], "additionalProperties": false }),
    },
    ToolSpec { name: "scenes_missing", description: "Mallas y texturas que Studio aún no tiene, y por tanto no se enviarían.", read_only: true, schema: empty },
    ToolSpec {
        name: "scene_extrude",
        description: "Da volumen a capas vectoriales de un gráfico dentro de una escena; siguen a su vector.",
        read_only: false,
        schema: || json!({ "type": "object", "properties": { "scene": { "type": "string" }, "graphic": { "type": "string" }, "layers": { "type": "array", "items": { "type": "string" }, "description": "Nombre o id; por defecto todas las que tienen área" }, "depth": { "type": "number" } }, "required": ["scene", "graphic"], "additionalProperties": false }),
    },
    ToolSpec { name: "scenes_update", description: "Actualiza los volúmenes desde sus vectores y las imágenes de la interfaz desde sus cámaras, con traza. No sube ni publica nada.", read_only: false, schema: empty },
    ToolSpec { name: "animations_list", description: "Animaciones del proyecto: escena y rig, duración, pistas, marcadores y lo que impide exportarlas. También los modelos que se pueden animar.", read_only: true, schema: empty },
    ToolSpec { name: "animation_inspect", description: "Un clip completo: uniones del rig, pistas con sus claves (posición en studs y giro en grados), curvas, marcadores, capas, restricciones, clips que usa, actores y avisos.", read_only: true, schema: anim_schema },
    ToolSpec {
        name: "animation_sample",
        description: "Evalúa un clip en unos segundos dados: transformación de cada unión y lugar de su pieza respecto a la raíz del rig.",
        read_only: true,
        schema: || json!({ "type": "object", "properties": { "animation": { "type": "string" }, "times": { "type": "array", "items": { "type": "number" }, "minItems": 1, "maxItems": 1000 } }, "required": ["animation", "times"], "additionalProperties": false }),
    },
    ToolSpec {
        name: "animation_new",
        description: "Crea un clip sobre un modelo con Motor6D de una escena, o sobre un rig de plantilla (R15 o R6) que se añade a la escena.",
        read_only: false,
        schema: || json!({ "type": "object", "properties": { "name": { "type": "string" }, "scene": { "type": "string" }, "model": { "type": "string", "description": "Nombre o id" }, "template": { "type": "string", "enum": ["R15", "R6"] }, "fps": { "type": "number" }, "seconds": { "type": "number" } }, "required": ["name", "scene"], "additionalProperties": false }),
    },
    ToolSpec {
        name: "animation_apply",
        description: "Pone claves por nombre de pieza (posición en studs, giro en grados; lo que no se diga se queda como está) o aplica comandos tipados a un clip, como un solo paso deshacible. Devuelve el inverso. Valida rig, fotogramas y duración.",
        read_only: false,
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "animation": { "type": "string" },
                    "label": { "type": "string" },
                    "keys": { "type": "array", "maxItems": 500, "items": { "type": "object", "properties": {
                        "part": { "type": "string" }, "kind": { "type": "string", "enum": ["Joint", "Model", "Camera", "Prop", "Goal"] }, "layer": { "type": "string" }, "weight": { "type": "number" }, "frame": { "type": "number" },
                        "position": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                        "rotation": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                        "fov": { "type": "number" }, "ease": { "type": "string" }, "direction": { "type": "string" }
                    }, "required": ["frame"], "additionalProperties": false } },
                    "commands": { "type": "array", "items": { "type": "object" } }
                },
                "required": ["animation"],
                "additionalProperties": false
            })
        },
    },
    ToolSpec {
        name: "animation_edit",
        description: "Cambios avanzados de un clip, en orden y como un solo paso deshacible: layer {name, additive}, constraint {rule: IK|Aim|Limit, part, frame, follow}, lock {part, from, to, fade}, use {animation, frame, actor}, crossfade {clip, frames}, actor {model}, path {actor, frame, position, rotation}, cue {kind: Vfx|Sound|Light|Focus, frame, target, value, duration}, flatten, refresh (trae los cambios del clip del que se adaptó) y fix {index} del diagnóstico.",
        read_only: false,
        schema: || json!({ "type": "object", "properties": { "animation": { "type": "string" }, "edits": { "type": "array", "minItems": 1, "maxItems": 200, "items": { "type": "object", "properties": { "do": { "type": "string", "enum": ["layer", "constraint", "lock", "use", "crossfade", "actor", "path", "cue", "flatten", "refresh", "fix"] } }, "required": ["do"] } } }, "required": ["animation", "edits"], "additionalProperties": false }),
    },
    ToolSpec { name: "animation_diagnose", description: "Contactos que deslizan o atraviesan el suelo, piezas dentro de otras, objetivos fuera de alcance y errores de horneado por articulación, con dónde y cuánto.", read_only: true, schema: anim_schema },
    ToolSpec {
        name: "animation_retarget",
        description: "Crea una animación nueva para otro rig a partir de una existente. Dice qué uniones se emparejaron, cuáles se pierden y cuáles quedan en reposo. `pairs` fuerza parejas origen/destino; destino vacío la deja fuera.",
        read_only: false,
        schema: || json!({ "type": "object", "properties": { "animation": { "type": "string" }, "name": { "type": "string" }, "scene": { "type": "string", "description": "Escena del modelo; por defecto la del clip" }, "model": { "type": "string" }, "pairs": { "type": "array", "maxItems": 200, "items": { "type": "array", "items": { "type": "string" }, "minItems": 2, "maxItems": 2 } } }, "required": ["animation", "name", "model"], "additionalProperties": false }),
    },
    ToolSpec { name: "animation_bake", description: "Hornea un clip y los rigs de su secuencia, y guarda sus secuencias editables en exports/, con las diferencias medidas. No las publica ni las envía a Studio.", read_only: false, schema: anim_schema },
    ToolSpec { name: "videos_list", description: "Secuencias de vídeo del proyecto, con su duración, y los formatos en que se exportan.", read_only: true, schema: empty },
    ToolSpec { name: "video_inspect", description: "Una secuencia completa: pistas, elementos con sus claves y transiciones, marcadores y lo que impide exportarla. Tiempos en segundos.", read_only: true, schema: video_schema },
    ToolSpec {
        name: "media_probe",
        description: "Qué es una imagen, vídeo o sonido del proyecto: duración, tamaño, fotogramas por segundo, si son variables y si tiene sonido.",
        read_only: true,
        schema: || json!({ "type": "object", "properties": { "file": { "type": "string", "description": "Ruta dentro del proyecto" } }, "required": ["file"], "additionalProperties": false }),
    },
    ToolSpec {
        name: "video_new",
        description: "Crea una secuencia de vídeo con una pista de imagen y una de sonido.",
        read_only: false,
        schema: || json!({ "type": "object", "properties": { "name": { "type": "string" }, "width": { "type": "integer", "minimum": 16, "maximum": 4096 }, "height": { "type": "integer", "minimum": 16, "maximum": 4096 }, "fps": { "type": "string", "description": "30, 29.97 o 30000/1001" } }, "required": ["name"], "additionalProperties": false }),
    },
    ToolSpec {
        name: "video_edit",
        description: "Edita una secuencia: todo o nada, como un solo paso deshacible. Tiempos en segundos; cosas por nombre o id. do: media {file, at, seconds?, lane?, insert?}, text {text, at, seconds}, document {name, target?, at, seconds?}, split {at, item?}, trim {item, edge: start|end, to, ripple?}, move {item, to, lanes?}, delete {item, ripple?}, speed {item, speed}, transition {item, edge?, kind, seconds?}, key {item, property, at, value: [..], ease?, direction?}, set {item?, property, value}, marker {name, at, game?, value?, follow?}, rate {fps}, snap {}, lane {audio?}. Los marcadores no se mueven al cambiar los fotogramas por segundo.",
        read_only: false,
        schema: || json!({ "type": "object", "properties": { "video": { "type": "string" }, "edits": { "type": "array", "items": { "type": "object" }, "minItems": 1, "maxItems": 500 } }, "required": ["video", "edits"], "additionalProperties": false }),
    },
    ToolSpec {
        name: "video_frame",
        description: "Guarda en exports/ la imagen de un instante.",
        read_only: false,
        schema: || json!({ "type": "object", "properties": { "video": { "type": "string" }, "at": { "type": "number", "minimum": 0 }, "width": { "type": "integer" } }, "required": ["video", "at"], "additionalProperties": false }),
    },
    ToolSpec {
        name: "video_export",
        description: "Exporta a exports/ en un trabajo de fondo que jobs_cancel puede parar sin dejar nada a medias. format: mp4, mp4-720, roblox, mov, gif, png, wav, flipbook (atlas con reproductor), videoframe (para Studio, con el id ya anotado) u otio. No sube ni publica nada. Devuelve el trabajo al momento; su resultado está en jobs_status.",
        read_only: false,
        schema: || json!({ "type": "object", "properties": { "video": { "type": "string" }, "format": { "type": "string" }, "fps": { "type": "integer", "description": "flipbook" }, "height": { "type": "integer", "description": "flipbook" } }, "required": ["video", "format"], "additionalProperties": false }),
    },
    ToolSpec { name: "jobs_status", description: "Trabajos en segundo plano de este servidor y su estado.", read_only: true, schema: empty },
    ToolSpec {
        name: "jobs_cancel",
        description: "Cancela un trabajo en segundo plano por id.",
        read_only: false,
        schema: || json!({ "type": "object", "properties": { "id": { "type": "integer" } }, "required": ["id"], "additionalProperties": false }),
    },
    ToolSpec { name: "extensions_list", description: "Extensiones del proyecto (carpeta extensions/): nombre, versión, permiso que piden y si el usuario lo concedió. Un agente puede verlas, pero no ejecutarlas ni concederles permiso.", read_only: true, schema: empty },
    ToolSpec { name: "macros_list", description: "Macros grabadas del proyecto: nombre, versión, parámetros y pasos.", read_only: true, schema: empty },
    ToolSpec {
        name: "macro_run",
        description: "Ejecuta una macro sobre el documento UI como un solo paso deshacible. Antes la prueba sobre una copia: si un paso no encaja, se detiene, dice cuál y no cambia nada.",
        read_only: false,
        schema: || json!({ "type": "object", "properties": { "name": { "type": "string" }, "args": { "type": "object", "additionalProperties": { "type": "string" } } }, "required": ["name"], "additionalProperties": false }),
    },
];

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn commands(args: &Value) -> Result<(String, Vec<Command>), String> {
    let cmds: Vec<Command> =
        serde_json::from_value(args.get("commands").cloned().unwrap_or(json!([])))
            .map_err(|e| format!("comandos inválidos: {e}"))?;
    if cmds.is_empty() {
        return Err("no hay comandos".into());
    }
    if cmds.len() > 500 {
        return Err("máximo 500 comandos por llamada".into());
    }
    Ok((
        args.get("label")
            .and_then(Value::as_str)
            .unwrap_or("MCP")
            .chars()
            .take(60)
            .collect(),
        cmds,
    ))
}

/// Refuse commands that would leave something Roblox does not have (a class,
/// a property, a type or a parent it refuses). Shared by MCP and the CLI.
pub fn bounded(doc: &Document, cmd: &Command) -> Result<(), String> {
    let key =
        |i: &creativity_roblox::Issue| (i.node_id.clone(), i.property.clone(), i.message.clone());
    let before: std::collections::HashSet<_> = creativity_roblox::fidelity_report(doc)
        .issues
        .iter()
        .map(key)
        .collect();
    let mut after = doc.clone();
    cmd.clone().apply(&mut after).map_err(|e| e.to_string())?;
    let new: Vec<_> = creativity_roblox::fidelity_report(&after)
        .issues
        .into_iter()
        // A local image waits for its upload; that is not a mistake.
        .filter(|i| {
            !(i.property.as_deref() == Some("Image")
                && after
                    .get(&creativity_core::NodeId::from_raw(i.node_id.clone()))
                    .is_some_and(|n| n.meta.local_image.is_some()))
        })
        .filter(|i| !before.contains(&key(i)))
        .map(|i| format!("{}: {}", i.node_name, i.message))
        .collect();
    if new.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "rechazado, no existe en Roblox: {}",
            new.join("; ")
        ))
    }
}

fn graphic(s: &EditSession, args: &Value) -> Result<Document, String> {
    let name = args.get("graphic").and_then(Value::as_str).unwrap_or("");
    let r = s
        .project
        .graphics()
        .find(|g| g.name == name || g.document_id.to_string() == name)
        .ok_or_else(|| format!("no hay ningún gráfico «{name}»"))?;
    s.project
        .load_document(&r.document_id)
        .map_err(|e| e.to_string())
}

fn text<'a>(args: &'a Value, key: &str) -> &'a str {
    args.get(key).and_then(Value::as_str).map_or("", str::trim)
}

fn scene_doc(s: &EditSession, args: &Value) -> Result<Document, String> {
    let name = text(args, "scene");
    let r = s
        .project
        .scenes()
        .find(|g| g.name == name || g.document_id.to_string() == name)
        .ok_or_else(|| format!("no hay ninguna escena «{name}»"))?;
    s.project
        .load_document(&r.document_id)
        .map_err(|e| e.to_string())
}

/// Run commands on a scene and save it. Returns its revision and the inverse.
fn scene_execute(s: &EditSession, doc: &Document, c: Command) -> Result<Value, String> {
    flow::accept(doc, &c)?;
    let (mut e, rec) = s
        .open_document(&doc.document_id)
        .map_err(|e| e.to_string())?;
    if rec.is_some() {
        return Err(
            "esa escena tiene cambios de una sesión interrumpida; ábrela en Creativity".into(),
        );
    }
    e.execute(c, None, "mcp").map_err(|e| e.to_string())?;
    e.save().map_err(|e| e.to_string())?;
    Ok(
        json!({ "scene": doc.document_id, "revision": e.doc.revision, "inverse": e.history.last_inverse() }),
    )
}

/// A clip and the scene it was made in.
fn anim_docs(s: &EditSession, args: &Value) -> Result<(Document, Document), String> {
    let d = anim::load(&s.project, text(args, "animation"))?;
    let scene = anim::scene_of(&s.project, &d)?;
    Ok((d, scene))
}

/// The same, with the clips it may use.
fn anim_all(s: &EditSession, args: &Value) -> Result<(Document, Document, Vec<Document>), String> {
    let (d, sc) = anim_docs(s, args)?;
    Ok((d, sc, anim::library(&s.project)))
}

/// Run commands on a clip and save it. Returns its revision and the inverse.
fn anim_execute(s: &EditSession, doc: &Document, c: Command) -> Result<Value, String> {
    clip::accept(doc, &c)?;
    let (mut e, rec) = s
        .open_document(&doc.document_id)
        .map_err(|e| e.to_string())?;
    if rec.is_some() {
        return Err(
            "esa animación tiene cambios de una sesión interrumpida; ábrela en Creativity".into(),
        );
    }
    e.execute(c, None, "mcp").map_err(|e| e.to_string())?;
    e.save().map_err(|e| e.to_string())?;
    Ok(
        json!({ "animation": doc.document_id, "revision": e.doc.revision, "inverse": e.history.last_inverse() }),
    )
}

/// A file in the project's inbox: the only place MCP may import from.
fn inbox(s: &EditSession, name: &str) -> Result<PathBuf, String> {
    let dir = s
        .project
        .root
        .join("inbox")
        .canonicalize()
        .map_err(|_| "el proyecto no tiene carpeta inbox/")?;
    let path = dir
        .join(name)
        .canonicalize()
        .map_err(|_| format!("no hay ningún archivo «{name}» en inbox/"))?;
    if path.parent() != Some(dir.as_path()) || !path.is_file() {
        return Err("solo se importa desde inbox/".into());
    }
    Ok(path)
}

/// Caches behind every read of a scene.
#[derive(Default)]
struct Caches {
    images: render::Images,
    meshes: Meshes,
}

impl Caches {
    fn ctx<'a>(&'a self, s: &'a EditSession) -> Ctx<'a> {
        Ctx {
            project: Some(&s.project),
            images: &self.images,
            meshes: &self.meshes,
        }
    }
}

/// The interface and the scenes as Studio receives them.
fn gather(s: &EditSession) -> Result<(Document, studio::Report), String> {
    studio::gather(&s.doc, &[], &Caches::default().ctx(s))
}

fn lacks(r: &studio::Report) -> Vec<String> {
    let meshes = r
        .meshes
        .iter()
        .map(|m| format!("{}: malla sin publicar, no se envía", m.name));
    let textures = r
        .textures
        .iter()
        .map(|t| format!("{}: {} sin publicar", t.name, t.map));
    meshes
        .chain(textures)
        .chain(r.problems.iter().map(|p| p.1.clone()))
        .collect()
}

impl Server {
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_path_buf(),
            jobs: Jobs::new(2),
        }
    }

    fn audit(&self, tool: &str, args: &Value, ok: bool) {
        // Filter arguments: never log full payloads, only their shape.
        let filtered = match args {
            Value::Object(m) => Value::Object(
                m.iter()
                    .map(|(k, v)| {
                        let v = match v {
                            Value::Array(a) => json!(format!("[{} elementos]", a.len())),
                            Value::String(s) if s.len() > 80 => json!(format!("{}…", &s[..80])),
                            other => other.clone(),
                        };
                        (k.clone(), v)
                    })
                    .collect(),
            ),
            _ => json!(null),
        };
        let line = json!({ "t": now(), "tool": tool, "args": filtered, "ok": ok });
        let dir = self.dir.join("journal");
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("mcp.log"))
        {
            let _ = writeln!(f, "{line}");
        }
    }

    /// Handle one JSON-RPC message; `None` for notifications.
    pub fn handle(&mut self, msg: Value) -> Option<Value> {
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(json!({}));
        let id = id?; // notifications (initialized, cancelled) need no answer
        let result = match method {
            "initialize" => Ok(json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "creativity", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "Herramientas del proyecto Creativity abierto. Las escrituras usan el mismo registro de comandos que la app y se pueden revertir con el comando inverso devuelto."
            })),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({
                "tools": TOOLS.iter().chain(creacion::TOOLS).map(|t| json!({
                    "name": t.name,
                    "description": t.description,
                    "inputSchema": (t.schema)(),
                    "annotations": { "readOnlyHint": t.read_only, "destructiveHint": false }
                })).collect::<Vec<_>>()
            })),
            "tools/call" => {
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                if !TOOLS.iter().chain(creacion::TOOLS).any(|t| t.name == name) {
                    Err((-32602, format!("herramienta desconocida: {name}")))
                } else {
                    let r = self.call(&name, &args);
                    self.audit(&name, &args, r.is_ok());
                    Ok(match r {
                        Ok(v) => {
                            json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }], "structuredContent": v, "isError": false })
                        }
                        Err(e) => {
                            json!({ "content": [{ "type": "text", "text": e }], "isError": true })
                        }
                    })
                }
            }
            _ => Err((-32601, format!("método no soportado: {method}"))),
        };
        Some(match result {
            Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
            Err((code, message)) => {
                json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
            }
        })
    }

    fn read(&self) -> Result<EditSession, String> {
        EditSession::open_read_only(&self.dir).map_err(|e| e.to_string())
    }

    fn write(&self) -> Result<EditSession, String> {
        match EditSession::open(&self.dir) {
            Ok((s, None)) => Ok(s),
            Ok((_, Some(r))) => Err(format!("hay {} cambios de una sesión interrumpida; ábrelos en Creativity para recuperarlos o descartarlos", r.entries)),
            Err(LockError::Busy(_)) => Err("el proyecto está abierto en la app de escritorio; ciérralo o haz los cambios allí (un solo escritor por proyecto)".into()),
            Err(e) => Err(e.to_string()),
        }
    }

    fn call(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        if let Some(r) = self.call_creacion(name, args) {
            return r;
        }
        match name {
            "project_inspect" => {
                let s = self.read()?;
                let tree: Vec<Value> = s
                    .doc
                    .walk()
                    .into_iter()
                    .map(|id| {
                        let n = &s.doc.nodes[&id];
                        json!({ "id": id, "class": n.class, "name": n.name, "parent": n.parent, "properties": n.properties, "local_image": n.meta.local_image, "component": n.meta.component, "source": n.meta.source, "variant": n.meta.variant, "bindings": n.meta.bindings })
                    })
                    .collect();
                Ok(json!({
                    "project": { "id": s.project.manifest.project_id, "name": s.project.manifest.name },
                    "document": { "id": s.doc.document_id, "name": s.doc.name, "revision": s.doc.revision, "nodes": tree, "design": s.doc.design },
                    "commands": REGISTRY,
                    "roblox_classes": creativity_roblox::CLASSES.iter().map(|c| c.name).collect::<Vec<_>>(),
                }))
            }
            "assets_search" => {
                let s = self.read()?;
                let q = args.get("query").and_then(Value::as_str).unwrap_or("");
                let cat = creativity_assets::Catalog::open(&s.project)?;
                let items: Vec<Value> = cat
                    .search(q)?
                    .into_iter()
                    .map(|a| {
                        let used_by: Vec<_> = creativity_assets::usages(&s.doc, &a.rel_path)
                            .iter()
                            .map(|n| json!({ "id": n.id, "name": n.name }))
                            .collect();
                        let links = cat.links_for(&a.sha256).unwrap_or_default();
                        json!({ "asset": a, "used_by": used_by, "published": links })
                    })
                    .collect();
                Ok(json!({ "assets": items }))
            }
            "document_apply_commands" => {
                let (label, cmds) = commands(args)?;
                let mut s = self.write()?;
                let n = cmds.len();
                let cmd = Command::Group {
                    label,
                    commands: cmds,
                };
                bounded(&s.doc, &cmd)?;
                s.execute(cmd, None, "mcp").map_err(|e| e.to_string())?;
                let inverse = s.history.last_inverse().cloned();
                s.save().map_err(|e| e.to_string())?;
                let report = creativity_roblox::fidelity_report(&s.doc);
                Ok(
                    json!({ "applied": n, "revision": s.doc.revision, "inverse": inverse, "fidelity_issues": report.issues }),
                )
            }
            "export_preview" => {
                let s = self.read()?;
                let report = creativity_roblox::fidelity_report(&s.doc);
                let (doc, rep) = gather(&s)?;
                let (_, mut warnings) = creativity_roblox::export_rbxmx(&doc)?;
                warnings.extend(lacks(&rep));
                let snap = Snapshot::from_document(&doc);
                Ok(
                    json!({ "instances": snap.nodes.len(), "editable_properties": report.editable_properties, "issues": report.issues.len(), "export_warnings": warnings, "published": false }),
                )
            }
            "export_run" => {
                let s = self.read()?;
                let raw = args
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(&s.doc.name);
                let clean: String = raw
                    .chars()
                    .map(|c| {
                        if c.is_alphanumeric() || c == '-' || c == '_' {
                            c
                        } else {
                            '_'
                        }
                    })
                    .take(60)
                    .collect();
                let out = s
                    .project
                    .root
                    .join("exports")
                    .join(format!("{clean}.rbxmx"));
                let (doc, rep) = gather(&s)?;
                let missing = lacks(&rep).len();
                let target = out.clone();
                let id = self
                    .jobs
                    .spawn(format!("Exportar {clean}.rbxmx"), move |ctx| {
                        ctx.progress(0.1, "serializando")?;
                        let (bytes, warnings) = creativity_roblox::export_rbxmx(&doc)?;
                        ctx.progress(0.8, "escribiendo")?;
                        creativity_document::write_atomic(&target, &bytes)
                            .map_err(|e| e.to_string())?;
                        Ok(format!(
                            "{} bytes, {} avisos",
                            bytes.len(),
                            warnings.len() + missing
                        ))
                    });
                match self.jobs.wait(id, Duration::from_secs(60)) {
                    Some(JobState::Done { message }) => {
                        Ok(json!({ "job": id, "path": out, "result": message }))
                    }
                    Some(other) => Err(format!("exportación no completada: {other:?}")),
                    None => Ok(json!({ "job": id, "state": "running" })),
                }
            }
            "compatibility_report" => {
                let s = self.read()?;
                Ok(
                    serde_json::to_value(creativity_roblox::fidelity_report(&s.doc))
                        .unwrap_or_default(),
                )
            }
            "roblox_diff" => {
                let s = self.read()?;
                let local = Snapshot::from_document(&gather(&s)?.0);
                let mut places = Vec::new();
                if let Ok(rd) = std::fs::read_dir(s.project.root.join("journal")) {
                    for e in rd.flatten() {
                        let name = e.file_name().to_string_lossy().to_string();
                        let Some(key) = name
                            .strip_prefix("sync-")
                            .and_then(|n| n.strip_suffix(".json"))
                        else {
                            continue;
                        };
                        let Ok(state) = serde_json::from_slice::<SyncState>(
                            &std::fs::read(e.path()).unwrap_or_default(),
                        ) else {
                            continue;
                        };
                        let ops = creativity_sync::diff(&state.s0, &local);
                        places.push(json!({ "place": key, "confirmed_revision": state.revision, "pending_operations": ops.len(), "operations": ops }));
                    }
                }
                if places.is_empty() {
                    return Ok(
                        json!({ "places": [], "status": "sin_sincronizaciones", "message": "Este proyecto aún no se ha enviado a ningún place de Studio" }),
                    );
                }
                Ok(
                    json!({ "places": places, "note": "Comparado con el último estado confirmado; los cambios hechos en Studio después no se ven aquí." }),
                )
            }
            "ui_rehearse" => {
                let s = self.read()?;
                Ok(json!({ "findings": creativity_ui_editor::rehearsal::rehearse(&s.doc) }))
            }
            "ui_insert_template" => {
                let id = args.get("id").and_then(Value::as_str).unwrap_or("");
                let t = creativity_ui_editor::templates::template(id)
                    .ok_or("no existe esa plantilla")?;
                let mut s = self.write()?;
                let gui = s
                    .doc
                    .roots
                    .iter()
                    .find(|r| s.doc.nodes[*r].class == "ScreenGui")
                    .cloned()
                    .ok_or("el documento no tiene ningún ScreenGui")?;
                let (root, cmd) = t.insert(gui);
                s.execute(cmd, None, "mcp").map_err(|e| e.to_string())?;
                let inverse = s.history.last_inverse().cloned();
                s.save().map_err(|e| e.to_string())?;
                Ok(json!({ "root": root, "revision": s.doc.revision, "inverse": inverse }))
            }
            "code_read" => {
                let s = self.read()?;
                let (source, err) = creativity_ui_editor::code::load(&s.project.root, &s.doc);
                Ok(
                    json!({ "source": source, "error": err.map(|e| format!("línea {}: {}", e.line, e.message)) }),
                )
            }
            "code_patch" => {
                use creativity_ui_editor::code;
                let src = args
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or("falta source")?;
                let mut s = self.write()?;
                let synced = code::apply(&s.doc, src)
                    .map_err(|e| format!("línea {}: {}", e.line, e.message))?;
                let mut inverse = None;
                if let Some(cmd) = synced.command {
                    s.execute(cmd, None, "mcp").map_err(|e| e.to_string())?;
                    inverse = s.history.last_inverse().cloned();
                    s.save().map_err(|e| e.to_string())?;
                }
                code::store(&s.project.root, &synced.source)?;
                Ok(
                    json!({ "revision": s.doc.revision, "inverse": inverse, "source": synced.source }),
                )
            }
            "luau_export" => {
                let s = self.read()?;
                let (files, warnings) = creativity_ui_editor::luau::write_all(
                    &s.doc,
                    &s.project.root.join("exports").join("luau"),
                )?;
                Ok(json!({ "files": files, "warnings": warnings }))
            }
            "graphics_list" => {
                let s = self.read()?;
                let images = render::Images::default();
                let mut out = Vec::new();
                for r in s.project.graphics() {
                    let d = s
                        .project
                        .load_document(&r.document_id)
                        .map_err(|e| e.to_string())?;
                    let outputs: Vec<Value> = derive::recipes(&d)
                        .into_iter()
                        .map(|n| {
                            let p = derive::planned(&d, &s.doc.design, &s.project, &images, &n.id);
                            let used: Vec<Value> = derive::consumers(&s.doc, &d)
                                .filter(|(_, g)| g.output == n.id)
                                .map(|(c, g)| json!({ "id": c.id, "name": c.name, "up_to_date": p.as_ref().is_some_and(|p| p.hash == g.hash) }))
                                .collect();
                            json!({ "id": n.id, "name": derive::label(&d, &n.id), "file": p.as_ref().map(|p| &p.rel_path), "size": p.as_ref().map(|p| p.shown), "used_by": used })
                        })
                        .collect();
                    let layers: Vec<Value> = d.walk().into_iter().map(|id| &d.nodes[&id]).map(|n| json!({ "id": n.id, "class": n.class, "name": n.name, "parent": n.parent, "properties": n.properties, "local_image": n.meta.local_image, "bindings": n.meta.bindings })).collect();
                    let states: Vec<&String> = d.design.scenarios.iter().map(|s| &s.name).collect();
                    out.push(json!({ "id": d.document_id, "name": d.name, "revision": d.revision, "states": states, "outputs": outputs, "layers": layers }));
                }
                Ok(json!({ "graphics": out }))
            }
            "graphic_new" => {
                let mut s = self.write()?;
                let mut d = presets::build(
                    args.get("preset").and_then(Value::as_str).unwrap_or(""),
                    s.project.manifest.project_id.clone(),
                )
                .ok_or("no existe esa plantilla")?;
                if let Some(n) = args
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                {
                    d.name = n.chars().take(60).collect();
                }
                if s.project.graphics().any(|g| g.name == d.name) {
                    return Err(format!("ya hay un gráfico «{}»", d.name));
                }
                s.project.add_document(&d).map_err(|e| e.to_string())?;
                Ok(
                    json!({ "id": d.document_id, "name": d.name, "outputs": derive::recipes(&d).iter().map(|n| &n.id).collect::<Vec<_>>() }),
                )
            }
            "graphic_apply_commands" => {
                let (label, cmds) = commands(args)?;
                let s = self.write()?;
                let (mut g, rec) = s
                    .open_document(&graphic(&s, args)?.document_id)
                    .map_err(|e| e.to_string())?;
                if rec.is_some() {
                    return Err("ese gráfico tiene cambios de una sesión interrumpida; ábrelo en Creativity".into());
                }
                let n = cmds.len();
                g.execute(
                    Command::Group {
                        label,
                        commands: cmds,
                    },
                    None,
                    "mcp",
                )
                .map_err(|e| e.to_string())?;
                let inverse = g.history.last_inverse().cloned();
                g.save().map_err(|e| e.to_string())?;
                let warnings: Vec<Value> = creativity_graphics::schema::check(&g.doc)
                    .into_iter()
                    .map(|(id, w)| json!({ "id": id, "message": w }))
                    .collect();
                Ok(
                    json!({ "applied": n, "revision": g.doc.revision, "inverse": inverse, "warnings": warnings }),
                )
            }
            "graphic_export" => {
                let s = self.read()?;
                let d = graphic(&s, args)?;
                let (dir, n) = derive::export_all(
                    &d,
                    &s.doc.design,
                    &s.project,
                    &render::Images::default(),
                    &mut |_, _| Ok(()),
                )?;
                Ok(json!({ "path": dir, "files": n }))
            }
            "graphics_update" => {
                let mut s = self.write()?;
                let images = render::Images::default();
                let (mut trace, mut waiting, mut orphans, mut inverses) =
                    (Vec::new(), Vec::new(), Vec::new(), Vec::new());
                let ids: Vec<_> = s
                    .project
                    .graphics()
                    .map(|g| g.document_id.clone())
                    .collect();
                for id in ids {
                    let d = s.project.load_document(&id).map_err(|e| e.to_string())?;
                    let (u, _) = derive::update(&s.doc, &d, &s.project, &images)?;
                    if let Some(c) = u.command {
                        s.execute(c, None, "mcp").map_err(|e| e.to_string())?;
                        // Undone last to first.
                        inverses.splice(0..0, s.history.last_inverse().cloned());
                        s.save().map_err(|e| e.to_string())?;
                        derive::log(&s.project, &u.trace)?;
                    }
                    trace.extend(u.trace);
                    orphans.extend(u.orphans);
                    waiting.extend(
                        u.waiting
                            .into_iter()
                            .map(|(n, f)| json!({ "node": n, "upload": f })),
                    );
                }
                Ok(
                    json!({ "updated": trace, "waiting_upload": waiting, "orphans": orphans, "inverse": inverses, "revision": s.doc.revision }),
                )
            }
            "scenes_list" => {
                let s = self.read()?;
                let caches = Caches::default();
                let ctx = caches.ctx(&s);
                let graphics = s
                    .project
                    .graphics()
                    .map(|g| s.project.load_document(&g.document_id))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| e.to_string())?;
                let mut out = Vec::new();
                for r in s.project.scenes() {
                    let d = s
                        .project
                        .load_document(&r.document_id)
                        .map_err(|e| e.to_string())?;
                    let models: Vec<Value> = flow::subjects(&d)
                        .iter()
                        .map(|id| {
                            let cost: Vec<Value> = scene::PROFILES.iter().map(|p| json!({ "profile": p.name, "cost": scene::stats(&d, &ctx, id, *p) })).collect();
                            json!({ "id": id, "name": d.nodes[id].name, "class": d.nodes[id].class, "profile": scene::profile(&d, id).name, "costs": cost })
                        })
                        .collect();
                    let old = link::outdated_images(&s.doc, &d, &ctx);
                    let cameras: Vec<Value> = link::renders(&d)
                        .iter()
                        .map(|c| {
                            let used: Vec<Value> = derive::consumers(&s.doc, &d).filter(|(_, g)| g.output == c.id).map(|(n, _)| json!({ "id": n.id, "name": n.name, "up_to_date": !old.contains(&n.id) })).collect();
                            json!({ "id": c.id, "name": c.name, "used_by": used })
                        })
                        .collect();
                    let volumes: Vec<_> = graphics
                        .iter()
                        .flat_map(|g| link::outdated(&d, g, &s.doc.design))
                        .collect();
                    let nodes: Vec<Value> = d.walk().into_iter().map(|id| &d.nodes[&id]).map(|n| json!({ "id": n.id, "class": n.class, "name": n.name, "parent": n.parent, "properties": n.properties, "component": n.meta.component, "source": n.meta.source })).collect();
                    out.push(json!({ "id": d.document_id, "name": d.name, "revision": d.revision, "models": models, "cameras": cameras, "outdated_volumes": volumes, "nodes": nodes }));
                }
                Ok(json!({ "scenes": out }))
            }
            "animations_list" => {
                let s = self.read()?;
                let lib = anim::library(&s.project);
                let lib: Vec<&Document> = lib.iter().collect();
                let mut out = Vec::new();
                for r in s.project.animations() {
                    let d = s
                        .project
                        .load_document(&r.document_id)
                        .map_err(|e| e.to_string())?;
                    out.push(match anim::scene_of(&s.project, &d).and_then(|sc| anim::inspect(&d, &sc, &lib)) {
                        Ok(i) => json!({ "id": d.document_id, "name": d.name, "revision": d.revision, "scene": i["scene"], "rig": i["rig"], "seconds": i["seconds"], "fps": i["fps"], "loop": i["loop"], "tracks": i["tracks"].as_array().map(Vec::len), "markers": i["markers"].as_array().map(Vec::len), "problem": i["problem"] }),
                        Err(e) => json!({ "id": d.document_id, "name": d.name, "revision": d.revision, "problem": e }),
                    });
                }
                let mut rigs = Vec::new();
                for r in s.project.scenes() {
                    let d = s
                        .project
                        .load_document(&r.document_id)
                        .map_err(|e| e.to_string())?;
                    for n in d.nodes.values().filter(|n| n.class == "Model") {
                        if let Ok(rig) = creativity_scene::rig::read(&d, &n.id) {
                            rigs.push(json!({ "scene": d.name, "model": n.id, "name": n.name, "joints": rig.joints.len(), "fingerprint": rig.fingerprint }));
                        }
                    }
                }
                Ok(json!({ "animations": out, "rigs": rigs }))
            }
            "animation_inspect" => {
                let s = self.read()?;
                let (d, sc, l) = anim_all(&s, args)?;
                anim::inspect(&d, &sc, &l.iter().collect::<Vec<_>>())
            }
            "animation_sample" => {
                let s = self.read()?;
                let (d, sc, l) = anim_all(&s, args)?;
                let times: Vec<f64> = serde_json::from_value(args["times"].clone())
                    .map_err(|_| "times es una lista de segundos")?;
                anim::sample(&d, &sc, &l.iter().collect::<Vec<_>>(), &times)
            }
            "animation_new" => {
                let mut s = self.write()?;
                let name: String = text(args, "name").chars().take(60).collect();
                if name.is_empty() {
                    return Err("falta el nombre".into());
                }
                if s.project.animations().any(|g| g.name == name) {
                    return Err(format!("ya hay una animación «{name}»"));
                }
                let sc = scene_doc(&s, args)?;
                let (fps, seconds) = (
                    args["fps"].as_f64().unwrap_or(30.0),
                    args["seconds"].as_f64().unwrap_or(2.0),
                );
                let (after, model, rig) = match text(args, "template") {
                    "" => (sc.clone(), flow::find(&sc, text(args, "model"))?, None),
                    t => {
                        let (m, c) = template::rig(t)?;
                        let mut after = sc.clone();
                        c.clone().apply(&mut after).map_err(|e| e.to_string())?;
                        (after, m, Some(c))
                    }
                };
                // The clip is valid before the rig is written anywhere.
                let d = anim_ops::new_clip(&after, &model, &name, fps, seconds)?;
                let added = rig.map(|c| scene_execute(&s, &sc, c)).transpose()?;
                s.project.add_document(&d).map_err(|e| e.to_string())?;
                Ok(json!({ "id": d.document_id, "rig": model, "scene_change": added }))
            }
            "animation_apply" => {
                let s = self.write()?;
                let d = anim::load(&s.project, text(args, "animation"))?;
                let c = match (&args["keys"], &args["commands"]) {
                    (Value::Null, _) => {
                        let (label, commands) = commands(args)?;
                        Command::Group { label, commands }
                    }
                    (k, Value::Null) => {
                        let specs: Vec<anim::KeySpec> = serde_json::from_value(k.clone())
                            .map_err(|e| format!("claves inválidas: {e}"))?;
                        if specs.len() > 500 {
                            return Err("máximo 500 claves por llamada".into());
                        }
                        anim::keys(&d, &anim::scene_of(&s.project, &d)?, &specs)?
                    }
                    _ => return Err("usa keys o commands, no los dos".into()),
                };
                anim_execute(&s, &d, c)
            }
            "animation_edit" => {
                let s = self.write()?;
                let (d, sc, l) = anim_all(&s, args)?;
                let list: Vec<anim::Edit> = serde_json::from_value(args["edits"].clone())
                    .map_err(|e| format!("cambios inválidos: {e}"))?;
                anim_execute(
                    &s,
                    &d,
                    anim::edits(&d, &sc, &l.iter().collect::<Vec<_>>(), &list)?,
                )
            }
            "animation_diagnose" => {
                let s = self.read()?;
                let (d, sc, l) = anim_all(&s, args)?;
                let b = Bound::open(&d, &sc, &l.iter().collect::<Vec<_>>())?;
                Ok(json!({ "found": diagnose::diagnose(&d, &b) }))
            }
            "animation_retarget" => {
                let mut s = self.write()?;
                let pairs: Vec<(String, String)> = match &args["pairs"] {
                    Value::Null => Vec::new(),
                    v => serde_json::from_value(v.clone())
                        .map_err(|e| format!("parejas inválidas: {e}"))?,
                };
                let name: String = text(args, "name").chars().take(60).collect();
                let (d, map) = anim::adapt(
                    &s.project,
                    text(args, "animation"),
                    text(args, "scene"),
                    text(args, "model"),
                    &name,
                    &pairs,
                )?;
                s.project.add_document(&d).map_err(|e| e.to_string())?;
                Ok(json!({ "id": d.document_id, "map": map }))
            }
            "animation_bake" => {
                let s = self.write()?;
                let (d, sc, l) = anim_all(&s, args)?;
                let b = Bound::strict(&d, &sc, &l.iter().collect::<Vec<_>>())?;
                let (all, files) = export::save(&s.project, &d, &b)?;
                Ok(
                    json!({ "reports": all.iter().map(anim::report).collect::<Vec<_>>(), "files": files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>() }),
                )
            }
            "scene_new" => {
                let mut s = self.write()?;
                let name: String = text(args, "name").chars().take(60).collect();
                if name.is_empty() {
                    return Err("falta el nombre".into());
                }
                if s.project.scenes().any(|g| g.name == name) {
                    return Err(format!("ya hay una escena «{name}»"));
                }
                let d = Document::new_scene(s.project.manifest.project_id.clone(), &name);
                s.project.add_document(&d).map_err(|e| e.to_string())?;
                Ok(json!({ "id": d.document_id, "name": d.name }))
            }
            "scene_import" => {
                let only = args.get("check").and_then(Value::as_bool).unwrap_or(false);
                let s = if only { self.read()? } else { self.write()? };
                let d = scene_doc(&s, args)?;
                let path = inbox(&s, text(args, "file"))?;
                let onto = match text(args, "onto") {
                    "" => None,
                    n => Some(flow::find(&d, n)?),
                };
                let scale = args.get("scale").and_then(Value::as_f64).map(|v| v as f32);
                let p =
                    flow::plan_file(&d, &Caches::default().ctx(&s), &path, onto.as_ref(), scale)?;
                let told = json!({ "root": p.root, "summary": p.summary, "losses": p.losses, "errors": p.errors });
                let done = match p.command {
                    Some(_) if !only && !p.errors.is_empty() => {
                        return Err(format!(
                            "no cumple el contrato de assets: {}",
                            p.errors.join("; ")
                        ))
                    }
                    Some(c) if !only => scene_execute(&s, &d, c)?,
                    _ => Value::Null,
                };
                Ok(json!({ "plan": told, "applied": done }))
            }
            "scene_apply_commands" => {
                let (label, cmds) = commands(args)?;
                let s = self.write()?;
                scene_execute(
                    &s,
                    &scene_doc(&s, args)?,
                    Command::Group {
                        label,
                        commands: cmds,
                    },
                )
            }
            "scene_check" => {
                let s = self.read()?;
                let d = scene_doc(&s, args)?;
                let caches = Caches::default();
                let ctx = caches.ctx(&s);
                let (mut found, mut differs) = (Vec::new(), std::collections::BTreeSet::new());
                for root in flow::subjects(&d) {
                    found.extend(contract::check(&d, &ctx, &root).into_iter().map(|f| json!({ "node": f.node, "error": f.level == Level::Error, "rule": f.rule, "message": f.message, "faces": f.faces, "fix": f.fix.map(|(l, c)| json!({ "label": l, "command": c })) })));
                    differs.extend(studio::differences(&d, &root));
                }
                Ok(json!({ "findings": found, "differences_in_studio": differs }))
            }
            "scene_export" => {
                let s = self.read()?;
                let d = scene_doc(&s, args)?;
                let (name, roots) = match text(args, "of") {
                    "" => (d.name.clone(), flow::subjects(&d)),
                    n => {
                        let id = flow::find(&d, n)?;
                        (d.nodes[&id].name.clone(), vec![id])
                    }
                };
                let dir = s.project.root.join("exports");
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let ext = if text(args, "format") == "obj" {
                    "obj"
                } else {
                    "glb"
                };
                let files = studio::export(
                    &d,
                    &Caches::default().ctx(&s),
                    &roots,
                    &dir.join(format!("{}.{ext}", derive::clean(&name))),
                )?;
                Ok(json!({ "files": files }))
            }
            "scenes_missing" => {
                let (_, rep) = gather(&self.read()?)?;
                Ok(json!({ "complete": rep.complete(), "report": rep }))
            }
            "scene_extrude" => {
                let s = self.write()?;
                let d = scene_doc(&s, args)?;
                let g = graphic(&s, args)?;
                let layers = match args.get("layers").and_then(Value::as_array) {
                    Some(l) => l
                        .iter()
                        .map(|l| flow::find(&g, l.as_str().unwrap_or("")))
                        .collect::<Result<Vec<_>, _>>()?,
                    None => g
                        .walk()
                        .into_iter()
                        .filter(|l| link::can_extrude(&g, l))
                        .collect(),
                };
                let (id, c) = flow::extrude(
                    &d,
                    &g,
                    &s.doc.design,
                    &layers,
                    &Caches::default().ctx(&s),
                    args.get("depth").and_then(Value::as_f64),
                    Default::default(),
                )?;
                Ok(json!({ "root": id, "applied": scene_execute(&s, &d, c)? }))
            }
            "scenes_update" => {
                let mut s = self.write()?;
                let caches = Caches::default();
                let ids: Vec<_> = s.project.scenes().map(|r| r.document_id.clone()).collect();
                let (mut volumes, mut problems) = (Vec::new(), Vec::new());
                for id in &ids {
                    for g in s.project.graphics() {
                        let d = s.project.load_document(id).map_err(|e| e.to_string())?;
                        let g = s
                            .project
                            .load_document(&g.document_id)
                            .map_err(|e| e.to_string())?;
                        let up =
                            link::reextrude(&d, &g, &s.doc.design, &s.project, &caches.meshes)?;
                        problems.extend(
                            up.problems
                                .into_iter()
                                .map(|(n, w)| json!({ "node": n, "message": w })),
                        );
                        if let Some(c) = up.command {
                            volumes.push(json!({ "changed": up.changed, "applied": scene_execute(&s, &d, c)? }));
                        }
                    }
                }
                let (mut trace, mut waiting, mut orphans, mut inverses) =
                    (Vec::new(), Vec::new(), Vec::new(), Vec::new());
                for id in &ids {
                    let d = s.project.load_document(id).map_err(|e| e.to_string())?;
                    let (u, _) = link::update_images(&s.doc, &d, &caches.ctx(&s))?;
                    if let Some(c) = u.command {
                        s.execute(c, None, "mcp").map_err(|e| e.to_string())?;
                        inverses.splice(0..0, s.history.last_inverse().cloned());
                        s.save().map_err(|e| e.to_string())?;
                        derive::log(&s.project, &u.trace)?;
                    }
                    trace.extend(u.trace);
                    orphans.extend(u.orphans);
                    waiting.extend(
                        u.waiting
                            .into_iter()
                            .map(|(n, f)| json!({ "node": n, "upload": f })),
                    );
                }
                Ok(
                    json!({ "volumes": volumes, "problems": problems, "updated": trace, "waiting_upload": waiting, "orphans": orphans, "inverse": inverses }),
                )
            }
            "videos_list" => {
                let s = self.read()?;
                let mut out = Vec::new();
                for r in s.project.videos() {
                    let d = s
                        .project
                        .load_document(&r.document_id)
                        .map_err(|e| e.to_string())?;
                    out.push(match seq::Sequence::read(&d) {
                        Ok(q) => json!({ "id": d.document_id, "name": d.name, "revision": d.revision, "width": q.width, "height": q.height, "fps": q.rate.to_string(), "seconds": time::seconds(q.length()) }),
                        Err(e) => json!({ "id": d.document_id, "name": d.name, "problem": e }),
                    });
                }
                let formats: Vec<Value> = video_export::PRESETS
                    .iter()
                    .map(|p| json!({ "id": p.id, "name": p.label }))
                    .collect();
                Ok(
                    json!({ "videos": out, "formats": formats, "ffmpeg": media::version().unwrap_or_else(|e| e) }),
                )
            }
            "video_inspect" => {
                let s = self.read()?;
                video::inspect(
                    &video::load(&s.project, text(args, "video"))?,
                    Some(&Stage::open(&s.project)),
                )
            }
            "media_probe" => {
                let s = self.read()?;
                let i = media::probe(
                    &s.project
                        .resolve(text(args, "file"))
                        .map_err(|e| e.to_string())?,
                )?;
                Ok(
                    json!({ "seconds": time::seconds(i.duration), "size": i.size, "fps": i.rate.map(|r| r.to_string()), "variable": i.variable, "audio": i.audio, "codecs": i.codecs }),
                )
            }
            "video_new" => {
                let mut s = self.write()?;
                let name = text(args, "name");
                if name.is_empty() || s.project.videos().any(|v| v.name == name) {
                    return Err(format!("ya hay un vídeo «{name}» o falta el nombre"));
                }
                let side = |k: &str, or: u64| {
                    args.get(k)
                        .and_then(Value::as_u64)
                        .unwrap_or(or)
                        .min(u32::MAX as u64) as u32
                };
                let fps = match text(args, "fps") {
                    "" => "30",
                    f => f,
                };
                let rate = Rate::parse(fps)
                    .ok_or_else(|| format!("«{fps}» no son fotogramas por segundo válidos"))?;
                let d = seq::new(
                    s.project.manifest.project_id.clone(),
                    name,
                    side("width", 1920),
                    side("height", 1080),
                    rate,
                );
                if let Some((_, why)) = seq::check(&d).into_iter().next() {
                    return Err(why);
                }
                s.project.add_document(&d).map_err(|e| e.to_string())?;
                Ok(json!({ "video": d.document_id, "name": d.name }))
            }
            "video_edit" => {
                let s = self.write()?;
                let d = video::load(&s.project, text(args, "video"))?;
                let list: Vec<video::Edit> =
                    serde_json::from_value(args.get("edits").cloned().unwrap_or_default())
                        .map_err(|e| format!("cambios inválidos: {e}"))?;
                let c = video::edits(&d, &s.project, &Stage::open(&s.project), &list)?;
                let (mut e, rec) = s.open_document(&d.document_id).map_err(|e| e.to_string())?;
                if rec.is_some() {
                    return Err(
                        "ese vídeo tiene cambios de una sesión interrumpida; ábrelo en Creativity"
                            .into(),
                    );
                }
                e.execute(c, None, "mcp").map_err(|e| e.to_string())?;
                e.save().map_err(|e| e.to_string())?;
                Ok(
                    json!({ "video": d.document_id, "revision": e.doc.revision, "inverse": e.history.last_inverse(), "problems": seq::check(&e.doc).into_iter().map(|p| p.1).collect::<Vec<_>>() }),
                )
            }
            "video_frame" => {
                let s = self.read()?;
                let t = args
                    .get("at")
                    .and_then(Value::as_f64)
                    .filter(|t| (0.0..=7200.0).contains(t))
                    .ok_or("el instante no es válido")?;
                let w = args
                    .get("width")
                    .and_then(Value::as_u64)
                    .unwrap_or(1280)
                    .min(4096) as u32;
                let p = video::still(
                    &Stage::open(&s.project),
                    &video::load(&s.project, text(args, "video"))?,
                    time::ticks(t),
                    w,
                )?;
                Ok(json!({ "path": p }))
            }
            "video_export" => {
                let s = self.read()?;
                let d = video::load(&s.project, text(args, "video"))?;
                let stage = Stage::open(&s.project);
                let format = text(args, "format").to_string();
                let known = ["flipbook", "videoframe", "otio"];
                let preset = video_export::preset(&format);
                if preset.is_none() && !known.contains(&format.as_str()) {
                    let p: Vec<&str> = video_export::PRESETS
                        .iter()
                        .map(|p| p.id)
                        .chain(known)
                        .collect();
                    return Err(format!(
                        "no existe el formato «{format}»: usa {}",
                        p.join(", ")
                    ));
                }
                if let Some(b) = preset
                    .map(|p| video_export::blockers(&stage, &d, p))
                    .filter(|b| !b.is_empty())
                {
                    return Err(b.join("; "));
                }
                let n = |k: &str| {
                    args.get(k)
                        .and_then(Value::as_u64)
                        .map(|v| v.min(4096) as u32)
                };
                let mut o = deliver::FlipOptions::default();
                o.fps = n("fps").unwrap_or(o.fps);
                o.height = n("height").unwrap_or(o.height);
                let id = self.jobs.spawn(format!("Exportar {} ({format})", d.name), move |ctx| {
                    let mut go = |f: f32, m: &str| ctx.progress(f, m);
                    let out = match (preset, format.as_str()) {
                        (Some(p), _) => {
                            let r = video_export::run(&stage, &d, p, &mut go)?;
                            json!({ "path": r.path, "width": r.width, "height": r.height, "frames": r.frames, "seconds": r.seconds, "bytes": r.bytes, "warnings": r.warnings })
                        }
                        (_, "flipbook") => serde_json::to_value(deliver::flipbook(&stage, &d, &o, &mut go)?).map_err(|e| e.to_string())?,
                        (_, "videoframe") => json!({ "files": deliver::video_frame(&stage, &d)? }),
                        _ => {
                            let (p, lost) = video::save_otio(&stage.project, &d)?;
                            json!({ "path": p, "lost": lost })
                        }
                    };
                    Ok(out.to_string())
                });
                Ok(json!({ "job": id }))
            }
            "jobs_status" => Ok(json!({ "jobs": self.jobs.list() })),
            "jobs_cancel" => {
                let id = args.get("id").and_then(Value::as_u64).ok_or("falta id")?;
                Ok(json!({ "cancelled": self.jobs.cancel(id) }))
            }
            "extensions_list" => {
                let s = self.read()?;
                let list: Vec<Value> = ext::list(&s.project)
                    .iter()
                    .map(|e| json!({ "name": e.manifest.name, "version": e.manifest.version, "description": e.manifest.description, "asks": e.manifest.permission, "granted": ext::granted(e) }))
                    .collect();
                Ok(json!({ "extensions": list }))
            }
            "macros_list" => {
                let s = self.read()?;
                let list: Vec<Value> = creativity_commands::macros::list(&s.project)
                    .iter()
                    .map(|m| json!({ "name": m.name, "version": m.version, "params": m.params, "steps": m.steps.iter().map(Command::label).collect::<Vec<_>>() }))
                    .collect();
                Ok(json!({ "macros": list }))
            }
            "macro_run" => {
                let mut s = self.write()?;
                let m = creativity_commands::macros::load(&s.project, text(args, "name")).map_err(|e| format!("no hay ninguna macro «{}»: {e}", text(args, "name")))?;
                let given: std::collections::BTreeMap<String, String> = args.get("args").and_then(Value::as_object).map(|o| o.iter().filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string()))).collect()).unwrap_or_default();
                let c = creativity_commands::macros::plan(&s.doc, &m, &given).map_err(|e| e.to_string())?;
                bounded(&s.doc, &c)?;
                s.execute(c, None, "mcp").map_err(|e| e.to_string())?;
                s.save().map_err(|e| e.to_string())?;
                Ok(json!({ "macro": m.name, "version": m.version, "revision": s.doc.revision }))
            }
            _ => Err(format!("herramienta desconocida: {name}")),
        }
    }

    /// Serve newline-delimited JSON-RPC on stdin/stdout until EOF.
    pub fn run_stdio(&mut self) -> std::io::Result<()> {
        let stdin = std::io::stdin();
        let mut out = std::io::stdout().lock();
        for line in stdin.lock().lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            let reply = match serde_json::from_str::<Value>(&line) {
                Ok(Value::Array(batch)) => {
                    let replies: Vec<Value> =
                        batch.into_iter().filter_map(|m| self.handle(m)).collect();
                    if replies.is_empty() {
                        None
                    } else {
                        Some(Value::Array(replies))
                    }
                }
                Ok(msg) => self.handle(msg),
                Err(e) => Some(
                    json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": format!("JSON inválido: {e}") } }),
                ),
            };
            if let Some(r) = reply {
                writeln!(out, "{r}")?;
                out.flush()?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
