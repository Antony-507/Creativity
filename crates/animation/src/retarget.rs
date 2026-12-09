//! A clip of one rig on another (plan §7.3). What is copied is how each limb
//! turned in the body's own space, so the rigs can have other sizes, offsets,
//! axes and rest poses. Nothing is guessed: a part without a match is listed.

use crate::clip::{Bound, Kind};
use crate::fit;
use crate::mix::{write_track, Written};
use crate::ops::{self, chain, clip_id, n, push, set};
use creativity_commands::Command;
use creativity_core::{NodeId, Value};
use creativity_document::{Document, Node};
use creativity_graphics::schema::{get, vec3};
use creativity_roblox::is_base_part;
use creativity_scene::rig::{self, Joint, RigDocument};
use creativity_scene::scene::{self, parts};
use creativity_scene::xf::{v3, Mat3, Quat, Vec3, Xf};
use std::collections::{BTreeMap, BTreeSet};

type R<T> = Result<T, String>;
type Pose = BTreeMap<NodeId, Xf>;

/// Share of the joints a clip moves that must find a match.
const ENOUGH: f32 = 0.5;

/// Roles, each one below the one it names.
const ROLES: &[(&str, &str, &str)] = &[
    ("hips", "", "cadera"),
    ("spine", "hips", "columna"),
    ("chest", "spine", "pecho"),
    ("neck", "chest", "cuello"),
    ("head", "neck", "cabeza"),
    ("clavicle", "chest", "clavícula"),
    ("upperarm", "clavicle", "brazo"),
    ("lowerarm", "upperarm", "antebrazo"),
    ("hand", "lowerarm", "mano"),
    ("upperleg", "hips", "muslo"),
    ("lowerleg", "upperleg", "pierna"),
    ("foot", "lowerleg", "pie"),
    ("toes", "foot", "dedos del pie"),
];

/// A role and its side: -1 left, 1 right, 0 neither.
type Role = (&'static str, i8);

fn label((role, side): Role) -> String {
    let l = ROLES.iter().find(|r| r.0 == role).map_or(role, |r| r.2);
    match side {
        0 => l.into(),
        s => format!("{l} {}{}", if s < 0 { "izquierd" } else { "derech" }, if l.ends_with('a') || l == "mano" { "a" } else { "o" }),
    }
}

/// Side of a name and what is left of it, in lower case.
fn sided(name: &str) -> (i8, String) {
    let name = name.rsplit(':').next().unwrap_or(name).replace('-', "_").replace(['.', ' '], "_");
    let mut s = name.to_lowercase();
    let mut side = 0;
    for (k, v) in [("left", -1), ("right", 1)] {
        if s.contains(k) {
            (side, s) = (v, s.replacen(k, "", 1));
        }
    }
    if side == 0 {
        for (k, v) in [("l", -1), ("r", 1)] {
            let words: Vec<&str> = s.split('_').collect();
            if words.len() > 1 && words.contains(&k) {
                side = v;
                s = words.into_iter().filter(|w| *w != k).collect::<Vec<_>>().join("_");
                break;
            }
        }
    }
    (side, s.replace('_', ""))
}

/// Role of each joint, by the name of the part or bone it moves.
pub fn roles(scene: &Document, r: &RigDocument) -> BTreeMap<Role, NodeId> {
    let names: Vec<(NodeId, i8, String)> = r
        .joints
        .iter()
        .map(|j| {
            let (s, n) = sided(scene.get(&j.part1).map_or("", |n| n.name.as_str()));
            (j.id.clone(), s, n)
        })
        .collect();
    // A leg is the thigh or the shin, depending on whether there is a thigh.
    let thigh = names.iter().any(|n| matches!(n.2.as_str(), "upleg" | "thigh" | "upperleg"));
    let mut out = BTreeMap::new();
    let mut spine: Vec<NodeId> = Vec::new();
    for (id, side, n) in names {
        let role = match n.trim_end_matches(|c: char| c.is_ascii_digit()) {
            "lowertorso" | "hips" | "hip" | "pelvis" => "hips",
            "head" => "head",
            "neck" => "neck",
            "clavicle" | "shoulder" | "collar" => "clavicle",
            "upperarm" | "arm" | "uparm" => "upperarm",
            "lowerarm" | "forearm" => "lowerarm",
            "hand" | "wrist" => "hand",
            "upperleg" | "upleg" | "thigh" => "upperleg",
            "leg" if !thigh => "upperleg",
            "lowerleg" | "leg" | "shin" | "calf" => "lowerleg",
            "foot" | "ankle" => "foot",
            "toebase" | "toe" | "toes" | "ball" => "toes",
            "spine" | "chest" | "upperchest" | "uppertorso" | "torso" if side == 0 => {
                spine.push(id);
                continue;
            }
            _ => continue,
        };
        let paired = !matches!(role, "hips" | "head" | "neck");
        if paired == (side != 0) {
            out.entry((role, side)).or_insert(id);
        }
    }
    // Spines go up in the order the rig has them.
    let mut spine = spine.into_iter();
    if let std::collections::btree_map::Entry::Vacant(e) = out.entry(("hips", 0)) {
        if let Some(first) = spine.next() {
            e.insert(first);
        }
    }
    if let Some(last) = spine.next_back() {
        out.insert(("chest", 0), last);
    }
    if let Some(first) = spine.next() {
        out.insert(("spine", 0), first);
    }
    out
}

/// What moves what.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Map {
    /// Joint of the source, joint of the target, and what they are.
    pub pairs: Vec<(NodeId, NodeId, String)>,
    /// Parts the source clip moves that nothing copies.
    pub lost: Vec<String>,
    /// Parts of the target that stay at rest.
    pub still: Vec<String>,
}

