//! Reading a clip document and evaluating it. Keys are quaternions; Euler
//! angles exist only to be shown and edited (see [`euler_near`]).

use crate::ease::{ease, Dir, Ease};
use creativity_core::{CFrame, NodeId};
use creativity_document::{Document, DocumentKind, Node};
use creativity_graphics::schema::{cframe, check_property, flag, get, num, vec2, vec3};
use creativity_graphics::temporal::{can_hold, is_temporal};
use creativity_scene::rig;
use creativity_scene::xf::{to_euler, v3, Vec3, Xf};
use std::collections::{BTreeMap, BTreeSet};

/// Two keys closer than this are the same instant.
pub const SAME: f64 = 1e-4;
pub const MAX_SECONDS: f64 = 600.0;
pub const MAX_KEYS: usize = 50_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// `Motor6D.Transform` of a joint.
    Joint,
    /// Displacement of the whole rig, when the clip controls it.
    Model,
    /// World CFrame and field of view.
    Camera,
    /// CFrame of another node of the scene, relative to its parent.
    Prop,
    /// Where a constraint pulls to, in the space of the rig's root at rest.
    Goal,
}

impl Kind {
    pub fn named(s: &str) -> Self {
        match s {
            "Model" => Kind::Model,
            "Camera" => Kind::Camera,
            "Prop" => Kind::Prop,
            "Goal" => Kind::Goal,
            _ => Kind::Joint,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Kind::Joint => "Joint",
            Kind::Model => "Model",
            Kind::Camera => "Camera",
            Kind::Prop => "Prop",
            Kind::Goal => "Goal",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub id: NodeId,
    pub frame: f64,
    pub x: Xf,
    pub fov: f64,
    pub weight: f64,
    pub ease: Ease,
    pub dir: Dir,
    pub handles: [f32; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub id: NodeId,
    pub name: String,
    pub kind: Kind,
    pub target: NodeId,
    pub enabled: bool,
    /// In time order.
    pub keys: Vec<Key>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub id: NodeId,
    pub name: String,
    pub frame: f64,
    pub value: String,
}

/// Tracks over the clip's own, added to them or instead of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub id: NodeId,
    pub name: String,
    pub additive: bool,
    pub weight: f64,
    pub enabled: bool,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// A chain of joints reaches for a place.
    Ik,
    /// A joint points at a place.
    Aim,
    /// A joint turns no further.
    Limit,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Constraint {
    pub id: NodeId,
    pub name: String,
    pub rule: Rule,
    /// Joint of the part that is placed, pointed or limited.
    pub target: NodeId,
    /// Joints above it that bend.
    pub chain: usize,
    /// Scene node it follows; its goal keys are then an offset.
    pub follows: Option<NodeId>,
    pub orient: bool,
    pub pole: Vec3,
    pub axis: Vec3,
    pub min: Vec3,
    pub max: Vec3,
    pub weight: f64,
    pub enabled: bool,
    pub goal: Option<Track>,
}

/// Another clip, used as it is: it is never copied or changed.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipRef {
    pub id: NodeId,
    pub name: String,
    pub source: String,
    pub start: f64,
    /// In frames of the source.
    pub offset: f64,
    pub duration: f64,
    pub speed: f64,
    pub repeat: f64,
    pub additive: bool,
    pub fade_in: f64,
    pub fade_out: f64,
    pub weight: f64,
    pub enabled: bool,
}

/// Another rig of the scene that plays its own clips.
#[derive(Clone, Debug, PartialEq)]
pub struct Actor {
    pub id: NodeId,
    pub name: String,
    pub rig: NodeId,
    pub fingerprint: String,
    pub enabled: bool,
    pub refs: Vec<ClipRef>,
    pub path: Option<Track>,
}

/// Something the scene does at an instant: particles, sound, light, focus.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub id: NodeId,
    pub name: String,
    pub frame: f64,
    pub kind: String,
    pub target: String,
    pub value: f64,
    pub duration: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub id: NodeId,
    pub name: String,
    pub scene: String,
    pub rig: NodeId,
    pub fingerprint: String,
    pub fps: f64,
    pub length: f64,
    pub looped: bool,
    pub priority: String,
    pub controlled: bool,
    /// Largest error an export may have.
    pub tolerance: (f32, f32),
    pub tracks: Vec<Track>,
    pub markers: Vec<Marker>,
    pub layers: Vec<Layer>,
    pub constraints: Vec<Constraint>,
    pub refs: Vec<ClipRef>,
    pub actors: Vec<Actor>,
    pub cues: Vec<Cue>,
}

pub fn root(doc: &Document) -> Option<&Node> {
    doc.roots.iter().filter_map(|r| doc.get(r)).find(|n| n.class == "Clip")
}

fn key(n: &Node) -> Key {
    let (a, b) = (vec2(n, "HandleOut"), vec2(n, "HandleIn"));
    Key {
        id: n.id.clone(),
        frame: num(n, "Frame"),
        x: cframe(n, "CFrame").into(),
        fov: num(n, "Fov"),
        weight: num(n, "Weight"),
        ease: Ease::named(&get(n, "Ease")),
        dir: Dir::named(&get(n, "Direction")),
        handles: [a.x, a.y, b.x, b.y],
    }
}

fn track(doc: &Document, t: &Node) -> Track {
    let mut keys: Vec<Key> = t.children.iter().filter_map(|i| doc.get(i)).filter(|n| n.class == "Key").map(key).collect();
    keys.sort_by(|a, b| a.frame.total_cmp(&b.frame));
    Track { id: t.id.clone(), name: t.name.clone(), kind: Kind::named(&get(t, "Kind")), target: NodeId::from_raw(get(t, "Target")), enabled: flag(t, "Enabled"), keys }
}

fn clip_ref(n: &Node) -> ClipRef {
    ClipRef {
        id: n.id.clone(),
        name: n.name.clone(),
        source: get(n, "Source"),
        start: num(n, "Start"),
        offset: num(n, "Offset").max(0.0),
        duration: num(n, "Duration").max(0.0),
        speed: num(n, "Speed").clamp(0.05, 20.0),
        repeat: num(n, "Repeat").round().clamp(1.0, 1000.0),
        additive: get(n, "Mode") == "Additive",
        fade_in: num(n, "FadeIn").max(0.0),
        fade_out: num(n, "FadeOut").max(0.0),
        weight: num(n, "Weight").clamp(0.0, 1.0),
        enabled: flag(n, "Enabled"),
    }
}

fn constraint(doc: &Document, n: &Node) -> Constraint {
    Constraint {
        id: n.id.clone(),
        name: n.name.clone(),
        rule: match get(n, "Type").as_str() {
            "Aim" => Rule::Aim,
            "Limit" => Rule::Limit,
            _ => Rule::Ik,
        },
        target: NodeId::from_raw(get(n, "Target")),
        chain: num(n, "Chain").round().clamp(1.0, 32.0) as usize,
        follows: Some(get(n, "GoalNode")).filter(|g| !g.is_empty()).map(NodeId::from_raw),
        orient: flag(n, "Orient"),
        pole: v3(vec3(n, "Pole")),
        axis: v3(vec3(n, "Axis")),
        min: v3(vec3(n, "Min")),
        max: v3(vec3(n, "Max")),
        weight: num(n, "Weight").clamp(0.0, 1.0),
        enabled: flag(n, "Enabled"),
        goal: n.children.iter().filter_map(|i| doc.get(i)).find(|c| c.class == "Track").map(|t| track(doc, t)),
    }
}

impl Clip {
    pub fn read(doc: &Document) -> Result<Clip, String> {
        let c = root(doc).ok_or("el documento no tiene clip")?;
        let under = |n: &Node, class: &'static str| -> Vec<&Node> { n.children.iter().filter_map(|i| doc.get(i)).filter(|n| n.class == class).collect() };
        let kids = |class: &'static str| under(c, class).into_iter();
        let tracks = kids("Track").map(|t| track(doc, t)).collect();
        let layers = kids("Layer")
            .map(|n| Layer {
                id: n.id.clone(),
                name: n.name.clone(),
                additive: get(n, "Mode") == "Additive",
                weight: num(n, "Weight").clamp(0.0, 1.0),
                enabled: flag(n, "Enabled"),
                tracks: under(n, "Track").into_iter().map(|t| track(doc, t)).collect(),
            })
            .collect();
        let actors = kids("Actor")
            .map(|n| Actor {
                id: n.id.clone(),
                name: n.name.clone(),
                rig: NodeId::from_raw(get(n, "Rig")),
                fingerprint: get(n, "Fingerprint"),
                enabled: flag(n, "Enabled"),
                refs: by_start(under(n, "ClipRef").into_iter().map(clip_ref).collect()),
                path: under(n, "Track").first().map(|t| track(doc, t)),
            })
            .collect();
        let mut cues: Vec<Cue> =
            kids("Cue").map(|n| Cue { id: n.id.clone(), name: n.name.clone(), frame: num(n, "Frame"), kind: get(n, "Kind"), target: get(n, "Target"), value: num(n, "Value"), duration: num(n, "Duration") }).collect();
        cues.sort_by(|a, b| a.frame.total_cmp(&b.frame));
        let mut markers: Vec<Marker> = kids("Marker").map(|n| Marker { id: n.id.clone(), name: n.name.clone(), frame: num(n, "Frame"), value: get(n, "Value") }).collect();
        markers.sort_by(|a, b| a.frame.total_cmp(&b.frame));
        Ok(Clip {
            id: c.id.clone(),
            name: c.name.clone(),
            scene: get(c, "Scene"),
            rig: NodeId::from_raw(get(c, "Rig")),
            fingerprint: get(c, "Fingerprint"),
            fps: num(c, "Fps"),
            length: num(c, "Length"),
            looped: flag(c, "Loop"),
            priority: get(c, "Priority"),
            controlled: get(c, "RootMotion") == "Controlled",
            tolerance: (num(c, "BakeStuds").clamp(1e-4, 1.0) as f32, num(c, "BakeDegrees").clamp(0.01, 45.0) as f32),
            tracks,
            markers,
            layers,
            constraints: kids("Constraint").map(|n| constraint(doc, n)).collect(),
            refs: by_start(kids("ClipRef").map(clip_ref).collect()),
            actors,
            cues,
        })
    }

