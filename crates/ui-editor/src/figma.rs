//! Import a Figma selection exported to JSON (REST shape, or the bundle the
//! plugin in `integrations/figma` writes) and reimport it without losing
//! local edits: every property is merged against the value last imported.

use base64::Engine;
use creativity_commands::Command;
use creativity_core::{Color3, NodeId, UDim, UDim2, Value, Vector2};
use creativity_document::{Component, Document, Node, NodeMeta, Origin};
use serde::Serialize;
use serde_json::Value as Json;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub const SOURCE: &str = "figma";
const MAX_NODES: usize = 5000;
const MAX_IMAGE: usize = 16 * 1024 * 1024;
/// Key in `Origin::base` for the local image path.
const IMAGE: &str = "#image";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Imported with a visible difference.
    Approximate,
    /// Not imported.
    Lost,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Note {
    pub id: String,
    pub name: String,
    pub level: Level,
    pub message: String,
}

#[derive(Clone, Debug)]
struct Item {
    id: String,
    parent: Option<String>,
    class: &'static str,
    name: String,
    props: BTreeMap<String, Value>,
    component: bool,
    /// Figma id of the component node this one instantiates.
    follows: Option<String>,
    image: Option<String>,
}

pub struct Import {
    items: Vec<Item>,
    pub notes: Vec<Note>,
    /// Project-relative path -> PNG bytes, to be written by the caller.
    pub images: BTreeMap<String, Vec<u8>>,
}

impl Import {
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Save the pictures into the project. Paths carry a content hash, so an
    /// existing file is never replaced by a different picture.
    pub fn write_images(&self, project: &creativity_document::Project) -> Result<(), String> {
        for (rel, bytes) in &self.images {
            let path = project.resolve(rel).map_err(|e| e.to_string())?;
            creativity_document::write_atomic(&path, bytes).map_err(|e| format!("no se pudo guardar una imagen: {e}"))?;
        }
        Ok(())
    }
}

// ---- parsing --------------------------------------------------------------

pub fn parse(bytes: &[u8]) -> Result<Import, String> {
    let json: Json = serde_json::from_slice(bytes).map_err(|e| format!("no es un JSON válido: {e}"))?;
    let mut roots: Vec<&Json> = Vec::new();
    collect_roots(&json, &mut roots);
    if roots.is_empty() {
        return Err("no contiene marcos de Figma; exporta una selección con el plugin de Creativity".into());
    }
    let mut imp = Import { items: vec![], notes: vec![], images: BTreeMap::new() };
    let mut pictures = BTreeMap::new();
    for (id, b64) in json.get("images").and_then(Json::as_object).into_iter().flatten() {
        let Some(bytes) = b64.as_str().and_then(|s| base64::engine::general_purpose::STANDARD.decode(s).ok()) else {
            continue;
        };
        if bytes.len() > MAX_IMAGE || !bytes.starts_with(b"\x89PNG") {
            continue;
        }
        let safe: String = id.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).take(40).collect();
        let path = format!("assets/originals/figma-{safe}-{}.png", &hex::encode(Sha256::digest(&bytes))[..8]);
        pictures.insert(id.clone(), path.clone());
        imp.images.insert(path, bytes);
    }
    for r in roots {
        visit(&mut imp, &pictures, r, None)?;
    }
    link_instances(&mut imp);
    Ok(imp)
}

fn kind(j: &Json) -> &str {
    j["type"].as_str().unwrap_or("")
}

/// Frames at the top of a selection, page or file.
fn collect_roots<'a>(j: &'a Json, out: &mut Vec<&'a Json>) {
    match kind(j) {
        "DOCUMENT" | "CANVAS" | "SECTION" => j["children"].as_array().into_iter().flatten().for_each(|c| collect_roots(c, out)),
        "" => {
            if let Some(d) = j.get("document") {
                collect_roots(d, out);
            }
            match j.get("nodes") {
                Some(Json::Array(a)) => a.iter().for_each(|c| collect_roots(c, out)),
                Some(Json::Object(o)) => o.values().for_each(|c| collect_roots(c, out)),
                _ => {}
            }
        }
        _ if j["id"].is_string() => out.push(j),
        _ => {}
    }
}

fn f(j: &Json, k: &str) -> f64 {
    j[k].as_f64().filter(|v| v.is_finite()).unwrap_or(0.0)
}

fn px(v: f64) -> i32 {
    v.round().clamp(-100_000.0, 100_000.0) as i32
}

fn u2(xs: f64, xo: f64, ys: f64, yo: f64) -> Value {
    Value::UDim2(UDim2::new(xs as f32, px(xo), ys as f32, px(yo)))
}

fn udim(v: f64) -> Value {
    Value::UDim(UDim { scale: 0.0, offset: px(v) })
}

struct Paint {
    color: Color3,
    alpha: f64,
    image: bool,
}

fn color(j: &Json) -> Color3 {
    Color3 { r: f(j, "r").clamp(0.0, 1.0) as f32, g: f(j, "g").clamp(0.0, 1.0) as f32, b: f(j, "b").clamp(0.0, 1.0) as f32 }
}

