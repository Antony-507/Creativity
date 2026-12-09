//! Constraints: reaching, pointing and limits. They only turn joints, so what
//! they give is an ordinary pose that any channel can hold.

use crate::clip::{blend, Constraint};
use creativity_core::NodeId;
use creativity_scene::rig::{self, Joint, RigDocument};
use creativity_scene::xf::{EulerRot, Quat, Vec3, Xf};
use std::collections::BTreeMap;

type Pose = BTreeMap<NodeId, Xf>;

fn of(t: &Pose, j: &Joint) -> Xf {
    t.get(&j.id).copied().unwrap_or(Xf::ID)
}

/// Frame a joint turns about, in the world.
fn frame(pose: &Pose, t: &Pose, j: &Joint) -> Xf {
    pose[&j.part0] * Xf::from(j.c0) * of(t, j)
}

/// Turn a joint by a world rotation about its own pivot.
fn turn(pose: &Pose, t: &mut Pose, j: &Joint, by: Quat) {
    let at = frame(pose, t, j);
    let x = (pose[&j.part0] * Xf::from(j.c0)).inv() * Xf::new(at.p, by * at.q);
    t.insert(j.id.clone(), Xf { p: of(t, j).p, q: x.q });
}

/// Shortest rotation between two directions, `None` when there is no telling.
fn arc(a: Vec3, b: Vec3) -> Option<Quat> {
    Some(Quat::from_rotation_arc(a.try_normalize()?, b.try_normalize()?))
}

/// Some direction across another one.
fn across(d: Vec3, hint: Vec3) -> Vec3 {
    let d = d.normalize_or(Vec3::Y);
    (hint - d * hint.dot(d)).try_normalize().unwrap_or_else(|| d.any_orthonormal_vector())
}

/// Bend a chain so that the part of the target joint gets to the goal.
pub fn reach(r: &RigDocument, root: Xf, t: &mut Pose, c: &Constraint, chain: &[usize], goal: Xf, weight: f64) {
    let before = t.clone();
    let Some(end) = r.joints.iter().find(|j| j.id == c.target) else {
        return;
    };
    let joints: Vec<&Joint> = chain.iter().map(|i| &r.joints[*i]).collect();
    let pose = rig::pose(r, root, t);
    let want = Xf::new(goal.p, if c.orient { goal.q } else { pose[&end.part1].q });
    let c1 = Xf::from(end.c1);
    // The end turns about this point, which the chain has to bring there.
    let g = (want * c1).p;
    let tip = |pose: &Pose, t: &Pose| frame(pose, t, end).p;
    let pole = root.q * c.pole;
    let a = frame(&pose, t, joints[0]).p;
    let hinge = (joints.len() == 2).then(|| hinge(r, &joints, end, c.pole)).flatten();
    if joints.len() == 2 {
        two(r, root, t, &joints, &tip, g, hinge);
    } else {
        ccd(r, root, t, &joints, &tip, g, pole);
    }
    // The bend faces the pole.
    if let (Some(d), true) = ((g - a).try_normalize(), joints.len() > 1) {
        let pose = rig::pose(r, root, t);
        let flat = |v: Vec3| (v - d * v.dot(d)).try_normalize();
        let bend = match hinge {
            // Known even when the limb is straight, so it cannot flip there.
            Some(h) => (pose[&joints[1].part0].q * h).cross(d),
            None => joints[1..].iter().map(|j| frame(&pose, t, j).p - a).sum::<Vec3>(),
        };
        if let (Some(k), Some(p), true) = (flat(bend), flat(pole), pole.length() > 1e-4 && (bend - d * bend.dot(d)).length() > 1e-3) {
            turn(&pose, t, joints[0], Quat::from_axis_angle(d, d.dot(k.cross(p)).atan2(k.dot(p))));
        }
    }
    let pose = rig::pose(r, root, t);
    let base = pose[&end.part0] * Xf::from(end.c0);
    let q = (base.q.conjugate() * want.q * c1.q).normalize();
    t.insert(end.id.clone(), Xf { p: of(t, end).p, q });
    if weight < 1.0 {
        for j in joints.iter().chain([&end]) {
            let x = blend(of(&before, j), of(t, j), weight as f32);
            t.insert(j.id.clone(), x);
        }
    }
}

/// Axis a knee or an elbow turns about, on the part above it: the one that
/// bends the limb towards the pole from the rest pose.
fn hinge(r: &RigDocument, j: &[&Joint], end: &Joint, pole: Vec3) -> Option<Vec3> {
    let rest = rig::pose(r, Xf::ID, &Pose::new());
    let at = |j: &Joint| (rest[&j.part0] * Xf::from(j.c0)).p;
    let m = (at(end) - at(j[0])).try_normalize()?.cross(pole.try_normalize()?);
    (m.length() > 0.05).then(|| rest[&j[1].part0].q.conjugate() * m.normalize())
}