    pub fn seconds(&self) -> f64 {
        self.length / self.fps
    }

    pub fn track(&self, kind: Kind, target: &NodeId) -> Option<&Track> {
        if kind == Kind::Goal {
            return self.constraints.iter().find(|c| &c.id == target)?.goal.as_ref();
        }
        self.tracks.iter().find(|t| t.kind == kind && (kind == Kind::Model || &t.target == target))
    }

    /// The track of a joint in a layer, or in the clip itself.
    pub fn track_in(&self, layer: Option<&NodeId>, kind: Kind, target: &NodeId) -> Option<&Track> {
        match layer.filter(|_| kind == Kind::Joint) {
            Some(l) => self.layers.iter().find(|x| &x.id == l)?.tracks.iter().find(|t| &t.target == target),
            None => self.track(kind, target),
        }
    }

    /// Every track with the node it is in and its name, when that is not the
    /// clip itself.
    pub fn all(&self) -> Vec<(Option<&NodeId>, &str, &Track)> {
        let mut v: Vec<_> = self.tracks.iter().map(|t| (None, "", t)).collect();
        v.extend(self.layers.iter().flat_map(|l| l.tracks.iter().map(move |t| (Some(&l.id), l.name.as_str(), t))));
        v.extend(self.constraints.iter().filter_map(|c| Some((Some(&c.id), c.name.as_str(), c.goal.as_ref()?))));
        v.extend(self.actors.iter().filter_map(|a| Some((Some(&a.id), a.name.as_str(), a.path.as_ref()?))));
        v
    }