/// The top visible paint, and what it loses.
fn paint(list: &Json) -> (Option<Paint>, Option<&'static str>) {
    let all: Vec<&Json> = list.as_array().into_iter().flatten().filter(|p| p["visible"].as_bool() != Some(false)).collect();
    let Some(p) = all.last() else {
        return (None, None);
    };
    let opacity = p["opacity"].as_f64().unwrap_or(1.0);
    let mut note = (all.len() > 1).then_some("varios rellenos: se usa el de arriba");
    let paint = match kind(p) {
        "SOLID" => Paint { color: color(&p["color"]), alpha: opacity * p["color"]["a"].as_f64().unwrap_or(1.0), image: false },
        "IMAGE" => Paint { color: Color3::rgb8(255, 255, 255), alpha: opacity, image: true },
        k if k.starts_with("GRADIENT") => {
            note = Some("degradado: se usa su primer color");
            Paint { color: color(&p["gradientStops"][0]["color"]), alpha: opacity, image: false }
        }
        _ => return (None, Some("tipo de relleno no admitido")),
    };
    (Some(paint), note)
}

fn bounds(j: &Json) -> Option<(f64, f64, f64, f64)> {
    let b = j.get("absoluteBoundingBox").filter(|b| b.is_object())?;
    Some((f(b, "x"), f(b, "y"), f(b, "width"), f(b, "height")))
}

fn looks_like_button(name: &str) -> bool {
    let n = name.trim().to_lowercase();
    ["button", "btn", "botón", "boton"].iter().any(|p| n.starts_with(p))
}

