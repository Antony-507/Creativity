//! Reading glTF, GLB and OBJ files into one intermediate form. Whatever a
//! Roblox prop cannot hold is listed in `losses`, never dropped in silence.

use crate::mesh::{self, Mesh};
use crate::skin::{Bone, Skin};
use crate::xf::{Mat3, Mat4, Quat, Vec3, Xf};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

pub const MAX_FILE: u64 = 256 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Image {
    pub name: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    pub name: String,
    /// Linear RGBA.
    pub color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub double_sided: bool,
    pub alpha: bool,
    pub color_map: Option<usize>,
    pub normal_map: Option<usize>,
    /// Roughness in G, metalness in B.
    pub rough_metal: Option<usize>,
}

impl Default for Material {
    fn default() -> Self {
        Self { name: String::new(), color: [1.0; 4], metallic: 0.0, roughness: 0.8, double_sided: false, alpha: false, color_map: None, normal_map: None, rough_metal: None }
    }
}

#[derive(Clone, Debug)]
pub struct INode {
    /// Path of names, stable while the source keeps its outline.
    pub key: String,
    pub name: String,
    pub parent: Option<usize>,
    pub world: Xf,
    /// Geometry in the node's space, scale included, and its material.
    pub pieces: Vec<(Mesh, Option<usize>)>,
    pub is_leaf: bool,
    /// A joint of some skin.
    pub bone: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Asset {
    pub nodes: Vec<INode>,
    pub materials: Vec<Material>,
    pub images: Vec<Image>,
    pub losses: Vec<String>,
}

pub fn supported(path: &Path) -> bool {
    matches!(ext(path).as_str(), "glb" | "gltf" | "obj")
}

pub fn ext(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase()
}

pub fn read(path: &Path) -> Result<Asset, String> {
    let bytes = load(path)?;
    let a = match ext(path).as_str() {
        "glb" | "gltf" => {
            let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
            // The reader indexes into buffers the file describes.
            std::panic::catch_unwind(|| gltf_asset(&bytes, &dir)).unwrap_or_else(|_| Err("el archivo glTF está dañado".into()))?
        }
        "obj" => obj_asset(&bytes, path)?,
        "fbx" | "blend" => return Err("FBX y .blend se convierten con Blender (Importar con Blender)".into()),
        e => return Err(format!("formato .{e} no admitido; usa glTF, GLB u OBJ")),
    };
    if a.nodes.iter().all(|n| n.pieces.is_empty()) {
        return Err("el archivo no contiene mallas".into());
    }
    Ok(a)
}

fn load(path: &Path) -> Result<Vec<u8>, String> {
    let err = |e: std::io::Error| format!("{}: {e}", path.display());
    if std::fs::metadata(path).map_err(err)?.len() > MAX_FILE {
        return Err(format!("el archivo supera {} MB", MAX_FILE / 1024 / 1024));
    }
    std::fs::read(path).map_err(err)
}

/// A file next to the model. Anything outside its folder is refused.
fn beside(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let decoded = percent(name);
    let p = Path::new(&decoded);
    if decoded.contains(':') || !p.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir)) {
        return Err(format!("referencia fuera de la carpeta del modelo: {name}"));
    }
    Ok(dir.join(p))
}

