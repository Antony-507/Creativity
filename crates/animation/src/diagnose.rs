//! What a clip does wrong against the world: feet that slide, parts that go
//! into the floor or into things, limbs that cannot reach, joints the bake
//! cannot follow. Everything is measured, and says where and how much.

use crate::clip::{Bound, Rule};
use crate::ease::Ease;
use crate::{export, mix, ops, retarget};
use creativity_commands::Command;
use creativity_core::NodeId;
use creativity_document::Document;
use creativity_graphics::schema::{flag, num, vec3};
use creativity_roblox::is_base_part;
use creativity_scene::scene::{parts, world};
use creativity_scene::xf::{v3, Vec3, Xf};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// Closer to the floor than this is touching it.
const TOUCH: f32 = 0.06;
/// Less than this is not worth saying.
const MIN_SLIDE: f32 = 0.1;
const MIN_DEPTH: f32 = 0.06;
const MIN_REACH: f32 = 0.05;
const MAX_SAMPLES: f64 = 4_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Kind {
    Slide,
    Floor,
    Inside,
    Reach,
    Bake,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Slide => "Deslizamiento",
            Kind::Floor => "Suelo",
            Kind::Inside => "Penetración",
            Kind::Reach => "Alcance",
            Kind::Bake => "Horneado",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Found {
    pub kind: Kind,
    /// Joint, or constraint when it is about reaching.
    pub id: NodeId,
    pub part: String,
    pub from: f64,
    pub to: f64,
    /// Studs, or degrees for the bake.
    pub amount: f32,
    pub message: String,
    /// Whether [`fix`] can do something.
    pub fixable: bool,
}

/// A stretch in which a part rests on the floor.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Contact {
    pub joint: NodeId,
    pub part: String,
    pub from: f64,
    pub to: f64,
    /// Studs it moved along the floor meanwhile.
    pub slide: f32,
}

fn corners(x: Xf, size: Vec3) -> [Vec3; 8] {
    std::array::from_fn(|k| x.point(size / 2.0 * Vec3::new(if k & 1 > 0 { 1. } else { -1. }, if k & 2 > 0 { 1. } else { -1. }, if k & 4 > 0 { 1. } else { -1. })))
}

fn solid(scene: &Document, id: &NodeId) -> Option<Vec3> {
    scene.get(id).filter(|n| is_base_part(&n.class)).map(|n| v3(vec3(n, "Size")))
}

/// Points of a link that can touch the floor, and how high the floor is for
/// them: a bone is a point that rests above it.
fn feet(b: &Bound) -> Vec<(NodeId, Vec<Vec3>)> {
    let roles = retarget::roles(b.scene, &b.rig);
    let of = |names: &[&str]| -> Vec<NodeId> { roles.iter().filter(|r| names.contains(&r.0 .0)).map(|r| r.1.clone()).collect() };
    let mut ids = of(&["foot", "toes"]);
    if ids.is_empty() {
        // Legs of one piece.
        ids = of(&["upperleg"]);
    }
    let rest = creativity_scene::rig::pose(&b.rig, Xf::ID, &BTreeMap::new());
    let low = floor(b) - b.root_at_rest().p.y;
    ids.into_iter()
        .filter_map(|id| {
            let link = &b.joint(&id)?.part1;
            let points = match solid(b.scene, link) {
                Some(s) => corners(Xf::ID, s).to_vec(),
                // Under the bone, where it stands at rest.
                None => vec![rest[link].inv().point(Vec3 { y: low, ..rest[link].p })],
            };
            Some((id, points))
        })
        .collect()
}

/// Height of the floor: where the rig stands at rest.
pub fn floor(b: &Bound) -> f32 {
    let mut low = f32::MAX;
    for id in std::iter::once(&b.rig.root).chain(b.rig.joints.iter().map(|j| &j.part1)) {
        if let Some(s) = solid(b.scene, id) {
            low = corners(world(b.scene, id), s).iter().map(|p| p.y).fold(low, f32::min);
        }
    }
    if low == f32::MAX {
        world(b.scene, &b.rig.root).p.y
    } else {
        low
    }
}

fn frames(b: &Bound) -> Vec<f64> {
    let step = (b.clip.length / MAX_SAMPLES).max(1.0);
    let n = (b.clip.length / step).floor() as usize;
    let mut f: Vec<f64> = (0..=n).map(|i| i as f64 * step).collect();
    if f.last().is_some_and(|l| b.clip.length - l > 1e-6) {
        f.push(b.clip.length);
    }
    f
}