fn visit(imp: &mut Import, pictures: &BTreeMap<String, String>, j: &Json, parent: Option<&Json>) -> Result<(), String> {
    let Some(id) = j["id"].as_str().map(str::to_string) else {
        return Ok(());
    };
    if imp.items.len() >= MAX_NODES {
        return Err(format!("la selección supera {MAX_NODES} objetos; impórtala por partes"));
    }
    if imp.items.iter().any(|i| i.id == id) {
        return Ok(());
    }
    let name = j["name"].as_str().unwrap_or("Figma").chars().take(100).collect::<String>();
    let k = kind(j);
    let picture = pictures.get(&id).cloned();
    let mut notes: Vec<(Level, &str)> = vec![];
    let (fill, fill_note) = paint(&j["fills"]);
    let mut class = match k {
        "TEXT" => "TextLabel",
        "FRAME" | "GROUP" | "COMPONENT" | "COMPONENT_SET" | "INSTANCE" | "RECTANGLE" | "ELLIPSE" | "SECTION" => "Frame",
        "LINE" | "VECTOR" | "STAR" | "REGULAR_POLYGON" | "POLYGON" | "BOOLEAN_OPERATION" => "ImageLabel",
        _ => {
            imp.notes.push(Note { id, name, level: Level::Lost, message: format!("el tipo {k} no tiene equivalente") });
            return Ok(());
        }
    };
    let is_image = class == "ImageLabel" || fill.as_ref().is_some_and(|p| p.image);
    if is_image {
        class = "ImageLabel";
        if picture.is_none() {
            notes.push((Level::Approximate, "sin imagen en el archivo: queda el hueco"));
        }
    }
    if looks_like_button(&name) && matches!(class, "Frame" | "ImageLabel") {
        class = if class == "Frame" { "TextButton" } else { "ImageButton" };
    }

    let Some((x, y, w, h)) = bounds(j) else {
        imp.notes.push(Note { id, name, level: Level::Lost, message: "no tiene tamaño".into() });
        return Ok(());
    };
    let mut props: BTreeMap<String, Value> = BTreeMap::new();
    let mut put = |k: &str, v: Value| {
        props.insert(k.to_string(), v);
    };
    put("BorderSizePixel", Value::Number(0.0));
    if j["visible"].as_bool() == Some(false) {
        put("Visible", Value::Bool(false));
    }
    if j["clipsContent"].as_bool() == Some(true) && matches!(class, "Frame" | "TextButton") {
        put("ClipsDescendants", Value::Bool(true));
    }
    let opacity = j["opacity"].as_f64().unwrap_or(1.0);
    let has_kids = j["children"].as_array().is_some_and(|c| !c.is_empty());
    if opacity < 1.0 && has_kids {
        notes.push((Level::Approximate, "la opacidad del grupo solo se aplica a su fondo"));
    }
    let round = |v: f64| Value::Number((v.clamp(0.0, 1.0) * 1000.0).round() / 1000.0);

    if class == "TextLabel" {
        let st = &j["style"];
        let c = fill.as_ref().map_or(Color3::rgb8(0, 0, 0), |p| p.color);
        put("BackgroundTransparency", Value::Number(1.0));
        put("Text", Value::String(j["characters"].as_str().unwrap_or("").to_string()));
        put("TextColor3", Value::Color3(c));
        put("TextTransparency", round(1.0 - fill.as_ref().map_or(1.0, |p| p.alpha) * opacity));
        put("TextSize", Value::Number(st["fontSize"].as_f64().unwrap_or(14.0).round().clamp(1.0, 100.0)));
        let weight = st["fontWeight"].as_f64().unwrap_or(400.0);
        let font = match weight as i32 {
            i32::MIN..=449 => "Gotham",
            450..=599 => "GothamMedium",
            600..=799 => "GothamBold",
            _ => "GothamBlack",
        };
        put("Font", Value::enum_item("Font", font));
        put(
            "TextXAlignment",
            Value::enum_item(
                "TextXAlignment",
                match st["textAlignHorizontal"].as_str() {
                    Some("RIGHT") => "Right",
                    Some("CENTER") => "Center",
                    _ => "Left",
                },
            ),
        );
        put(
            "TextYAlignment",
            Value::enum_item(
                "TextYAlignment",
                match st["textAlignVertical"].as_str() {
                    Some("BOTTOM") => "Bottom",
                    Some("CENTER") => "Center",
                    _ => "Top",
                },
            ),
        );
        put("TextWrapped", Value::Bool(st["textAutoResize"].as_str() != Some("WIDTH_AND_HEIGHT")));
        if st["fontFamily"].as_str().is_some_and(|f| !f.starts_with("Gotham") && !f.starts_with("Montserrat")) {
            notes.push((Level::Approximate, "la fuente se sustituye por Gotham"));
        }
        if j["characterStyleOverrides"].as_array().is_some_and(|a| a.iter().any(|v| v.as_i64() != Some(0))) {
            notes.push((Level::Approximate, "varios estilos en un texto: se usa el principal"));
        }
    } else {
        match &fill {
            Some(p) if !is_image => {
                put("BackgroundColor3", Value::Color3(p.color));
                put("BackgroundTransparency", round(1.0 - p.alpha * opacity));
            }
            _ => put("BackgroundTransparency", Value::Number(1.0)),
        }
        if is_image {
            put("ImageTransparency", round(1.0 - opacity));
        }
        if class == "TextButton" {
            put("Text", Value::String(String::new()));
        }
    }
    if let Some(n) = fill_note {
        notes.push((Level::Approximate, n));
    }

    // Placement.
    let flow = parent.is_some_and(|p| matches!(p["layoutMode"].as_str(), Some("HORIZONTAL" | "VERTICAL")));
    match parent.and_then(|p| bounds(p).map(|b| (p, b))) {
        Some((p, (bx, by, bw, bh))) => {
            let (dx, dy) = (x - bx, y - by);
            if flow {
                if j["layoutPositioning"].as_str() == Some("ABSOLUTE") {
                    notes.push((Level::Approximate, "posición absoluta dentro de auto layout: entra en la lista"));
                }
                let horizontal = p["layoutMode"] == "HORIZONTAL";
                let stretch = j["layoutAlign"] == "STRETCH" || j[if horizontal { "layoutSizingVertical" } else { "layoutSizingHorizontal" }] == "FILL";
                if f(j, "layoutGrow") > 0.0 {
                    notes.push((Level::Approximate, "«rellenar» en auto layout queda con tamaño fijo"));
                }
                put(
                    "Size",
                    match (stretch, horizontal) {
                        (true, true) => u2(0.0, w, 1.0, 0.0),
                        (true, false) => u2(1.0, 0.0, 0.0, h),
                        _ => u2(0.0, w, 0.0, h),
                    },
                );
                let i = p["children"].as_array().and_then(|c| c.iter().position(|c| c["id"] == j["id"])).unwrap_or(0);
                put("LayoutOrder", Value::Number(i as f64));
            } else {
                let c = &j["constraints"];
                let (px_, sx, ax) = axis(c["horizontal"].as_str(), dx, w, bw);
                let (py_, sy, ay) = axis(c["vertical"].as_str(), dy, h, bh);
                put("Position", u2(px_.0, px_.1, py_.0, py_.1));
                put("Size", u2(sx.0, sx.1, sy.0, sy.1));
                if ax != 0.0 || ay != 0.0 {
                    put("AnchorPoint", Value::Vector2(Vector2 { x: ax, y: ay }));
                }
            }
        }
        None => {
            let screen = w.max(h) >= 640.0 && w.min(h) >= 360.0;
            put("Position", u2(0.0, 0.0, 0.0, 0.0));
            put("Size", if screen { u2(1.0, 0.0, 1.0, 0.0) } else { u2(0.0, w, 0.0, h) });
        }
    }
    if f(j, "rotation").abs() > 0.01 {
        notes.push((Level::Lost, "rotación"));
    }
    if j["effects"].as_array().is_some_and(|e| e.iter().any(|e| e["visible"].as_bool() != Some(false))) {
        notes.push((Level::Lost, "sombras y desenfoques"));
    }
    if j["isMask"].as_bool() == Some(true) {
        notes.push((Level::Lost, "máscara"));
    }

    let parent_id = parent.and_then(|p| p["id"].as_str()).map(str::to_string);
    let follows = (k == "INSTANCE").then(|| j["componentId"].as_str().map(str::to_string)).flatten();
    imp.items.push(Item { id: id.clone(), parent: parent_id, class, name: name.clone(), props, component: k == "COMPONENT", follows, image: picture.filter(|_| is_image) });

    // Modifiers.
    let mut modifier = |suffix: &str, class: &'static str, list: Vec<(&str, Value)>| {
        imp.items.push(Item {
            id: format!("{id}#{suffix}"),
            parent: Some(id.clone()),
            class,
            name: class.into(),
            props: list.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
            component: false,
            follows: None,
            image: None,
        });
    };
    if class != "TextLabel" {
        let radius = f(j, "cornerRadius");
        if k == "ELLIPSE" {
            modifier("corner", "UICorner", vec![("CornerRadius", Value::UDim(UDim { scale: 0.5, offset: 0 }))]);
        } else if radius > 0.0 {
            modifier("corner", "UICorner", vec![("CornerRadius", udim(radius))]);
        } else if let Some(r) = j["rectangleCornerRadii"].as_array() {
            let max = r.iter().filter_map(Json::as_f64).fold(0.0, f64::max);
            if max > 0.0 {
                modifier("corner", "UICorner", vec![("CornerRadius", udim(max))]);
                notes.push((Level::Approximate, "esquinas distintas: se usa la mayor"));
            }
        }
    }
    let (stroke, _) = paint(&j["strokes"]);
    if let Some(s) = stroke.filter(|_| f(j, "strokeWeight") > 0.0 && !matches!(k, "LINE" | "VECTOR")) {
        let mut list = vec![("Color", Value::Color3(s.color)), ("Thickness", Value::Number(f(j, "strokeWeight"))), ("Transparency", round(1.0 - s.alpha * opacity))];
        if class != "TextLabel" {
            list.push(("ApplyStrokeMode", Value::enum_item("ApplyStrokeMode", "Border")));
        }
        modifier("stroke", "UIStroke", list);
        if j["strokeAlign"].as_str().is_some_and(|a| a != "OUTSIDE") && class != "TextLabel" {
            notes.push((Level::Approximate, "Roblox dibuja el borde por fuera"));
        }
    }
    if let Some(mode @ ("HORIZONTAL" | "VERTICAL")) = j["layoutMode"].as_str() {
        let horizontal = mode == "HORIZONTAL";
        let (main, cross) = (j["primaryAxisAlignItems"].as_str().unwrap_or("MIN"), j["counterAxisAlignItems"].as_str().unwrap_or("MIN"));
        if main == "SPACE_BETWEEN" {
            notes.push((Level::Approximate, "«espacio entre» queda con separación fija"));
        }
        if j["layoutWrap"] == "WRAP" {
            notes.push((Level::Approximate, "el salto de línea de auto layout no se aplica"));
        }
        let pick = |v: &str, names: [&str; 3]| match v {
            "CENTER" => names[1].to_string(),
            "MAX" => names[2].to_string(),
            _ => names[0].to_string(),
        };
        let (ha, va) = if horizontal { (main, cross) } else { (cross, main) };
        modifier(
            "list",
            "UIListLayout",
            vec![
                ("FillDirection", Value::enum_item("FillDirection", if horizontal { "Horizontal" } else { "Vertical" })),
                ("SortOrder", Value::enum_item("SortOrder", "LayoutOrder")),
                ("Padding", udim(f(j, "itemSpacing"))),
                ("HorizontalAlignment", Value::enum_item("HorizontalAlignment", &pick(ha, ["Left", "Center", "Right"]))),
                ("VerticalAlignment", Value::enum_item("VerticalAlignment", &pick(va, ["Top", "Center", "Bottom"]))),
            ],
        );
        let pads: Vec<(&str, f64)> = [("PaddingTop", "paddingTop"), ("PaddingBottom", "paddingBottom"), ("PaddingLeft", "paddingLeft"), ("PaddingRight", "paddingRight")].map(|(a, b)| (a, f(j, b))).to_vec();
        if pads.iter().any(|p| p.1 != 0.0) {
            modifier("padding", "UIPadding", pads.into_iter().map(|(k, v)| (k, udim(v))).collect());
        }
    }
    imp.notes.extend(notes.into_iter().map(|(level, m)| Note { id: id.clone(), name: name.clone(), level, message: m.into() }));
    // A flattened picture already contains its children.
    if !is_image || imp.items.iter().find(|i| i.id == id).is_some_and(|i| i.image.is_none()) || fill.is_some_and(|p| p.image) {
        for c in j["children"].as_array().into_iter().flatten() {
            visit(imp, pictures, c, Some(j))?;
        }
    }
    Ok(())
}