    /// Whether what the keys say is all there is.
    pub fn plain(&self) -> bool {
        self.refs.is_empty() && !self.layers.iter().any(|l| l.enabled && !l.tracks.is_empty()) && !self.constraints.iter().any(|c| c.enabled)
    }

    /// A frame of playback back inside the clip.
    pub fn wrap(&self, frame: f64) -> f64 {
        if self.looped && self.length > 0.0 {
            frame.rem_euclid(self.length)
        } else {
            frame.clamp(0.0, self.length)
        }
    }

    /// Joint transforms the keys and layers say, over some others. Joints
    /// without keys stay at rest.
    pub fn transforms_over(&self, mut below: BTreeMap<NodeId, Xf>, frame: f64) -> BTreeMap<NodeId, Xf> {
        for t in self.tracks.iter().filter(|t| t.kind == Kind::Joint && t.enabled) {
            if let Some((x, _)) = t.at(frame) {
                below.insert(t.target.clone(), x);
            }
        }
        for l in self.layers.iter().filter(|l| l.enabled) {
            for t in l.tracks.iter().filter(|t| t.kind == Kind::Joint && t.enabled) {
                if let Some((x, _)) = t.at(frame) {
                    let was = below.get(&t.target).copied().unwrap_or(Xf::ID);
                    below.insert(t.target.clone(), mixed(was, x, l.weight, l.additive));
                }
            }
        }
        below
    }

