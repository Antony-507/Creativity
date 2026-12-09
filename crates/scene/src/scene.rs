//! What a scene document shows: transforms, references, meshes with their
//! modifiers, textures, profiles and measured cost.

use crate::import;
use crate::mesh::Mesh;
use crate::shape;
use crate::xf::{v3, Mat3, Vec3, Xf};
use creativity_assets::sha256_hex;
use creativity_core::{NodeId, Value};
use creativity_document::{Document, Node, Project};
use creativity_graphics::render::Images;
use creativity_graphics::schema::{cframe, flag, get, num, vec3};
use creativity_roblox::is_base_part;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

pub struct Ctx<'a> {
    pub project: Option<&'a Project>,
    pub images: &'a Images,
    pub meshes: &'a Meshes,
}

// ---- transforms -----------------------------------------------------------

pub fn local(n: &Node) -> Xf {
    cframe(n, "CFrame").into()
}

pub fn world(doc: &Document, id: &NodeId) -> Xf {
    let Some(n) = doc.get(id) else { return Xf::ID };
    let up = n.parent.as_ref().map_or(Xf::ID, |p| world(doc, p));
    up * local(n)
}

/// World transform expressed under `parent`.
pub fn under(doc: &Document, parent: Option<&NodeId>, w: Xf) -> Xf {
    parent.map_or(Xf::ID, |p| world(doc, p)).inv() * w
}

/// Parts of a subtree, itself included.
pub fn parts(doc: &Document, id: &NodeId) -> Vec<NodeId> {
    doc.subtree(id).into_iter().filter(|n| is_base_part(&doc.nodes[n].class)).collect()
}

/// Box around the parts, in the space of `frame`.
pub fn bounds(doc: &Document, ids: &[NodeId], frame: Xf) -> Option<(Vec3, Vec3)> {
    let inv = frame.inv();
    let mut out: Option<(Vec3, Vec3)> = None;
    for id in ids.iter().flat_map(|i| parts(doc, i)) {
        let x = inv * world(doc, &id);
        let h = v3(vec3(&doc.nodes[&id], "Size")) / 2.0;
        for k in 0..8 {
            let s = Vec3::new(if k & 1 > 0 { 1. } else { -1. }, if k & 2 > 0 { 1. } else { -1. }, if k & 4 > 0 { 1. } else { -1. });
            let p = x.point(h * s);
            out = Some(out.map_or((p, p), |(lo, hi)| (lo.min(p), hi.max(p))));
        }
    }
    out
}

/// Ancestors, nearest first.
pub fn ancestors(doc: &Document, id: &NodeId) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut cur = doc.get(id).and_then(|n| n.parent.clone());
    while let Some(p) = cur {
        cur = doc.get(&p).and_then(|n| n.parent.clone());
        out.push(p);
    }
    out
}

/// The outermost model (or part) a node belongs to.
pub fn top(doc: &Document, id: &NodeId) -> NodeId {
    ancestors(doc, id).pop().unwrap_or_else(|| id.clone())
}

// ---- references -----------------------------------------------------------

/// Target of a reference. Inside an instance, a reference to a node of the
/// main means the copy of that node.
pub fn target(doc: &Document, n: &Node, prop: &str) -> Option<NodeId> {
    let t = n.get(prop)?.as_ref_id().filter(|t| doc.contains(t))?;
    if n.meta.source.is_none() || n.meta.overrides.contains(prop) {
        return Some(t.clone());
    }
    let follows = |id: &NodeId| {
        let mut cur = doc.get(id).and_then(|n| n.meta.source.clone());
        let mut left = 32;
        while let Some(s) = cur {
            if &s == t {
                return true;
            }
            left -= 1;
            cur = (left > 0).then(|| doc.get(&s).and_then(|n| n.meta.source.clone())).flatten();
        }
        false
    };
    for a in ancestors(doc, &n.id) {
        if doc.nodes[&a].meta.source.is_none() {
            break;
        }
        if let Some(c) = doc.subtree(&a).into_iter().find(|c| follows(c)) {
            return Some(c);
        }
    }
    Some(t.clone())
}

// ---- profiles -------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct Profile {
    pub name: &'static str,
    /// Share of the source triangles.
    pub ratio: f32,
    /// Largest texture side.
    pub side: u32,
}

pub const PROFILES: [Profile; 3] = [Profile { name: "Movil", ratio: 0.35, side: 512 }, Profile { name: "Estandar", ratio: 0.65, side: 1024 }, Profile { name: "Alta", ratio: 1.0, side: 4096 }];