/// (position, size, anchor) on one axis from a Figma constraint.
#[allow(clippy::type_complexity)]
fn axis(constraint: Option<&str>, at: f64, len: f64, total: f64) -> ((f64, f64), (f64, f64), f32) {
    match constraint {
        Some("RIGHT" | "BOTTOM") => ((1.0, at + len - total), (0.0, len), 1.0),
        Some("CENTER") => ((0.5, at + len / 2.0 - total / 2.0), (0.0, len), 0.5),
        Some("LEFT_RIGHT" | "TOP_BOTTOM") => ((0.0, at), (1.0, len - total), 0.0),
        Some("SCALE") if total > 0.0 => ((at / total, 0.0), (len / total, 0.0), 0.0),
        _ => ((0.0, at), (0.0, len), 0.0),
    }
}

/// Keep instance links only when the whole component is in the import.
fn link_instances(imp: &mut Import) {
    let mains: BTreeSet<String> = imp.items.iter().filter(|i| i.component).map(|i| i.id.clone()).collect();
    let all: BTreeSet<String> = imp.items.iter().map(|i| i.id.clone()).collect();
    let roots: Vec<(String, String)> = imp.items.iter().filter_map(|i| i.follows.clone().map(|f| (i.id.clone(), f))).collect();
    for (root, main) in roots {
        if !mains.contains(&main) {
            let it = imp.items.iter_mut().find(|i| i.id == root).expect("collected above");
            it.follows = None;
            imp.notes.push(Note { id: root, name: it.name.clone(), level: Level::Approximate, message: "su componente no está en la selección: entra sin vínculo".into() });
            continue;
        }
        // Children of instance 5:1 are I5:1;2:3 where 2:3 is in the main.
        let prefix = format!("I{root};");
        for i in &mut imp.items {
            let target = match i.id.strip_prefix(&prefix) {
                Some(t) => t.to_string(),
                None => match i.id.strip_prefix(&root) {
                    Some(m) if m.starts_with('#') => format!("{main}{m}"),
                    _ => continue,
                },
            };
            if all.contains(&target) {
                i.follows = Some(target);
            }
        }
    }
}