fn percent(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match (b[i], b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn uri(dir: &Path, uri: &str) -> Result<Vec<u8>, String> {
    match uri.strip_prefix("data:") {
        Some(d) => {
            let (head, data) = d.split_once(',').ok_or("URI de datos no válida")?;
            if !head.ends_with(";base64") {
                return Err("URI de datos sin base64".into());
            }
            base64(data)
        }
        None => load(&beside(dir, uri)?),
    }
}

fn base64(s: &str) -> Result<Vec<u8>, String> {
    use ::base64::Engine;
    ::base64::engine::general_purpose::STANDARD.decode(s.trim()).map_err(|_| "base64 no válido".to_string())
}

fn gltf_asset(bytes: &[u8], dir: &Path) -> Result<Asset, String> {
    let g = gltf::Gltf::from_slice(bytes).map_err(|e| format!("glTF no válido: {e}"))?;
    let required: Vec<&str> = g.extensions_required().filter(|e| !matches!(*e, "KHR_materials_unlit" | "KHR_texture_transform")).collect();
    if !required.is_empty() {
        return Err(format!("usa extensiones no admitidas: {}. Expórtalo sin compresión", required.join(", ")));
    }
    let mut a = Asset::default();
    let mut loss = BTreeSet::new();
    let mut buffers: Vec<Vec<u8>> = Vec::new();
    for b in g.buffers() {
        let data = match b.source() {
            gltf::buffer::Source::Bin => g.blob.clone().ok_or("falta el bloque binario")?,
            gltf::buffer::Source::Uri(u) => uri(dir, u)?,
        };
        if data.len() < b.length() {
            return Err("un búfer está incompleto".into());
        }
        buffers.push(data);
    }
    let fits = |v: &gltf::buffer::View| v.offset().checked_add(v.length()).is_some_and(|e| e <= buffers[v.buffer().index()].len());
    if !g.views().all(|v| fits(&v)) {
        return Err("una vista sale de su búfer".into());
    }
    for x in g.accessors() {
        if let Some(v) = x.view() {
            let stride = v.stride().unwrap_or(x.size());
            let need = x.count().saturating_sub(1).checked_mul(stride).and_then(|n| n.checked_add(x.size() + x.offset()));
            if need.is_none_or(|n| n > v.length()) {
                return Err("un bloque de vértices sale de su vista".into());
            }
        }
    }
    let slice = |v: gltf::buffer::View| buffers[v.buffer().index()][v.offset()..v.offset() + v.length()].to_vec();

    // Images that cannot be used keep their slot as `None`.
    let mut slots: Vec<Option<usize>> = Vec::new();
    for (i, im) in g.images().enumerate() {
        let name = im.name().map_or_else(|| format!("textura{}", i + 1), str::to_string);
        let data = match im.source() {
            gltf::image::Source::View { view, .. } => Ok(slice(view)),
            gltf::image::Source::Uri { uri: u, .. } => uri(dir, u),
        };
        slots.push(match data {
            Ok(b) if creativity_assets::detect_image(&b).is_some() => {
                a.images.push(Image { name, bytes: b });
                Some(a.images.len() - 1)
            }
            Ok(_) => {
                loss.insert(format!("textura «{name}»: solo se admiten PNG y JPEG"));
                None
            }
            Err(e) => {
                loss.insert(format!("textura «{name}» no encontrada: {e}"));
                None
            }
        });
    }
    let tex = |t: gltf::texture::Texture| slots[t.source().index()];
    for m in g.materials() {
        let p = m.pbr_metallic_roughness();
        let name = m.name().map_or_else(|| format!("Material{}", a.materials.len() + 1), str::to_string);
        if m.emissive_texture().is_some() || m.emissive_factor() != [0.0; 3] {
            loss.insert(format!("material «{name}»: emisión"));
        }
        if m.occlusion_texture().is_some() {
            loss.insert(format!("material «{name}»: oclusión ambiental"));
        }
        if m.normal_texture().is_some_and(|n| n.scale() != 1.0) {
            loss.insert(format!("material «{name}»: intensidad del mapa de normales"));
        }
        if [p.base_color_texture().map(|t| t.tex_coord()), p.metallic_roughness_texture().map(|t| t.tex_coord()), m.normal_texture().map(|t| t.tex_coord())].iter().flatten().any(|s| *s > 0) {
            loss.insert(format!("material «{name}»: segundo conjunto de UV"));
        }
        if m.alpha_mode() == gltf::material::AlphaMode::Mask {
            loss.insert(format!("material «{name}»: recorte alfa duro (se usa transparencia)"));
        }
        a.materials.push(Material {
            name,
            color: p.base_color_factor(),
            metallic: p.metallic_factor(),
            roughness: p.roughness_factor(),
            double_sided: m.double_sided(),
            alpha: m.alpha_mode() != gltf::material::AlphaMode::Opaque,
            color_map: p.base_color_texture().and_then(|t| tex(t.texture())),
            normal_map: m.normal_texture().and_then(|t| tex(t.texture())),
            rough_metal: p.metallic_roughness_texture().and_then(|t| tex(t.texture())),
        });
    }
    if g.animations().len() > 0 {
        loss.insert(format!("{} animaciones (Fase 5)", g.animations().len()));
    }
    if g.cameras().len() > 0 {
        loss.insert("cámaras".into());
    }
    if g.extensions_used().any(|e| e == "KHR_texture_transform") {
        loss.insert("desplazamiento de texturas (KHR_texture_transform)".into());
    }

    let scene = g.default_scene().or_else(|| g.scenes().next()).ok_or("el archivo no tiene escenas")?;
    let mut todo: Vec<(gltf::Node, Option<usize>, Mat4)> = scene.nodes().map(|n| (n, None, Mat4::IDENTITY)).collect();
    todo.reverse();
    let mut names: BTreeMap<String, usize> = BTreeMap::new();
    let joints: BTreeSet<usize> = g.skins().flat_map(|s| s.joints().map(|j| j.index()).collect::<Vec<_>>()).collect();
    let mut mats: BTreeMap<usize, Mat4> = BTreeMap::new();
    let mut skinned = Vec::new();
    while let Some((n, parent, up)) = todo.pop() {
        if a.nodes.len() > 20_000 {
            return Err("el archivo tiene demasiados nodos".into());
        }
        let m = up * Mat4::from_cols_array_2d(&n.transform().matrix());
        if !m.is_finite() {
            return Err("una transformación no es válida".into());
        }
        let name = n.name().map_or_else(|| format!("Nodo{}", n.index() + 1), str::to_string);
        let base = parent.map_or(String::new(), |p| format!("{}/", a.nodes[p].key)) + &name;
        let c = names.entry(base.clone()).or_insert(0);
        *c += 1;
        let key = if *c > 1 { format!("{base}#{c}") } else { base };
        let (world, local) = split(m);
        mats.insert(n.index(), m);
        let mut pieces = Vec::new();
        if let Some(gm) = n.mesh() {
            if gm.weights().is_some() || gm.primitives().any(|p| p.morph_targets().len() > 0) {
                loss.insert(format!("«{name}»: formas (morph targets)"));
            }
            for p in gm.primitives() {
                if p.mode() != gltf::mesh::Mode::Triangles {
                    loss.insert(format!("«{name}»: líneas, puntos o tiras"));
                    continue;
                }
                if p.attributes().any(|(s, _)| matches!(s, gltf::Semantic::Colors(_))) {
                    loss.insert(format!("«{name}»: color por vértice"));
                }
                let mut mesh = primitive(&p, &buffers).map_err(|e| format!("«{name}»: {e}"))?;
                mesh.name = name.clone();
                if n.skin().is_none() || mesh.skin.is_none() {
                    if n.skin().is_some() {
                        loss.insert(format!("«{name}»: piel sin pesos"));
                    }
                    mesh.skin = None;
                    mesh.transform(local);
                }
                if mesh.positions.iter().flatten().any(|x| !x.is_finite()) {
                    return Err(format!("«{name}»: coordenadas no válidas"));
                }
                pieces.push((mesh, p.material().index()));
            }
        }
        let i = a.nodes.len();
        let is_leaf = n.children().len() == 0;
        if n.light().is_some() {
            loss.insert(format!("luz «{name}»"));
        }
        if let (Some(s), true) = (n.skin(), pieces.iter().any(|(p, _): &(Mesh, _)| p.skin.is_some())) {
            skinned.push((i, s));
        }
        let bone = joints.contains(&n.index());
        a.nodes.push(INode { key, name, parent, world, pieces, is_leaf, bone });
        let mut kids: Vec<_> = n.children().map(|c| (c, Some(i), m)).collect();
        kids.reverse();
        todo.extend(kids);
    }
    let mut names: BTreeSet<String> = BTreeSet::new();
    if let Some(n) = a.nodes.iter().filter(|n| n.bone).find(|n| !names.insert(n.name.clone())) {
        return Err(format!("hay dos huesos llamados «{}»: Roblox los confundiría", n.name));
    }
    for (i, s) in skinned {
        let name = a.nodes[i].name.clone();
        let err = |e: String| format!("«{name}»: {e}");
        let (bones, moves, order) = bind(&g, &s, &mats, &buffers).map_err(err)?;
        if a.nodes[i].pieces.iter().any(|(p, _)| p.skin.is_none()) {
            return Err(err("solo una parte tiene pesos".into()));
        }
        // A skin places its own vertices; the node says nothing.
        a.nodes[i].world = Xf::ID;
        for (m, _) in &mut a.nodes[i].pieces {
            pose(m, &bones, &moves, &order).map_err(err)?;
        }
    }
    a.losses = loss.into_iter().collect();
    Ok(a)
}

type Bind = (Vec<Bone>, Vec<Mat4>, Vec<u16>);

/// Bones of a skin where the file has them, parents first, what each one does
/// to a vertex there, and the new index of each joint.
fn bind(g: &gltf::Gltf, s: &gltf::Skin, mats: &BTreeMap<usize, Mat4>, buffers: &[Vec<u8>]) -> Result<Bind, String> {
    let up: BTreeMap<usize, usize> = g.nodes().flat_map(|n| n.children().map(|c| (c.index(), n.index())).collect::<Vec<_>>()).collect();
    let joints: Vec<usize> = s.joints().map(|j| j.index()).collect();
    let depth = |j: usize| std::iter::successors(Some(j), |x| up.get(x).copied()).take(10_000).count();
    let mut order: Vec<usize> = (0..joints.len()).collect();
    order.sort_by_key(|k| (depth(joints[*k]), *k));
    let ibm: Vec<Mat4> = s.reader(|b| buffers.get(b.index()).map(Vec::as_slice)).read_inverse_bind_matrices().map_or_else(|| vec![Mat4::IDENTITY; joints.len()], |m| m.map(|m| Mat4::from_cols_array_2d(&m)).collect());
    if ibm.len() < joints.len() || joints.is_empty() || joints.len() > 1000 {
        return Err("la piel no tiene una matriz por hueso".into());
    }
    let (mut bones, mut moves, mut new) = (Vec::new(), Vec::new(), vec![0u16; joints.len()]);
    for k in order {
        let world = mats.get(&joints[k]).ok_or("un hueso está fuera de la escena")?;
        let node = g.nodes().nth(joints[k]).ok_or("falta un hueso")?;
        let mine = std::iter::successors(up.get(&joints[k]).copied(), |x| up.get(x).copied()).take(10_000).find_map(|x| joints.iter().position(|j| *j == x));
        new[k] = bones.len() as u16;
        bones.push(Bone { name: node.name().map_or_else(|| format!("Nodo{}", node.index() + 1), str::to_string), parent: mine.map(|m| new[m] as usize), bind: split(*world).0 });
        moves.push(*world * ibm[k]);
    }
    Ok((bones, moves, new))
}

/// Put a skinned mesh in the pose the file has its bones in.
fn pose(m: &mut Mesh, bones: &[Bone], moves: &[Mat4], order: &[u16]) -> Result<(), String> {
    let Some(mut s) = m.skin.take() else {
        return Ok(());
    };
    s.joints.iter_mut().flatten().for_each(|j| *j = order.get(*j as usize).copied().unwrap_or(u16::MAX));
    s.bones = bones.to_vec();
    s.clean()?;
    for (i, (j, w)) in s.joints.iter().zip(&s.weights).enumerate() {
        let mut by = Mat4::ZERO;
        for k in 0..4 {
            by += moves[j[k] as usize] * w[k];
        }
        m.positions[i] = by.transform_point3(Vec3::from(m.positions[i])).to_array();
        if let Some(n) = m.normals.get_mut(i) {
            *n = (Mat3::from_mat4(by).inverse().transpose() * Vec3::from(*n)).normalize_or(Vec3::Y).to_array();
        }
    }
    if moves[0].determinant() < 0.0 {
        m.triangles.iter_mut().for_each(|t| t.swap(1, 2));
    }
    if m.positions.iter().flatten().any(|x| !x.is_finite()) {
        return Err("coordenadas no válidas".into());
    }
    m.skin = Some(s);
    Ok(())
}

/// Rigid part of a transform, and what is left of it for the geometry:
/// scale, shear and mirroring.
fn split(m: Mat4) -> (Xf, Mat3) {
    let l = Mat3::from_mat4(m);
    let x = l.x_axis.try_normalize().unwrap_or(Vec3::X);
    let y = (l.y_axis - x * x.dot(l.y_axis)).try_normalize().unwrap_or_else(|| x.any_orthonormal_vector());
    let q = Quat::from_mat3(&Mat3::from_cols(x, y, x.cross(y))).normalize();
    (Xf::new(m.w_axis.truncate(), q), Mat3::from_quat(q.conjugate()) * l)
}

fn primitive(p: &gltf::Primitive, buffers: &[Vec<u8>]) -> Result<Mesh, String> {
    let r = p.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
    let mut m = Mesh { positions: r.read_positions().ok_or("falta la geometría")?.collect(), ..Mesh::default() };
    let n = m.positions.len();
    m.normals = r.read_normals().map(|x| x.collect::<Vec<_>>()).filter(|x| x.len() == n).unwrap_or_default();
    m.uvs = r.read_tex_coords(0).map(|t| t.into_f32().collect::<Vec<_>>()).filter(|x| x.len() == n).unwrap_or_default();
    let idx: Vec<u32> = r.read_indices().map_or_else(|| (0..n as u32).collect(), |i| i.into_u32().collect());
    if idx.iter().any(|i| *i as usize >= n) {
        return Err("un índice sale de la malla".into());
    }
    m.triangles = idx.as_chunks().0.to_vec();
    if let (Some(j), Some(w)) = (r.read_joints(0), r.read_weights(0)) {
        let s = Skin { bones: Vec::new(), joints: j.into_u16().collect(), weights: w.into_f32().collect() };
        m.skin = (s.joints.len() == n && s.weights.len() == n).then_some(s);
    }
    Ok(m)
}

/// The only mesh of a canonical file.
pub fn read_mesh(bytes: &[u8]) -> Result<Mesh, String> {
    let g = gltf::Gltf::from_slice(bytes).map_err(|e| e.to_string())?;
    let blob = vec![g.blob.clone().ok_or("falta el bloque binario")?];
    let p = g.meshes().next().and_then(|m| m.primitives().next()).ok_or("sin malla")?;
    std::panic::catch_unwind(|| {
        let mut m = primitive(&p, &blob)?;
        // Written here: in its own space, bones where they were bound.
        m.skin = match (m.skin.take(), g.skins().next()) {
            (Some(mut s), Some(k)) => {
                let mats = g.nodes().map(|n| (n.index(), Mat4::IDENTITY)).collect();
                let (bones, moves, order) = bind(&g, &k, &mats, &blob)?;
                s.joints.iter_mut().flatten().for_each(|j| *j = order.get(*j as usize).copied().unwrap_or(u16::MAX));
                s.bones = bones.into_iter().zip(moves).map(|(b, m)| Bone { bind: split(m.inverse()).0, ..b }).collect();
                s.clean()?;
                Some(s)
            }
            _ => None,
        };
        Ok(m)
    })
    .unwrap_or_else(|_| Err("malla dañada".into()))
}

fn obj_asset(bytes: &[u8], path: &Path) -> Result<Asset, String> {
    let text = String::from_utf8_lossy(bytes);
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut a = Asset::default();
    let mut by_name: BTreeMap<String, usize> = BTreeMap::new();
    for lib in text.lines().filter_map(|l| l.trim().strip_prefix("mtllib ")) {
        match beside(&dir, lib.trim()).and_then(|p| load(&p)) {
            Ok(b) => mtl(&String::from_utf8_lossy(&b), &dir, &mut a, &mut by_name),
            Err(e) => a.losses.push(format!("biblioteca de materiales «{}»: {e}", lib.trim())),
        }
    }
    let mut at: BTreeMap<String, usize> = BTreeMap::new();
    for m in mesh::parse_obj(&text)? {
        let mat = m.material.as_ref().and_then(|n| by_name.get(n)).copied();
        if let (None, Some(n)) = (mat, &m.material) {
            a.losses.push(format!("material «{n}» no encontrado"));
        }
        let name = m.name.clone();
        let i = *at.entry(name.clone()).or_insert_with(|| {
            a.nodes.push(INode { key: name.clone(), name, parent: None, world: Xf::ID, pieces: Vec::new(), is_leaf: true, bone: false });
            a.nodes.len() - 1
        });
        a.nodes[i].pieces.push((m, mat));
    }
    a.losses.push("OBJ no lleva metalness, rugosidad, jerarquía ni rig".into());
    a.losses.dedup();
    Ok(a)
}

fn mtl(text: &str, dir: &Path, a: &mut Asset, by_name: &mut BTreeMap<String, usize>) {
    for line in text.lines() {
        let (k, rest) = line.trim().split_once(char::is_whitespace).unwrap_or((line.trim(), ""));
        let rest = rest.trim();
        if k == "newmtl" {
            by_name.insert(rest.into(), a.materials.len());
            a.materials.push(Material { name: rest.into(), ..Material::default() });
            continue;
        }
        let Some(i) = a.materials.len().checked_sub(1) else {
            continue;
        };
        let nums: Vec<f32> = rest.split_whitespace().filter_map(|s| s.parse().ok()).filter(|x: &f32| x.is_finite()).collect();
        match (k, nums.as_slice()) {
            ("Kd", [r, g, b, ..]) => {
                let lin = |c: f32| c.clamp(0.0, 1.0).powf(2.2);
                let al = a.materials[i].color[3];
                a.materials[i].color = [lin(*r), lin(*g), lin(*b), al];
            }
            ("d", [d, ..]) => a.materials[i].color[3] = d.clamp(0.0, 1.0),
            ("map_Kd" | "map_Bump" | "norm", _) => {
                // Options come first; the file is the last word.
                let file = if rest.starts_with('-') { rest.rsplit(' ').next().unwrap_or(rest) } else { rest };
                let found = beside(dir, file).and_then(|p| load(&p)).ok().filter(|b| creativity_assets::detect_image(b).is_some());
                match found {
                    Some(bytes) => {
                        let name = Path::new(file).file_stem().and_then(|s| s.to_str()).unwrap_or("textura").to_string();
                        a.images.push(Image { name, bytes });
                        let n = Some(a.images.len() - 1);
                        if k == "map_Kd" {
                            a.materials[i].color_map = n;
                        } else {
                            a.materials[i].normal_map = n;
                        }
                    }
                    None => a.losses.push(format!("textura «{file}» no encontrada o no admitida")),
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glb::{self, Item};
    use crate::shape::primitive as shape;

    #[test]
    fn rigid_part_is_separated_from_scale_and_mirror() {
        let q = Quat::from_euler(glam::EulerRot::YXZ, 0.4, 1.0, -2.0);
        for s in [Vec3::new(2.0, 3.0, 4.0), Vec3::new(-1.0, 1.0, 1.0), Vec3::new(1.0, -2.0, -3.0)] {
            let m = Mat4::from_scale_rotation_translation(s, q, Vec3::new(1.0, 2.0, 3.0));
            let (x, l) = split(m);
            let p = Vec3::new(0.3, -0.7, 1.1);
            assert!(x.point(l * p).abs_diff_eq(m.transform_point3(p), 1e-4));
            assert!((l.determinant() < 0.0) == (s.x * s.y * s.z < 0.0));
        }
    }

    #[test]
    fn glb_round_trip_keeps_geometry_and_material() {
        let m = shape("Wedge");
        let png = creativity_graphics::render::png(&image::RgbaImage::from_pixel(2, 2, image::Rgba([9, 8, 7, 255]))).unwrap();
        let mat = glb::Material { name: "Cuero".into(), color: [0.2, 0.4, 0.6, 1.0], metallic: 0.5, roughness: 0.25, color_map: Some(png.clone()), ..Default::default() };
        let bytes = glb::write(&[Item { name: "A".into(), mesh: &m, scale: Vec3::new(-2.0, 1.0, 1.0), at: Xf::at(Vec3::X), material: Some(mat) }]);
        let dir = std::env::temp_dir().join(format!("crt-glb-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.glb");
        std::fs::write(&f, &bytes).unwrap();
        let a = read(&f).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(a.nodes[0].name, "A");
        assert_eq!(a.images[0].bytes, png);
        assert_eq!((a.materials[0].name.as_str(), a.materials[0].metallic, a.materials[0].color_map), ("Cuero", 0.5, Some(0)));
        let g = &a.nodes[0].pieces[0].0;
        assert!(g.size().abs_diff_eq(Vec3::new(2.0, 1.0, 1.0), 1e-5));
        // Mirrored by its transform, still facing out.
        let vol: f32 = g.triangles.iter().map(|t| g.pos(t[0]).dot(g.pos(t[1]).cross(g.pos(t[2]))) / 6.0).sum();
        assert!((vol - 1.0).abs() < 1e-3, "{vol}");
        assert_eq!(read_mesh(&bytes).unwrap().positions, m.positions);
    }

    #[test]
    fn damaged_or_hostile_files_are_errors() {
        let dir = std::env::temp_dir().join(format!("crt-bad-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let m = shape("Block");
        let good = glb::write(&[Item { name: "A".into(), mesh: &m, scale: Vec3::ONE, at: Xf::ID, material: None }]);
        for cut in [10, 30, good.len() / 2, good.len() - 4] {
            let f = dir.join("c.glb");
            std::fs::write(&f, &good[..cut]).unwrap();
            assert!(read(&f).is_err(), "truncated at {cut}");
        }
        let esc = r#"{"asset":{"version":"2.0"},"buffers":[{"uri":"../../secreto.bin","byteLength":4}],"scenes":[{"nodes":[]}]}"#;
        let f = dir.join("e.gltf");
        std::fs::write(&f, esc).unwrap();
        assert!(read(&f).unwrap_err().contains("fuera de la carpeta"));
        assert!(beside(&dir, "C:/x.png").is_err() && beside(&dir, "%2e%2e/x.png").is_err() && beside(&dir, "tex/a%20b.png").is_ok());
        let f = dir.join("m.fbx");
        std::fs::write(&f, "x").unwrap();
        assert!(read(&f).unwrap_err().contains("Blender"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