pub fn profile_named(name: &str) -> Profile {
    PROFILES.into_iter().find(|p| p.name == name).unwrap_or(PROFILES[2])
}

/// Profile of the nearest model that sets one.
pub fn profile(doc: &Document, id: &NodeId) -> Profile {
    std::iter::once(id.clone()).chain(ancestors(doc, id)).filter_map(|i| doc.get(&i)).filter(|n| n.class == "Model" && n.get("Profile").is_some()).map(|n| profile_named(&get(n, "Profile"))).next().unwrap_or(PROFILES[2])
}

// ---- meshes ---------------------------------------------------------------

pub struct Shown {
    pub mesh: Mesh,
    /// Content of the geometry that is sent.
    pub hash: String,
}

impl Shown {
    /// Name the mesh carries through files and Studio.
    pub fn tag(&self) -> String {
        tag(&self.hash)
    }
    pub fn file(&self) -> Vec<u8> {
        canonical(&self.mesh, &self.tag())
    }
}

pub fn tag(hash: &str) -> String {
    format!("cr_{}", &hash[..16])
}

pub fn canonical(m: &Mesh, name: &str) -> Vec<u8> {
    crate::glb::write(&[crate::glb::Item { name: name.into(), mesh: m, scale: Vec3::ONE, at: Xf::ID, material: None }])
}

pub fn mesh_hash(m: &Mesh) -> String {
    sha256_hex(&canonical(m, "mesh"))
}

/// Mesh files read and modified so far.
// ponytail: never evicted; clear it on project close if scenes reach gigabytes.
type SourceCache = HashMap<String, Result<Arc<Mesh>, String>>;

#[derive(Default)]
pub struct Meshes {
    sources: Mutex<SourceCache>,
    shown: Mutex<HashMap<String, Arc<Shown>>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Meshes {
    pub fn source(&self, project: Option<&Project>, rel: &str) -> Result<Arc<Mesh>, String> {
        if let Some(m) = lock(&self.sources).get(rel) {
            return m.clone();
        }
        let read = || -> Result<Arc<Mesh>, String> {
            if rel.is_empty() {
                return Err("sin archivo de malla".into());
            }
            let p = project.ok_or("sin proyecto")?.resolve(rel).map_err(|e| e.to_string())?;
            let b = std::fs::read(&p).map_err(|_| format!("falta {rel}"))?;
            Ok(Arc::new(import::read_mesh(&b).map_err(|e| format!("{rel}: {e}"))?))
        };
        let m = read();
        lock(&self.sources).insert(rel.into(), m.clone());
        m
    }

    /// Forget files that were missing, so a restored one is seen.
    pub fn retry(&self) {
        lock(&self.sources).retain(|_, m| m.is_ok());
    }

    pub fn insert(&self, rel: &str, m: Mesh) {
        lock(&self.sources).insert(rel.into(), Ok(Arc::new(m)));
    }

    /// Geometry of a part with its modifiers, at a profile. Roblox shapes have
    /// no file and do not change.
    pub fn shown(&self, project: Option<&Project>, n: &Node, p: Profile) -> Result<Arc<Shown>, String> {
        if n.class == "Part" {
            let s = get(n, "Shape");
            return Ok(self.keep(&s, || Shown { mesh: shape::primitive(&s), hash: format!("{s:-<16}") }));
        }
        let rel = get(n, "Mesh");
        let src = self.source(project, &rel)?;
        let size = vec3(n, "Size");
        let uv = num(n, "BoxUv");
        let mods = ["Clean", "Flip", "Mirror", "Smooth", "Detail"].map(|k| n.get(k).map(|v| serde_json::to_string(v).unwrap_or_default()));
        let key = format!("{rel}|{mods:?}|{uv}|{:?}|{}", (uv > 0.0).then_some(size), p.ratio);
        Ok(self.keep(&key, || {
            let mesh = modified(&src, n, p);
            Shown { hash: mesh_hash(&mesh), mesh }
        }))
    }

    fn keep(&self, key: &str, make: impl FnOnce() -> Shown) -> Arc<Shown> {
        if let Some(s) = lock(&self.shown).get(key) {
            return s.clone();
        }
        let s = Arc::new(make());
        lock(&self.shown).insert(key.into(), s.clone());
        s
    }
}

fn modified(src: &Mesh, n: &Node, p: Profile) -> Mesh {
    let mut m = src.clone();
    if flag(n, "Clean") && m.skin.is_none() {
        m.clean();
    }
    if flag(n, "Flip") {
        m.flip();
    }
    // What follows makes other vertices, and a skin is made of weights per vertex.
    if m.skin.is_some() {
        return m;
    }
    let axis = match get(n, "Mirror").as_str() {
        "X" => Some(Vec3::new(-1.0, 1.0, 1.0)),
        "Y" => Some(Vec3::new(1.0, -1.0, 1.0)),
        "Z" => Some(Vec3::new(1.0, 1.0, -1.0)),
        _ => None,
    };
    if let Some(a) = axis {
        m.transform(Mat3::from_diagonal(a));
    }
    let ratio = num(n, "Detail") as f32 * p.ratio;
    if ratio < 1.0 {
        m = m.simplify(ratio);
    }
    let smooth = num(n, "Smooth") as f32;
    if smooth > 0.0 {
        m = m.smooth(smooth);
    }
    let uv = num(n, "BoxUv") as f32;
    if uv > 0.0 {
        let s = scale_of(n, &m);
        let native = m.positions.clone();
        m.positions.iter_mut().for_each(|p| *p = (Vec3::from(*p) * s).to_array());
        m = m.box_uv(uv);
        if s.min_element() > 1e-6 {
            m.positions.iter_mut().for_each(|p| *p = (Vec3::from(*p) / s).to_array());
        } else {
            m.positions = native;
        }
    }
    m
}

/// Mesh units to studs.
pub fn scale_of(n: &Node, m: &Mesh) -> Vec3 {
    let (s, b) = (v3(vec3(n, "Size")), m.size());
    let k = |s: f32, b: f32| if b > 1e-6 { s / b } else { 1.0 };
    Vec3::new(k(s.x, b.x), k(s.y, b.y), k(s.z, b.z))
}

// ---- textures -------------------------------------------------------------

pub const MAPS: [(&str, &str); 4] = [("ColorFile", "ColorMap"), ("NormalFile", "NormalMap"), ("MetalnessFile", "MetalnessMap"), ("RoughnessFile", "RoughnessMap")];

pub fn surface<'a>(doc: &'a Document, part: &Node) -> Option<&'a Node> {
    part.children.iter().filter_map(|c| doc.get(c)).find(|c| c.class == "SurfaceAppearance")
}

