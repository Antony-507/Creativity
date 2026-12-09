//! Binary glTF and OBJ writers.

use crate::mesh::Mesh;
use crate::xf::{Vec3, Xf};
use serde_json::{json, Value as J};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Material {
    pub name: String,
    /// Linear RGBA.
    pub color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub double_sided: bool,
    pub blend: bool,
    /// PNG or JPEG files.
    pub color_map: Option<Vec<u8>>,
    pub normal_map: Option<Vec<u8>>,
    /// Roughness in G, metalness in B.
    pub rough_metal: Option<Vec<u8>>,
}

pub struct Item<'a> {
    pub name: String,
    pub mesh: &'a Mesh,
    /// Mesh units to studs.
    pub scale: Vec3,
    pub at: Xf,
    pub material: Option<Material>,
}

#[derive(Default)]
struct Out {
    bin: Vec<u8>,
    views: Vec<J>,
    accessors: Vec<J>,
    images: Vec<J>,
    textures: Vec<J>,
}

impl Out {
    fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        let mut v = json!({ "buffer": 0, "byteOffset": self.bin.len(), "byteLength": bytes.len() });
        if let Some(t) = target {
            v["target"] = t.into();
        }
        self.bin.extend_from_slice(bytes);
        self.views.push(v);
        self.views.len() - 1
    }

    fn floats<const N: usize>(&mut self, data: &[[f32; N]], bounds: bool) -> usize {
        let bytes: Vec<u8> = data.iter().flatten().flat_map(|f| f.to_le_bytes()).collect();
        let view = self.view(&bytes, Some(34962));
        let mut a = json!({ "bufferView": view, "componentType": 5126, "count": data.len(), "type": format!("VEC{N}") });
        if bounds {
            let f = |pick: fn(f32, f32) -> f32| -> Vec<f32> { (0..N).map(|i| data.iter().map(|d| d[i]).reduce(pick).unwrap_or(0.0)).collect() };
            a["min"] = json!(f(f32::min));
            a["max"] = json!(f(f32::max));
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }

    fn raw(&mut self, bytes: &[u8], count: usize, component: u32, kind: &str) -> usize {
        let view = self.view(bytes, None);
        self.accessors.push(json!({ "bufferView": view, "componentType": component, "count": count, "type": kind }));
        self.accessors.len() - 1
    }

    fn image(&mut self, bytes: &[u8]) -> usize {
        let mime = creativity_assets::detect_image(bytes).unwrap_or("image/png");
        let view = self.view(bytes, None);
        self.images.push(json!({ "bufferView": view, "mimeType": mime }));
        self.textures.push(json!({ "source": self.images.len() - 1, "sampler": 0 }));
        self.textures.len() - 1
    }
}