pub fn contacts(b: &Bound) -> Vec<Contact> {
    let ground = floor(b);
    let when = frames(b);
    let poses: Vec<BTreeMap<NodeId, Xf>> = when.iter().map(|f| b.pose(*f)).collect();
    let mut out = Vec::new();
    for (id, points) in feet(b) {
        let j = b.joint(&id).expect("just listed");
        let name = b.part_name(j);
        let at: Vec<Vec<Vec3>> = poses.iter().map(|p| points.iter().map(|v| p[&j.part1].point(*v)).collect()).collect();
        let down = |i: usize, k: usize| at[i][k].y < ground + TOUCH;
        let mut open: Option<Contact> = None;
        for i in 0..when.len() {
            if !(0..points.len()).any(|k| down(i, k)) {
                out.extend(open.take());
                continue;
            }
            let c = open.get_or_insert_with(|| Contact { joint: id.clone(), part: name.clone(), from: when[i], to: when[i], slide: 0.0 });
            c.to = when[i];
            if i > 0 {
                // A foot that rolls leaves some point where it was.
                let moved = (0..points.len()).filter(|k| down(i, *k) && down(i - 1, *k)).map(|k| (at[i][k] - at[i - 1][k]).with_y(0.0).length()).reduce(f32::min);
                c.slide += moved.filter(|_| c.from < when[i]).unwrap_or(0.0);
            }
        }
        out.extend(open);
    }
    out.retain(|c| c.to - c.from > 0.5);
    out
}

/// How far two boxes go into each other, and nothing when they do not.
fn overlap(a: Xf, sa: Vec3, b: Xf, sb: Vec3) -> Option<f32> {
    let (x, y) = ([a.q * Vec3::X, a.q * Vec3::Y, a.q * Vec3::Z], [b.q * Vec3::X, b.q * Vec3::Y, b.q * Vec3::Z]);
    let mut axes: Vec<Vec3> = x.iter().chain(&y).copied().collect();
    axes.extend(x.iter().flat_map(|u| y.iter().filter_map(move |v| u.cross(*v).try_normalize())));
    let d = b.p - a.p;
    let mut depth = f32::MAX;
    for n in axes {
        let r = |q: &[Vec3; 3], s: Vec3| (0..3).map(|i| q[i].dot(n).abs() * s[i] / 2.0).sum::<f32>();
        let k = r(&x, sa) + r(&y, sb) - d.dot(n).abs();
        if k <= 0.0 {
            return None;
        }
        depth = depth.min(k);
    }
    Some(depth)
}

/// Stretches of frames in which something is over a limit, with the worst.
fn runs(when: &[f64], v: &[f32], min: f32) -> Vec<(f64, f64, f32)> {
    let mut out: Vec<(f64, f64, f32)> = Vec::new();
    let mut open = false;
    for (f, x) in when.iter().zip(v) {
        if *x < min {
            open = false;
        } else if open {
            let l = out.last_mut().expect("open");
            (l.1, l.2) = (*f, l.2.max(*x));
        } else {
            out.push((*f, *f, *x));
            open = true;
        }
    }
    out
}