fn part(scene: &Document, j: &Joint) -> String {
    scene.get(&j.part1).map_or(String::new(), |n| n.name.clone())
}

/// Joints above one, nearest first.
fn above(r: &RigDocument, id: &NodeId) -> Vec<NodeId> {
    let up = |i: &NodeId| r.joints.iter().find(|j| &j.id == i).and_then(|j| j.parent.clone());
    std::iter::successors(up(id), up).collect()
}

/// Pairs by role, then by equal names; `manual` (part of the source, part of
/// the target) wins over both, and an empty target leaves a part out.
pub fn map(source: &Bound, scene: &Document, target: &RigDocument, manual: &[(String, String)]) -> R<Map> {
    let (ra, rb) = (roles(source.scene, &source.rig), roles(scene, target));
    let mut to: BTreeMap<NodeId, (NodeId, String)> = BTreeMap::new();
    for (role, a) in &ra {
        if let Some(b) = rb.get(role) {
            to.insert(a.clone(), (b.clone(), label(*role)));
        }
    }
    let taken: BTreeSet<NodeId> = to.values().map(|t| t.0.clone()).collect();
    for a in &source.rig.joints {
        let name = part(source.scene, a);
        if let Some(b) = target.joints.iter().find(|b| part(scene, b) == name && !taken.contains(&b.id)) {
            to.entry(a.id.clone()).or_insert_with(|| (b.id.clone(), name));
        }
    }
    for (a, b) in manual {
        let ja = source.rig.joints.iter().find(|j| part(source.scene, j) == *a).ok_or_else(|| format!("el rig de origen no tiene «{a}»"))?;
        to.remove(&ja.id);
        if !b.is_empty() {
            let jb = target.joints.iter().find(|j| part(scene, j) == *b).ok_or_else(|| format!("el rig de destino no tiene «{b}»"))?;
            to.retain(|_, t| t.0 != jb.id);
            to.insert(ja.id.clone(), (jb.id.clone(), format!("{a} → {b}")));
        }
    }
    // Above stays above.
    for (a, (b, what)) in &to {
        let up = above(target, b);
        for x in above(&source.rig, a) {
            if let Some((y, other)) = to.get(&x) {
                if !up.contains(y) && y != b {
                    return Err(format!("rigs incompatibles: en el destino, «{what}» no cuelga de «{other}»"));
                }
            }
        }
    }
    let moved: BTreeSet<NodeId> = {
        let f = fit::instants(source);
        let poses: Vec<Pose> = f.iter().map(|f| source.transforms(*f)).collect();
        source.rig.joints.iter().map(|j| j.id.clone()).filter(|j| poses.iter().any(|p| p.get(j).is_some_and(|x| x.p.length() > 1e-3 || x.q.angle_between(Quat::IDENTITY) > 1e-3))).collect()
    };
    let mut m = Map::default();
    let copied: BTreeSet<&NodeId> = to.values().map(|t| &t.0).collect();
    m.still = target.joints.iter().filter(|j| !copied.contains(&j.id)).map(|j| part(scene, j)).collect();
    m.lost = source.rig.joints.iter().filter(|j| moved.contains(&j.id) && !to.contains_key(&j.id)).map(|j| part(source.scene, j)).collect();
    let used = moved.iter().filter(|j| to.contains_key(*j)).count();
    if to.is_empty() || (used as f32) < moved.len() as f32 * ENOUGH {
        return Err(format!(
            "rigs incompatibles: de las {} piezas que mueve el clip solo {used} tienen equivalente{}. Empareja las demás a mano",
            moved.len(),
            if m.lost.is_empty() { String::new() } else { format!(" (faltan {})", m.lost.join(", ")) }
        ));
    }
    m.pairs = source.rig.joints.iter().filter_map(|j| to.get(&j.id).map(|(b, l)| (j.id.clone(), b.clone(), l.clone()))).collect();
    let fa = body(&source.rig, &ra);
    let fb = body(target, &rb);
    if fa.1 && fb.1 {
        // The limbs of each side are where the body says they are.
        let side = |r: &RigDocument, f: Quat, id: &NodeId| (f.conjugate() * pivots(r)[id]).x;
        for ((role, s), a) in ra.iter().filter(|r| r.0 .1 != 0) {
            let Some((b, _)) = to.get(a) else { continue };
            let (x, y) = (side(&source.rig, fa.0, a), side(target, fb.0, b));
            if x * y < -1e-3 {
                return Err(format!("rigs incompatibles: «{}» está en el otro lado del cuerpo", label((role, *s))));
            }
        }
    }
    Ok(m)
}

