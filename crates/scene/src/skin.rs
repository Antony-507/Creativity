//! Skins: which bones move each vertex. Bones are found by name, like Roblox
//! does, and the pose comes from where they are in the document.

use crate::mesh::Mesh;
use crate::scene::{ancestors, world};
use crate::xf::{Vec3, Xf};
use creativity_core::NodeId;
use creativity_document::Document;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    /// Where the bone was when the skin was made, in the mesh's own units.
    pub bind: Xf,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Skin {
    /// Parents first.
    pub bones: Vec<Bone>,
    /// One per vertex.
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
}

impl Skin {
    /// Indices within reach, weights that add up to one.
    pub fn clean(&mut self) -> Result<(), String> {
        if self.joints.len() != self.weights.len() || self.bones.is_empty() {
            return Err("la piel no tiene un peso por vértice".into());
        }
        for (j, w) in self.joints.iter_mut().zip(&mut self.weights) {
            if j.iter().zip(w.iter()).any(|(j, w)| *w != 0.0 && *j as usize >= self.bones.len()) {
                return Err("la piel usa un hueso que no existe".into());
            }
            let sum: f32 = w.iter().sum();
            if !sum.is_finite() || w.iter().any(|w| *w < 0.0) {
                return Err("la piel tiene pesos no válidos".into());
            }
            for k in 0..4 {
                w[k] = match sum > 1e-6 {
                    true => w[k] / sum,
                    false => f32::from(k == 0),
                };
                if w[k] == 0.0 || j[k] as usize >= self.bones.len() {
                    j[k] = 0;
                }
            }
        }
        Ok(())
    }
}

/// The bones of a skin in the document: those of the nearest model that has any.
pub fn bones(doc: &Document, part: &NodeId, skin: &Skin) -> BTreeMap<usize, NodeId> {
    for up in std::iter::once(part.clone()).chain(ancestors(doc, part)) {
        let by: BTreeMap<&str, NodeId> = doc.subtree(&up).into_iter().filter(|i| doc.nodes[i].class == "Bone").map(|i| (doc.nodes[&i].name.as_str(), i)).collect();
        let found: BTreeMap<usize, NodeId> = skin.bones.iter().enumerate().filter_map(|(k, b)| Some((k, by.get(b.name.as_str())?.clone()))).collect();
        if !found.is_empty() {
            return found;
        }
    }
    BTreeMap::new()
}

fn studs(x: Xf, k: Vec3) -> Xf {
    Xf { p: x.p * k, q: x.q }
}

/// The mesh bent by its bones, in studs and in the part's space.
pub fn deform(doc: &Document, part: &NodeId, m: &Mesh, k: Vec3) -> Option<Mesh> {
    let s = m.skin.as_ref()?;
    let by = bones(doc, part, s);
    let inv = world(doc, part).inv();
    let moves: Vec<Xf> = s.bones.iter().enumerate().map(|(i, b)| by.get(&i).map_or(Xf::ID, |id| inv * world(doc, id) * studs(b.bind, k).inv())).collect();
    let mut out = m.clone();
    out.skin = None;
    let n = Vec3::ONE / k.abs().max(Vec3::splat(1e-6));
    for (i, (j, w)) in s.joints.iter().zip(&s.weights).enumerate() {
        let sum = |f: &dyn Fn(Xf) -> Vec3| (0..4).filter(|c| w[*c] > 0.0).map(|c| f(moves[j[c] as usize]) * w[c]).sum::<Vec3>();
        let p = Vec3::from(m.positions[i]) * k;
        out.positions[i] = sum(&|x| x.point(p)).to_array();
        if let Some(v) = m.normals.get(i) {
            let v = (Vec3::from(*v) * n).normalize_or_zero();
            out.normals[i] = sum(&|x| x.q * v).normalize_or(v).to_array();
        }
    }
    Some(out)
}

