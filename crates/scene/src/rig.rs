//! The rig document (plan §7.4): read from the scene's Motor6D joints and bones, with
//! stable identities, rest pose and a structural fingerprint. Animation (5A)
//! poses it; nothing here interpolates.

use crate::scene::{parts, target, world};
use crate::xf::{Quat, Vec3, Xf};
use creativity_assets::sha256_hex;
use creativity_core::{CFrame, NodeId};
use creativity_document::Document;
use creativity_graphics::schema::cframe;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const SCHEMA: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Joint {
    /// Identity of the joint node; survives renames.
    pub id: NodeId,
    pub name: String,
    pub parent: Option<NodeId>,
    pub part0: NodeId,
    pub part1: NodeId,
    pub c0: CFrame,
    pub c1: CFrame,
    /// Part1 relative to Part0 at rest (Transform = identity).
    pub rest: CFrame,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RigDocument {
    pub schema: u32,
    pub units: String,
    pub axes: String,
    pub root: NodeId,
    /// Parents first.
    pub joints: Vec<Joint>,
    /// Same joints, hierarchy and rest pose give the same value. Moving the
    /// model, renaming or recoloring it does not change it.
    pub fingerprint: String,
}

/// `Part1 = Part0 * C0 * Transform * C1^-1`
pub fn part1(part0: Xf, c0: Xf, transform: Xf, c1: Xf) -> Xf {
    part0 * c0 * transform * c1.inv()
}

/// The transform that puts Part1 where it is.
pub fn transform_of(part0: Xf, c0: Xf, c1: Xf, part1: Xf) -> Xf {
    c0.inv() * part0.inv() * part1 * c1
}

/// Parts hung from each part by motors or bones, as (part0, part1, joint). A
/// bone is its own joint: it turns at its place in what it hangs from.
fn edges(doc: &Document, root: &NodeId) -> Vec<(NodeId, NodeId, NodeId)> {
    let mut out = Vec::new();
    for j in doc.subtree(root).into_iter().map(|i| &doc.nodes[&i]).filter(|n| n.class == "Motor6D") {
        if let (Some(a), Some(b)) = (target(doc, j, "Part0"), target(doc, j, "Part1")) {
            out.push((a, b, j.id.clone()));
        }
    }
    for b in doc.subtree(root).into_iter().map(|i| &doc.nodes[&i]).filter(|n| n.class == "Bone") {
        if let Some(p) = &b.parent {
            out.push((p.clone(), b.id.clone(), b.id.clone()));
        }
    }
    out
}

/// Whether a motor from `p0` to `p1` would hang a part from itself, or from two.
pub fn would_cycle(doc: &Document, p0: &NodeId, p1: &NodeId) -> bool {
    let up: BTreeMap<NodeId, NodeId> = doc.roots.iter().flat_map(|r| edges(doc, r)).map(|(a, b, _)| (b, a)).collect();
    if up.contains_key(p1) {
        return true;
    }
    let mut cur = Some(p0.clone());
    let mut left = up.len() + 1;
    while let Some(c) = cur {
        if &c == p1 || left == 0 {
            return true;
        }
        left -= 1;
        cur = up.get(&c).cloned();
    }
    false
}

pub fn read(doc: &Document, model: &NodeId) -> Result<RigDocument, String> {
    let inside: BTreeSet<NodeId> = parts(doc, model).into_iter().chain(doc.subtree(model).into_iter().filter(|i| doc.nodes[i].class == "Bone")).collect();
    let mut e = edges(doc, model);
    if e.is_empty() {
        return Err("el modelo no tiene Motor6D ni huesos".into());
    }
    let name = |i: &NodeId| doc.get(i).map_or("?", |n| n.name.as_str()).to_string();
    if let Some((_, b, _)) = e.iter().find(|(a, b, _)| !inside.contains(a) || !inside.contains(b)) {
        return Err(format!("el motor de {} une piezas de fuera del modelo", name(b)));
    }
    let mut parent_of: BTreeMap<&NodeId, &NodeId> = BTreeMap::new();
    for (_, b, j) in &e {
        if parent_of.insert(b, j).is_some() {
            return Err(format!("{} cuelga de dos motores", name(b)));
        }
    }
    let heads: BTreeSet<NodeId> = e.iter().map(|(a, ..)| a.clone()).filter(|a| !parent_of.contains_key(a)).collect();
    let [root] = heads.iter().collect::<Vec<_>>()[..] else {
        return Err(if heads.is_empty() { "los motores forman un ciclo".into() } else { format!("hay {} raíces: {}", heads.len(), heads.iter().map(&name).collect::<Vec<_>>().join(", ")) });
    };
    let root = root.clone();
    // Order by structure, not by how the document was built.
    e.sort_by_key(|(_, b, j)| (name(b), j.clone()));
    let mut joints: Vec<Joint> = Vec::new();
    let mut todo = vec![root.clone()];
    while let Some(p) = todo.pop() {
        for (a, b, j) in e.iter().filter(|(a, ..)| a == &p) {
            let n = &doc.nodes[j];
            let (c0, c1) = if n.class == "Bone" { (cframe(n, "CFrame"), CFrame::default()) } else { (cframe(n, "C0"), cframe(n, "C1")) };
            let parent = joints.iter().find(|x| &x.part1 == a).map(|x| x.id.clone());
            joints.push(Joint { id: j.clone(), name: n.name.clone(), parent, part0: a.clone(), part1: b.clone(), c0, c1, rest: part1(Xf::ID, c0.into(), Xf::ID, c1.into()).into() });
            todo.push(b.clone());
        }
    }
    if joints.len() != e.len() {
        return Err("los motores forman un ciclo".into());
    }
    let fingerprint = fingerprint(&joints);
    Ok(RigDocument { schema: SCHEMA, units: "studs".into(), axes: "Y arriba, -Z al frente".into(), root, joints, fingerprint })
}

fn fingerprint(joints: &[Joint]) -> String {
    let mut s = String::new();
    for j in joints {
        let r = |c: CFrame| [c.x, c.y, c.z, c.qx, c.qy, c.qz, c.qw].map(|v| (v * 1000.0).round() as i64);
        s += &format!("{}<{:?}:{:?}:{:?};", j.id, j.parent.as_ref().map(NodeId::as_str), r(j.c0), r(j.c1));
    }
    sha256_hex(s.as_bytes())[..16].into()
}

/// World transform of every part for a pose (joint → Transform).
pub fn pose(rig: &RigDocument, root: Xf, transforms: &BTreeMap<NodeId, Xf>) -> BTreeMap<NodeId, Xf> {
    let mut out = BTreeMap::from([(rig.root.clone(), root)]);
    for j in &rig.joints {
        let t = transforms.get(&j.id).copied().unwrap_or(Xf::ID);
        let x = part1(out[&j.part0], j.c0.into(), t, j.c1.into());
        out.insert(j.part1.clone(), x);
    }
    out
}

/// Joints whose parts are not where the rest pose says, and how far.
pub fn off_rest(doc: &Document, rig: &RigDocument) -> Vec<(NodeId, f32)> {
    rig.joints
        .iter()
        .filter_map(|j| {
            let rest = world(doc, &j.part0) * Xf::from(j.rest);
            let is = world(doc, &j.part1);
            let d = rest.p.distance(is.p) + rest.q.angle_between(is.q);
            (d > 0.01).then(|| (j.id.clone(), d))
        })
        .collect()
}

/// Shortest-path interpolation, so a joint never spins the long way round.
pub fn mix(a: Xf, b: Xf, t: f32) -> Xf {
    Xf::new(Vec3::lerp(a.p, b.p, t), Quat::slerp(a.q, b.q, t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops;
    use crate::scene::testing::*;
    use creativity_core::Value;
    use creativity_document::Node;

    /// Shoulder off-center and turned, elbow with both offsets: nothing is
    /// symmetric, so a swapped or inverted C0/C1 cannot pass.
    fn arm() -> (Document, NodeId, [NodeId; 3], [NodeId; 2]) {
        let mut d = doc();
        let m = add(&mut d, None, at(Node::new("Model", "Brazo"), 3.0, 1.0, -2.0));
        let torso = add(&mut d, Some(&m), at(Node::new("Part", "Torso"), 0.0, 5.0, 0.0));
        let upper = add(&mut d, Some(&m), at(Node::new("Part", "Brazo"), 1.5, 5.2, 0.1));
        let hand = add(&mut d, Some(&m), at(Node::new("Part", "Mano"), 1.5, 3.4, 0.3));
        let mut j = |p0: &NodeId, p1: &NodeId, c1: Xf| {
            let c0 = world(&d, p0).inv() * world(&d, p1) * c1;
            let n = Node::new("Motor6D", "J").prop("Part0", Value::Ref(p0.clone())).prop("Part1", Value::Ref(p1.clone())).prop("C0", ops::cf(c0)).prop("C1", ops::cf(c1));
            add(&mut d, Some(p0), n)
        };
        let a = j(&torso, &upper, Xf::new(Vec3::new(-0.4, 0.8, 0.2), Quat::from_euler(glam::EulerRot::YXZ, 0.5, -0.3, 1.2)));
        let b = j(&upper, &hand, Xf::new(Vec3::new(0.1, 0.9, -0.3), Quat::from_rotation_x(-1.0)));
        (d, m, [torso, upper, hand], [a, b])
    }

    #[test]
    fn motor_relation_holds_on_an_asymmetric_rig() {
        let (d, m, [torso, upper, hand], [a, b]) = arm();
        let r = read(&d, &m).unwrap();
        assert_eq!(r.root, torso);
        assert_eq!(r.joints[1].parent, Some(a.clone()));
        let rest = pose(&r, world(&d, &torso), &BTreeMap::new());
        for p in [&upper, &hand] {
            assert!(rest[p].p.abs_diff_eq(world(&d, p).p, 1e-4) && rest[p].q.angle_between(world(&d, p).q) < 1e-3);
        }
        assert!(off_rest(&d, &r).is_empty());
        // The joint's frame stays fixed on both parts: turning about it moves
        // Part1 around that point, and the transform can be read back.
        let t = Xf::new(Vec3::ZERO, Quat::from_euler(glam::EulerRot::YXZ, 0.9, 0.2, -0.6));
        let posed = pose(&r, world(&d, &torso), &BTreeMap::from([(a.clone(), t)]));
        let j = &r.joints[0];
        let (c0, c1) = (Xf::from(j.c0), Xf::from(j.c1));
        assert!((posed[&torso] * c0).p.abs_diff_eq((posed[&upper] * c1).p, 1e-4));
        let back = transform_of(posed[&torso], c0, c1, posed[&upper]);
        assert!(back.q.angle_between(t.q) < 1e-3 && back.p.length() < 1e-4);
        // Children follow rigidly.
        let rel = |x: &BTreeMap<NodeId, Xf>| x[&upper].inv() * x[&hand];
        assert!(rel(&rest).p.abs_diff_eq(rel(&posed).p, 1e-4));
        let _ = b;
        let half = mix(Xf::ID, Xf::new(Vec3::X, Quat::from_rotation_y(3.0)), 0.5);
        assert!((half.q.angle_between(Quat::IDENTITY) - 1.5).abs() < 1e-3);
    }

    #[test]
    fn bones_are_joints_with_their_bind_pose() {
        let mut d = doc();
        let m = add(&mut d, None, at(Node::new("Model", "Bicho"), 3.0, 1.0, -2.0));
        let torso = add(&mut d, Some(&m), Node::new("Part", "Raiz"));
        let body = add(&mut d, Some(&m), at(Node::new("MeshPart", "Cuerpo"), 0.0, 2.0, 0.0));
        let j = Node::new("Motor6D", "J").prop("Part0", Value::Ref(torso.clone())).prop("Part1", Value::Ref(body.clone())).prop("C0", ops::cf(Xf::at(Vec3::Y * 2.0)));
        add(&mut d, Some(&torso), j);
        // Off to one side and turned: nothing is symmetric.
        let x = [Xf::new(Vec3::new(0.5, 0.2, 0.0), Quat::from_rotation_z(0.6)), Xf::new(Vec3::new(0.1, 1.0, -0.3), Quat::from_rotation_x(-0.8))];
        let a = add(&mut d, Some(&body), Node::new("Bone", "Hombro").prop("CFrame", ops::cf(x[0])));
        let b = add(&mut d, Some(&a), Node::new("Bone", "Codo").prop("CFrame", ops::cf(x[1])));
        let r = read(&d, &m).unwrap();
        assert!(off_rest(&d, &r).is_empty());
        assert_eq!((r.joints.len(), r.root.clone()), (3, torso.clone()));
        let t = Xf::new(Vec3::ZERO, Quat::from_euler(glam::EulerRot::YXZ, 0.9, 0.2, -0.6));
        let p = pose(&r, world(&d, &torso), &BTreeMap::from([(a.clone(), t)]));
        // What Studio calls TransformedWorldCFrame.
        let want = world(&d, &body) * x[0] * t;
        assert!(p[&a].p.abs_diff_eq(want.p, 1e-4) && p[&a].q.angle_between(want.q) < 1e-3);
        assert!(p[&b].p.abs_diff_eq((want * x[1]).p, 1e-4));
        assert!(crate::scene::check(&d).is_empty(), "{:?}", crate::scene::check(&d));
        let f = r.fingerprint;
        d.set_property(&b, "CFrame", Some(ops::cf(Xf::ID))).unwrap();
        assert!(read(&d, &m).unwrap().fingerprint != f);
    }

    #[test]
    fn fingerprint_is_structural_and_bad_rigs_are_refused() {
        let (mut d, m, [torso, upper, hand], [a, _]) = arm();
        let f = read(&d, &m).unwrap().fingerprint;
        for c in ops::translate(&d, std::slice::from_ref(&m), Vec3::ONE) {
            c.apply(&mut d).unwrap();
        }
        d.get_mut(&upper).unwrap().name = "Otro".into();
        assert_eq!(read(&d, &m).unwrap().fingerprint, f);
        assert!(would_cycle(&d, &hand, &torso) && would_cycle(&d, &torso, &hand));
        assert!(ops::joint(&d, "Motor6D", &hand, &torso).is_err());
        let mut bad = d.clone();
        bad.set_property(&a, "Part0", Some(Value::Ref(hand.clone()))).unwrap();
        assert!(read(&bad, &m).unwrap_err().contains("ciclo"));
        d.set_property(&a, "C1", Some(ops::cf(Xf::at(Vec3::X)))).unwrap();
        let r = read(&d, &m).unwrap();
        assert!(r.fingerprint != f && off_rest(&d, &r).len() == 1);
        let j = serde_json::to_string(&r).unwrap();
        assert_eq!(serde_json::from_str::<RigDocument>(&j).unwrap(), r);
    }
}