/// Where each joint turns at rest, from the root.
fn pivots(r: &RigDocument) -> BTreeMap<NodeId, Vec3> {
    let p = rig::pose(r, Xf::ID, &Pose::new());
    r.joints.iter().map(|j| (j.id.clone(), (p[&j.part0] * Xf::from(j.c0)).p)).collect()
}

/// The body's axes at rest (X right, Y up, -Z front), from where the limbs
/// are, and whether they could be told.
fn body(r: &RigDocument, roles: &BTreeMap<Role, NodeId>) -> (Quat, bool) {
    let p = pivots(r);
    let at = |role: &'static str, s: i8| roles.get(&(role, s)).and_then(|j| p.get(j)).copied();
    let Some((l, rt)) = ["upperleg", "upperarm", "clavicle"].into_iter().find_map(|k| Some((at(k, -1)?, at(k, 1)?))) else {
        return (Quat::IDENTITY, false);
    };
    let Some(x) = (rt - l).try_normalize() else {
        return (Quat::IDENTITY, false);
    };
    let up = match (at("hips", 0), at("head", 0).or(at("neck", 0)).or(at("chest", 0))) {
        (Some(a), Some(b)) if b.distance(a) > 1e-3 => b - a,
        _ => Vec3::Y,
    };
    let Some(y) = (up - x * x.dot(up)).try_normalize() else {
        return (Quat::IDENTITY, false);
    };
    (Quat::from_mat3(&Mat3::from_cols(x, y, x.cross(y))), true)
}

/// Where a limb points at rest, from the root: to the next joint, or along
/// the part when nothing hangs from it.
fn points(scene: &Document, r: &RigDocument, roles: &BTreeMap<Role, NodeId>, role: Role) -> Option<Vec3> {
    let id = roles.get(&role)?;
    let j = r.joints.iter().find(|j| &j.id == id)?;
    let (p, at) = (pivots(r), rig::pose(r, Xf::ID, &Pose::new()));
    let x = at[&j.part1];
    let solid = scene.get(&j.part1).filter(|n| is_base_part(&n.class));
    let next = ROLES.iter().filter(|k| k.1 == role.0).find_map(|k| roles.get(&(k.0, role.1)));
    if let Some(q) = next {
        return (p[q] - if solid.is_some() { x.p } else { p[id] }).try_normalize();
    }
    let s = v3(vec3(solid?, "Size"));
    let k = (0..3).max_by(|a, b| s[*a].total_cmp(&s[*b]))?;
    let rest = (0..3).filter(|i| *i != k).map(|i| s[i]).fold(0.0, f32::max);
    let axis = x.q * [Vec3::X, Vec3::Y, Vec3::Z][k];
    (s[k] > rest * 1.1).then(|| if axis.dot(x.p - p[id]) < 0.0 { -axis } else { axis })
}

/// How high the hips are over the lowest point.
fn height(scene: &Document, r: &RigDocument, roles: &BTreeMap<Role, NodeId>, up: Vec3) -> Option<f32> {
    let p = pivots(r);
    let hips = p.get(roles.get(&("hips", 0))?)?.dot(up);
    // The legs when there are: a skinned body is one part, as tall as it is.
    let feet = [-1, 1].into_iter().filter_map(|s| ["toes", "foot", "lowerleg"].into_iter().find_map(|k| roles.get(&(k, s)))).filter_map(|j| p.get(j)).map(|p| p.dot(up)).reduce(f32::min);
    let low = feet.unwrap_or_else(|| {
        let at = rig::pose(r, Xf::ID, &Pose::new());
        at.iter().filter_map(|(i, x)| Some(x.p.dot(up) - v3(vec3(scene.get(i).filter(|n| is_base_part(&n.class))?, "Size")).max_element() / 2.0)).fold(hips, f32::min)
    });
    (hips - low > 1e-3).then_some(hips - low)
}

/// Poses of a target for a source clip.
struct Copy<'a> {
    source: &'a Bound<'a>,
    target: &'a RigDocument,
    /// Source joint, rest of its part, alignment and rest of the target's part.
    by: BTreeMap<NodeId, (NodeId, Quat, Quat, Quat)>,
    /// From the source's root space to the target's.
    turn: Quat,
    scale: f32,
    hips: Option<(NodeId, NodeId)>,
}