pub fn diagnose(doc: &Document, b: &Bound) -> Vec<Found> {
    let mut out = Vec::new();
    let in_place = !b.clip.controlled;
    for c in contacts(b) {
        if c.slide < MIN_SLIDE {
            continue;
        }
        let message = if in_place {
            let speed = c.slide as f64 / ((c.to - c.from) / b.clip.fps).max(1e-6);
            format!("{} recorre {:.2} studs apoyado: el clip es en el sitio y encaja a {speed:.1} studs/s", c.part, c.slide)
        } else {
            format!("{} se desliza {:.2} studs mientras apoya", c.part, c.slide)
        };
        out.push(Found { kind: Kind::Slide, id: c.joint, part: c.part, from: c.from, to: c.to, amount: c.slide, message, fixable: !in_place });
    }

    let ground = floor(b);
    let when = frames(b);
    let poses: Vec<BTreeMap<NodeId, Xf>> = when.iter().map(|f| b.pose(*f)).collect();
    let mine: BTreeSet<NodeId> = std::iter::once(&b.clip.rig).chain(b.clip.actors.iter().map(|a| &a.rig)).flat_map(|m| parts(b.scene, m)).collect();
    let things: Vec<(NodeId, Vec3)> = b
        .scene
        .nodes
        .values()
        .filter(|n| is_base_part(&n.class) && !mine.contains(&n.id) && flag(n, "CanCollide") && creativity_scene::ops::visible(b.scene, &n.id))
        .map(|n| (n.id.clone(), v3(vec3(n, "Size"))))
        .collect();
    // Boxes of things that stay put.
    let still: Vec<Xf> = things.iter().map(|t| world(b.scene, &t.0)).collect();
    let props = b.clip.tracks.iter().any(|t| t.kind == crate::clip::Kind::Prop && t.enabled);
    let moved: Vec<Vec<Xf>> = if props && !things.is_empty() {
        when.iter()
            .map(|f| {
                let d = b.scene_at(*f);
                things.iter().map(|t| world(&d, &t.0)).collect()
            })
            .collect()
    } else {
        Vec::new()
    };
    let rest = creativity_scene::rig::pose(&b.rig, b.root_at_rest(), &BTreeMap::new());
    for j in &b.rig.joints {
        let Some(size) = solid(b.scene, &j.part1) else {
            continue;
        };
        if num(&b.scene.nodes[&j.part1], "Transparency") >= 1.0 {
            continue;
        }
        let part = b.part_name(j);
        let sunk: Vec<f32> = poses.iter().map(|p| ground - corners(p[&j.part1], size).iter().map(|c| c.y).fold(f32::MAX, f32::min)).collect();
        for (from, to, amount) in runs(&when, &sunk, MIN_DEPTH) {
            out.push(Found { kind: Kind::Floor, id: j.id.clone(), part: part.clone(), from, to, amount, message: format!("{part} se hunde {amount:.2} studs en el suelo"), fixable: false });
        }
        for (k, (thing, s)) in things.iter().enumerate() {
            // What it already touches at rest is how it was made.
            if overlap(rest[&j.part1], size, still[k], *s).is_some() {
                continue;
            }
            let reach = (size.length() + s.length()) / 2.0;
            let v: Vec<f32> = poses
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let (x, y) = (p[&j.part1], moved.get(i).map_or(still[k], |m| m[k]));
                    if x.p.distance(y.p) > reach {
                        return 0.0;
                    }
                    overlap(x, size, y, *s).unwrap_or(0.0)
                })
                .collect();
            for (from, to, amount) in runs(&when, &v, MIN_DEPTH) {
                let other = b.scene.get(thing).map_or("", |n| n.name.as_str());
                out.push(Found { kind: Kind::Inside, id: j.id.clone(), part: part.clone(), from, to, amount, message: format!("{part} entra {amount:.2} studs en «{other}» (cajas, aproximado)"), fixable: false });
            }
        }
    }

    for c in b.clip.constraints.iter().filter(|c| c.enabled && c.rule == Rule::Ik) {
        let Some(j) = b.joint(&c.target) else {
            continue;
        };
        let v: Vec<f32> = when
            .iter()
            .zip(&poses)
            .map(|(f, p)| {
                let full = c.weight * c.goal.as_ref().map_or(1.0, |g| g.weight(*f)) > 0.99;
                match b.goal_at(c, *f).filter(|_| full) {
                    // Where the joint turns: the part may be turned about it.
                    Some(g) => (p[&j.part0] * Xf::from(j.c0) * b.transforms(*f).get(&j.id).copied().unwrap_or(Xf::ID)).p.distance((Xf { p: g.p, q: if c.orient { g.q } else { p[&j.part1].q } } * Xf::from(j.c1)).p),
                    None => 0.0,
                }
            })
            .collect();
        for (from, to, amount) in runs(&when, &v, MIN_REACH) {
            out.push(Found { kind: Kind::Reach, id: c.id.clone(), part: b.part_name(j), from, to, amount, message: format!("«{}» se queda a {amount:.2} studs de su objetivo", c.name), fixable: false });
        }
    }

    if let Ok(k) = export::bake(doc, b) {
        let seconds = k.sequence.length * b.clip.fps;
        for e in k.out_of_tolerance() {
            let id = b.rig.joints.iter().find(|j| b.part_name(j) == e.part).map(|j| j.id.clone());
            if let Some(id) = id {
                out.push(Found {
                    kind: Kind::Bake,
                    id,
                    part: e.part.clone(),
                    from: 0.0,
                    to: seconds,
                    amount: e.degrees,
                    message: format!("{}: la animación horneada se aparta {:.3} studs y {:.2}°", e.part, e.studs, e.degrees),
                    fixable: true,
                });
            }
        }
    }
    out
}