/// What is wrong between a skin and the bones of its model.
pub fn problems(doc: &Document, part: &NodeId, m: &Mesh, k: Vec3) -> Vec<String> {
    let Some(s) = &m.skin else { return Vec::new() };
    let by = bones(doc, part, s);
    let inv = world(doc, part).inv();
    let mut out = Vec::new();
    for (i, b) in s.bones.iter().enumerate() {
        match by.get(&i) {
            None => out.push(format!("falta el hueso «{}»", b.name)),
            Some(id) => {
                let (is, was) = (inv * world(doc, id), studs(b.bind, k));
                if is.p.distance(was.p) > 0.02 || is.q.angle_between(was.q) > 0.02 {
                    out.push(format!("el hueso «{}» no está en la pose con la que se hizo la piel", b.name));
                }
            }
        }
    }
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::glb::{self, Item};
    use crate::import::{read, read_mesh};
    use crate::scene::testing::{add, at, doc, size};
    use crate::xf::Quat;
    use creativity_document::Node;
    use std::f32::consts::FRAC_PI_2;

    /// A bar of four rings along Y whose two bones meet in the middle. The
    /// second one is turned, so a bind pose that is dropped shows.
    pub fn bar() -> Mesh {
        let mut m = Mesh::default();
        let (mut joints, mut weights) = (Vec::new(), Vec::new());
        for (r, y) in [-2.0f32, -0.5, 0.5, 2.0].into_iter().enumerate() {
            for (x, z) in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
                m.positions.push([x, y, z]);
                joints.push([u16::from(r > 1), 0, 0, 0]);
                weights.push([1.0, 0.0, 0.0, 0.0]);
            }
        }
        for r in 0..3u32 {
            for k in 0..4u32 {
                let (a, b) = (r * 4 + k, r * 4 + (k + 1) % 4);
                m.triangles.extend([[a, a + 4, b], [b, a + 4, b + 4]]);
            }
        }
        let bone = |name: &str, parent, y, q| Bone { name: name.into(), parent, bind: Xf::new(Vec3::new(0.0, y, 0.0), q) };
        m.skin = Some(Skin { bones: vec![bone("Base", None, -2.0, Quat::IDENTITY), bone("Punta", Some(0), 0.0, Quat::from_rotation_y(0.7))], joints, weights });
        m
    }

    #[test]
    fn a_bone_bends_only_its_vertices_at_any_size() {
        let m = bar();
        let mut d = doc();
        let k = Vec3::splat(2.0);
        let p = add(&mut d, None, size(at(Node::new("MeshPart", "Cuerpo"), 3.0, 4.0, 5.0), 2.0, 8.0, 2.0));
        let b0 = add(&mut d, Some(&p), at(Node::new("Bone", "Base"), 0.0, -4.0, 0.0));
        let x1 = Xf::new(Vec3::new(0.0, 4.0, 0.0), Quat::from_rotation_y(0.7));
        let b1 = add(&mut d, Some(&b0), Node::new("Bone", "Punta").prop("CFrame", crate::ops::cf(x1)));
        assert!(problems(&d, &p, &m, k).is_empty(), "{:?}", problems(&d, &p, &m, k));
        let rest = deform(&d, &p, &m, k).unwrap();
        assert!(rest.positions.iter().zip(&m.positions).all(|(a, b)| Vec3::from(*a).abs_diff_eq(Vec3::from(*b) * k, 1e-4)));
        // Turned a quarter about the world's Z at the joint.
        let turn = Xf { p: Vec3::ZERO, q: x1.q.conjugate() * Quat::from_rotation_z(FRAC_PI_2) * x1.q };
        d.get_mut(&b1).unwrap().properties.insert("CFrame".into(), creativity_core::Value::CFrame((x1 * turn).into()));
        let bent = deform(&d, &p, &m, k).unwrap();
        assert!(Vec3::from(bent.positions[0]).abs_diff_eq(Vec3::new(-1.0, -4.0, -1.0), 1e-4));
        assert!(Vec3::from(bent.positions[12]).abs_diff_eq(Vec3::new(-4.0, -1.0, -1.0), 1e-3), "{:?}", bent.positions[12]);
        assert!(problems(&d, &p, &m, k)[0].contains("Punta"));
    }

    #[test]
    fn skins_travel_in_files() {
        let m = bar();
        let bytes = glb::write(&[Item { name: "Cuerpo".into(), mesh: &m, scale: Vec3::ONE, at: Xf::ID, material: None }]);
        let back = read_mesh(&bytes).unwrap();
        let (a, b) = (m.skin.as_ref().unwrap(), back.skin.as_ref().unwrap());
        assert!(a.joints == b.joints && a.weights == b.weights);
        for (x, y) in a.bones.iter().zip(&b.bones) {
            assert!(x.name == y.name && x.parent == y.parent && x.bind.p.abs_diff_eq(y.bind.p, 1e-5) && x.bind.q.angle_between(y.bind.q) < 1e-3, "{x:?} {y:?}");
        }
        // Scaled and placed: the skin decides where the vertices are, not the node.
        let file = std::env::temp_dir().join(format!("crt-skin-{}.glb", uuid::Uuid::new_v4()));
        let at = Xf::new(Vec3::new(1.0, 2.0, 3.0), Quat::from_rotation_x(0.4));
        std::fs::write(&file, glb::write(&[Item { name: "Cuerpo".into(), mesh: &m, scale: Vec3::new(1.0, 2.0, 1.0), at, material: None }])).unwrap();
        let got = read(&file).unwrap();
        std::fs::remove_file(&file).ok();
        let n = got.nodes.iter().find(|n| !n.pieces.is_empty()).unwrap();
        let p = &n.pieces[0].0;
        assert!(p.positions.iter().zip(&m.positions).all(|(a, b)| Vec3::from(*a).abs_diff_eq(at.point(Vec3::from(*b) * Vec3::new(1.0, 2.0, 1.0)), 1e-4)));
        assert!(p.skin.as_ref().unwrap().bones[1].bind.p.abs_diff_eq(at.point(Vec3::ZERO), 1e-4));
        assert_eq!(got.nodes.iter().filter(|n| n.bone).count(), 2);
    }

    #[test]
    fn bad_skins_are_refused() {
        let mut s = bar().skin.unwrap();
        s.weights[0] = [2.0, 2.0, 0.0, 0.0];
        s.clean().unwrap();
        assert_eq!(s.weights[0], [0.5, 0.5, 0.0, 0.0]);
        s.joints[0] = [9, 0, 0, 0];
        assert!(s.clone().clean().is_err());
        s.joints.pop();
        assert!(s.clean().is_err());
    }
}