impl<'a> Copy<'a> {
    fn new(source: &'a Bound<'a>, scene: &Document, target: &'a RigDocument, m: &Map) -> Self {
        let (ra, rb) = (roles(source.scene, &source.rig), roles(scene, target));
        let (fa, fb) = (body(&source.rig, &ra), body(target, &rb));
        let turn = if fa.1 && fb.1 { fb.0 * fa.0.conjugate() } else { Quat::IDENTITY };
        let rest = |r: &RigDocument| -> BTreeMap<NodeId, Quat> {
            let p = rig::pose(r, Xf::ID, &Pose::new());
            r.joints.iter().map(|j| (j.id.clone(), p[&j.part1].q)).collect()
        };
        let (qa, qb) = (rest(&source.rig), rest(target));
        let role_of = |a: &NodeId| ra.iter().find(|(_, j)| *j == a).map(|(r, _)| *r);
        let align = |role: Role| -> Quat {
            // A hand keeps on its forearm, whatever pose the rig rests in.
            let mut cur = role;
            loop {
                let limb = matches!(cur.0, "upperarm" | "lowerarm" | "upperleg" | "lowerleg");
                if let (true, Some(a), Some(b)) = (limb, points(source.scene, &source.rig, &ra, cur), points(scene, target, &rb, cur)) {
                    return Quat::from_rotation_arc(b, turn * a);
                }
                match cur.0 {
                    "hand" | "lowerarm" => cur = (ROLES.iter().find(|r| r.0 == cur.0).map_or("", |r| r.1), cur.1),
                    _ => return Quat::IDENTITY,
                }
            }
        };
        let by = m.pairs.iter().map(|(a, b, _)| (b.clone(), (a.clone(), qa[a], role_of(a).map_or(Quat::IDENTITY, align), qb[b]))).collect();
        let hips = m.pairs.iter().find(|p| ra.get(&("hips", 0)) == Some(&p.0)).or(m.pairs.first().filter(|_| ra.is_empty())).map(|p| (p.0.clone(), p.1.clone()));
        let scale = match (height(source.scene, &source.rig, &ra, fa.0 * Vec3::Y), height(scene, target, &rb, fb.0 * Vec3::Y)) {
            (Some(a), Some(b)) => b / a,
            _ => 1.0,
        };
        Self { source, target, by, turn, scale, hips }
    }

    fn at(&self, frame: f64) -> Pose {
        let t = self.source.transforms(frame);
        let now = rig::pose(&self.source.rig, Xf::ID, &t);
        let of = |id: &NodeId| self.source.joint(id).expect("mapped from it");
        let mut out = Pose::new();
        let mut place = BTreeMap::from([(self.target.root.clone(), Xf::ID)]);
        for j in &self.target.joints {
            let base = place[&j.part0] * Xf::from(j.c0);
            let mut x = Xf::ID;
            if let Some((a, rest_a, align, rest_b)) = self.by.get(&j.id) {
                let by = now[&of(a).part1].q * rest_a.conjugate();
                let want = self.turn * by * self.turn.conjugate() * *align * *rest_b;
                x.q = (base.q.conjugate() * want * Xf::from(j.c1).q).normalize();
                if self.hips.as_ref().is_some_and(|h| h.1 == j.id) {
                    let a = of(a);
                    let frame = now[&a.part0] * Xf::from(a.c0);
                    let rest = rig::pose(&self.source.rig, Xf::ID, &Pose::new())[&a.part0] * Xf::from(a.c0);
                    let moved = (frame * t.get(&a.id).copied().unwrap_or(Xf::ID)).p - rest.p;
                    let home = rig::pose(self.target, Xf::ID, &Pose::new())[&j.part0] * Xf::from(j.c0);
                    x.p = base.inv().point(home.p + self.turn * moved * self.scale);
                }
                out.insert(j.id.clone(), x);
            }
            place.insert(j.part1.clone(), base * x * Xf::from(j.c1).inv());
        }
        out
    }
}

/// Text of manual pairs, as the clip keeps it.
fn written(manual: &[(String, String)]) -> String {
    manual.iter().map(|(a, b)| format!("{a}={b}")).collect::<Vec<_>>().join(";")
}

pub fn parsed(text: &str) -> Vec<(String, String)> {
    text.split(';').filter_map(|p| p.split_once('=')).map(|(a, b)| (a.trim().to_string(), b.trim().to_string())).filter(|p| !p.0.is_empty()).collect()
}

struct Made {
    map: Map,
    tracks: Vec<Written>,
}