/// File that is sent for a map: the source, or a copy reduced to the profile
/// and with the normal orientation Roblox uses. Built on demand.
pub fn texture_file(ctx: &Ctx, n: &Node, file_prop: &str, p: Profile) -> Result<Option<String>, String> {
    let rel = get(n, file_prop);
    if rel.is_empty() {
        return Ok(None);
    }
    let img = ctx.images.get(ctx.project, &rel).ok_or_else(|| format!("falta la textura {rel}"))?;
    let flip = file_prop == "NormalFile" && get(n, "NormalY") == "DirectX";
    let big = img.width().max(img.height()) > p.side;
    if !flip && !big {
        return Ok(Some(rel));
    }
    let project = ctx.project.ok_or("sin proyecto")?;
    let hash = sha256_hex(format!("tex1|{}x{}|{}|{flip}|{}", img.width(), img.height(), sha256_hex(img.as_raw()), p.side).as_bytes());
    let stem = std::path::Path::new(&rel).file_stem().and_then(|s| s.to_str()).unwrap_or("textura").to_string();
    let out = format!("assets/derived/{}-{}.png", creativity_graphics::derive::clean(&stem), &hash[..12]);
    let path = project.resolve(&out).map_err(|e| e.to_string())?;
    if !path.exists() {
        let mut i = (*img).clone();
        if flip {
            i.pixels_mut().for_each(|p| p[1] = 255 - p[1]);
        }
        if big {
            let k = p.side as f32 / i.width().max(i.height()) as f32;
            let side = |v: u32| ((v as f32 * k).round() as u32).max(1);
            i = image::imageops::resize(&i, side(i.width()), side(i.height()), image::imageops::FilterType::Triangle);
        }
        creativity_document::write_atomic(&path, &creativity_graphics::render::png(&i)?).map_err(|e| e.to_string())?;
    }
    Ok(Some(out))
}

/// Models and renders that a material or texture file reaches.
pub fn impact(doc: &Document, rel: &str) -> Vec<NodeId> {
    let mut out = BTreeSet::new();
    for s in doc.nodes.values().filter(|n| n.class == "SurfaceAppearance" && MAPS.iter().any(|(f, _)| get(n, f) == rel)) {
        if let Some(p) = &s.parent {
            out.insert(p.clone());
        }
    }
    out.into_iter().collect()
}