pub fn write(items: &[Item]) -> Vec<u8> {
    let mut o = Out::default();
    let (mut nodes, mut meshes, mut materials, mut skins) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut tops: Vec<usize> = Vec::new();
    for it in items {
        let m = it.mesh;
        let mut attrs = json!({ "POSITION": o.floats(&m.positions, true) });
        if m.normals.len() == m.positions.len() {
            attrs["NORMAL"] = o.floats(&m.normals, false).into();
        }
        if m.uvs.len() == m.positions.len() {
            attrs["TEXCOORD_0"] = o.floats(&m.uvs, false).into();
        }
        if let Some(s) = &m.skin {
            let bytes: Vec<u8> = s.joints.iter().flatten().flat_map(|j| j.to_le_bytes()).collect();
            attrs["JOINTS_0"] = o.raw(&bytes, s.joints.len(), 5123, "VEC4").into();
            attrs["WEIGHTS_0"] = o.floats(&s.weights, false).into();
        }
        let idx: Vec<u8> = m.triangles.iter().flatten().flat_map(|i| i.to_le_bytes()).collect();
        let view = o.view(&idx, Some(34963));
        o.accessors.push(json!({ "bufferView": view, "componentType": 5125, "count": m.triangles.len() * 3, "type": "SCALAR" }));
        let mut prim = json!({ "attributes": attrs, "indices": o.accessors.len() - 1 });
        if let Some(mat) = &it.material {
            let mut pbr = json!({ "baseColorFactor": mat.color, "metallicFactor": mat.metallic, "roughnessFactor": mat.roughness });
            let mut j = json!({ "name": mat.name, "doubleSided": mat.double_sided });
            if mat.blend {
                j["alphaMode"] = "BLEND".into();
            }
            if let Some(b) = &mat.color_map {
                pbr["baseColorTexture"] = json!({ "index": o.image(b) });
            }
            if let Some(b) = &mat.rough_metal {
                pbr["metallicRoughnessTexture"] = json!({ "index": o.image(b) });
            }
            if let Some(b) = &mat.normal_map {
                j["normalTexture"] = json!({ "index": o.image(b) });
            }
            j["pbrMetallicRoughness"] = pbr;
            materials.push(j);
            prim["material"] = (materials.len() - 1).into();
        }
        meshes.push(json!({ "name": it.name, "primitives": [prim] }));
        let me = nodes.len();
        tops.push(me);
        nodes.push(json!({
            "name": it.name, "mesh": meshes.len() - 1,
            "translation": it.at.p.to_array(), "rotation": it.at.q.to_array(), "scale": it.scale.to_array(),
        }));
        // ponytail: bones shared by several skins are written once per skin.
        if let Some(s) = &m.skin {
            let first = nodes.len();
            let place: Vec<Xf> = s.bones.iter().map(|b| it.at * Xf { p: b.bind.p * it.scale, q: b.bind.q }).collect();
            for (i, b) in s.bones.iter().enumerate() {
                let x = b.parent.map_or(Xf::ID, |p| place[p]).inv() * place[i];
                let kids: Vec<usize> = (0..s.bones.len()).filter(|k| s.bones[*k].parent == Some(i)).map(|k| first + k).collect();
                let mut j = json!({ "name": b.name, "translation": x.p.to_array(), "rotation": x.q.to_array() });
                if !kids.is_empty() {
                    j["children"] = json!(kids);
                }
                if b.parent.is_none() {
                    tops.push(first + i);
                }
                nodes.push(j);
            }
            let mesh = it.at.mat() * crate::xf::Mat4::from_scale(it.scale);
            let bytes: Vec<u8> = place.iter().flat_map(|x| (x.inv().mat() * mesh).to_cols_array()).flat_map(f32::to_le_bytes).collect();
            let ibm = o.raw(&bytes, place.len(), 5126, "MAT4");
            skins.push(json!({ "inverseBindMatrices": ibm, "joints": (first..first + place.len()).collect::<Vec<_>>() }));
            nodes[me]["skin"] = (skins.len() - 1).into();
        }
    }
    let mut root = json!({
        "asset": { "version": "2.0", "generator": "Creativity" },
        "scene": 0,
        "scenes": [{ "nodes": tops }],
        "nodes": nodes, "meshes": meshes, "accessors": o.accessors, "bufferViews": o.views,
        "buffers": [{ "byteLength": o.bin.len().next_multiple_of(4) }],
    });
    for (k, v) in [("materials", materials), ("images", o.images), ("textures", o.textures), ("skins", skins)] {
        if !v.is_empty() {
            root[k] = v.into();
        }
    }
    if root.get("textures").is_some() {
        root["samplers"] = json!([{ "wrapS": 10497, "wrapT": 10497 }]);
    }
    let mut text = serde_json::to_vec(&root).unwrap_or_default();
    text.resize(text.len().next_multiple_of(4), b' ');
    o.bin.resize(o.bin.len().next_multiple_of(4), 0);
    let mut out = Vec::with_capacity(28 + text.len() + o.bin.len());
    let u = |n: usize| (n as u32).to_le_bytes();
    out.extend(b"glTF");
    out.extend(u(2));
    out.extend(u(28 + text.len() + o.bin.len()));
    out.extend(u(text.len()));
    out.extend(b"JSON");
    out.extend(text);
    out.extend(u(o.bin.len()));
    out.extend(b"BIN\0");
    out.extend(o.bin);
    out
}

/// OBJ and MTL text. Maps are named, not embedded; rigs are not representable.
pub fn write_obj(items: &[Item], mtl_name: &str, maps: &BTreeMap<String, String>) -> (String, String) {
    use std::fmt::Write;
    let (mut s, mut mtl) = (format!("mtllib {mtl_name}\n"), String::new());
    let (mut v, mut t, mut n) = (1u32, 1u32, 1u32);
    for it in items {
        let m = it.mesh;
        let _ = writeln!(s, "o {}", it.name);
        for p in &m.positions {
            let w = it.at.point(Vec3::from(*p) * it.scale);
            let _ = writeln!(s, "v {} {} {}", w.x, w.y, w.z);
        }
        for u in &m.uvs {
            let _ = writeln!(s, "vt {} {}", u[0], 1.0 - u[1]);
        }
        for x in &m.normals {
            let w = it.at.q * (Vec3::from(*x) / it.scale).normalize_or_zero();
            let _ = writeln!(s, "vn {} {} {}", w.x, w.y, w.z);
        }
        if let Some(mat) = &it.material {
            let _ = writeln!(s, "usemtl {}", mat.name);
            let g = |c: f32| c.max(0.0).powf(1.0 / 2.2);
            let _ = writeln!(mtl, "newmtl {}\nKd {} {} {}\nd {}", mat.name, g(mat.color[0]), g(mat.color[1]), g(mat.color[2]), mat.color[3]);
            if let Some(f) = maps.get(&mat.name) {
                let _ = writeln!(mtl, "map_Kd {f}");
            }
        }
        for tri in &m.triangles {
            s.push('f');
            for i in tri {
                let _ = match (!m.uvs.is_empty(), !m.normals.is_empty()) {
                    (true, true) => write!(s, " {}/{}/{}", v + i, t + i, n + i),
                    (true, false) => write!(s, " {}/{}", v + i, t + i),
                    (false, true) => write!(s, " {}//{}", v + i, n + i),
                    (false, false) => write!(s, " {}", v + i),
                };
            }
            s.push('\n');
        }
        v += m.positions.len() as u32;
        t += m.uvs.len() as u32;
        n += m.normals.len() as u32;
    }
    (s, mtl)
}