fn solve(source: &Bound, scene: &Document, target: &RigDocument, model: &NodeId, manual: &[(String, String)]) -> R<Made> {
    ops::unique_names(scene, target)?;
    if let Some((_, why)) = source.problems().into_iter().next() {
        return Err(format!("el clip de origen: {why}"));
    }
    let map = map(source, scene, target, manual)?;
    let c = Copy::new(source, scene, target, &map);
    let when = fit::instants(source);
    let keys = fit::rig_keys(target, &when, |f| c.at(f), source.clip.tolerance);
    let mut tracks: Vec<_> = keys.into_iter().map(|(j, k)| (Kind::Joint, j.clone(), target.joints.iter().find(|x| x.id == j).map_or(String::new(), |j| part(scene, j)), k)).collect();
    if source.clip.controlled && when.iter().any(|f| source.displacement(*f).p.length() > 1e-3) {
        let path = fit::keys(
            &when,
            |f| {
                let x = source.displacement(f);
                Xf::new(c.turn * x.p * c.scale, c.turn * x.q * c.turn.conjugate())
            },
            source.clip.tolerance,
        );
        tracks.push((Kind::Model, model.clone(), scene.get(model).map_or(String::new(), |n| n.name.clone()), path));
    }
    Ok(Made { map, tracks })
}

fn fill(d: &mut Document, out: &mut Vec<Command>, source: &Bound, from: &Document, made: &Made) -> R<()> {
    let root = clip_id(d)?;
    for (p, v) in [("Length", n(source.clip.length)), ("Loop", Value::Bool(source.clip.looped)), ("RetargetOf", Value::String(from.document_id.to_string())), ("RetargetRevision", n(from.revision as f64))] {
        push(d, out, set(&root, p, v))?;
    }
    for p in ["Priority", "RootMotion", "BakeStuds", "BakeDegrees"] {
        if let Some(v) = from.get(&clip_id(from)?).and_then(|c| c.get(p)) {
            push(d, out, set(&root, p, v.clone()))?;
        }
    }
    for (kind, target, name, keys) in &made.tracks {
        write_track(d, out, &root, *kind, target, name, keys)?;
    }
    for m in source.markers() {
        let node = Node::new("Marker", &m.name).prop("Frame", n(m.frame)).prop("Value", Value::String(m.value));
        push(d, out, Command::CreateNode { node, parent: Some(root.clone()), index: None })?;
    }
    Ok(())
}

/// A new clip for a model, from a clip of another rig.
pub fn retarget(from: &Document, source: &Bound, scene: &Document, model: &NodeId, name: &str, manual: &[(String, String)]) -> R<(Document, Map)> {
    let target = rig::read(scene, model)?;
    let made = solve(source, scene, &target, model, manual)?;
    let mut d = ops::new_clip(scene, model, name, source.clip.fps, source.clip.seconds())?;
    let root = clip_id(&d)?;
    let map = written(manual);
    chain(&d.clone(), "Adaptar a otro rig", |x, out| {
        if !map.is_empty() {
            push(x, out, set(&root, "RetargetMap", Value::String(map)))?;
        }
        fill(x, out, source, from, &made)
    })?
    .apply(&mut d)
    .map_err(|e| e.to_string())?;
    Ok((d, made.map))
}

/// Id of the clip another one was adapted from, and the revision it had.
pub fn origin(doc: &Document) -> Option<(String, u64)> {
    let c = crate::clip::root(doc)?;
    let of = get(c, "RetargetOf");
    (!of.is_empty()).then(|| (of, creativity_graphics::schema::num(c, "RetargetRevision") as u64))
}

/// The same again after the source changed. What was adapted is replaced;
/// layers, constraints, cues and markers added here stay.
pub fn refresh(doc: &Document, b: &Bound, from: &Document, source: &Bound) -> R<(Command, Map)> {
    if origin(doc).is_none_or(|o| o.0 != from.document_id.to_string()) {
        return Err("el clip no se adaptó de ese".into());
    }
    let manual = parsed(&crate::clip::root(doc).map_or(String::new(), |c| get(c, "RetargetMap")));
    let made = solve(source, b.scene, &b.rig, &b.clip.rig, &manual)?;
    let fps = b.clip.fps;
    if (fps - source.clip.fps).abs() > 1e-6 {
        return Err(format!("el clip va a {fps} fotogramas por segundo y el de origen a {}: iguálalos", source.clip.fps));
    }
    let names: BTreeSet<String> = source.markers().into_iter().map(|m| m.name).collect();
    let c = chain(doc, "Actualizar desde el origen", |d, out| {
        // A longer clip first: keys past the end are refused.
        let gone: Vec<NodeId> =
            b.clip.tracks.iter().filter(|t| matches!(t.kind, Kind::Joint | Kind::Model)).map(|t| t.id.clone()).chain(b.clip.markers.iter().filter(|m| names.contains(&m.name)).map(|m| m.id.clone())).collect();
        for id in gone {
            push(d, out, Command::DeleteNode { id })?;
        }
        fill(d, out, source, from, &made)
    })?;
    crate::clip::accept(doc, &c)?;
    Ok((c, made.map))
}