/// Renders that show a node: changing it makes them out of date.
pub fn renders_of(doc: &Document, id: &NodeId) -> Vec<NodeId> {
    doc.nodes
        .values()
        .filter(|r| r.class == "Render")
        .filter(|r| match target(doc, r, "Target") {
            Some(t) => &t == id || doc.is_ancestor(&t, id) || doc.is_ancestor(id, &t),
            None => true,
        })
        .map(|r| r.id.clone())
        .collect()
}

// ---- cost -----------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Stats {
    pub parts: usize,
    pub triangles: usize,
    pub vertices: usize,
    pub geometry_bytes: u64,
    pub texture_bytes: u64,
    pub max_side: u32,
    pub size: [f32; 3],
    /// Distinct meshes and textures: shared ones are loaded once.
    pub meshes: usize,
    pub textures: usize,
}

impl Stats {
    pub fn memory(&self) -> u64 {
        self.geometry_bytes + self.texture_bytes
    }
}

/// Measured cost of a model at a profile.
pub fn stats(doc: &Document, ctx: &Ctx, root: &NodeId, p: Profile) -> Stats {
    let mut s = Stats::default();
    let (mut meshes, mut textures) = (BTreeSet::new(), BTreeMap::new());
    for id in parts(doc, root) {
        let n = &doc.nodes[&id];
        s.parts += 1;
        if let Ok(m) = ctx.meshes.shown(ctx.project, n, p) {
            s.triangles += m.mesh.triangles.len();
            s.vertices += m.mesh.positions.len();
            if meshes.insert(m.hash.clone()) && n.class == "MeshPart" {
                s.geometry_bytes += (m.mesh.positions.len() * 32 + m.mesh.triangles.len() * 12) as u64;
            }
        }
        for rel in surface(doc, n).into_iter().flat_map(|a| MAPS.map(|(f, _)| get(a, f))).filter(|r| !r.is_empty()) {
            if let Some(i) = ctx.images.get(ctx.project, &rel) {
                let k = (p.side as f32 / i.width().max(i.height()) as f32).min(1.0);
                let dim = |v: u32| ((v as f32 * k).round() as u32).max(1);
                s.max_side = s.max_side.max(dim(i.width())).max(dim(i.height()));
                textures.insert(rel, dim(i.width()) as u64 * dim(i.height()) as u64 * 4);
            }
        }
    }
    s.meshes = meshes.len();
    s.textures = textures.len();
    s.texture_bytes = textures.values().sum();
    if let Some((lo, hi)) = bounds(doc, std::slice::from_ref(root), world(doc, root)) {
        s.size = (hi - lo).to_array();
    }
    s
}

/// Every problem of shape and type, as (node, message).
pub fn check(doc: &Document) -> Vec<(NodeId, String)> {
    let mut out = Vec::new();
    for n in doc.nodes.values() {
        let parent = n.parent.as_ref().and_then(|p| doc.get(p)).map(|p| p.class.as_str());
        if !creativity_graphics::spatial::is_spatial(&n.class) {
            out.push((n.id.clone(), format!("la clase {} no existe en una escena", n.class)));
            continue;
        }
        if !creativity_graphics::spatial::can_hold(parent, &n.class) {
            out.push((n.id.clone(), format!("{} no puede estar en {}", n.class, parent.unwrap_or("la raíz"))));
        }
        for (k, v) in &n.properties {
            if let Err(e) = creativity_graphics::schema::check_property(&n.class, k, v) {
                out.push((n.id.clone(), e));
            }
        }
        let refs: &[&str] = match n.class.as_str() {
            "WeldConstraint" | "Motor6D" => &["Part0", "Part1"],
            "Render" => &["Target"],
            _ => &[],
        };
        for r in refs {
            let set = n.get(r).and_then(Value::as_ref_id).is_some_and(|i| !i.as_str().is_empty());
            let found = target(doc, n, r).and_then(|t| doc.get(&t).map(|t| t.class.clone()));
            match found {
                None if set || *r != "Target" => out.push((n.id.clone(), format!("{}: {r} no apunta a ninguna pieza", n.name))),
                Some(c) if *r != "Target" && !is_base_part(&c) => out.push((n.id.clone(), format!("{}: {r} debe ser una pieza, no {c}", n.name))),
                _ => {}
            }
        }
    }
    out
}

#[cfg(test)]
pub mod testing {
    use super::*;
    use creativity_core::{ProjectId, Vector3};