/// What corrects something found: hold the foot where it landed, or straighten
/// the curve the bake cannot follow.
pub fn fix(doc: &Document, b: &Bound, f: &Found) -> Result<Command, String> {
    match f.kind {
        Kind::Slide if f.fixable => {
            let fade = (b.clip.fps / 10.0).round().clamp(1.0, 4.0);
            mix::lock(doc, b, &f.id, f.from, f.to, fade)
        }
        Kind::Bake => {
            // A straight stretch is what Roblox interpolates: nothing is lost.
            let keys: Vec<NodeId> =
                b.clip.all().into_iter().filter(|(_, _, t)| t.target == f.id).flat_map(|(_, _, t)| &t.keys).filter(|k| !matches!(k.ease, Ease::Linear | Ease::Constant)).map(|k| k.id.clone()).collect();
            if keys.is_empty() {
                return Err("lo que no se puede seguir no viene de las curvas de esta unión: alarga la mezcla o separa sus claves".into());
            }
            Ok(ops::set_ease(doc, &keys, "Linear", "InOut"))
        }
        _ => Err("esto se corrige a mano: mueve la pose o el objetivo".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::testing::*;
    use crate::clip::Kind as K;
    use creativity_core::Value;
    use creativity_document::Node;
    use creativity_scene::ops as sops;

    fn set_root(d: &mut Document, controlled: bool) {
        let id = crate::clip::root(d).unwrap().id.clone();
        let c = ops::set(&id, "RootMotion", Value::enum_item("AnmRootMotion", if controlled { "Controlled" } else { "InPlace" }));
        run(d, c);
    }

    /// The model goes forward without a step.
    fn sliding() -> (Document, Document) {
        let (s, mut d) = r15();
        let m = crate::Clip::read(&d).unwrap().rig;
        set_root(&mut d, true);
        for (f, z) in [(0.0, 0.0), (30.0, -2.0)] {
            let c = ops::set_key(&d, K::Model, &m, "R15", f, Xf::at(Vec3::Z * z), None).unwrap();
            run(&mut d, c);
        }
        let j = joint(&s, &d, "Head");
        let c = ops::set_key(&d, K::Joint, &j, "Head", 0.0, Xf::ID, None).unwrap();
        run(&mut d, c);
        (s, d)
    }

    #[test]
    fn a_foot_that_slides_is_measured_and_locking_it_stops_it() {
        let (s, mut d) = sliding();
        let b = Bound::new(&d, &s).unwrap();
        let found = diagnose(&d, &b);
        let slides: Vec<&Found> = found.iter().filter(|f| f.kind == Kind::Slide).collect();
        assert_eq!(slides.len(), 2, "{found:?}");
        assert!(slides.iter().all(|f| (f.amount - 2.0).abs() < 0.05 && f.fixable && f.from == 0.0 && f.to == 30.0), "{slides:?}");
        // A little of the way: past that the leg is not long enough.
        let mut short = slides[0].clone();
        short.to = 3.0;
        let c = fix(&d, &b, &short).unwrap();
        run(&mut d, c);
        let b = Bound::new(&d, &s).unwrap();
        let after: Vec<Contact> = contacts(&b).into_iter().filter(|c| c.joint == short.id && c.from < 3.0).collect();
        let held = b.pose(3.0)[&b.joint(&short.id).unwrap().part1].p.distance(b.pose(0.0)[&b.joint(&short.id).unwrap().part1].p);
        assert!(held < 0.02, "{held} {after:?}");
        let other = diagnose(&d, &b).into_iter().filter(|f| f.kind == Kind::Slide && f.id != short.id).count();
        assert_eq!(other, 1);
    }

    #[test]
    fn in_place_it_says_the_speed_it_fits_and_offers_nothing() {
        let (s, mut d) = r15();
        // Legs that swing with straight feet.
        for (f, a) in [(0.0, 20.0), (30.0, -20.0)] {
            let j = joint(&s, &d, "LeftUpperLeg");
            let c = ops::set_key(&d, K::Joint, &j, "LeftUpperLeg", f, turn(a), None).unwrap();
            run(&mut d, c);
        }
        let b = Bound::new(&d, &s).unwrap();
        for f in diagnose(&d, &b).iter().filter(|f| f.kind == Kind::Slide) {
            assert!(!f.fixable && f.message.contains("studs/s") && fix(&d, &b, f).is_err());
        }
    }

    #[test]
    fn going_through_the_floor_or_a_wall_is_found_with_its_frames() {
        let (mut s, mut d) = r15();
        let wall = Node::new("Part", "Muro").prop("CFrame", sops::cf(Xf::at(Vec3::new(1.5, 4.0, -2.0)))).prop("Size", Value::Vector3(creativity_core::Vector3::new(4.0, 2.0, 1.0)));
        s.insert(wall, None, None).unwrap();
        for (f, a) in [(0.0, 0.0), (15.0, 90.0), (30.0, 0.0)] {
            let j = joint(&s, &d, "RightUpperArm");
            let c = ops::set_key(&d, K::Joint, &j, "RightUpperArm", f, turn(a), None).unwrap();
            run(&mut d, c);
        }
        let j = joint(&s, &d, "LowerTorso");
        for (f, y) in [(20.0, 0.0), (30.0, -0.5)] {
            let c = ops::set_key(&d, K::Joint, &j, "LowerTorso", f, Xf::at(Vec3::Y * y), None).unwrap();
            run(&mut d, c);
        }
        let b = Bound::new(&d, &s).unwrap();
        let found = diagnose(&d, &b);
        let inside = found.iter().find(|f| f.kind == Kind::Inside && f.part == "RightHand").unwrap_or_else(|| panic!("{found:?}"));
        assert!(inside.message.contains("Muro") && inside.from > 5.0 && inside.to < 25.0, "{inside:?}");
        let floor = found.iter().find(|f| f.kind == Kind::Floor && f.part == "LeftFoot").unwrap();
        assert!((floor.amount - 0.5).abs() < 0.02 && floor.from > 20.0 && floor.to == 30.0, "{floor:?}");
    }

    #[test]
    fn a_goal_out_of_reach_is_named() {
        let (s, mut d) = r15();
        let j = joint(&s, &d, "RightHand");
        let (id, c) = mix::add_constraint(&d, &Bound::new(&d, &s).unwrap(), Rule::Ik, &j, 0.0, None).unwrap();
        run(&mut d, c);
        let b = Bound::new(&d, &s).unwrap();
        assert!(diagnose(&d, &b).iter().all(|f| f.kind != Kind::Reach), "where it was, it reaches");
        let c = ops::set_key(&d, K::Goal, &id, "Objetivo", 30.0, Xf::at(Vec3::new(10.0, 0.0, 0.0)), None).unwrap();
        run(&mut d, c);
        let b = Bound::new(&d, &s).unwrap();
        let found = diagnose(&d, &b);
        let r = found.iter().find(|f| f.kind == Kind::Reach).unwrap();
        assert!(r.id == id && r.to == 30.0 && r.amount > 5.0, "{r:?}");
    }

    #[test]
    fn a_bake_that_cannot_follow_is_measured_by_joint_and_corrected() {
        let (s, mut d) = r15();
        let j = joint(&s, &d, "RightUpperArm");
        for (f, a) in [(0.0, 0.0), (1.0, 170.0), (2.0, -170.0), (3.0, 10.0)] {
            let c = ops::set_key(&d, K::Joint, &j, "RightUpperArm", f, turn(a), None).unwrap();
            run(&mut d, c);
        }
        let keys: Vec<NodeId> = d.nodes.values().filter(|n| n.class == "Key").map(|n| n.id.clone()).collect();
        let c = ops::set_ease(&d, &keys, "Elastic", "Out");
        run(&mut d, c);
        let id = crate::clip::root(&d).unwrap().id.clone();
        let c = ops::set(&id, "BakeDegrees", Value::Number(5.0));
        run(&mut d, c);
        let b = Bound::new(&d, &s).unwrap();
        let found = diagnose(&d, &b);
        let bad = found.iter().find(|f| f.kind == Kind::Bake && f.part == "RightUpperArm").unwrap_or_else(|| panic!("{found:?}"));
        assert!(bad.amount > 0.5);
        let c = fix(&d, &b, bad).unwrap();
        run(&mut d, c);
        let b = Bound::new(&d, &s).unwrap();
        assert!(diagnose(&d, &b).iter().all(|f| f.kind != Kind::Bake), "{:?}", diagnose(&d, &b));
    }
}