// ---- merge ----------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Conflict {
    pub node: NodeId,
    pub name: String,
    /// Property, `Name`, or `#removed` when Figma deleted an edited node.
    pub key: String,
    pub local: Option<Value>,
    pub figma: Option<Value>,
}

pub const REMOVED: &str = "#removed";

#[derive(Default)]
pub struct Merge {
    /// `None` when nothing changes.
    pub command: Option<Command>,
    pub conflicts: Vec<Conflict>,
    pub created: usize,
    pub updated: usize,
    pub removed: usize,
    /// Imported nodes the user deleted locally; not brought back.
    pub kept_deleted: usize,
    pub root: Option<NodeId>,
}

/// Merge into `doc`. New roots go under `parent`. Local edits win unless
/// their (node, key) is in `take_figma`.
pub fn merge(doc: &Document, imp: &Import, parent: &NodeId, take_figma: &BTreeSet<(NodeId, String)>) -> Result<Merge, String> {
    let mut m = Merge::default();
    let mut cmds: Vec<Command> = Vec::new();
    let existing: BTreeMap<&str, &Node> = doc.nodes.values().filter_map(|n| n.meta.origin.as_ref().filter(|o| o.source == SOURCE).map(|o| (o.id.as_str(), n))).collect();
    let mut ids: BTreeMap<&str, NodeId> = existing.iter().map(|(k, n)| (*k, n.id.clone())).collect();
    let incoming: BTreeSet<&str> = imp.items.iter().map(|i| i.id.as_str()).collect();
    // Everything ever imported below each incoming root.
    let mut known: BTreeSet<String> = BTreeSet::new();
    let mut stale: Vec<&Node> = Vec::new();
    for root in imp.items.iter().filter(|i| i.parent.is_none()).filter_map(|i| existing.get(i.id.as_str())) {
        known.extend(root.meta.origin.as_ref().expect("has origin").known.iter().cloned());
    }
    for (id, n) in &existing {
        if known.contains(*id) && !incoming.contains(id) {
            stale.push(n);
        }
    }
    for i in &imp.items {
        ids.entry(&i.id).or_default();
    }
    let mut skipped: BTreeSet<&str> = BTreeSet::new();
    // New nodes inside an instance we already have go first, so that adding
    // them to the component does not copy them in again.
    let mut front: BTreeSet<&str> = BTreeSet::new();
    for i in &imp.items {
        let p = i.parent.as_deref().unwrap_or("");
        if i.follows.is_some() && !existing.contains_key(i.id.as_str()) && (existing.contains_key(p) || front.contains(p)) {
            front.insert(&i.id);
        }
    }
    let (first, rest): (Vec<&Item>, Vec<&Item>) = imp.items.iter().partition(|i| front.contains(i.id.as_str()));
    for i in first.into_iter().chain(rest) {
        let follows = i.follows.as_ref().and_then(|f| ids.get(f.as_str())).cloned();
        let mut origin = Origin { source: SOURCE.into(), id: i.id.clone(), name: i.name.clone(), parent: i.parent.clone(), base: i.props.clone(), known: vec![] };
        if let Some(p) = &i.image {
            origin.base.insert(IMAGE.into(), Value::String(p.clone()));
        }
        if i.parent.is_none() {
            let mut all: Vec<String> = known.iter().cloned().chain(imp.items.iter().map(|x| x.id.clone())).collect();
            all.sort();
            all.dedup();
            origin.known = all;
            m.root.get_or_insert_with(|| ids[i.id.as_str()].clone());
        }
        let Some(cur) = existing.get(i.id.as_str()) else {
            let orphan = i.parent.as_deref().is_some_and(|p| skipped.contains(p));
            if orphan || known.contains(&i.id) {
                skipped.insert(&i.id);
                m.kept_deleted += usize::from(!orphan);
                continue;
            }
            let mut n = Node::new(i.class, &i.name);
            n.id = ids[i.id.as_str()].clone();
            n.properties = i.props.clone();
            n.meta.origin = Some(origin);
            n.meta.local_image = i.image.clone();
            if i.component {
                n.meta.component = Some(Component { name: i.name.clone(), ..Default::default() });
            }
            if let Some(f) = follows {
                n.meta.source = Some(f.clone());
                // Differences from the main are overrides of this instance.
                let main = imp.items.iter().find(|x| ids.get(x.id.as_str()) == Some(&f));
                n.meta.overrides = main.map(|s| differing(&s.props, &i.props)).unwrap_or_default();
            }
            let p = i.parent.as_deref().map(|p| ids[p].clone()).unwrap_or_else(|| parent.clone());
            cmds.push(Command::CreateNode { node: n, parent: Some(p), index: None });
            m.created += 1;
            continue;
        };
        let old = cur.meta.origin.as_ref().expect("has origin");
        let mut edits: Vec<Command> = Vec::new();
        let take = |key: &str| take_figma.contains(&(cur.id.clone(), key.to_string()));
        let mut meta: NodeMeta = cur.meta.clone();
        for key in old.base.keys().chain(i.props.keys()).filter(|k| *k != IMAGE).collect::<BTreeSet<_>>() {
            let (base, new, now) = (old.base.get(key), i.props.get(key), cur.get(key));
            if new == now || (new == base && !take(key)) {
                continue;
            }
            if now == base || take(key) {
                edits.push(Command::SetProperty { id: cur.id.clone(), property: key.clone(), value: new.cloned() });
            } else {
                m.conflicts.push(Conflict { node: cur.id.clone(), name: cur.name.clone(), key: key.clone(), local: now.cloned(), figma: new.cloned() });
            }
        }
        if i.name != cur.name && (i.name != old.name || take("Name")) {
            if cur.name == old.name || take("Name") {
                edits.push(Command::Rename { id: cur.id.clone(), name: i.name.clone() });
            } else {
                let v = |s: &str| Some(Value::String(s.into()));
                m.conflicts.push(Conflict { node: cur.id.clone(), name: cur.name.clone(), key: "Name".into(), local: v(&cur.name), figma: v(&i.name) });
            }
        }
        let old_image = old.base.get(IMAGE).and_then(Value::as_str);
        if i.image.as_deref() != old_image && cur.meta.local_image.as_deref() == old_image {
            meta.local_image = i.image.clone();
            // The uploaded id belongs to the previous picture.
            if cur.get("Image").is_some() {
                edits.push(Command::SetProperty { id: cur.id.clone(), property: "Image".into(), value: None });
            }
        }
        if i.parent != old.parent {
            // Follow a move in Figma only if it was not moved here.
            let here = cur.parent.as_ref();
            let was = old.parent.as_deref().and_then(|p| ids.get(p));
            if let Some(p) = i.parent.as_deref().filter(|p| !skipped.contains(p)).map(|p| &ids[p]).filter(|_| here == was) {
                edits.push(Command::Reparent { id: cur.id.clone(), parent: Some(p.clone()), index: None });
            }
        }
        meta.origin = Some(origin);
        if !edits.is_empty() || meta.local_image != cur.meta.local_image {
            m.updated += 1;
        }
        if meta != cur.meta {
            // First: the edits below may mark overrides in the metadata.
            cmds.push(Command::SetMeta { id: cur.id.clone(), meta });
        }
        cmds.extend(edits);
    }
    // Gone from Figma: delete if untouched here, otherwise ask.
    let stale_ids: BTreeSet<&NodeId> = stale.iter().map(|n| &n.id).collect();
    let mut gone: BTreeSet<NodeId> = BTreeSet::new();
    // Mains first: what follows them goes with them.
    stale.sort_by_key(|n| n.meta.source.is_some());
    for n in &stale {
        if n.meta.source.as_ref().is_some_and(|s| gone.contains(s)) {
            continue;
        }
        let under_stale = n.parent.as_ref().is_some_and(|p| stale_ids.contains(p));
        if under_stale {
            continue; // goes with its parent
        }
        let touched = doc.subtree(&n.id).iter().any(|c| {
            let c = &doc.nodes[c];
            match &c.meta.origin {
                Some(o) if stale_ids.contains(&c.id) => c.name != o.name || o.base.iter().any(|(k, v)| k != IMAGE && c.get(k) != Some(v)) || c.properties.keys().any(|k| !o.base.contains_key(k) && k != "Image"),
                _ => true,
            }
        });
        if !touched || take_figma.contains(&(n.id.clone(), REMOVED.into())) {
            gone.insert(n.id.clone());
            m.removed += 1;
        } else {
            m.conflicts.push(Conflict { node: n.id.clone(), name: n.name.clone(), key: REMOVED.into(), local: None, figma: None });
        }
    }
    cmds.extend(gone.into_iter().map(|id| Command::DeleteNode { id }));
    if !cmds.is_empty() {
        m.command = Some(Command::Group { label: if known.is_empty() { "Importar de Figma".into() } else { "Actualizar desde Figma".into() }, commands: cmds });
    }
    Ok(m)
}