/// Models of a scene a clip could be adapted to.
pub fn targets(scene: &Document) -> Vec<NodeId> {
    scene
        .nodes
        .values()
        .filter(|n| n.class == "Model" && !parts(scene, &n.id).is_empty() && rig::read(scene, &n.id).is_ok())
        .map(|n| n.id.clone())
        .filter(|m| !scene::ancestors(scene, m).iter().any(|a| rig::read(scene, a).is_ok()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::testing::*;
    use creativity_scene::ops as sops;
    use std::f32::consts::FRAC_PI_2;

    fn world(b: &Bound, name: &str, f: f64) -> Xf {
        let id = b.rig.joints.iter().map(|j| &j.part1).find(|i| b.scene.nodes[*i].name == name).unwrap();
        b.pose(f)[id]
    }

    /// A body of bones resting with its arms out and looking at +Z, the way
    /// files made elsewhere come. Three times the size, its arm bones turned.
    fn biped(s: &mut Document) -> NodeId {
        let m = Node::new("Model", "Heroe").prop("CFrame", sops::cf(Xf::at(Vec3::new(20.0, 0.0, 0.0))));
        let id = m.id.clone();
        s.insert(m, None, None).unwrap();
        let body = Node::new("MeshPart", "Cuerpo").prop("CFrame", sops::cf(Xf::at(Vec3::Y * 8.0)));
        let root = body.id.clone();
        s.insert(body, Some(id.clone()), None).unwrap();
        let mut at: BTreeMap<String, (NodeId, Xf)> = BTreeMap::from([(String::new(), (root, Xf::at(Vec3::Y * 8.0)))]);
        let mut add = |name: &str, up: &str, p: [f32; 3], q: Quat| {
            let x = Xf::new(Vec3::from(p), q);
            let (pid, px) = at[up].clone();
            let node = Node::new("Bone", name).prop("CFrame", sops::cf(px.inv() * x));
            at.insert(name.into(), (node.id.clone(), x));
            s.insert(node, Some(pid), None).unwrap();
        };
        add("mixamorig:Hips", "", [0.0, 8.0, 0.0], Quat::IDENTITY);
        add("mixamorig:Spine", "mixamorig:Hips", [0.0, 9.0, 0.0], Quat::IDENTITY);
        add("mixamorig:Spine2", "mixamorig:Spine", [0.0, 11.0, 0.0], Quat::IDENTITY);
        add("mixamorig:Head", "mixamorig:Spine2", [0.0, 14.0, 0.0], Quat::IDENTITY);
        // It looks at +Z, so its left is +X.
        for (side, k) in [("Left", 1.0f32), ("Right", -1.0)] {
            let n = |s: &str| format!("mixamorig:{side}{s}");
            let q = Quat::from_rotation_z(-FRAC_PI_2 * k) * Quat::from_rotation_y(0.4);
            add(&n("Arm"), "mixamorig:Spine2", [2.0 * k, 12.0, 0.0], q);
            add(&n("ForeArm"), &n("Arm"), [5.0 * k, 12.0, 0.0], q);
            add(&n("Hand"), &n("ForeArm"), [8.0 * k, 12.0, 0.0], q);
            add(&n("UpLeg"), "mixamorig:Hips", [1.0 * k, 7.5, 0.0], Quat::from_rotation_x(3.0));
            add(&n("Leg"), &n("UpLeg"), [1.0 * k, 4.0, 0.2], Quat::from_rotation_x(3.0));
            add(&n("Foot"), &n("Leg"), [1.0 * k, 0.5, 0.0], Quat::IDENTITY);
        }
        id
    }

    fn pivot(b: &Bound, name: &str, f: f64) -> Vec3 {
        let j = b.rig.joints.iter().find(|j| b.part_name(j) == name).unwrap();
        b.pivot(&j.id, f).unwrap().p
    }

    /// Right arm forward, bent elbow, hips down and forward.
    fn source() -> (Document, Document) {
        let (s, mut d) = r15();
        for (part, f, x) in [
            ("RightUpperArm", 0.0, Xf::ID),
            ("RightUpperArm", 20.0, Xf::new(Vec3::ZERO, Quat::from_rotation_x(FRAC_PI_2))),
            ("RightLowerArm", 20.0, Xf::new(Vec3::ZERO, Quat::from_rotation_x(0.5))),
            ("LeftUpperLeg", 20.0, Xf::new(Vec3::ZERO, Quat::from_rotation_x(0.8))),
            ("LowerTorso", 0.0, Xf::ID),
            ("LowerTorso", 20.0, Xf::at(Vec3::new(0.0, -0.4, -0.2))),
        ] {
            let c = ops::set_key(&d, Kind::Joint, &joint(&s, &d, part), part, f, x, None).unwrap();
            run(&mut d, c);
        }
        let c = ops::add_marker(&d, 12.0, "Golpe", "fuerte").unwrap().1;
        run(&mut d, c);
        (s, d)
    }

    #[test]
    fn names_of_several_tools_give_the_same_roles() {
        for (n, want) in
            [("mixamorig:LeftForeArm", (-1, "forearm")), ("upper_arm.L", (-1, "upperarm")), ("thigh_r", (1, "thigh")), ("Right Arm", (1, "arm")), ("RightUpperLeg", (1, "upperleg")), ("spine_01", (0, "spine01"))]
        {
            assert_eq!(sided(n), (want.0, want.1.to_string()), "{n}");
        }
    }

    #[test]
    fn an_arm_forward_is_forward_on_a_body_of_bones_that_rests_otherwise() {
        let (mut s, d) = source();
        let hero = biped(&mut s);
        let a = Bound::new(&d, &s).unwrap();
        let (e, m) = retarget(&d, &a, &s, &hero, "Golpe héroe", &[]).unwrap();
        assert!(m.lost.is_empty(), "{m:?}");
        let b = Bound::new(&e, &s).unwrap();
        // At the start the arm hangs, though the bones rest with it out.
        let arm = |f| (pivot(&b, "mixamorig:RightForeArm", f) - pivot(&b, "mixamorig:RightArm", f)).normalize();
        assert!(arm(0.0).abs_diff_eq(Vec3::NEG_Y, 0.02), "{}", arm(0.0));
        // Forward is +Z for this body.
        assert!(arm(20.0).abs_diff_eq(Vec3::Z, 0.02), "{}", arm(20.0));
        let fore = (pivot(&b, "mixamorig:RightHand", 20.0) - pivot(&b, "mixamorig:RightForeArm", 20.0)).normalize();
        assert!(fore.abs_diff_eq(Quat::from_rotation_x(-0.5) * Vec3::Z, 0.03), "{fore}");
        let leg = (pivot(&b, "mixamorig:LeftLeg", 20.0) - pivot(&b, "mixamorig:LeftUpLeg", 20.0)).normalize();
        assert!(leg.z > 0.5 && leg.y < 0.0, "{leg}");
        // The other side did not move.
        let other = (pivot(&b, "mixamorig:LeftForeArm", 20.0) - pivot(&b, "mixamorig:LeftArm", 20.0)).normalize();
        assert!(other.abs_diff_eq(Vec3::NEG_Y, 0.02));
        // Hips as far as the legs are longer, forward for it.
        let hips = world(&b, "mixamorig:Hips", 20.0).p - world(&b, "mixamorig:Hips", 0.0).p;
        let k = hips.y / -0.4;
        assert!(k > 2.0 && k < 5.0 && (hips.z - 0.2 * k).abs() < 0.02, "{hips}");
        assert_eq!(b.markers().iter().map(|m| (m.name.as_str(), m.frame)).collect::<Vec<_>>(), [("Golpe", 12.0)]);
        // And the bake of that is still within tolerance.
        assert!(crate::export::bake(&e, &b).unwrap().out_of_tolerance().is_empty());
    }

    #[test]
    fn six_joints_take_what_they_can_and_say_what_they_cannot() {
        let (mut s, d) = source();
        let (m, c) = crate::template::rig("R6").unwrap();
        c.apply(&mut s).unwrap();
        let a = Bound::new(&d, &s).unwrap();
        let (e, map) = retarget(&d, &a, &s, &m, "R6", &[]).unwrap();
        assert_eq!(map.lost, ["RightLowerArm"]);
        let b = Bound::new(&e, &s).unwrap();
        let x = world(&b, "Right Arm", 20.0);
        let down = x.q * Vec3::NEG_Y;
        assert!(down.abs_diff_eq(Vec3::NEG_Z, 0.02), "{down}");
        assert!((world(&b, "Torso", 20.0).p - world(&b, "Torso", 0.0).p).y < -0.3);
    }

    #[test]
    fn same_rig_bigger_gives_the_same_pose() {
        let (s0, d) = source();
        let mut s = s0.clone();
        let (m, c) = crate::template::rig("R15").unwrap();
        c.apply(&mut s).unwrap();
        sops::scale(&s, std::slice::from_ref(&m), 2.0).unwrap().apply(&mut s).unwrap();
        let a = Bound::new(&d, &s).unwrap();
        let (e, map) = retarget(&d, &a, &s, &m, "Grande", &[]).unwrap();
        assert!(map.lost.is_empty() && map.still.is_empty(), "{map:?}");
        let b = Bound::new(&e, &s).unwrap();
        for f in [0.0, 7.0, 20.0, 30.0] {
            let (x, y) = (a.transforms(f), b.transforms(f));
            for (p, q, _) in &map.pairs {
                let (p, q) = (x.get(p).copied().unwrap_or(Xf::ID), y.get(q).copied().unwrap_or(Xf::ID));
                assert!(p.q.angle_between(q.q) < 0.02 && (p.p * 2.0).abs_diff_eq(q.p, 0.03), "{f}: {p:?} {q:?}");
            }
        }
    }

    #[test]
    fn rigs_that_do_not_match_are_refused_until_they_are_paired() {
        let (mut s, d) = source();
        let m = Node::new("Model", "Serpiente");
        let id = m.id.clone();
        s.insert(m, None, None).unwrap();
        let body = Node::new("Part", "Cabezon");
        let mut up = body.id.clone();
        s.insert(body, Some(id.clone()), None).unwrap();
        for k in 0..5 {
            let b = Node::new("Bone", &format!("Anillo{k}")).prop("CFrame", sops::cf(Xf::at(Vec3::X)));
            let next = b.id.clone();
            s.insert(b, Some(up), None).unwrap();
            up = next;
        }
        let a = Bound::new(&d, &s).unwrap();
        let e = retarget(&d, &a, &s, &id, "X", &[]).unwrap_err();
        assert!(e.contains("incompatibles") && e.contains("RightUpperArm"), "{e}");
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        // Upside down: the forearm above the arm.
        let e = retarget(&d, &a, &s, &id, "X", &[pair("RightUpperArm", "Anillo3"), pair("RightLowerArm", "Anillo1")]).unwrap_err();
        assert!(e.contains("no cuelga"), "{e}");
        let (c, map) = retarget(&d, &a, &s, &id, "X", &[pair("RightUpperArm", "Anillo1"), pair("RightLowerArm", "Anillo3")]).unwrap();
        assert_eq!(map.pairs.len(), 2);
        assert_eq!(get(crate::clip::root(&c).unwrap(), "RetargetMap"), "RightUpperArm=Anillo1;RightLowerArm=Anillo3");
        assert!(retarget(&d, &a, &s, &id, "X", &[pair("Cola", "Anillo1")]).unwrap_err().contains("Cola"));
        // Sides swapped by name.
        let (m6, c6) = crate::template::rig("R6").unwrap();
        c6.apply(&mut s).unwrap();
        let side = |n: &str| s.subtree(&m6).into_iter().find(|i| s.nodes[i].name == n && s.nodes[i].class == "Part").unwrap();
        let (l, r) = (side("Left Arm"), side("Right Arm"));
        s.get_mut(&l).unwrap().name = "Right Arm".into();
        s.get_mut(&r).unwrap().name = "Left Arm".into();
        let a = Bound::new(&d, &s).unwrap();
        assert!(retarget(&d, &a, &s, &m6, "X", &[]).unwrap_err().contains("otro lado"));
    }

    #[test]
    fn refreshing_brings_the_changes_and_keeps_what_was_added() {
        let (mut s, mut d) = source();
        let hero = biped(&mut s);
        let mut e = retarget(&d, &Bound::new(&d, &s).unwrap(), &s, &hero, "Héroe", &[]).unwrap().0;
        assert_eq!(origin(&e), Some((d.document_id.to_string(), d.revision)));
        let c = ops::add_marker(&e, 3.0, "Polvo", "").unwrap().1;
        run(&mut e, c);
        let c = crate::mix::add_layer(&e, "Retoque", true).unwrap().1;
        run(&mut e, c);
        let c = ops::set_key(&d, Kind::Joint, &joint(&s, &d, "RightUpperArm"), "RightUpperArm", 20.0, Xf::new(Vec3::ZERO, Quat::from_rotation_x(-0.6)), None).unwrap();
        run(&mut d, c);
        let golpe = Bound::new(&d, &s).unwrap().clip.markers[0].id.clone();
        let c = ops::shift(&d, &[golpe], 2.0).unwrap();
        run(&mut d, c);
        let (a, b) = (Bound::new(&d, &s).unwrap(), Bound::new(&e, &s).unwrap());
        let before = b.transforms(20.0);
        let c = refresh(&e, &b, &d, &a).unwrap().0;
        drop(b);
        let mut e2 = e.clone();
        run(&mut e2, c);
        let b = Bound::new(&e2, &s).unwrap();
        assert!(b.transforms(20.0) != before && b.clip.layers.len() == 1);
        let marks: BTreeSet<(String, i64)> = b.markers().into_iter().map(|m| (m.name, m.frame as i64)).collect();
        assert_eq!(marks, BTreeSet::from([("Golpe".to_string(), 14), ("Polvo".to_string(), 3)]));
        assert!(refresh(&d, &a, &e, &b).is_err());
    }
}