    pub fn transforms(&self, frame: f64) -> BTreeMap<NodeId, Xf> {
        self.transforms_over(BTreeMap::new(), frame)
    }

    /// How far the clip carries the model, when it does.
    pub fn displacement(&self, frame: f64) -> Xf {
        let t = self.tracks.iter().find(|t| t.kind == Kind::Model && t.enabled).filter(|_| self.controlled);
        t.and_then(|t| t.at(frame)).map_or(Xf::ID, |v| v.0)
    }

    pub fn camera(&self, frame: f64) -> Option<(Xf, f64)> {
        self.tracks.iter().find(|t| t.kind == Kind::Camera && t.enabled)?.at(frame)
    }

    /// Every instant with a key, in order.
    pub fn key_frames(&self) -> Vec<f64> {
        let mut v: Vec<f64> = self.all().into_iter().flat_map(|t| t.2.keys.iter().map(|k| k.frame)).collect();
        v.sort_by(f64::total_cmp);
        v.dedup_by(|a, b| (*a - *b).abs() < SAME);
        v
    }
}

impl Track {
    pub fn key_at(&self, frame: f64) -> Option<&Key> {
        self.keys.iter().find(|k| (k.frame - frame).abs() < SAME)
    }

    /// Value and field of view. Before the first key and after the last one
    /// it holds.
    pub fn at(&self, frame: f64) -> Option<(Xf, f64)> {
        let (a, b, t) = self.around(frame)?;
        Some((if t == 0.0 { a.x } else { blend(a.x, b.x, t as f32) }, a.fov + (b.fov - a.fov) * t))
    }

    /// How much a goal pulls.
    pub fn weight(&self, frame: f64) -> f64 {
        self.around(frame).map_or(1.0, |(a, b, t)| (a.weight + (b.weight - a.weight) * t).clamp(0.0, 1.0))
    }

    /// The keys around a frame, and how far it is from one to the other.
    fn around(&self, frame: f64) -> Option<(&Key, &Key, f64)> {
        let next = self.keys.partition_point(|k| k.frame <= frame + 1e-9);
        let Some(a) = next.checked_sub(1).and_then(|i| self.keys.get(i)) else {
            return self.keys.first().map(|k| (k, k, 0.0));
        };
        let Some(b) = self.keys.get(next) else {
            return Some((a, a, 0.0));
        };
        Some((a, b, ease(a.ease, a.dir, a.handles, (frame - a.frame) / (b.frame - a.frame))))
    }

