//! 3D scenes for other engines: a folder with the model in glTF (meters),
//! `creativity.json` and the import script of that engine.

use crate::*;
use creativity_scene::flow;
use creativity_scene::scene::{Ctx, Meshes};
use creativity_scene::studio::{self, STUD_METERS};

const UNITY_SCRIPT: &str = include_str!("../../../integrations/unity/Editor/CreativityImporter.cs");
const UNREAL_SCRIPT: &str = include_str!("../../../integrations/unreal/importar_creativity.py");
const GODOT_SCRIPT: &str = include_str!("../../../integrations/godot/importar_creativity.gd");

const LOSSES: &[&str] = &[
    "Scripts Luau y lógica del juego",
    "Materiales de Roblox: solo color, textura, rugosidad y metal (PBR)",
    "Física, restricciones, luces, sonidos y partículas",
    "Interfaces (ScreenGui)",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Unity,
    Unreal,
    Godot,
    /// Any other engine that reads glTF: model + JSON manifest only.
    Generic,
}

impl Engine {
    pub fn folder(self) -> &'static str {
        match self {
            Engine::Unity => "unity",
            Engine::Unreal => "unreal",
            Engine::Godot => "godot",
            Engine::Generic => "motor",
        }
    }
    fn script(self) -> Option<(&'static str, &'static str)> {
        match self {
            Engine::Unity => Some(("CreativityImporter.cs", UNITY_SCRIPT)),
            Engine::Unreal => Some(("importar_creativity.py", UNREAL_SCRIPT)),
            Engine::Godot => Some(("importar_creativity.gd", GODOT_SCRIPT)),
            Engine::Generic => None,
        }
    }
}

/// Files: [glb, creativity.json, script?, scene.tscn?].
fn files(p: &Project, e: Engine, r: &Resource) -> (PathBuf, Vec<PathBuf>) {
    let dir = exports(p, e.folder()).join(clean(&r.name));
    let mut list = vec![dir.join(format!("{}.glb", clean(&r.name))), dir.join("creativity.json")];
    if let Some((name, _)) = e.script() {
        list.push(dir.join(name));
    }
    if e == Engine::Godot {
        list.push(dir.join(format!("{}.tscn", clean(&r.name))));
    }
    (dir, list)
}

/// Godot 4 text scene that instances the glTF.
pub fn tscn(glb: &str, root: &str) -> String {
    format!(
        "[gd_scene load_steps=2 format=3]\n\n[ext_resource type=\"PackedScene\" path=\"res://{glb}\" id=\"1\"]\n\n[node name=\"{root}\" type=\"Node3D\"]\n\n[node name=\"Modelo\" parent=\".\" instance=ExtResource(\"1\")]\n"
    )
}

fn scene(p: &Project, r: &Resource) -> Result<(creativity_document::Document, Vec<creativity_core::NodeId>), String> {
    if r.kind != Kind::Scene {
        return Err("solo lleva escenas 3D".into());
    }
    let d = load(p, DocumentKind::Scene, &r.name)?;
    let roots = flow::subjects(&d);
    if roots.is_empty() {
        return Err(format!("«{}» no tiene modelos", r.name));
    }
    Ok((d, roots))
}

fn run(e: Engine, p: &Project, r: &Resource, really: bool) -> Result<Preview, String> {
    let (d, roots) = scene(p, r)?;
    let (_, list) = files(p, e, r);
    if !really {
        return Ok(Preview { files: list, lost: LOSSES.iter().map(|s| s.to_string()).collect() });
    }
    let images = creativity_graphics::render::Images::default();
    let meshes = Meshes::default();
    let ctx = Ctx { project: Some(p), images: &images, meshes: &meshes };
    studio::export_scaled(&d, &ctx, &roots, &list[0], STUD_METERS)?;
    let models: Vec<&str> = roots.iter().filter_map(|id| d.get(id)).map(|n| n.name.as_str()).collect();
    let manifest = serde_json::json!({
        "creativity": 1,
        "scene": r.name,
        "file": list[0].file_name().and_then(|s| s.to_str()),
        "units": "meters",
        "stud_meters": STUD_METERS,
        "up": "Y",
        "models": models,
        "lost": LOSSES,
        "engine": e.folder(),
    });
    write(&list[1], serde_json::to_string_pretty(&manifest).expect("serializable").as_bytes())?;
    if let Some((_, body)) = e.script() {
        write(&list[2], body.as_bytes())?;
    }
    if e == Engine::Godot {
        let glb = list[0].file_name().and_then(|s| s.to_str()).unwrap_or("modelo.glb");
        write(&list[3], tscn(glb, &clean(&r.name)).as_bytes())?;
    }
    Ok(Preview { files: list, lost: LOSSES.iter().map(|s| s.to_string()).collect() })
}

fn scenes(p: &Project) -> Vec<Resource> {
    docs(p, DocumentKind::Scene).into_iter().map(|name| Resource { kind: Kind::Scene, name }).collect()
}

pub struct Unity;
pub struct Unreal;