fn differing(a: &BTreeMap<String, Value>, b: &BTreeMap<String, Value>) -> BTreeSet<String> {
    a.keys().chain(b.keys()).filter(|k| a.get(*k) != b.get(*k)).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use creativity_commands::{expand, History};
    use creativity_core::ProjectId;
    use serde_json::json;

    fn solid(r: f64) -> Json {
        json!([{ "type": "SOLID", "color": { "r": r, "g": 0, "b": 0, "a": 1 } }])
    }
    fn bb(x: i32, y: i32, w: i32, h: i32) -> Json {
        json!({ "x": x, "y": y, "width": w, "height": h })
    }
    fn screen() -> Json {
        json!({ "document": { "id": "1:1", "type": "FRAME", "name": "HUD", "absoluteBoundingBox": bb(100, 100, 1280, 720), "fills": [], "children": [
            { "id": "1:2", "type": "COMPONENT", "name": "Tarjeta", "absoluteBoundingBox": bb(120, 120, 200, 80), "fills": solid(0.5), "cornerRadius": 8,
              "layoutMode": "VERTICAL", "itemSpacing": 6, "paddingLeft": 10, "children": [
                { "id": "1:3", "type": "TEXT", "name": "Título", "characters": "Hola", "absoluteBoundingBox": bb(130, 120, 100, 20), "fills": solid(1.0),
                  "style": { "fontSize": 18, "fontWeight": 700, "fontFamily": "Inter", "textAlignHorizontal": "CENTER" } } ] },
            { "id": "1:4", "type": "INSTANCE", "componentId": "1:2", "name": "Tarjeta", "absoluteBoundingBox": bb(1180, 700, 200, 80), "fills": solid(0.5), "cornerRadius": 8,
              "constraints": { "horizontal": "RIGHT", "vertical": "BOTTOM" }, "layoutMode": "VERTICAL", "itemSpacing": 6, "paddingLeft": 10, "children": [
                { "id": "I1:4;1:3", "type": "TEXT", "name": "Título", "characters": "Adiós", "absoluteBoundingBox": bb(1190, 700, 100, 20), "fills": solid(1.0),
                  "style": { "fontSize": 18, "fontWeight": 700, "fontFamily": "Inter", "textAlignHorizontal": "CENTER" } } ] },
            { "id": "1:5", "type": "RECTANGLE", "name": "Botón jugar", "absoluteBoundingBox": bb(640, 400, 160, 48), "fills": solid(0.2), "effects": [{ "type": "DROP_SHADOW" }] },
            { "id": "1:6", "type": "STICKY", "name": "Nota" } ] } })
    }

    struct T {
        d: Document,
        h: History,
        gui: NodeId,
    }
    impl T {
        fn new() -> Self {
            let mut d = Document::new_ui(ProjectId::new(), "t");
            let g = Node::new("ScreenGui", "G");
            let gui = g.id.clone();
            d.insert(g, None, None).unwrap();
            Self { d, h: History::new(), gui }
        }
        fn import(&mut self, j: &Json, take: &[(NodeId, &str)]) -> Merge {
            let imp = parse(&serde_json::to_vec(j).unwrap()).unwrap();
            let take = take.iter().map(|(n, k)| (n.clone(), k.to_string())).collect();
            let m = merge(&self.d, &imp, &self.gui, &take).unwrap();
            if let Some(c) = m.command.clone() {
                let c = expand(&self.d, c).unwrap();
                self.h.execute(&mut self.d, c).unwrap();
                self.d.check_integrity().unwrap();
            }
            m
        }
        fn at(&self, id: &str) -> &Node {
            self.d.nodes.values().find(|n| n.meta.origin.as_ref().is_some_and(|o| o.id == id)).unwrap()
        }
        fn set(&mut self, id: &str, p: &str, v: Value) {
            let c = Command::SetProperty { id: self.at(id).id.clone(), property: p.into(), value: Some(v) };
            let c = expand(&self.d, c).unwrap();
            self.h.execute(&mut self.d, c).unwrap();
        }
    }
    fn s(t: &str) -> Value {
        Value::String(t.into())
    }

    #[test]
    fn first_import_maps_layout_components_and_reports_losses() {
        let mut t = T::new();
        t.import(&screen(), &[]);
        assert!(creativity_roblox::fidelity_report(&t.d).issues.is_empty(), "{:?}", creativity_roblox::fidelity_report(&t.d).issues);
        assert_eq!(t.at("1:1").get("Size"), Some(&u2(1.0, 0.0, 1.0, 0.0)));
        // Bottom-right instance keeps its corner on any screen.
        assert_eq!(t.at("1:4").get("Position"), Some(&u2(1.0, 0.0, 1.0, -40.0)));
        assert_eq!(t.at("1:4").get("AnchorPoint"), Some(&Value::Vector2(Vector2 { x: 1.0, y: 1.0 })));
        assert_eq!(t.at("1:4").meta.source.as_ref(), Some(&t.at("1:2").id));
        assert_eq!(t.at("I1:4;1:3").meta.source.as_ref(), Some(&t.at("1:3").id));
        assert!(t.at("I1:4;1:3").meta.overrides.contains("Text"));
        assert_eq!(t.at("1:5").class, "TextButton");
        assert_eq!(t.at("1:2#padding").get("PaddingLeft"), Some(&udim(10.0)));
        let imp = parse(&serde_json::to_vec(&screen()).unwrap()).unwrap();
        for (id, level) in [("1:6", Level::Lost), ("1:5", Level::Lost), ("1:3", Level::Approximate)] {
            assert!(imp.notes.iter().any(|n| n.id == id && n.level == level), "{id}");
        }
        t.h.undo(&mut t.d).unwrap();
        assert_eq!(t.d.nodes.len(), 1, "one undo step");
    }

    #[test]
    fn reimport_keeps_local_edits_and_never_duplicates() {
        let mut t = T::new();
        t.import(&screen(), &[]);
        let n = t.d.nodes.len();
        let m = t.import(&screen(), &[]);
        assert!(m.command.is_none() && m.created == 0, "same file changes nothing");
        // Local edit on one property, Figma changes others three times.
        t.set("1:3", "Text", s("Mío"));
        for i in 1..=3 {
            let mut j = screen();
            j["document"]["children"][0]["children"][0]["style"]["fontSize"] = json!(18 + i);
            let m = t.import(&j, &[]);
            assert!(m.conflicts.is_empty());
            assert_eq!(t.at("1:3").get("Text"), Some(&s("Mío")));
            assert_eq!(t.at("1:3").get("TextSize"), Some(&Value::Number(18.0 + i as f64)));
            assert_eq!(t.d.nodes.len(), n);
        }
        // Both changed the same property.
        let mut j = screen();
        j["document"]["children"][0]["children"][0]["characters"] = json!("De Figma");
        let m = t.import(&j, &[]);
        assert_eq!((m.conflicts.len(), m.conflicts[0].key.as_str()), (1, "Text"));
        assert_eq!(t.at("1:3").get("Text"), Some(&s("Mío")));
        assert!(t.import(&j, &[]).conflicts.is_empty(), "kept local once, not asked again");
        let id = t.at("1:3").id.clone();
        t.import(&j, &[(id, "Text")]);
        assert_eq!(t.at("1:3").get("Text"), Some(&s("De Figma")));
    }

    #[test]
    fn deletions_on_either_side_are_respected() {
        let mut t = T::new();
        t.import(&screen(), &[]);
        // Deleted here: not brought back.
        let id = t.at("1:5").id.clone();
        t.h.execute(&mut t.d, Command::DeleteNode { id }).unwrap();
        let m = t.import(&screen(), &[]);
        assert_eq!((m.created, m.kept_deleted), (0, 1));
        // Deleted in Figma and untouched here: goes away. Edited here: asked.
        let mut j = screen();
        j["document"]["children"].as_array_mut().unwrap().remove(1);
        t.set("I1:4;1:3", "Text", s("Local"));
        let m = t.import(&j, &[]);
        assert_eq!(m.removed, 0);
        assert_eq!(m.conflicts[0].key, REMOVED);
        let id = t.at("1:4").id.clone();
        let m = t.import(&j, &[(id, REMOVED)]);
        assert_eq!(m.removed, 1);
        assert!(!t.d.nodes.values().any(|n| n.name == "Tarjeta" && n.meta.source.is_some()));
    }

    #[test]
    fn a_child_added_to_or_removed_from_the_component_is_not_duplicated() {
        let mut t = T::new();
        t.import(&screen(), &[]);
        let n = t.d.nodes.len();
        let mut j = screen();
        let extra = |id: &str| json!({ "id": id, "type": "RECTANGLE", "name": "Extra", "absoluteBoundingBox": bb(130, 150, 50, 10), "fills": solid(0.1) });
        j["document"]["children"][0]["children"].as_array_mut().unwrap().push(extra("1:9"));
        j["document"]["children"][1]["children"].as_array_mut().unwrap().push(extra("I1:4;1:9"));
        t.import(&j, &[]);
        assert_eq!(t.d.nodes.len(), n + 2);
        assert_eq!(t.at("I1:4;1:9").meta.source.as_ref(), Some(&t.at("1:9").id));
        assert!(t.import(&j, &[]).command.is_none());
        t.import(&screen(), &[]);
        assert_eq!(t.d.nodes.len(), n);
        // Instance listed before its component.
        let mut t = T::new();
        j["document"]["children"].as_array_mut().unwrap().swap(0, 1);
        t.import(&j, &[]);
        assert_eq!(t.d.nodes.len(), n + 2);
    }

    #[test]
    fn hostile_or_wrong_files_are_refused() {
        assert!(parse(b"{").is_err());
        assert!(parse(b"{\"a\":1}").is_err());
        let j = json!({ "nodes": [{ "id": "../../x", "type": "VECTOR", "name": "v", "absoluteBoundingBox": bb(0, 0, 10, 10) }],
            "images": { "../../x": base64::engine::general_purpose::STANDARD.encode(b"\x89PNG...."), "y": "bm8=" } });
        let imp = parse(&serde_json::to_vec(&j).unwrap()).unwrap();
        assert_eq!(imp.images.len(), 1);
        assert!(imp.images.keys().all(|p| p.starts_with("assets/originals/figma-") && !p.contains("..")));
    }
}
