//! Turns an imported file into scene nodes, and brings a newer version of the
//! file into nodes that were imported before (three-way, like Figma's).

use crate::import::{Asset, Material};
use crate::scene::{canonical, mesh_hash, Meshes};
use crate::xf::{vector3, Vec3, Xf};
use creativity_assets::Catalog;
use creativity_commands::Command;
use creativity_core::{Color3, NodeId, Value};
use creativity_document::{write_atomic, Document, Node, Origin, Project};
use creativity_graphics::derive::clean;
use std::collections::{BTreeMap, BTreeSet};

/// One node the file asks for, parents first.
#[derive(Clone, Debug)]
pub struct Want {
    pub key: String,
    pub parent: Option<String>,
    pub class: &'static str,
    pub name: String,
    pub props: BTreeMap<String, Value>,
}

pub struct Prepared {
    pub wants: Vec<Want>,
    pub losses: Vec<String>,
}

/// Relative luminance steps Roblox and glTF agree on.
pub fn to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

pub fn to_linear(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Write meshes and textures into the project and describe the nodes.
pub fn prepare(project: &Project, catalog: &Catalog, meshes: &Meshes, asset: &Asset, name: &str, scale: f32) -> Result<Prepared, String> {
    if !(scale.is_finite() && scale > 0.0) {
        return Err("la escala debe ser mayor que cero".into());
    }
    let mut losses = asset.losses.clone();
    let mut images: Vec<Option<String>> = Vec::new();
    for i in &asset.images {
        images.push(match catalog.import_bytes(project, &i.name, &i.bytes) {
            Ok((r, _)) => Some(r.rel_path),
            Err(e) => {
                losses.push(format!("textura «{}»: {e}", i.name));
                None
            }
        });
    }
    let mut surfaces: Vec<Option<BTreeMap<String, Value>>> = Vec::new();
    for m in &asset.materials {
        surfaces.push(surface(project, catalog, asset, &images, m, &mut losses)?);
    }

    let mut wants = vec![Want { key: String::new(), parent: None, class: "Model", name: name.into(), props: BTreeMap::new() }];
    let worlds: Vec<Xf> = asset.nodes.iter().map(|n| Xf::new(n.world.p * scale, n.world.q)).collect();
    // Subtrees without geometry are only worth keeping as sockets.
    let mut full = vec![false; asset.nodes.len()];
    for i in (0..asset.nodes.len()).rev() {
        full[i] |= !asset.nodes[i].pieces.is_empty();
        if let (true, Some(p)) = (full[i], asset.nodes[i].parent) {
            full[p] = true;
        }
    }
    // An empty node above a bone is an armature, not a socket that was lost.
    let mut bony = vec![false; asset.nodes.len()];
    for i in (0..asset.nodes.len()).rev() {
        bony[i] |= asset.nodes[i].bone;
        if let (true, Some(p)) = (bony[i], asset.nodes[i].parent) {
            bony[p] = true;
        }
    }
    let mut skinned: Vec<(String, Xf, String)> = Vec::new();
    // Key and world of the node that holds another's children, and of its part.
    #[allow(clippy::type_complexity)]
    let mut holder: Vec<(String, Xf, Option<(String, Xf)>)> = Vec::new();
    for (i, n) in asset.nodes.iter().enumerate() {
        let (up_key, up_xf, up_part) = n.parent.map_or((String::new(), Xf::ID, None), |p| holder[p].clone());
        let cf = |from: Xf, to: Xf| Value::CFrame((from.inv() * to).into());
        if !full[i] {
            match &up_part {
                Some((k, x)) if n.is_leaf && !n.bone => wants.push(Want { key: n.key.clone(), parent: Some(k.clone()), class: "Attachment", name: n.name.clone(), props: [("CFrame".into(), cf(*x, worlds[i]))].into() }),
                _ if bony[i] => {}
                _ => losses.push(format!("nodo vacío «{}» (un socket debe colgar de una malla)", n.name)),
            }
            holder.push((up_key, up_xf, up_part));
            continue;
        }
        let only_sockets = asset.nodes.iter().enumerate().all(|(c, x)| x.parent != Some(i) || !full[c]);
        let single = n.pieces.len() == 1 && only_sockets;
        let (mut key, mut base) = (up_key.clone(), up_xf);
        if !single {
            wants.push(Want { key: n.key.clone(), parent: Some(up_key), class: "Model", name: n.name.clone(), props: [("CFrame".into(), cf(up_xf, worlds[i]))].into() });
            (key, base) = (n.key.clone(), worlds[i]);
        }
        let mut first = None;
        for (k, (mesh, mat)) in n.pieces.iter().enumerate() {
            let mut m = mesh.clone();
            for p in &mut m.positions {
                *p = (Vec3::from(*p) * scale).to_array();
            }
            for b in m.skin.iter_mut().flat_map(|s| &mut s.bones) {
                b.bind.p *= scale;
            }
            let at = worlds[i] * Xf::at(m.recenter());
            let hash = mesh_hash(&m);
            let rel = format!("assets/meshes/{}-{}.glb", clean(&n.name), &hash[..16]);
            let path = project.resolve(&rel).map_err(|e| e.to_string())?;
            if !path.exists() {
                write_atomic(&path, &canonical(&m, &n.name)).map_err(|e| e.to_string())?;
            }
            let material = mat.and_then(|i| asset.materials.get(i));
            let mut props: BTreeMap<String, Value> =
                [("CFrame".to_string(), cf(base, at)), ("Size".to_string(), Value::Vector3(vector3(m.size().max(Vec3::splat(0.001))))), ("Mesh".to_string(), Value::String(rel.clone()))].into();
            if m.normals.is_empty() {
                props.insert("Smooth".into(), Value::Number(45.0));
            }
            let skin = mat.and_then(|i| surfaces[i].clone());
            if let Some(x) = material {
                plain(x, skin.is_some(), &mut props);
            }
            let part = match (single, material) {
                (true, _) => n.key.clone(),
                (false, Some(x)) if n.pieces.len() > 1 => format!("{}/@{}", n.key, x.name),
                _ => format!("{}/@{k}", n.key),
            };
            let label = match material {
                Some(x) if n.pieces.len() > 1 => format!("{} {}", n.name, x.name),
                _ => n.name.clone(),
            };
            if m.skin.is_some() {
                skinned.push((part.clone(), at, label.clone()));
            }
            meshes.insert(&rel, m);
            wants.push(Want { key: part.clone(), parent: Some(key.clone()), class: "MeshPart", name: label, props });
            if let Some(s) = skin {
                wants.push(Want { key: format!("{part}/@material"), parent: Some(part.clone()), class: "SurfaceAppearance", name: material.map_or_else(String::new, |m| m.name.clone()), props: s });
            }
            first.get_or_insert((part, at));
        }
        holder.push((if single { up_key_of(&wants, &n.key) } else { key }, base, first));
    }
    if let Some((part, at, label)) = skinned.first() {
        if skinned.len() > 1 {
            losses.push(format!("{} mallas con piel: los huesos quedan en «{label}»; suelda las demás a ella", skinned.len()));
        }
        // Nearest bone above, and where it is.
        let mut under: Vec<Option<(String, Xf)>> = Vec::new();
        for (i, n) in asset.nodes.iter().enumerate() {
            let up = n.parent.and_then(|p| under[p].clone());
            if !n.bone {
                if up.is_some() && !n.pieces.is_empty() && n.pieces.iter().all(|p| p.0.skin.is_none()) {
                    losses.push(format!("«{}» cuelga de un hueso y no lo seguirá: únela con un Motor6D o dale pesos", n.name));
                }
                under.push(up);
                continue;
            }
            let (parent, x) = up.unwrap_or((part.clone(), *at));
            let key = format!("{}/@hueso", n.key);
            wants.push(Want { key: key.clone(), parent: Some(parent), class: "Bone", name: n.name.clone(), props: [("CFrame".to_string(), Value::CFrame((x.inv() * worlds[i]).into()))].into() });
            under.push(Some((key, worlds[i])));
        }
    }
    losses.sort();
    losses.dedup();
    Ok(Prepared { wants, losses })
}

fn up_key_of(wants: &[Want], key: &str) -> String {
    wants.iter().find(|w| w.key == key).and_then(|w| w.parent.clone()).unwrap_or_default()
}

/// Values of a part whose material has no textures (or behind them).
fn plain(m: &Material, textured: bool, props: &mut BTreeMap<String, Value>) {
    if !textured {
        let c = Color3 { r: to_srgb(m.color[0]), g: to_srgb(m.color[1]), b: to_srgb(m.color[2]) };
        props.insert("Color".into(), Value::Color3(c));
        props.insert("Material".into(), Value::enum_item("Material", if m.metallic > 0.5 { "Metal" } else { "SmoothPlastic" }));
        if m.alpha && m.color[3] < 1.0 {
            props.insert("Transparency".into(), Value::Number(((1.0 - m.color[3]) * 1000.0).round() as f64 / 1000.0));
        }
    }
    if m.double_sided {
        props.insert("DoubleSided".into(), Value::Bool(true));
    }
}

fn surface(project: &Project, catalog: &Catalog, asset: &Asset, images: &[Option<String>], m: &Material, losses: &mut Vec<String>) -> Result<Option<BTreeMap<String, Value>>, String> {
    let file = |i: Option<usize>| i.and_then(|i| images[i].clone());
    let (color, normal) = (file(m.color_map), file(m.normal_map));
    if color.is_none() && normal.is_none() && m.rough_metal.is_none() {
        if m.roughness != 1.0 || m.metallic > 0.0 {
            losses.push(format!("material «{}» sin texturas: se aproxima con Color y Material (metal {:.2}, rugosidad {:.2})", m.name, m.metallic, m.roughness));
        }
        return Ok(None);
    }
    let mut p = BTreeMap::new();
    if let Some(c) = color {
        p.insert("ColorFile".into(), Value::String(c));
    }
    if let Some(n) = normal {
        p.insert("NormalFile".into(), Value::String(n));
    }
    let tint = [m.color[0], m.color[1], m.color[2]].map(to_srgb);
    if tint != [1.0; 3] {
        p.insert("Color".into(), Value::Color3(Color3 { r: tint[0], g: tint[1], b: tint[2] }));
    }
    if m.alpha {
        p.insert("AlphaMode".into(), Value::enum_item("AlphaMode", "Transparency"));
        if m.color[3] < 1.0 {
            losses.push(format!("material «{}»: opacidad {:.2} (usa Transparency en la pieza)", m.name, m.color[3]));
        }
    }
    let packed = m.rough_metal.and_then(|i| image::load_from_memory(&asset.images[i].bytes).ok()).map(|i| i.to_rgba8());
    let [rough, metal] = split_channels(packed.as_ref(), m.roughness, m.metallic);
    for (prop, img, label) in [("RoughnessFile", rough, "rugosidad"), ("MetalnessFile", metal, "metal")] {
        let bytes = creativity_graphics::render::png(&img)?;
        let (r, _) = catalog.import_bytes(project, &format!("{}-{label}", clean(&m.name)), &bytes)?;
        p.insert(prop.into(), Value::String(r.rel_path));
    }
    Ok(Some(p))
}

/// Roughness (G) and metalness (B) of a packed map as two grey maps. These
/// hold data, so no gamma is applied.
pub fn split_channels(packed: Option<&image::RgbaImage>, rough: f32, metal: f32) -> [image::RgbaImage; 2] {
    [(1, rough), (2, metal)].map(|(ch, k)| {
        let g = |v: f32| {
            let b = (v * k).round().clamp(0.0, 255.0) as u8;
            image::Rgba([b, b, b, 255])
        };
        match packed {
            Some(i) => image::RgbaImage::from_fn(i.width(), i.height(), |x, y| g(i.get_pixel(x, y)[ch] as f32)),
            None => image::RgbaImage::from_pixel(4, 4, g(255.0)),
        }
    })
}

fn node(w: &Want, source: &str) -> Node {
    let mut n = Node::new(w.class, if w.name.trim().is_empty() { w.class } else { &w.name });
    n.name = n.name.chars().take(100).collect();
    n.properties = w.props.clone();
    n.meta.origin = Some(Origin { source: source.into(), id: w.key.clone(), name: n.name.clone(), parent: w.parent.clone(), base: w.props.clone(), known: Vec::new() });
    n
}

const SCALE: &str = "$scale";

/// Commands that place a first import.
pub fn place(p: &Prepared, source: &str, scale: f32, parent: Option<NodeId>) -> (NodeId, Command) {
    let mut ids: BTreeMap<&str, NodeId> = BTreeMap::new();
    let mut commands = Vec::new();
    for w in &p.wants {
        let mut n = node(w, source);
        if let (None, Some(o)) = (&w.parent, n.meta.origin.as_mut()) {
            o.known = p.wants.iter().map(|w| w.key.clone()).collect();
            o.known.sort();
            o.base.insert(SCALE.into(), Value::Number(scale as f64));
        }
        ids.insert(&w.key, n.id.clone());
        let at = w.parent.as_ref().map(|k| ids[k.as_str()].clone()).or_else(|| parent.clone());
        commands.push(Command::CreateNode { node: n, parent: at, index: None });
    }
    (ids[""].clone(), Command::Group { label: format!("Importar {}", p.wants[0].name), commands })
}

/// Root of the import a node belongs to.
pub fn import_root(doc: &Document, id: &NodeId) -> Option<NodeId> {
    std::iter::once(id.clone()).chain(crate::scene::ancestors(doc, id)).find(|i| doc.get(i).and_then(|n| n.meta.origin.as_ref()).is_some_and(|o| o.id.is_empty()))
}

pub fn scale_of_import(root: &Node) -> f32 {
    root.meta.origin.as_ref().and_then(|o| o.base.get(SCALE)).and_then(Value::as_f64).unwrap_or(1.0) as f32
}

#[derive(Debug, Default)]
pub struct Reimport {
    pub command: Option<Command>,
    pub added: Vec<String>,
    pub changed: Vec<NodeId>,
    /// Values kept because they were edited here.
    pub kept: Vec<(NodeId, String)>,
    pub removed: Vec<String>,
    /// Gone from the file but kept: something local hangs from them.
    pub held: Vec<NodeId>,
    pub losses: Vec<String>,
}

/// Bring a newer file into an imported model. Local edits win over the file,
/// nodes deleted here stay deleted, and what was added here is kept.
pub fn reimport(doc: &Document, root: &NodeId, p: &Prepared, source: &str) -> Result<Reimport, String> {
    let rn = doc.get(root).ok_or("el modelo ya no existe")?;
    let ro = rn.meta.origin.clone().filter(|o| o.id.is_empty()).ok_or("el modelo no viene de un archivo")?;
    let mut out = Reimport { losses: p.losses.clone(), ..Default::default() };
    let mut cmds = Vec::new();
    let mut have: BTreeMap<String, NodeId> = BTreeMap::new();
    for id in doc.subtree(root) {
        if let Some(o) = &doc.nodes[&id].meta.origin {
            have.entry(o.id.clone()).or_insert(id);
        }
    }
    let known: BTreeSet<&String> = ro.known.iter().collect();
    let mut gone: BTreeSet<&str> = BTreeSet::new();
    for w in &p.wants {
        let parent_gone = w.parent.as_deref().is_some_and(|k| gone.contains(k));
        let Some(id) = have.get(&w.key).cloned().filter(|i| doc.nodes[i].class == w.class) else {
            let parent = w.parent.as_ref().and_then(|k| have.get(k)).cloned();
            if parent_gone || (known.contains(&w.key) && !have.contains_key(&w.key)) || parent.is_none() {
                gone.insert(&w.key);
                continue;
            }
            let n = node(w, source);
            have.insert(w.key.clone(), n.id.clone());
            out.added.push(w.name.clone());
            cmds.push(Command::CreateNode { node: n, parent, index: None });
            continue;
        };
        let n = &doc.nodes[&id];
        let mut meta = n.meta.clone();
        let o = meta.origin.as_mut().expect("has an origin");
        let keys: BTreeSet<String> = o.base.keys().chain(w.props.keys()).filter(|k| *k != SCALE).cloned().collect();
        for k in keys {
            let (base, cur, new) = (o.base.get(&k), n.get(&k), w.props.get(&k));
            if base == new {
                continue;
            }
            let value = if cur == base {
                new.cloned()
            } else if let (true, Some(Value::Vector3(b)), Some(Value::Vector3(c)), Some(Value::Vector3(v))) = (k == "Size", base, cur, new) {
                // A part scaled here keeps its proportion to the file.
                let r = |c: f32, b: f32, v: f32| if b > 0.0 { v * c / b } else { v };
                Some(Value::Vector3(creativity_core::Vector3::new(r(c.x, b.x, v.x), r(c.y, b.y, v.y), r(c.z, b.z, v.z))))
            } else {
                out.kept.push((id.clone(), k.clone()));
                cur.cloned()
            };
            if value.as_ref() != cur {
                if k == "CFrame" {
                    hold_sockets(doc, n, value.as_ref(), &mut cmds);
                }
                cmds.push(Command::SetProperty { id: id.clone(), property: k.clone(), value });
                if out.changed.last() != Some(&id) {
                    out.changed.push(id.clone());
                }
            }
        }
        let name: String = w.name.chars().take(100).collect();
        if n.name == o.name && o.name != name && !name.trim().is_empty() && w.parent.is_some() {
            cmds.push(Command::Rename { id: id.clone(), name: name.clone() });
        }
        let scale = o.base.get(SCALE).cloned();
        o.base = w.props.clone();
        o.name = name;
        o.source = source.into();
        if let Some(s) = scale {
            o.base.insert(SCALE.into(), s);
        }
        if w.parent.is_none() {
            let mut k: BTreeSet<String> = o.known.iter().cloned().collect();
            k.extend(p.wants.iter().map(|w| w.key.clone()));
            o.known = k.into_iter().collect();
        }
        if meta != n.meta {
            cmds.push(Command::SetMeta { id: id.clone(), meta });
        }
    }
    let wanted: BTreeSet<&str> = p.wants.iter().map(|w| w.key.as_str()).collect();
    let classes: BTreeMap<&str, &str> = p.wants.iter().map(|w| (w.key.as_str(), w.class)).collect();
    let stale: Vec<NodeId> =
        doc.subtree(root).into_iter().filter(|i| doc.nodes[i].meta.origin.as_ref().is_some_and(|o| !wanted.contains(o.id.as_str()) || classes.get(o.id.as_str()) != Some(&doc.nodes[i].class.as_str()))).collect();
    let refs: BTreeSet<&NodeId> = doc.nodes.values().flat_map(|n| n.properties.values().filter_map(Value::as_ref_id)).collect();
    for id in &stale {
        let sub = doc.subtree(id);
        if doc.get(id).and_then(|n| n.parent.as_ref()).is_some_and(|p| stale.contains(p)) {
            continue;
        }
        let local = sub.iter().any(|i| !stale.contains(i) || refs.contains(i));
        if local {
            out.held.push(id.clone());
        } else {
            out.removed.push(doc.nodes[id].name.clone());
            cmds.push(Command::DeleteNode { id: id.clone() });
        }
    }
    if !cmds.is_empty() {
        out.command = Some(Command::Group { label: format!("Reimportar {}", rn.name), commands: cmds });
    }
    Ok(out)
}

/// Sockets and joints added here stay where they are when their part's
/// center moves.
fn hold_sockets(doc: &Document, part: &Node, new: Option<&Value>, cmds: &mut Vec<Command>) {
    let moved = Xf::from(new.and_then(Value::as_cframe).unwrap_or_default()).inv() * crate::scene::local(part);
    for c in part.children.iter().filter_map(|c| doc.get(c)) {
        if c.meta.origin.is_none() && matches!(c.class.as_str(), "Attachment" | "Bone") {
            let x = moved * crate::scene::local(c);
            cmds.push(Command::SetProperty { id: c.id.clone(), property: "CFrame".into(), value: Some(Value::CFrame(x.into())) });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::{INode, Image};
    use crate::mesh::Mesh;
    use crate::scene::{check, world};
    use crate::shape::primitive;

    struct T {
        p: Project,
        c: Catalog,
        m: Meshes,
        dir: std::path::PathBuf,
    }

    impl T {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("crt-build-{}", uuid::Uuid::new_v4()));
            let p = Project::create(&dir, "P").unwrap();
            let c = Catalog::open(&p).unwrap();
            Self { p, c, m: Meshes::default(), dir }
        }
        fn prep(&self, a: &Asset) -> Prepared {
            prepare(&self.p, &self.c, &self.m, a, "Cofre", 2.0).unwrap()
        }
    }

    fn stretched(s: Vec3, at: Vec3) -> Mesh {
        let mut m = primitive("Block");
        m.positions.iter_mut().for_each(|p| *p = (Vec3::from(*p) * s + at).to_array());
        m
    }

    fn n(key: &str, parent: Option<usize>, at: Vec3, pieces: Vec<(Mesh, Option<usize>)>, leaf: bool) -> INode {
        INode { key: key.into(), name: key.rsplit('/').next().unwrap().into(), parent, world: Xf::at(at), pieces, is_leaf: leaf, bone: false }
    }

    /// Two-material chest with a lid and a socket.
    pub fn chest(lid: f32) -> Asset {
        let png = creativity_graphics::render::png(&image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 128, 255, 255]))).unwrap();
        Asset {
            nodes: vec![
                n("Base", None, Vec3::ZERO, vec![(stretched(Vec3::ONE, Vec3::Y), Some(0)), (stretched(Vec3::splat(0.5), Vec3::ZERO), Some(1))], false),
                n("Base/Tapa", Some(0), Vec3::new(0.0, 2.0, 0.0), vec![(stretched(Vec3::new(1.0, lid, 1.0), Vec3::new(0.0, lid / 2.0, 0.0)), Some(0))], false),
                n("Base/Tapa/Asa", Some(1), Vec3::new(0.0, 3.0, 0.0), vec![], true),
                n("Luz", None, Vec3::ZERO, vec![], true),
            ],
            materials: vec![
                Material { name: "Madera".into(), color_map: Some(0), rough_metal: Some(0), roughness: 0.5, metallic: 1.0, ..Default::default() },
                Material { name: "Hierro".into(), color: [0.5, 0.0, 0.0, 1.0], metallic: 1.0, ..Default::default() },
            ],
            images: vec![Image { name: "madera".into(), bytes: png }],
            losses: vec![],
        }
    }

    fn by<'a>(d: &'a Document, key: &str) -> &'a Node {
        d.nodes.values().find(|n| n.meta.origin.as_ref().is_some_and(|o| o.id == key)).unwrap_or_else(|| panic!("{key}"))
    }

    fn imported(t: &T) -> (Document, NodeId) {
        let mut d = Document::new_scene(t.p.manifest.project_id.clone(), "E");
        let (root, c) = place(&t.prep(&chest(1.0)), "assets/originals/cofre.glb", 2.0, None);
        c.apply(&mut d).unwrap();
        (d, root)
    }

    #[test]
    fn places_pieces_materials_and_sockets() {
        let t = T::new();
        let (d, _) = imported(&t);
        assert!(check(&d).is_empty(), "{:?}", check(&d));
        // Two materials: a group with one part each. Scale 2, recentred.
        let wood = by(&d, "Base/@Madera");
        assert_eq!(world(&d, &wood.id).p, Vec3::new(0.0, 2.0, 0.0));
        assert_eq!(wood.get("Size").unwrap().as_vector3().unwrap().to_array(), [2.0; 3]);
        assert_eq!(by(&d, "Base/@Hierro").get("Material"), Some(&Value::enum_item("Material", "Metal")));
        let skin = by(&d, "Base/@Madera/@material");
        let img = |k: &str| image::open(t.p.resolve(skin.get(k).unwrap().as_str().unwrap()).unwrap()).unwrap().to_rgba8().get_pixel(0, 0)[0];
        assert_eq!((img("RoughnessFile"), img("MetalnessFile")), (64, 255), "G x 0.5 and B, no gamma");
        let lid = by(&d, "Base/Tapa");
        assert_eq!((lid.class.as_str(), world(&d, &lid.id).p.y), ("MeshPart", 5.0));
        let handle = by(&d, "Base/Tapa/Asa");
        assert_eq!((handle.class.as_str(), world(&d, &handle.id).p.y), ("Attachment", 6.0));
        assert!(t.prep(&chest(1.0)).losses.iter().any(|l| l.contains("Luz")));
        std::fs::remove_dir_all(&t.dir).ok();
    }

    #[test]
    fn a_skinned_file_brings_its_bones() {
        let t = T::new();
        let mut m = crate::skin::tests::bar();
        m.name = "Cuerpo".into();
        let file = t.dir.join("bicho.glb");
        let x = Xf::new(Vec3::new(1.0, 3.0, 0.0), crate::xf::Quat::from_rotation_y(0.5));
        std::fs::write(&file, crate::glb::write(&[crate::glb::Item { name: "Cuerpo".into(), mesh: &m, scale: Vec3::splat(0.5), at: x, material: None }])).unwrap();
        let p = t.prep(&crate::import::read(&file).unwrap());
        assert!(p.losses.is_empty(), "{:?}", p.losses);
        let mut d = Document::new_scene(t.p.manifest.project_id.clone(), "E");
        let (root, c) = place(&p, "assets/originals/bicho.glb", 2.0, None);
        c.apply(&mut d).unwrap();
        assert!(check(&d).is_empty(), "{:?}", check(&d));
        let r = crate::rig::read(&d, &root).unwrap();
        assert_eq!(r.joints.iter().map(|j| j.name.as_str()).collect::<Vec<_>>(), ["Base", "Punta"]);
        // Scale 2 on import: the joint of the second bone is at the node's place.
        assert!(world(&d, &r.joints[1].id).p.abs_diff_eq(Vec3::new(2.0, 6.0, 0.0), 1e-3));
        let (images, body) = (Default::default(), d.get(&r.root).unwrap().clone());
        // From disk, not from memory, and nothing that breaks the weights.
        let meshes = Meshes::default();
        let ctx = crate::scene::Ctx { project: Some(&t.p), images: &images, meshes: &meshes };
        let s = ctx.meshes.shown(ctx.project, &body.clone().prop("Detail", Value::Number(0.1)), crate::scene::PROFILES[0]).unwrap();
        assert!(s.mesh.skin.is_some() && s.mesh.positions.len() == 16);
        let k = crate::scene::scale_of(&body, &s.mesh);
        assert!(crate::skin::problems(&d, &r.root, &s.mesh, k).is_empty(), "{:?}", crate::skin::problems(&d, &r.root, &s.mesh, k));
        let again = reimport(&d, &root, &p, "assets/originals/bicho.glb").unwrap();
        assert!(again.command.is_none(), "{again:?}");
        crate::ops::scale(&d, std::slice::from_ref(&root), 3.0).unwrap().apply(&mut d).unwrap();
        let body = d.get(&r.root).unwrap().clone();
        assert!(crate::skin::problems(&d, &r.root, &s.mesh, crate::scene::scale_of(&body, &s.mesh)).is_empty());
        d.set_property(&r.joints[1].id, "CFrame", Some(Value::CFrame(Xf::ID.into()))).unwrap();
        assert!(crate::contract::check(&d, &ctx, &root).iter().any(|f| f.message.contains("Punta")));
        std::fs::remove_dir_all(&t.dir).ok();
    }

    #[test]
    fn reimport_keeps_sockets_overrides_and_deletions() {
        let t = T::new();
        let (mut d, root) = imported(&t);
        let same = reimport(&d, &root, &t.prep(&chest(1.0)), "assets/originals/cofre.glb").unwrap();
        assert!(same.command.is_none(), "{same:?}");

        let lid = by(&d, "Base/Tapa").id.clone();
        let wood = by(&d, "Base/@Madera").id.clone();
        // Local work: a socket on the lid, a colour, a bigger piece, a deletion.
        let mut s = Node::new("Attachment", "Efecto");
        s.properties.insert("CFrame".into(), Value::CFrame(Xf::at(Vec3::new(0.0, -1.0, 0.0)).into()));
        let sid = s.id.clone();
        d.insert(s, Some(lid.clone()), None).unwrap();
        let before = world(&d, &sid).p;
        d.set_property(&lid, "Color", Some(Value::Color3(Color3::rgb8(1, 2, 3)))).unwrap();
        d.set_property(&wood, "Size", Some(Value::Vector3(creativity_core::Vector3::new(4.0, 2.0, 2.0)))).unwrap();
        d.remove(&by(&d, "Base/@Hierro").id.clone()).unwrap();

        let mut a = chest(3.0);
        a.nodes[0].pieces[0].0 = stretched(Vec3::new(1.5, 1.0, 1.0), Vec3::Y);
        a.nodes.push(n("Candado", None, Vec3::ZERO, vec![(primitive("Ball"), None)], true));
        let r = reimport(&d, &root, &t.prep(&a), "assets/originals/cofre.glb").unwrap();
        assert_eq!(r.added, ["Candado"]);
        r.command.unwrap().apply(&mut d).unwrap();
        d.check_integrity().unwrap();
        assert_eq!(d.nodes[&lid].get("Size").unwrap().as_vector3().unwrap().y, 6.0, "new mesh");
        assert_eq!(d.nodes[&lid].get("Color"), Some(&Value::Color3(Color3::rgb8(1, 2, 3))));
        assert!(world(&d, &sid).p.abs_diff_eq(before, 1e-4), "the socket did not move");
        assert_eq!(d.nodes[&wood].get("Size").unwrap().as_vector3().unwrap().x, 6.0, "twice the file's 3");
        assert!(d.nodes.values().all(|n| n.meta.origin.as_ref().is_none_or(|o| o.id != "Base/@Hierro")), "stays deleted");

        // The lid disappears from the file, but it holds a local socket.
        a.nodes.truncate(1);
        let r = reimport(&d, &root, &t.prep(&a), "assets/originals/cofre.glb").unwrap();
        assert_eq!(r.held, [lid]);
        assert_eq!(r.removed, ["Candado"]);
        std::fs::remove_dir_all(&t.dir).ok();
    }
}