impl Adapter for Unity {
    fn info(&self) -> Info {
        Info {
            id: "unity",
            name: "Unity",
            version: "1.0",
            target: "Unity 2021.3 o posterior · glTF binario (.glb) en metros + script de editor",
            exports: &["Escenas 3D (modelos, mallas, materiales PBR y texturas)"],
            imports: &[],
            licence: "El paquete y el script (MIT o Apache-2.0) son tuyos. Unity requiere su licencia; glTFast es Apache-2.0.",
            install: "Unity y el paquete glTFast (com.unity.cloud.gltfast) o UnityGLTF. Copia CreativityImporter.cs en Assets/Editor/.",
            losses: LOSSES,
            ownership: "Todo queda en exports/unity de tu proyecto; nada se sube.",
            writes_project: false,
        }
    }
    fn inspect(&self, p: &Project) -> Vec<Resource> {
        scenes(p)
    }
    fn validate(&self, p: &Project, r: &Resource) -> Result<(), String> {
        scene(p, r).map(|_| ())
    }
    fn preview(&self, p: &Project, r: &Resource) -> Result<Preview, String> {
        run(Engine::Unity, p, r, false)
    }
    fn execute(&self, p: &Project, r: &Resource) -> Result<Preview, String> {
        run(Engine::Unity, p, r, true)
    }
}

impl Adapter for Unreal {
    fn info(&self) -> Info {
        Info {
            id: "unreal",
            name: "Unreal Engine",
            version: "1.0",
            target: "Unreal Engine 5.1 o posterior · glTF binario (.glb) en metros + script de Python del editor",
            exports: &["Escenas 3D (modelos, mallas, materiales PBR y texturas)"],
            imports: &[],
            licence: "El paquete y el script (MIT o Apache-2.0) son tuyos. Unreal Engine tiene su propio acuerdo de licencia de Epic.",
            install: "Unreal Engine 5 con «Python Editor Script Plugin» activado (el glTF lo lee Interchange).",
            losses: LOSSES,
            ownership: "Todo queda en exports/unreal de tu proyecto; nada se sube.",
            writes_project: false,
        }
    }
    fn inspect(&self, p: &Project) -> Vec<Resource> {
        scenes(p)
    }
    fn validate(&self, p: &Project, r: &Resource) -> Result<(), String> {
        scene(p, r).map(|_| ())
    }
    fn preview(&self, p: &Project, r: &Resource) -> Result<Preview, String> {
        run(Engine::Unreal, p, r, false)
    }
    fn execute(&self, p: &Project, r: &Resource) -> Result<Preview, String> {
        run(Engine::Unreal, p, r, true)
    }
}

pub struct Godot;
pub struct GenericEngine;

impl Adapter for Godot {
    fn info(&self) -> Info {
        Info {
            id: "godot",
            name: "Godot",
            version: "1.0",
            target: "Godot 4.x · glTF binario (.glb) en metros + escena .tscn + script GDScript",
            exports: &["Escenas 3D (modelos, mallas, materiales PBR y texturas)"],
            imports: &[],
            licence: "El paquete y el script (MIT o Apache-2.0) son tuyos. Godot es MIT.",
            install: "Godot 4. Copia la carpeta en tu proyecto; abre la .tscn o ejecuta importar_creativity.gd (Archivo > Ejecutar).",
            losses: LOSSES,
            ownership: "Todo queda en exports/godot de tu proyecto; nada se sube.",
            writes_project: false,
        }
    }
    fn inspect(&self, p: &Project) -> Vec<Resource> {
        scenes(p)
    }
    fn validate(&self, p: &Project, r: &Resource) -> Result<(), String> {
        scene(p, r).map(|_| ())
    }
    fn preview(&self, p: &Project, r: &Resource) -> Result<Preview, String> {
        run(Engine::Godot, p, r, false)
    }
    fn execute(&self, p: &Project, r: &Resource) -> Result<Preview, String> {
        run(Engine::Godot, p, r, true)
    }
}

impl Adapter for GenericEngine {
    fn info(&self) -> Info {
        Info {
            id: "motor",
            name: "Otro motor (glTF)",
            version: "1.0",
            target: "Cualquier motor comercial que lea glTF 2.0 · .glb en metros + manifiesto creativity.json",
            exports: &["Escenas 3D (modelos, mallas, materiales PBR y texturas)"],
            imports: &[],
            licence: "El paquete es tuyo. El motor de destino tiene su propia licencia; glTF es un estándar abierto de Khronos.",
            install: "Un motor o herramienta con importador glTF 2.0; el manifiesto indica unidades, eje vertical y modelos.",
            losses: LOSSES,
            ownership: "Todo queda en exports/motor de tu proyecto; nada se sube.",
            writes_project: false,
        }
    }
    fn inspect(&self, p: &Project) -> Vec<Resource> {
        scenes(p)
    }
    fn validate(&self, p: &Project, r: &Resource) -> Result<(), String> {
        scene(p, r).map(|_| ())
    }
    fn preview(&self, p: &Project, r: &Resource) -> Result<Preview, String> {
        run(Engine::Generic, p, r, false)
    }
    fn execute(&self, p: &Project, r: &Resource) -> Result<Preview, String> {
        run(Engine::Generic, p, r, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered() {
        for id in ["unity", "unreal", "godot", "motor"] {
            assert!(crate::get(id).is_some(), "{id}");
        }
    }

    #[test]
    fn scripts_and_scene() {
        assert!(Engine::Godot.script().unwrap().1.contains("extends EditorScript"));
        assert!(Engine::Generic.script().is_none());
        let t = tscn("Coche.glb", "Coche");
        assert!(t.starts_with("[gd_scene"));
        assert!(t.contains("res://Coche.glb"));
        assert!(t.contains("instance=ExtResource(\"1\")"));
    }
}
