//! Exchange with Rojo projects (F24).
//!
//! **Export** writes, into a folder, a Rojo project that maps every root of
//! an interface document to `StarterGui/<Nombre>` from its own `.rbxmx`
//! file, plus the Luau of the design as a ModuleScript in
//! `ReplicatedStorage`. The instances keep the identity attributes the
//! Studio bridge uses, so syncing with Rojo and sending from Creativity
//! never duplicates them. An existing `default.project.json` is kept: only
//! the entries of Creativity are added or replaced in it.
//!
//! **Import** reads the `.rbxmx` files that a Rojo project maps under
//! `StarterGui` and turns them into an interface document, keeping the
//! node ids written by Creativity. What Creativity cannot represent is
//! listed, never dropped silently.

use crate::export::{export_rbxmx, ATTR_NODE};
use crate::{class_spec, validate_property};
use creativity_core::{Color3, NodeId, ProjectId, Rect, UDim, UDim2, Value, ValueKind, Vector2, Vector3};
use creativity_document::{Document, Node};
use rbx_dom_weak::{Instance, WeakDom};
use rbx_types::Variant;
use serde_json::{json, Map, Value as Json};
use std::path::{Path, PathBuf};

pub const PROJECT_FILE: &str = "default.project.json";
const GUI_DIR: &str = "src/StarterGui";
const CODE_DIR: &str = "src/ReplicatedStorage";
/// Marks the tree entries Creativity owns inside a Rojo project.
const MARK: &str = "$creativity";

/// What an export wrote.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RojoExport {
    pub files: Vec<PathBuf>,
    pub warnings: Vec<String>,
    /// The project file existed and was kept, with Creativity's entries updated.
    pub merged: bool,
}

fn clean(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if s.is_empty() {
        "Interfaz".into()
    } else {
        s
    }
}