    /// Position and continuous Euler degrees at each frame, for curves.
    pub fn channels(&self, frames: impl Iterator<Item = f64>) -> Vec<[f32; 6]> {
        let mut last: Option<[f32; 3]> = None;
        frames
            .filter_map(|f| self.at(f))
            .map(|(x, _)| {
                let e = euler_near(x, last.unwrap_or_default());
                last = Some(e);
                [x.p.x, x.p.y, x.p.z, e[0], e[1], e[2]]
            })
            .collect()
    }
}

fn by_start(mut v: Vec<ClipRef>) -> Vec<ClipRef> {
    v.sort_by(|a, b| a.start.total_cmp(&b.start));
    v
}

/// A value over another one, added to it or instead of it.
pub fn mixed(below: Xf, x: Xf, weight: f64, additive: bool) -> Xf {
    match additive {
        true => below * blend(Xf::ID, x, weight as f32),
        false => blend(below, x, weight as f32),
    }
}

/// [`rig::mix`], but curves may overshoot their keys.
pub fn blend(a: Xf, b: Xf, t: f32) -> Xf {
    if (0.0..=1.0).contains(&t) {
        return rig::mix(a, b, t);
    }
    let b_q = if a.q.dot(b.q) < 0.0 { -b.q } else { b.q };
    let (axis, angle) = (a.q.conjugate() * b_q).normalize().to_axis_angle();
    Xf::new(a.p + (b.p - a.p) * t, a.q * creativity_scene::xf::Quat::from_axis_angle(axis, angle * t))
}

/// The Euler angles of a rotation closest to some others. The same rotation
/// has infinitely many; picking the closest keeps curves free of jumps.
pub fn euler_near(x: Xf, near: [f32; 3]) -> [f32; 3] {
    let e = to_euler(CFrame::from(x));
    let twin = [180.0 - e[0], e[1] + 180.0, e[2] + 180.0];
    let turn = |v: [f32; 3]| std::array::from_fn::<f32, 3, _>(|i| v[i] - ((v[i] - near[i]) / 360.0).round() * 360.0);
    let far = |v: &[f32; 3]| (0..3).map(|i| (v[i] - near[i]).abs()).sum::<f32>();
    let (a, b) = (turn(e), turn(twin));
    if far(&b) + 1e-3 < far(&a) {
        b
    } else {
        a
    }
}

pub use crate::eval::Bound;

/// What makes a clip invalid by itself, as (node, message).
pub fn check(doc: &Document) -> Vec<(NodeId, String)> {
    let mut out = Vec::new();
    if doc.kind != DocumentKind::Animation {
        return out;
    }
    let clips: Vec<&NodeId> = doc.roots.iter().collect();
    if clips.len() != 1 {
        out.push((clips.get(1).map_or_else(|| NodeId::from_raw(""), |i| (*i).clone()), "un documento de animación tiene un solo clip".into()));
    }
    for n in doc.nodes.values() {
        let parent = n.parent.as_ref().and_then(|p| doc.get(p)).map(|p| p.class.as_str());
        if !is_temporal(&n.class) {
            out.push((n.id.clone(), format!("la clase {} no existe en una animación", n.class)));
            continue;
        }
        if !can_hold(parent, &n.class) {
            out.push((n.id.clone(), format!("{} no puede estar en {}", n.class, parent.unwrap_or("la raíz"))));
        }
        for (k, v) in &n.properties {
            if let Err(e) = check_property(&n.class, k, v) {
                out.push((n.id.clone(), e));
            }
        }
    }
    let Ok(c) = Clip::read(doc) else { return out };
    if c.seconds() > MAX_SECONDS {
        out.push((c.id.clone(), format!("el clip dura más de {MAX_SECONDS} segundos")));
    }
    if c.all().iter().map(|t| t.2.keys.len()).sum::<usize>() > MAX_KEYS {
        out.push((c.id.clone(), format!("el clip tiene más de {MAX_KEYS} claves")));
    }
    let mut seen = BTreeSet::new();
    for (owner, _, t) in c.all() {
        let who = if matches!(t.kind, Kind::Model | Kind::Camera) { String::new() } else { t.target.to_string() };
        if !seen.insert((owner, t.kind, who)) {
            out.push((t.id.clone(), format!("«{}» tiene dos pistas", t.name)));
        }
        for w in t.keys.windows(2) {
            if w[1].frame - w[0].frame < SAME {
                out.push((w[1].id.clone(), format!("«{}» tiene dos claves en el fotograma {}", t.name, w[1].frame)));
            }
        }
    }
    for n in doc.nodes.values().filter(|n| n.class == "Track") {
        let Some(p) = n.parent.as_ref().and_then(|p| doc.get(p)) else {
            continue;
        };
        let k = Kind::named(&get(n, "Kind"));
        let ok = match p.class.as_str() {
            "Layer" => k == Kind::Joint,
            "Constraint" => k == Kind::Goal && p.children.len() == 1,
            "Actor" => k == Kind::Model && p.children.iter().filter(|c| doc.get(c).is_some_and(|c| c.class == "Track")).count() == 1,
            _ => k != Kind::Goal,
        };
        if !ok {
            out.push((n.id.clone(), format!("la pista «{}» no puede estar en «{}»", n.name, p.name)));
        }
    }
    for k in &c.constraints {
        if k.min.cmpgt(k.max).any() {
            out.push((k.id.clone(), format!("«{}» tiene un giro mínimo mayor que el máximo", k.name)));
        }
        if k.rule == Rule::Aim && k.axis.length() < 1e-4 {
            out.push((k.id.clone(), format!("«{}» no tiene eje que apuntar", k.name)));
        }
    }
    let inside = |f: f64| f >= -SAME && f <= c.length + SAME;
    for (id, name, f) in
        c.all().into_iter().flat_map(|(_, _, t)| t.keys.iter().map(move |k| (&k.id, &t.name, k.frame))).chain(c.markers.iter().map(|m| (&m.id, &m.name, m.frame))).chain(c.cues.iter().map(|m| (&m.id, &m.name, m.frame)))
    {
        if !inside(f) {
            out.push((id.clone(), format!("«{name}» tiene algo en el fotograma {f}, fuera del clip")));
        }
    }
    out
}

/// Refuse commands that would leave a clip malformed.
pub fn accept(doc: &Document, c: &creativity_commands::Command) -> Result<(), String> {
    let mut after = doc.clone();
    c.clone().apply(&mut after).map_err(|e| e.to_string())?;
    let before = check(doc);
    match check(&after).into_iter().find(|p| !before.contains(p)) {
        Some((_, why)) => Err(why),
        None => Ok(()),
    }
}

#[cfg(test)]
pub mod testing {
    use super::*;
    use crate::{ops, template};
    use creativity_core::ProjectId;