/// Two bones: exact.
fn two(r: &RigDocument, root: Xf, t: &mut Pose, j: &[&Joint], tip: &dyn Fn(&Pose, &Pose) -> Vec3, g: Vec3, hinge: Option<Vec3>) {
    let pose = rig::pose(r, root, t);
    let (a, b, e) = (frame(&pose, t, j[0]).p, frame(&pose, t, j[1]), tip(&pose, t));
    let (u, v) = (a - b.p, e - b.p);
    let (l1, l2) = (u.length(), v.length());
    if l1 < 1e-5 || l2 < 1e-5 {
        return;
    }
    let d = (g - a).length().clamp((l1 - l2).abs() + 1e-4, l1 + l2 - 1e-4);
    let want = ((l1 * l1 + l2 * l2 - d * d) / (2.0 * l1 * l2)).clamp(-1.0, 1.0).acos();
    let n = u.cross(v);
    let now = n.length().atan2(u.dot(v));
    let by = match hinge {
        // Straight first, then bent on its hinge: the same way always.
        Some(h) => {
            let straight = arc(v, -u).unwrap_or_default();
            Quat::from_axis_angle(across(u, pose[&j[1].part0].q * h), want - std::f32::consts::PI) * straight
        }
        // A straight limb has no plane to bend in but the joint's X.
        None => Quat::from_axis_angle(if n.length() > 1e-3 * l1 * l2 { n.normalize() } else { across(v, b.q * Vec3::X) }, want - now),
    };
    turn(&pose, t, j[1], by);
    let pose = rig::pose(r, root, t);
    if let Some(q) = arc(tip(&pose, t) - a, g - a) {
        turn(&pose, t, j[0], q);
    }
}

/// Any other length: one joint at a time, from the tip.
fn ccd(r: &RigDocument, root: Xf, t: &mut Pose, joints: &[&Joint], tip: &dyn Fn(&Pose, &Pose) -> Vec3, g: Vec3, pole: Vec3) {
    let pose = rig::pose(r, root, t);
    let a = frame(&pose, t, joints[0]).p;
    let v = tip(&pose, t) - a;
    let straight = joints[1..].iter().all(|j| (frame(&pose, t, j).p - a).cross(v).length() < 1e-3 * v.length_squared().max(1e-6));
    if joints.len() > 1 && straight && (g - a).length() < v.length() - 1e-3 {
        // In a line there is no way to shorten it.
        let axis = if pole.length() > 1e-4 { across(v, v.cross(pole)) } else { across(v, frame(&pose, t, joints[0]).q * Vec3::X) };
        for (i, j) in joints.iter().enumerate() {
            let pose = rig::pose(r, root, t);
            turn(&pose, t, j, Quat::from_axis_angle(axis, if i == 0 { 0.3 } else { -0.3 }));
        }
    }
    let mut last = Vec3::MAX;
    for _ in 0..200 {
        for j in joints.iter().rev() {
            let pose = rig::pose(r, root, t);
            let p = frame(&pose, t, j).p;
            if let Some(q) = arc(tip(&pose, t) - p, g - p) {
                turn(&pose, t, j, q);
            }
        }
        let pose = rig::pose(r, root, t);
        let e = tip(&pose, t);
        if e.distance(g) < 1e-4 || e.distance(last) < 1e-6 {
            break;
        }
        last = e;
    }
}

/// Turn the part of a joint so that its axis points at the goal.
pub fn aim(r: &RigDocument, root: Xf, t: &mut Pose, c: &Constraint, goal: Xf, weight: f64) {
    let Some(j) = r.joints.iter().find(|j| j.id == c.target) else {
        return;
    };
    let pose = rig::pose(r, root, t);
    let was = of(t, j);
    if let Some(q) = arc(pose[&j.part1].q * c.axis, goal.p - frame(&pose, t, j).p) {
        turn(&pose, t, j, q);
        let x = blend(was, of(t, j), weight as f32);
        t.insert(j.id.clone(), x);
    }
}

/// Degrees of a transform, clamped axis by axis.
pub fn limit(t: &mut Pose, c: &Constraint) {
    let Some(x) = t.get(&c.target).copied() else {
        return;
    };
    let (ry, rx, rz) = x.q.to_euler(EulerRot::YXZ);
    let e = Vec3::new(rx, ry, rz) * 180.0 / std::f32::consts::PI;
    let k = e.clamp(c.min, c.max);
    if k != e {
        let k = k * std::f32::consts::PI / 180.0;
        let x = blend(x, Xf { p: x.p, q: Quat::from_euler(EulerRot::YXZ, k.y, k.x, k.z) }, c.weight as f32);
        t.insert(c.target.clone(), x);
    }
}