fn rel(p: &Path, root: &Path) -> String {
    p.strip_prefix(root).unwrap_or(p).to_string_lossy().replace('\\', "/")
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Write `doc` as a Rojo project in `dir`. `luau` is the module of the
/// design, if the caller has one.
pub fn export_rojo(doc: &Document, dir: &Path, luau: Option<&str>) -> Result<RojoExport, String> {
    let project_file = dir.join(PROJECT_FILE);
    let mut out = RojoExport::default();
    let mut project: Json = match std::fs::read(&project_file) {
        Ok(b) => {
            out.merged = true;
            serde_json::from_slice(&b).map_err(|e| format!("{PROJECT_FILE} no es JSON válido: {e}"))?
        }
        Err(_) => json!({ "name": clean(&doc.name), "tree": { "$className": "DataModel" } }),
    };
    let tree = project.get_mut("tree").and_then(Json::as_object_mut).ok_or(format!("{PROJECT_FILE} no tiene «tree»"))?;
    let service = |tree: &mut Map<String, Json>, name: &str| -> Result<Map<String, Json>, String> {
        let e = tree.entry(name.to_string()).or_insert_with(|| json!({ "$className": name }));
        let m = e.as_object_mut().ok_or(format!("{name} no es un objeto en {PROJECT_FILE}"))?;
        // Entries written by an earlier export are replaced, not accumulated.
        m.retain(|_, v| v.get(MARK).is_none());
        Ok(m.clone())
    };
    let mut gui = service(tree, "StarterGui")?;
    let mut used = std::collections::BTreeSet::new();
    for root in &doc.roots {
        let n = &doc.nodes[root];
        let mut name = clean(&n.name);
        let mut k = 2;
        while !used.insert(name.clone()) {
            name = format!("{}-{k}", clean(&n.name));
            k += 1;
        }
        if gui.contains_key(&name) {
            return Err(format!("StarterGui.{name} ya existe en {PROJECT_FILE} y no lo creó Creativity: cambia el nombre de la interfaz"));
        }
        let mut one = doc.clone();
        one.roots = vec![root.clone()];
        let (bytes, warnings) = export_rbxmx(&one)?;
        out.warnings.extend(warnings);
        let file = dir.join(GUI_DIR).join(format!("{name}.rbxmx"));
        write(&file, &bytes)?;
        gui.insert(name, json!({ "$path": rel(&file, dir), MARK: true }));
        out.files.push(file);
    }
    tree.insert("StarterGui".into(), Json::Object(gui));
    if let Some(src) = luau {
        let mut rs = service(tree, "ReplicatedStorage")?;
        let name = format!("{}UI", clean(&doc.name));
        let file = dir.join(CODE_DIR).join(format!("{name}.luau"));
        write(&file, src.as_bytes())?;
        rs.insert(name, json!({ "$path": rel(&file, dir), MARK: true }));
        tree.insert("ReplicatedStorage".into(), Json::Object(rs));
        out.files.push(file);
    }
    write(&project_file, &serde_json::to_vec_pretty(&project).map_err(|e| e.to_string())?)?;
    out.files.push(project_file);
    Ok(out)
}

/// What an import read.
#[derive(Clone, Debug, PartialEq)]
pub struct RojoImport {
    pub document: Document,
    pub files: Vec<PathBuf>,
    /// What could not be brought in, by instance and property.
    pub losses: Vec<String>,
}

/// The `.rbxmx` files a project maps under `StarterGui`.
fn gui_files(tree: &Json, dir: &Path, inside: bool, out: &mut Vec<PathBuf>, losses: &mut Vec<String>) {
    let Some(m) = tree.as_object() else { return };
    let here = inside || m.get("$className").and_then(Json::as_str) == Some("StarterGui");
    if here {
        if let Some(p) = m.get("$path").and_then(Json::as_str) {
            let path = dir.join(p);
            if path.is_dir() {
                let mut found: Vec<PathBuf> = std::fs::read_dir(&path).into_iter().flatten().flatten().map(|e| e.path()).collect();
                found.sort();
                for f in found {
                    match f.extension().and_then(|e| e.to_str()) {
                        Some("rbxmx") => out.push(f),
                        Some(other) if other != "json" || !f.to_string_lossy().ends_with(".meta.json") => losses.push(format!("{}: formato .{other} no admitido (usa .rbxmx)", rel(&f, dir))),
                        _ => {}
                    }
                }
            } else if p.ends_with(".rbxmx") {
                out.push(path);
            } else {
                losses.push(format!("{p}: formato no admitido (usa .rbxmx)"));
            }
        }
    }
    for (k, v) in m {
        if !k.starts_with('$') {
            gui_files(v, dir, here, out, losses);
        }
    }
}

fn number(v: &Variant) -> Option<f64> {
    Some(match v {
        Variant::Float32(n) => *n as f64,
        Variant::Float64(n) => *n,
        Variant::Int32(n) => *n as f64,
        Variant::Int64(n) => *n as f64,
        _ => return None,
    })
}

fn cframe(c: &rbx_types::CFrame) -> creativity_core::CFrame {
    let m = &c.orientation;
    let (m00, m01, m02) = (m.x.x, m.x.y, m.x.z);
    let (m10, m11, m12) = (m.y.x, m.y.y, m.y.z);
    let (m20, m21, m22) = (m.z.x, m.z.y, m.z.z);
    let t = m00 + m11 + m22;
    let (qx, qy, qz, qw) = if t > 0.0 {
        let s = (t + 1.0).sqrt() * 2.0;
        ((m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s, 0.25 * s)
    } else if m00 > m11 && m00 > m22 {
        let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
        (0.25 * s, (m01 + m10) / s, (m02 + m20) / s, (m21 - m12) / s)
    } else if m11 > m22 {
        let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
        ((m01 + m10) / s, 0.25 * s, (m12 + m21) / s, (m02 - m20) / s)
    } else {
        let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
        ((m02 + m20) / s, (m12 + m21) / s, 0.25 * s, (m10 - m01) / s)
    };
    creativity_core::CFrame { x: c.position.x, y: c.position.y, z: c.position.z, qx, qy, qz, qw }
}

/// A Roblox value as Creativity's, for a property of the given kind.
fn from_variant(kind: ValueKind, enum_type: Option<&str>, v: &Variant) -> Option<Value> {
    Some(match (kind, v) {
        (ValueKind::String, Variant::String(s)) => Value::String(s.clone()),
        (ValueKind::Content, Variant::Content(c)) => Value::Content(c.as_uri().unwrap_or_default().to_string()),
        (ValueKind::Content, Variant::ContentId(c)) => Value::Content(c.as_str().to_string()),
        (ValueKind::Number, v) => Value::Number(number(v)?),
        (ValueKind::Bool, Variant::Bool(b)) => Value::Bool(*b),
        (ValueKind::Color3, Variant::Color3(c)) => Value::Color3(Color3 { r: c.r, g: c.g, b: c.b }),
        (ValueKind::Color3, Variant::Color3uint8(c)) => Value::Color3(Color3::rgb8(c.r, c.g, c.b)),
        (ValueKind::UDim, Variant::UDim(u)) => Value::UDim(UDim { scale: u.scale, offset: u.offset }),
        (ValueKind::UDim2, Variant::UDim2(u)) => Value::UDim2(UDim2 { x: UDim { scale: u.x.scale, offset: u.x.offset }, y: UDim { scale: u.y.scale, offset: u.y.offset } }),
        (ValueKind::Vector2, Variant::Vector2(p)) => Value::Vector2(Vector2 { x: p.x, y: p.y }),
        (ValueKind::Vector3, Variant::Vector3(p)) => Value::Vector3(Vector3::new(p.x, p.y, p.z)),
        (ValueKind::Rect, Variant::Rect(r)) => Value::Rect(Rect { min: Vector2 { x: r.min.x, y: r.min.y }, max: Vector2 { x: r.max.x, y: r.max.y } }),
        (ValueKind::CFrame, Variant::CFrame(c)) => Value::CFrame(cframe(c)),
        (ValueKind::CFrame, Variant::OptionalCFrame(Some(c))) => Value::CFrame(cframe(c)),
        (ValueKind::Enum, Variant::Enum(e)) => {
            let name = enum_type?;
            let db = rbx_reflection_database::get().ok()?;
            let item = db.enums.get(name)?.items.iter().find(|(_, n)| **n == e.to_u32())?.0;
            Value::enum_item(name, item)
        }
        _ => return None,
    })
}

/// How a property of a class is written to files, walking up the classes.
fn serialization(class: &str, prop: &str) -> Option<&'static rbx_reflection::PropertySerialization<'static>> {
    let db = rbx_reflection_database::get().ok()?;
    let mut c = db.classes.get(class)?;
    loop {
        if let Some(p) = c.properties.get(prop) {
            return match &p.kind {
                rbx_reflection::PropertyKind::Canonical { serialization } => Some(serialization),
                _ => None,
            };
        }
        c = db.classes.get(c.superclass?)?;
    }
}

/// Files store some properties under a newer name (`Font` as `FontFace`,
/// `CornerRadius` as one radius per corner…). Find the editable property
/// that was written as `written`, and its value, by running the same
/// conversion the writer uses on each candidate.
fn migrated(class: &str, spec: &crate::ClassSpec, written: &str, v: &Variant) -> Option<(&'static str, Value)> {
    use rbx_reflection::PropertySerialization as S;
    for q in spec.properties() {
        let found = match serialization(class, q.name)? {
            S::SerializesAs(name) if *name == written => from_variant(q.kind, q.enum_type, v),
            S::Migrate(m) if m.new_property_names().contains(&written) => match q.kind {
                ValueKind::Enum => {
                    let name = q.enum_type?;
                    let db = rbx_reflection_database::get().ok()?;
                    db.enums.get(name)?.items.iter().find(|(_, n)| m.perform(&Variant::Enum(rbx_types::Enum::from_u32(**n))).ok().as_ref() == Some(v)).map(|(item, _)| Value::enum_item(name, item))
                }
                ValueKind::Bool => [true, false].into_iter().find(|b| m.perform(&Variant::Bool(*b)).ok().as_ref() == Some(v)).map(Value::Bool),
                _ => from_variant(q.kind, q.enum_type, v),
            },
            _ => None,
        };
        if let Some(val) = found {
            return Some((q.name, val));
        }
    }
    None
}

fn node_of(dom: &WeakDom, inst: &Instance, parent: Option<&NodeId>, doc: &mut Document, losses: &mut Vec<String>) {
    let Some(spec) = class_spec(&inst.class) else {
        losses.push(format!("{} ({}): clase no admitida, se omite con lo que contiene", inst.name, inst.class));
        return;
    };
    let mut id = None;
    if let Some(Variant::Attributes(a)) = inst.properties.get(&"Attributes".into()) {
        // Attribute strings come back from files as binary strings.
        id = match a.get(ATTR_NODE) {
            Some(Variant::String(s)) => Some(NodeId::from_raw(s.clone())),
            Some(Variant::BinaryString(b)) => std::str::from_utf8(b.as_ref()).ok().map(NodeId::from_raw),
            _ => None,
        };
    }
    let id = id.filter(|i| !doc.contains(i)).unwrap_or_default();
    let mut n = Node::new(&inst.class, &inst.name);
    n.id = id.clone();
    let mut props: Vec<_> = inst.properties.iter().collect();
    props.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
    for (k, v) in props {
        let k = k.as_str();
        if matches!(k, "Attributes" | "Tags" | "Name" | "SourceAssetId" | "UniqueId" | "HistoryId" | "Capabilities" | "DefinesCapabilities") {
            continue;
        }
        if let Variant::Ref(_) = v {
            losses.push(format!("{}.{k}: las referencias no se importan", inst.name));
            continue;
        }
        let Some(p) = spec.property(k) else {
            match migrated(&inst.class, spec, k, v) {
                Some((name, val)) => {
                    n.properties.entry(name.to_string()).or_insert(val);
                }
                None => losses.push(format!("{}.{k}: propiedad que Creativity no edita", inst.name)),
            }
            continue;
        };
        match from_variant(p.kind, p.enum_type, v).filter(|val| validate_property(&inst.class, k, val).is_ok()) {
            Some(val) => {
                n.properties.insert(k.to_string(), val);
            }
            None => losses.push(format!("{}.{k}: valor no convertible", inst.name)),
        }
    }
    if doc.insert(n, parent.cloned(), None).is_err() {
        losses.push(format!("{}: no se pudo colocar", inst.name));
        return;
    }
    for c in inst.children() {
        if let Some(ci) = dom.get_by_ref(*c) {
            node_of(dom, ci, Some(&id), doc, losses);
        }
    }
}

/// Read the interfaces a Rojo project maps under `StarterGui`.
pub fn import_rojo(dir: &Path, project_id: ProjectId) -> Result<RojoImport, String> {
    let bytes = std::fs::read(dir.join(PROJECT_FILE)).map_err(|_| format!("la carpeta no tiene {PROJECT_FILE}: no es un proyecto Rojo"))?;
    let project: Json = serde_json::from_slice(&bytes).map_err(|e| format!("{PROJECT_FILE} no es JSON válido: {e}"))?;
    let name = project.get("name").and_then(Json::as_str).unwrap_or("Rojo").to_string();
    let (mut files, mut losses) = (Vec::new(), Vec::new());
    gui_files(project.get("tree").unwrap_or(&Json::Null), dir, false, &mut files, &mut losses);
    if files.is_empty() {
        return Err("el proyecto no asigna ningún archivo .rbxmx a StarterGui".into());
    }
    let mut doc = Document::new_ui(project_id, &name);
    for f in &files {
        let dom = rbx_xml::from_reader_default(std::fs::File::open(f).map_err(|e| format!("{}: {e}", f.display()))?).map_err(|e| format!("{}: {e}", rel(f, dir)))?;
        let top = dom.root().children().to_vec();
        if top.len() != 1 {
            losses.push(format!("{}: Rojo espera una sola instancia raíz y hay {}", rel(f, dir), top.len()));
        }
        for r in top {
            if let Some(inst) = dom.get_by_ref(r) {
                node_of(&dom, inst, None, &mut doc, &mut losses);
            }
        }
    }
    Ok(RojoImport { document: doc, files, losses })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        std::env::temp_dir().join(format!("crt-rojo-{}", NodeId::new()))
    }

    #[test]
    fn a_hud_goes_to_rojo_and_comes_back_with_the_same_ids() {
        let doc = crate::template::hud_template(ProjectId::new());
        let dir = temp();
        let out = export_rojo(&doc, &dir, Some("return {}\n")).unwrap();
        assert!(!out.merged);
        assert_eq!(out.files.len(), 3, "{:?}", out.files);
        let project: Json = serde_json::from_slice(&std::fs::read(dir.join(PROJECT_FILE)).unwrap()).unwrap();
        assert_eq!(project["tree"]["StarterGui"]["CreativityHUD"]["$path"], "src/StarterGui/CreativityHUD.rbxmx");
        let module = format!("{}UI", clean(&doc.name));
        assert_eq!(project["tree"]["ReplicatedStorage"][&module]["$path"], format!("src/ReplicatedStorage/{module}.luau"));

        let back = import_rojo(&dir, doc.project_id.clone()).unwrap();
        assert!(back.losses.is_empty(), "{:?}", back.losses);
        assert_eq!(back.document.nodes.len(), doc.nodes.len());
        for (id, n) in &doc.nodes {
            let b = back.document.get(id).unwrap_or_else(|| panic!("{} keeps its id", n.name));
            assert_eq!((&b.class, &b.name, b.parent.as_ref()), (&n.class, &n.name, n.parent.as_ref()));
            for (k, v) in &n.properties {
                match (v, b.properties.get(k)) {
                    (Value::Number(a), Some(Value::Number(c))) => assert!((a - c).abs() < 1e-4, "{}.{k}", n.name),
                    (Value::Color3(a), Some(Value::Color3(c))) => assert!((a.r - c.r).abs() < 1e-4 && (a.g - c.g).abs() < 1e-4 && (a.b - c.b).abs() < 1e-4),
                    (a, c) => assert_eq!(Some(a), c, "{}.{k}", n.name),
                }
            }
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_existing_rojo_project_is_kept_and_exporting_again_does_not_pile_up() {
        let dir = temp();
        std::fs::create_dir_all(dir.join("src/server")).unwrap();
        let theirs = json!({ "name": "Juego", "tree": { "$className": "DataModel", "ServerScriptService": { "$className": "ServerScriptService", "Server": { "$path": "src/server" } }, "StarterGui": { "$className": "StarterGui", "Menu": { "$path": "src/menu.rbxmx" } } } });
        std::fs::write(dir.join(PROJECT_FILE), serde_json::to_vec_pretty(&theirs).unwrap()).unwrap();
        let mut doc = crate::template::hud_template(ProjectId::new());
        export_rojo(&doc, &dir, None).unwrap();
        let out = export_rojo(&doc, &dir, None).unwrap();
        assert!(out.merged);
        let p: Json = serde_json::from_slice(&std::fs::read(dir.join(PROJECT_FILE)).unwrap()).unwrap();
        assert_eq!(p["tree"]["ServerScriptService"]["Server"]["$path"], "src/server", "the user's entries stay");
        assert_eq!(p["tree"]["StarterGui"]["Menu"]["$path"], "src/menu.rbxmx");
        assert_eq!(p["tree"]["StarterGui"].as_object().unwrap().len(), 3, "$className, Menu and one HUD");
        // A name that is the user's is never overwritten.
        let root = doc.roots[0].clone();
        doc.nodes.get_mut(&root).unwrap().name = "Menu".into();
        assert!(export_rojo(&doc, &dir, None).unwrap_err().contains("no lo creó Creativity"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn what_cannot_be_imported_is_listed() {
        let dir = temp();
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        let mut dom = WeakDom::new(rbx_dom_weak::InstanceBuilder::new("Folder"));
        let gui = dom.insert(dom.root_ref(), rbx_dom_weak::InstanceBuilder::new("ScreenGui").with_name("Tienda").with_property("ResetOnSpawn", false));
        dom.insert(gui, rbx_dom_weak::InstanceBuilder::new("TextLabel").with_name("Precio").with_property("Text", "10").with_property("MaxVisibleGraphemes", 3i32));
        dom.insert(gui, rbx_dom_weak::InstanceBuilder::new("Script").with_name("Lógica"));
        let mut bytes = Vec::new();
        rbx_xml::to_writer_default(&mut bytes, &dom, &[gui]).unwrap();
        std::fs::write(dir.join("ui/Tienda.rbxmx"), bytes).unwrap();
        std::fs::write(dir.join("ui/Otra.rbxm"), b"x").unwrap();
        let p = json!({ "name": "Tienda", "tree": { "$className": "DataModel", "StarterGui": { "$className": "StarterGui", "$path": "ui" } } });
        std::fs::write(dir.join(PROJECT_FILE), serde_json::to_vec(&p).unwrap()).unwrap();
        let r = import_rojo(&dir, ProjectId::new()).unwrap();
        let label = r.document.find_by_name("Precio").unwrap();
        assert_eq!(label.get("Text"), Some(&Value::String("10".into())));
        let all = r.losses.join("\n");
        assert!(all.contains("Lógica (Script): clase no admitida"), "{all}");
        assert!(all.contains("Otra.rbxm: formato .rbxm no admitido"), "{all}");
        assert!(import_rojo(&dir.join("ui"), ProjectId::new()).unwrap_err().contains("no es un proyecto Rojo"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