    /// A scene with the R15 template and an empty one-second clip over it.
    pub fn r15() -> (Document, Document) {
        let mut s = Document::new_scene(ProjectId::new(), "Escena");
        let (m, c) = template::rig("R15").unwrap();
        c.apply(&mut s).unwrap();
        let d = ops::new_clip(&s, &m, "Clip", 30.0, 1.0).unwrap();
        (s, d)
    }
    pub fn joint(s: &Document, d: &Document, part: &str) -> NodeId {
        let b = Bound::loose(d, s).unwrap();
        let j = b.rig.joints.iter().find(|j| s.nodes[&j.part1].name == part).unwrap();
        j.id.clone()
    }
    pub fn run(d: &mut Document, c: creativity_commands::Command) {
        accept(d, &c).unwrap();
        c.apply(d).unwrap();
    }
    pub fn turn(deg: f32) -> Xf {
        Xf::new(creativity_scene::xf::Vec3::ZERO, creativity_scene::xf::Quat::from_rotation_x(deg.to_radians()))
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;
    use crate::ops;
    use creativity_core::Value;
    use creativity_scene::ops as sops;
    use creativity_scene::scene::world;
    use creativity_scene::xf::{Quat, Vec3};

    #[test]
    fn keys_hold_at_the_ends_ease_between_and_take_the_short_way() {
        let (s, mut d) = r15();
        let j = joint(&s, &d, "RightUpperArm");
        for (f, a) in [(5.0, 170.0), (15.0, -170.0)] {
            let c = ops::set_key(&d, Kind::Joint, &j, "RightUpperArm", f, turn(a), None).unwrap();
            run(&mut d, c);
        }
        let b = Bound::new(&d, &s).unwrap();
        let at = |f: f64| to_euler(b.clip.transforms(f)[&j].into())[0];
        let ang = |f: f64| b.clip.transforms(f)[&j].q.angle_between(turn(180.0).q).to_degrees();
        assert!((b.clip.transforms(0.0)[&j].q.angle_between(turn(170.0).q)).abs() < 1e-3, "held before");
        assert!((b.clip.transforms(29.0)[&j].q.angle_between(turn(-170.0).q)).abs() < 1e-3, "held after");
        assert!(ang(10.0) < 0.1, "through 180, not through 0: {}", at(10.0));
        // The curve the user sees has no 340° jump.
        let t = b.clip.track(Kind::Joint, &j).unwrap();
        let ch = t.channels((0..=60).map(|i| i as f64 / 2.0));
        assert!(ch.windows(2).all(|w| (0..3).all(|i| (w[1][3 + i] - w[0][3 + i]).abs() < 15.0)), "{ch:?}");
    }

    #[test]
    fn parts_follow_their_joints_and_props_follow_their_welds() {
        let (mut s, _) = r15();
        let rig_root = s.roots[0].clone();
        let hand = s.nodes.values().find(|n| n.name == "RightHand").unwrap().id.clone();
        // A sword in another model, welded to the hand.
        let (sword, c) = sops::create(&s, None, Node::new("Part", "Espada"), Xf::at(world(&s, &hand).p + Vec3::new(0.0, 0.0, -1.0))).unwrap();
        c.apply(&mut s).unwrap();
        let (_, c) = sops::joint(&s, "WeldConstraint", &hand, &sword).unwrap();
        c.apply(&mut s).unwrap();
        let mut d = ops::new_clip(&s, &rig_root, "Clip", 30.0, 1.0).unwrap();
        let j = joint(&s, &d, "RightUpperArm");
        let c = ops::set_key(&d, Kind::Joint, &j, "RightUpperArm", 0.0, turn(90.0), None).unwrap();
        run(&mut d, c);
        let b = Bound::new(&d, &s).unwrap();
        let after = b.scene_at(0.0);
        let rel = |doc: &Document| world(doc, &hand).inv() * world(doc, &sword);
        assert!(world(&s, &hand).p.distance(world(&after, &hand).p) > 1.0);
        assert!(rel(&s).p.distance(rel(&after).p) < 1e-3, "the sword stays in the hand");
        // The shoulder itself did not move.
        let piv = b.pivot(&j, 0.0).unwrap();
        let up = s.nodes.values().find(|n| n.name == "RightUpperArm").unwrap().id.clone();
        let jn = b.rig.joints.iter().find(|x| x.id == j).unwrap();
        assert!((world(&after, &up) * Xf::from(jn.c1)).p.distance(piv.p) < 1e-3);
    }

    #[test]
    fn the_model_moves_only_when_the_clip_controls_it() {
        let (s, mut d) = r15();
        let none = NodeId::from_raw("");
        for (f, z) in [(0.0, 0.0), (30.0, -6.0)] {
            let c = ops::set_key(&d, Kind::Model, &none, "Modelo", f, Xf::at(Vec3::new(0.0, 0.0, z)), None).unwrap();
            run(&mut d, c);
        }
        let root_at = |d: &Document| {
            let b = Bound::new(d, &s).unwrap();
            b.pose(15.0)[&b.rig.root].p.z - b.root_at_rest().p.z
        };
        assert_eq!(root_at(&d), 0.0);
        let id = root(&d).unwrap().id.clone();
        run(&mut d, ops::set(&id, "RootMotion", Value::enum_item("AnmRootMotion", "Controlled")));
        assert!((root_at(&d) + 3.0).abs() < 1e-4);
    }

    #[test]
    fn another_topology_is_refused_and_bad_documents_are_named() {
        let (mut s, mut d) = r15();
        let j = joint(&s, &d, "Head");
        let c = ops::set_key(&d, Kind::Joint, &j, "Head", 3.0, turn(5.0), None).unwrap();
        run(&mut d, c);
        assert!(Bound::new(&d, &s).is_ok());
        let dup = Node::new("Key", "x").prop("Frame", Value::Number(3.0));
        let t = Clip::read(&d).unwrap().tracks[0].id.clone();
        let bad = creativity_commands::Command::CreateNode { node: dup, parent: Some(t), index: None };
        assert!(accept(&d, &bad).unwrap_err().contains("dos claves"));
        let out = creativity_commands::Command::SetProperty { id: Clip::read(&d).unwrap().tracks[0].keys[0].id.clone(), property: "Frame".into(), value: Some(Value::Number(99.0)) };
        assert!(accept(&d, &out).unwrap_err().contains("fuera del clip"));
        creativity_commands::Command::DeleteNode { id: j }.apply(&mut s).unwrap();
        assert!(Bound::new(&d, &s).err().unwrap().contains("rig cambió"));
        assert_eq!(Bound::loose(&d, &s).unwrap().problems().len(), 1);
    }

    #[test]
    fn angles_stay_close_to_the_ones_before() {
        for (x, near) in [(370.0f32, 350.0f32), (-200.0, -190.0), (95.0, 85.0)] {
            let e = euler_near(turn(x), [near, 0.0, 0.0]);
            assert!((e[0] - x).abs() < 0.05 && e[1].abs() < 0.05, "{x}: {e:?}");
            assert!(Xf::from(creativity_scene::xf::from_euler([0.0; 3], e)).q.angle_between(turn(x).q) < 1e-2);
        }
        let over = blend(Xf::ID, Xf::new(Vec3::X, Quat::from_rotation_y(1.0)), 1.5);
        assert!((over.p.x - 1.5).abs() < 1e-5 && (over.q.angle_between(Quat::from_rotation_y(1.5))) < 1e-3);
    }
}