    pub fn doc() -> Document {
        Document::new_scene(ProjectId::new(), "Escena")
    }
    pub fn add(d: &mut Document, parent: Option<&NodeId>, n: Node) -> NodeId {
        let id = n.id.clone();
        d.insert(n, parent.cloned(), None).unwrap();
        id
    }
    pub fn at(n: Node, x: f32, y: f32, z: f32) -> Node {
        n.prop("CFrame", Value::CFrame(Xf::at(Vec3::new(x, y, z)).into()))
    }
    pub fn size(n: Node, x: f32, y: f32, z: f32) -> Node {
        n.prop("Size", Value::Vector3(Vector3::new(x, y, z)))
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;
    use creativity_core::Value;

    #[test]
    fn transforms_nest_and_references_follow_the_instance() {
        let mut d = doc();
        let m = add(&mut d, None, at(Node::new("Model", "M"), 10.0, 0.0, 0.0));
        let a = add(&mut d, Some(&m), at(size(Node::new("Part", "A"), 2.0, 2.0, 2.0), 0.0, 1.0, 0.0));
        let b = add(&mut d, Some(&m), at(Node::new("Part", "B"), 0.0, 5.0, 0.0));
        add(&mut d, Some(&a), Node::new("Motor6D", "J").prop("Part0", Value::Ref(a.clone())).prop("Part1", Value::Ref(b.clone())));
        assert_eq!(world(&d, &a).p, Vec3::new(10.0, 1.0, 0.0));
        assert_eq!(bounds(&d, std::slice::from_ref(&a), Xf::ID).unwrap().0, Vec3::new(9.0, 0.0, -1.0));
        assert!(check(&d).is_empty(), "{:?}", check(&d));

        creativity_ui_editor::ops::make_component(&d, &m).unwrap().apply(&mut d).unwrap();
        let (i, c) = creativity_ui_editor::ops::instantiate(&d, &m, None).unwrap();
        c.apply(&mut d).unwrap();
        let j = d.subtree(&i).into_iter().find(|n| d.nodes[n].class == "Motor6D").unwrap();
        let t = target(&d, &d.nodes[&j], "Part1").unwrap();
        assert!(t != b && d.is_ancestor(&i, &t) && d.nodes[&t].name == "B");
        assert!(creativity_ui_editor::ops::differences(&d, &i).is_empty());
        // A plain copy points to its own parts.
        let (k, cmds) = creativity_ui_editor::ops::duplicate(&d, &a, Some(m.clone()), None);
        cmds.into_iter().for_each(|c| drop(c.apply(&mut d).unwrap()));
        let jj = d.nodes[&k].children[0].clone();
        assert_eq!(d.nodes[&jj].get("Part0"), Some(&Value::Ref(k)));
    }

    #[test]
    fn profiles_reduce_geometry_and_textures() {
        let dir = std::env::temp_dir().join(format!("crt-prof-{}", uuid::Uuid::new_v4()));
        let p = Project::create(&dir, "P").unwrap();
        let (images, meshes) = (Images::default(), Meshes::default());
        let ctx = Ctx { project: Some(&p), images: &images, meshes: &meshes };
        meshes.insert("m", shape::primitive("Ball"));
        images.insert("t.png", image::RgbaImage::from_pixel(2048, 1024, image::Rgba([1, 200, 3, 255])));
        let mut d = doc();
        let m = add(&mut d, None, Node::new("Model", "M"));
        let a = add(&mut d, Some(&m), Node::new("MeshPart", "A").prop("Mesh", Value::String("m".into())));
        let s = add(&mut d, Some(&a), Node::new("SurfaceAppearance", "S").prop("NormalFile", Value::String("t.png".into())).prop("NormalY", Value::enum_item("ScnNormal", "DirectX")));
        let [mob, std, hi] = PROFILES.map(|p| stats(&d, &ctx, &m, p));
        assert!(mob.triangles < std.triangles && std.triangles < hi.triangles && mob.memory() < std.memory());
        assert_eq!((mob.max_side, hi.max_side), (512, 2048));
        let f = texture_file(&ctx, &d.nodes[&s], "NormalFile", PROFILES[0]).unwrap().unwrap();
        let out = images.get(Some(&p), &f).unwrap();
        assert_eq!((out.width(), out.height(), out.get_pixel(0, 0)[1]), (512, 256, 55));
        d.set_property(&m, "Profile", Some(Value::enum_item("ScnProfile", "Movil"))).unwrap();
        assert_eq!(profile(&d, &a).name, "Movil");
        assert_eq!(impact(&d, "t.png"), [a]);
        std::fs::remove_dir_all(dir).ok();
    }
}
