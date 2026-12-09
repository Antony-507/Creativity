//! Editing a clip, as commands.

use crate::clip::{root, Bound, Clip, Kind, SAME};
use creativity_commands::Command;
use creativity_core::{CFrame, NodeId, Value};
use creativity_document::{Document, Node};
use creativity_graphics::schema::{cframe, get, num};
use creativity_scene::rig::{self, RigDocument};
use creativity_scene::xf::{Quat, Vec3, Xf};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub type R<T> = Result<T, String>;

pub fn set(id: &NodeId, p: &str, v: Value) -> Command {
    Command::SetProperty { id: id.clone(), property: p.into(), value: Some(v) }
}

pub fn group(label: impl Into<String>, commands: Vec<Command>) -> Command {
    Command::Group { label: label.into(), commands }
}

pub(crate) fn cf(x: Xf) -> Value {
    Value::CFrame(CFrame::from(x))
}

pub(crate) fn n(v: f64) -> Value {
    Value::Number(v)
}

pub(crate) fn clip_id(doc: &Document) -> R<NodeId> {
    root(doc).map(|n| n.id.clone()).ok_or_else(|| "el documento no tiene clip".into())
}

/// Several steps as one command, each seeing the ones before.
pub(crate) fn chain(doc: &Document, label: &str, steps: impl FnOnce(&mut Document, &mut Vec<Command>) -> R<()>) -> R<Command> {
    let mut d = doc.clone();
    let mut out = Vec::new();
    steps(&mut d, &mut out)?;
    Ok(group(label, out))
}

pub(crate) fn push(d: &mut Document, out: &mut Vec<Command>, c: Command) -> R<()> {
    c.clone().apply(d).map_err(|e| e.to_string())?;
    out.push(c);
    Ok(())
}

/// Poses find their part by name in Studio.
pub fn unique_names(scene: &Document, r: &RigDocument) -> R<()> {
    let mut seen = BTreeSet::new();
    for id in std::iter::once(&r.root).chain(r.joints.iter().map(|j| &j.part1)) {
        if !seen.insert(scene.nodes[id].name.clone()) {
            return Err(format!("el rig tiene dos piezas llamadas «{}»: Roblox las confundiría", scene.nodes[id].name));
        }
    }
    Ok(())
}

pub fn new_clip(scene: &Document, model: &NodeId, name: &str, fps: f64, seconds: f64) -> R<Document> {
    let r = rig::read(scene, model)?;
    unique_names(scene, &r)?;
    let mut d = Document::new_animation(scene.project_id.clone(), name);
    let c = Node::new("Clip", name)
        .prop("Scene", Value::String(scene.document_id.to_string()))
        .prop("Rig", Value::String(model.to_string()))
        .prop("Fingerprint", Value::String(r.fingerprint))
        .prop("Fps", n(fps))
        .prop("Length", n((fps * seconds).round().max(1.0)));
    d.insert(c, None, None).map_err(|e| e.to_string())?;
    match crate::clip::check(&d).into_iter().next() {
        Some((_, why)) => Err(why),
        None => Ok(d),
    }
}

/// The track of a target in the clip or in one of its nodes, made if there is
/// none.
fn track(d: &mut Document, out: &mut Vec<Command>, owner: Option<&NodeId>, kind: Kind, target: &NodeId, name: &str) -> R<NodeId> {
    let c = Clip::read(d)?;
    let owner = if kind == Kind::Goal { Some(target) } else { owner };
    if let Some((_, _, t)) = c.all().into_iter().find(|(o, _, t)| *o == owner && t.kind == kind && (kind == Kind::Model || &t.target == target)) {
        return Ok(t.id.clone());
    }
    let node = Node::new("Track", name).prop("Kind", Value::enum_item("AnmKind", kind.name())).prop("Target", Value::String(target.to_string()));
    let id = node.id.clone();
    push(d, out, Command::CreateNode { node, parent: Some(owner.cloned().unwrap_or(c.id)), index: None })?;
    Ok(id)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn put(d: &mut Document, out: &mut Vec<Command>, owner: Option<&NodeId>, kind: Kind, target: &NodeId, name: &str, frame: f64, x: Xf, fov: Option<f64>) -> R<NodeId> {
    let t = track(d, out, owner, kind, target, name)?;
    let c = Clip::read(d)?;
    if !(-SAME..=c.length + SAME).contains(&frame) {
        return Err(format!("el fotograma {frame} está fuera del clip"));
    }
    let tr = c.all().into_iter().find(|x| x.2.id == t).unwrap().2;
    if let Some(k) = tr.key_at(frame) {
        push(d, out, set(&k.id, "CFrame", cf(x)))?;
        if let Some(f) = fov {
            push(d, out, set(&k.id, "Fov", n(f)))?;
        }
        return Ok(k.id.clone());
    }
    let mut node = Node::new("Key", "Clave").prop("Frame", n(frame)).prop("CFrame", cf(x));
    if let Some(f) = fov {
        node = node.prop("Fov", n(f));
    }
    // A key inside a curve keeps its style.
    if let Some(prev) = tr.keys.iter().rfind(|k| k.frame < frame).and_then(|k| d.get(&k.id)) {
        for p in ["Ease", "Direction", "HandleOut", "HandleIn"] {
            if let Some(v) = prev.get(p) {
                node = node.prop(p, v.clone());
            }
        }
    }
    let id = node.id.clone();
    push(d, out, Command::CreateNode { node, parent: Some(t), index: None })?;
    Ok(id)
}

pub fn set_key(doc: &Document, kind: Kind, target: &NodeId, name: &str, frame: f64, x: Xf, fov: Option<f64>) -> R<Command> {
    chain(doc, &format!("Clave de {name}"), |d, out| put(d, out, None, kind, target, name, frame, x, fov).map(|_| ()))
}

/// A key of a joint in a layer, or of an actor's path.
pub fn set_key_in(doc: &Document, owner: &NodeId, kind: Kind, target: &NodeId, name: &str, frame: f64, x: Xf) -> R<Command> {
    chain(doc, &format!("Clave de {name}"), |d, out| put(d, out, Some(owner), kind, target, name, frame, x, None).map(|_| ()))
}

/// Several joints at a frame, as (joint, part name, transform).
pub fn set_pose(doc: &Document, label: &str, frame: f64, pose: &[(NodeId, String, Xf)]) -> R<Command> {
    chain(doc, label, |d, out| pose.iter().try_for_each(|(j, name, x)| put(d, out, None, Kind::Joint, j, name, frame, *x, None).map(|_| ())))
}

/// Drop nodes of the clip; a track left without keys goes too.
pub fn delete(doc: &Document, ids: &[NodeId]) -> Command {
    let mut gone: BTreeSet<NodeId> = BTreeSet::new();
    for node in ids.iter().filter_map(|i| doc.get(i)).filter(|n| n.class != "Clip") {
        let emptied = node.parent.as_ref().and_then(|p| doc.get(p)).filter(|t| t.class == "Track" && t.children.iter().all(|k| ids.contains(k)));
        gone.insert(emptied.map_or(node.id.clone(), |t| t.id.clone()));
    }
    let roots = gone.iter().filter(|i| doc.nodes[*i].parent.as_ref().is_none_or(|p| !gone.contains(p)));
    group("Eliminar", roots.map(|i| Command::DeleteNode { id: i.clone() }).collect())
}

/// Property with the frame something is at.
pub(crate) fn timed(class: &str) -> Option<&'static str> {
    match class {
        "Key" | "Marker" | "Cue" => Some("Frame"),
        "ClipRef" => Some("Start"),
        _ => None,
    }
}

fn at_frame(doc: &Document, id: &NodeId, f: f64) -> Command {
    set(id, doc.get(id).and_then(|n| timed(&n.class)).unwrap_or("Frame"), n(f))
}

fn frames(doc: &Document, ids: &[NodeId]) -> Vec<(NodeId, f64)> {
    ids.iter().filter_map(|i| doc.get(i)).filter_map(|n| Some((n.id.clone(), num(n, timed(&n.class)?)))).collect()
}

/// Move keys and markers in time. A key that lands on another of its track
/// replaces it; nothing leaves the clip.
fn place(doc: &Document, label: &str, to: &[(NodeId, f64)]) -> R<Command> {
    let c = Clip::read(doc)?;
    let moved: BTreeMap<&NodeId, f64> = to.iter().map(|(i, f)| (i, *f)).collect();
    let mut out = Vec::new();
    for (_, _, t) in c.all() {
        let mut landed: Vec<f64> = Vec::new();
        for k in t.keys.iter().filter(|k| moved.contains_key(&k.id)) {
            let f = moved[&k.id];
            if landed.iter().any(|g| (g - f).abs() < SAME) {
                return Err("dos claves de la misma pista acabarían en el mismo fotograma".into());
            }
            landed.push(f);
        }
        for k in t.keys.iter().filter(|k| !moved.contains_key(&k.id)) {
            if landed.iter().any(|g| (g - k.frame).abs() < SAME) {
                out.push(Command::DeleteNode { id: k.id.clone() });
            }
        }
    }
    for (id, f) in to {
        if !(-SAME..=c.length + SAME).contains(f) {
            return Err("algo quedaría fuera del clip".into());
        }
        out.push(at_frame(doc, id, f.clamp(0.0, c.length)));
    }
    Ok(group(label, out))
}

/// Shift in time, stopping at the ends of the clip.
pub fn shift(doc: &Document, ids: &[NodeId], by: f64) -> R<Command> {
    let c = Clip::read(doc)?;
    let f = frames(doc, ids);
    if f.is_empty() {
        return Err("selecciona claves".into());
    }
    let (lo, hi) = f.iter().fold((f64::MAX, f64::MIN), |(l, h), (_, f)| (l.min(*f), h.max(*f)));
    let by = by.max(-lo).min((c.length - hi).max(-lo));
    place(doc, "Mover claves", &f.into_iter().map(|(i, f)| (i, f + by)).collect::<Vec<_>>())
}

/// Stretch in time around a frame, to whole frames if asked.
pub fn stretch(doc: &Document, ids: &[NodeId], pivot: f64, k: f64, whole: bool) -> R<Command> {
    if !(k.is_finite() && k > 0.0) {
        return Err("la escala debe ser mayor que cero".into());
    }
    let at = |f: f64| pivot + (f - pivot) * k;
    let to: Vec<_> = frames(doc, ids).into_iter().map(|(i, f)| (i, if whole { at(f).round() } else { at(f) })).collect();
    if to.is_empty() {
        return Err("selecciona claves".into());
    }
    place(doc, "Escalar el tiempo", &to)
}

fn all_timed(doc: &Document) -> Vec<NodeId> {
    doc.nodes.values().filter(|n| timed(&n.class).is_some()).map(|n| n.id.clone()).collect()
}

/// Lengths in frames that stretch with the clip, without the ones in frames of
/// another clip.
fn lengths(doc: &Document, k: f64) -> Vec<Command> {
    let mut out = Vec::new();
    for x in doc.nodes.values() {
        let props: &[&str] = match x.class.as_str() {
            "ClipRef" => &["FadeIn", "FadeOut"],
            "Cue" => &["Duration"],
            _ => &[],
        };
        out.extend(props.iter().map(|p| (p, num(x, p))).filter(|(_, v)| *v > 0.0).map(|(p, v)| set(&x.id, p, n(v * k))));
    }
    out
}

/// Make the whole clip last a different time. Markers stay on their poses.
pub fn retime(doc: &Document, length: f64) -> R<Command> {
    let c = Clip::read(doc)?;
    if !(length.is_finite() && length >= 1.0) {
        return Err("la duración debe ser de al menos un fotograma".into());
    }
    let k = length / c.length;
    let mut out = vec![set(&c.id, "Length", n(length))];
    out.extend(frames(doc, &all_timed(doc)).into_iter().map(|(i, f)| at_frame(doc, &i, f * k)));
    out.extend(lengths(doc, k));
    // The clips in use keep their place in the scene.
    out.extend(doc.nodes.values().filter(|x| x.class == "ClipRef").map(|x| set(&x.id, "Speed", n(num(x, "Speed") / k))));
    Ok(group("Cambiar la duración", out))
}

/// Change the frame rate without moving anything in time: frames may become
/// fractional. Returns how many did.
pub fn set_fps(doc: &Document, fps: f64) -> R<(usize, Command)> {
    let c = Clip::read(doc)?;
    if !(1.0..=240.0).contains(&fps) {
        return Err("los fotogramas por segundo van de 1 a 240".into());
    }
    let k = fps / c.fps;
    let f = frames(doc, &all_timed(doc));
    let off = f.iter().filter(|(_, f)| (f * k - (f * k).round()).abs() > SAME).count();
    let mut out = vec![set(&c.id, "Fps", n(fps)), set(&c.id, "Length", n(c.length * k))];
    out.extend(f.into_iter().map(|(i, f)| at_frame(doc, &i, f * k)));
    out.extend(lengths(doc, k));
    Ok((off, group(format!("{fps} fotogramas por segundo"), out)))
}

/// Round every key and marker to a whole frame. Returns the largest change,
/// in seconds.
pub fn to_whole_frames(doc: &Document) -> R<(f64, Command)> {
    let c = Clip::read(doc)?;
    let f = frames(doc, &all_timed(doc));
    let worst = f.iter().map(|(_, f)| (f - f.round()).abs()).fold(0.0, f64::max) / c.fps;
    let mut grown = doc.clone();
    let longer = set(&c.id, "Length", n((c.length - SAME).ceil()));
    longer.clone().apply(&mut grown).map_err(|e| e.to_string())?;
    let moved = place(&grown, "Ajustar a fotogramas", &f.into_iter().map(|(i, f)| (i, f.round())).collect::<Vec<_>>())?;
    Ok((worst, group("Ajustar a fotogramas", vec![longer, moved])))
}

/// Make the clip longer or shorter without stretching it. What would be left
/// outside is named, not cut.
pub fn set_length(doc: &Document, length: f64) -> R<Command> {
    let c = Clip::read(doc)?;
    let last = frames(doc, &all_timed(doc)).into_iter().map(|(_, f)| f).fold(0.0, f64::max);
    if last > length + SAME {
        return Err(format!("hay claves o marcadores hasta el fotograma {last}: muévelos o estira el clip"));
    }
    Ok(set(&c.id, "Length", n(length)))
}

pub fn set_ease(doc: &Document, keys: &[NodeId], ease: &str, direction: &str) -> Command {
    let keys = keys.iter().filter(|i| doc.get(i).is_some_and(|n| n.class == "Key"));
    group(format!("Aceleración {ease}"), keys.flat_map(|i| [set(i, "Ease", Value::enum_item("AnmEase", ease)), set(i, "Direction", Value::enum_item("AnmDirection", direction))]).collect())
}

pub fn add_marker(doc: &Document, frame: f64, name: &str, value: &str) -> R<(NodeId, Command)> {
    if name.trim().is_empty() {
        return Err("el marcador necesita un nombre".into());
    }
    let node = Node::new("Marker", name.trim()).prop("Frame", n(frame)).prop("Value", Value::String(value.into()));
    Ok((node.id.clone(), Command::CreateNode { node, parent: Some(clip_id(doc)?), index: None }))
}

// ---- copy and paste -------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Copied {
    tracks: Vec<CopiedTrack>,
    /// Frame from the first one, name, value.
    markers: Vec<(f64, String, String)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct CopiedTrack {
    kind: String,
    /// Layer, constraint or actor it is in.
    #[serde(default)]
    owner: Option<NodeId>,
    target: NodeId,
    name: String,
    keys: Vec<(f64, BTreeMap<String, Value>)>,
}

pub fn copy(doc: &Document, ids: &[NodeId]) -> R<Copied> {
    let c = Clip::read(doc)?;
    let first = frames(doc, ids).into_iter().map(|(_, f)| f).fold(f64::MAX, f64::min);
    let mut tracks = Vec::new();
    for (owner, _, t) in c.all() {
        let keys: Vec<_> = t.keys.iter().filter(|k| ids.contains(&k.id)).map(|k| (k.frame - first, doc.nodes[&k.id].properties.clone())).collect();
        if !keys.is_empty() {
            tracks.push(CopiedTrack { kind: t.kind.name().into(), owner: owner.cloned(), target: t.target.clone(), name: t.name.clone(), keys });
        }
    }
    let markers: Vec<_> = c.markers.iter().filter(|m| ids.contains(&m.id)).map(|m| (m.frame - first, m.name.clone(), m.value.clone())).collect();
    if tracks.is_empty() && markers.is_empty() {
        return Err("selecciona claves para copiarlas".into());
    }
    Ok(Copied { tracks, markers })
}

/// Paste starting at a frame, on the other side of the body if mirrored.
pub fn paste(doc: &Document, what: &Copied, frame: f64, mirror: Option<&Mirror>) -> R<(Vec<NodeId>, Command)> {
    let mut ids = Vec::new();
    let c = chain(doc, "Pegar claves", |d, out| {
        for t in &what.tracks {
            let kind = Kind::named(&t.kind);
            if t.owner.as_ref().is_some_and(|o| !d.contains(o)) {
                return Err(format!("lo que tenía a «{}» no está en este clip", t.name));
            }
            let (target, name) = match mirror.filter(|_| kind == Kind::Joint) {
                Some(m) => m.other(&t.target).ok_or_else(|| format!("«{}» no está en este rig", t.name))?,
                None => (t.target.clone(), t.name.clone()),
            };
            for (f, props) in &t.keys {
                let x = props.get("CFrame").and_then(Value::as_cframe).map_or(Xf::ID, Xf::from);
                let x = match mirror {
                    Some(m) if kind == Kind::Joint => m.flip(&t.target, x),
                    Some(_) => reflect(x),
                    None => x,
                };
                let id = put(d, out, t.owner.as_ref(), kind, &target, &name, frame + f, x, None)?;
                for (k, v) in props.iter().filter(|(k, _)| !matches!(k.as_str(), "Frame" | "CFrame")) {
                    push(d, out, set(&id, k, v.clone()))?;
                }
                ids.push(id);
            }
        }
        for (f, name, value) in &what.markers {
            let (id, c) = add_marker(d, frame + f, name, value)?;
            push(d, out, c)?;
            ids.push(id);
        }
        Ok(())
    })?;
    Ok((ids, c))
}

// ---- mirror ---------------------------------------------------------------

const SIDES: &[(&str, &str)] = &[("Left", "Right"), ("left", "right"), ("Izquierd", "Derech"), ("izquierd", "derech"), ("_L", "_R"), (".L", ".R"), ("L_", "R_")];

/// The same name on the other side, if it has one.
pub fn other_side(name: &str) -> Option<String> {
    SIDES.iter().find_map(|(l, r)| {
        let (a, b) = if name.contains(l) {
            (l, r)
        } else if name.contains(r) {
            (r, l)
        } else {
            return None;
        };
        Some(name.replacen(a, b, 1))
    })
}

/// Reflection across the plane between left and right.
pub fn reflect(x: Xf) -> Xf {
    Xf { p: Vec3::new(-x.p.x, x.p.y, x.p.z), q: Quat::from_xyzw(x.q.x, -x.q.y, -x.q.z, x.q.w) }
}

/// Pairs of joints of a rig.
pub struct Mirror {
    /// Joint → (paired joint, part name, rotation of its C0, of the pair's).
    pairs: BTreeMap<NodeId, (NodeId, String, Quat, Quat)>,
}

impl Mirror {
    pub fn new(scene: &Document, rig: &RigDocument) -> Self {
        let name = |j: &rig::Joint| scene.get(&j.part1).map_or(String::new(), |n| n.name.clone());
        let pairs = rig
            .joints
            .iter()
            .map(|j| {
                let o = other_side(&name(j)).and_then(|o| rig.joints.iter().find(|k| name(k) == o)).unwrap_or(j);
                (j.id.clone(), (o.id.clone(), name(o), Xf::from(j.c0).q, Xf::from(o.c0).q))
            })
            .collect();
        Self { pairs }
    }
    pub fn other(&self, joint: &NodeId) -> Option<(NodeId, String)> {
        self.pairs.get(joint).map(|p| (p.0.clone(), p.1.clone()))
    }
    /// A joint's transform, as its pair would have it: reflected in the axes of
    /// the part, not in those of the joint, which may be turned.
    pub fn flip(&self, joint: &NodeId, x: Xf) -> Xf {
        let Some((_, _, a, b)) = self.pairs.get(joint) else {
            return reflect(x);
        };
        let (a, b) = (Xf::new(Vec3::ZERO, *a), Xf::new(Vec3::ZERO, *b));
        b.inv() * reflect(a * x * a.inv()) * b
    }
}

/// Swap sides of the pose at a frame.
pub fn mirror_pose(doc: &Document, b: &Bound, layer: Option<&NodeId>, frame: f64) -> R<Command> {
    let m = Mirror::new(b.scene, &b.rig);
    let now = b.keyed(frame);
    let mut pose: Vec<_> = now.iter().filter_map(|(j, x)| m.other(j).map(|(o, name)| (o, name, m.flip(j, *x)))).collect();
    if pose.is_empty() {
        return Err("no hay pose que reflejar".into());
    }
    // The pair of a joint without keys is at rest.
    for j in now.keys() {
        if let Some(t) = b.clip.track(Kind::Joint, j).filter(|_| !pose.iter().any(|p| &p.0 == j)) {
            pose.push((j.clone(), t.name.clone(), Xf::ID));
        }
    }
    crate::mix::set_layered(doc, b, layer, "Reflejar pose", frame, &pose)
}

/// Every joint of the rig at a frame, as it looks.
pub fn full_pose(b: &Bound, frame: f64) -> Vec<(NodeId, String, Xf)> {
    let now = b.transforms(frame);
    b.rig.joints.iter().map(|j| (j.id.clone(), b.part_name(j), now.get(&j.id).copied().unwrap_or(Xf::ID))).collect()
}

// ---- saved poses ----------------------------------------------------------

/// Keep the pose at a frame: of the whole rig, or of some joints.
pub fn save_pose(doc: &Document, b: &Bound, frame: f64, name: &str, only: &[NodeId]) -> R<(NodeId, Command)> {
    let node = Node::new("SavedPose", if name.trim().is_empty() { "Pose" } else { name.trim() });
    let id = node.id.clone();
    let mut out = vec![Command::CreateNode { node, parent: Some(clip_id(doc)?), index: None }];
    for (j, part, x) in full_pose(b, frame).into_iter().filter(|(j, ..)| only.is_empty() || only.contains(j)) {
        out.push(Command::CreateNode { node: Node::new("PoseJoint", &part).prop("Target", Value::String(j.to_string())).prop("CFrame", cf(x)), parent: Some(id.clone()), index: None });
    }
    if out.len() == 1 {
        return Err("selecciona uniones del rig".into());
    }
    Ok((id, group("Guardar pose", out)))
}

pub fn apply_pose(doc: &Document, b: &Bound, layer: Option<&NodeId>, pose: &NodeId, frame: f64, mirrored: bool) -> R<Command> {
    let p = doc.get(pose).filter(|n| n.class == "SavedPose").ok_or("esa pose ya no existe")?;
    let m = Mirror::new(b.scene, &b.rig);
    let mut out = Vec::new();
    for k in p.children.iter().filter_map(|i| doc.get(i)) {
        let j = NodeId::from_raw(get(k, "Target"));
        let x: Xf = cframe(k, "CFrame").into();
        let (o, name) = m.other(&j).ok_or_else(|| format!("«{}» no está en este rig", k.name))?;
        out.push(if mirrored { (o, name, m.flip(&j, x)) } else { (j, k.name.clone(), x) });
    }
    crate::mix::set_layered(doc, b, layer, &format!("Pose {}", p.name), frame, &out)
}

// ---- rig version ----------------------------------------------------------

/// What accepting the rig as it is now would change.
#[derive(Debug)]
pub struct Relink {
    pub summary: Vec<String>,
    pub command: Command,
}

/// Point the clip at a rig's current joints: by identity, then by part name.
/// Refused when an animated joint has no counterpart.
pub fn relink(doc: &Document, scene: &Document, model: &NodeId) -> R<Relink> {
    let c = Clip::read(doc)?;
    let r = rig::read(scene, model)?;
    let name = |j: &rig::Joint| scene.nodes[&j.part1].name.clone();
    let (mut out, mut summary) = (Vec::new(), Vec::new());
    for k in c.constraints.iter().filter(|k| !r.joints.iter().any(|j| j.id == k.target)) {
        let part = doc.get(&k.id).map(|n| get(n, "Part")).unwrap_or_default();
        let j = r.joints.iter().find(|j| name(j) == part).ok_or_else(|| format!("el rig no tiene ninguna unión para «{}»: elimina esa restricción o corrige el rig", k.name))?;
        out.push(set(&k.id, "Target", Value::String(j.id.to_string())));
    }
    for a in &c.actors {
        if let Ok(x) = rig::read(scene, &a.rig) {
            if x.fingerprint != a.fingerprint {
                summary.push(format!("Actor {}: huella {} → {}", a.name, a.fingerprint, x.fingerprint));
                out.push(set(&a.id, "Fingerprint", Value::String(x.fingerprint)));
            }
        }
    }
    for (_, _, t) in c.all().into_iter().filter(|t| t.2.kind == Kind::Joint) {
        if r.joints.iter().any(|j| j.id == t.target) {
            continue;
        }
        let j = r.joints.iter().find(|j| name(j) == t.name).ok_or_else(|| format!("el rig no tiene ninguna unión para «{}»: elimina esa pista o corrige el rig", t.name))?;
        summary.push(format!("{} pasa a la unión {}", t.name, j.name));
        out.push(set(&t.id, "Target", Value::String(j.id.to_string())));
    }
    for k in doc.nodes.values().filter(|n| n.class == "PoseJoint") {
        if let Some(j) = r.joints.iter().find(|j| name(j) == k.name) {
            out.push(set(&k.id, "Target", Value::String(j.id.to_string())));
        }
    }
    if r.fingerprint != c.fingerprint {
        summary.push(format!("Huella {} → {}", c.fingerprint, r.fingerprint));
    }
    for (p, v) in [("Scene", scene.document_id.to_string()), ("Rig", model.to_string()), ("Fingerprint", r.fingerprint)] {
        out.push(set(&c.id, p, Value::String(v)));
    }
    Ok(Relink { summary, command: group("Aceptar versión del rig", out) })
}

/// Note the id Studio gave to a published clip, with what was published.
pub fn record_published(doc: &Document, id: &str) -> R<Command> {
    let digits = id.trim().trim_start_matches("rbxassetid://");
    let num: u64 = digits.parse().ok().filter(|n| *n > 0).ok_or("el AnimationId es un número como 123456789 o rbxassetid://123456789")?;
    let c = Clip::read(doc)?;
    Ok(group(
        "Registrar AnimationId",
        vec![set(&c.id, "PublishedId", Value::String(num.to_string())), set(&c.id, "PublishedRevision", n(doc.revision as f64)), set(&c.id, "PublishedFingerprint", Value::String(c.fingerprint))],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::testing::*;
    use crate::template;
    use creativity_core::ProjectId;
    use creativity_scene::xf::EulerRot;

    fn keyed(v: &[(&str, f64, f32)]) -> (Document, Document) {
        let (s, mut d) = r15();
        for (p, f, a) in v {
            let j = joint(&s, &d, p);
            let c = set_key(&d, Kind::Joint, &j, p, *f, turn(*a), None).unwrap();
            run(&mut d, c);
        }
        (s, d)
    }
    fn at(d: &Document, part: &str) -> Vec<f64> {
        Clip::read(d).unwrap().tracks.iter().find(|t| t.name == part).map(|t| t.keys.iter().map(|k| k.frame).collect()).unwrap_or_default()
    }
    fn id(d: &Document, part: &str, f: f64) -> NodeId {
        Clip::read(d).unwrap().tracks.iter().find(|t| t.name == part).unwrap().key_at(f).unwrap().id.clone()
    }

    #[test]
    fn keys_move_scale_and_replace_without_leaving_the_clip() {
        let (_, mut d) = keyed(&[("Head", 5.0, 1.0), ("Head", 10.0, 2.0), ("Head", 20.0, 3.0)]);
        let a = id(&d, "Head", 5.0);
        let c = shift(&d, std::slice::from_ref(&a), 5.0).unwrap();
        run(&mut d, c);
        assert_eq!(at(&d, "Head"), [10.0, 20.0], "it took the place of the other");
        let b = id(&d, "Head", 20.0);
        let c = shift(&d, &[a.clone(), b.clone()], 99.0).unwrap();
        run(&mut d, c);
        assert_eq!(at(&d, "Head"), [20.0, 30.0], "stopped at the end, together");
        let c = stretch(&d, &[a.clone(), b.clone()], 30.0, 2.0, true).unwrap();
        run(&mut d, c);
        assert_eq!(at(&d, "Head"), [10.0, 30.0]);
        assert!(stretch(&d, &[a.clone(), b.clone()], 10.0, 0.01, true).unwrap_err().contains("mismo fotograma"));
        assert!(stretch(&d, &[b], 0.0, 3.0, true).is_err());
        let c = delete(&d, std::slice::from_ref(&a));
        run(&mut d, c);
        assert_eq!(at(&d, "Head"), [30.0]);
        let c = delete(&d, &[id(&d, "Head", 30.0)]);
        run(&mut d, c);
        assert!(Clip::read(&d).unwrap().tracks.is_empty());
    }

    #[test]
    fn setting_a_key_twice_edits_it_and_undo_is_exact() {
        let (s, mut d) = keyed(&[("Head", 5.0, 1.0)]);
        let before = d.clone();
        let j = joint(&s, &d, "Head");
        let c = set_key(&d, Kind::Joint, &j, "Head", 5.0, turn(40.0), None).unwrap();
        let back = c.apply(&mut d).unwrap();
        assert_eq!(at(&d, "Head"), [5.0]);
        back.apply(&mut d).unwrap();
        assert_eq!(d.nodes, before.nodes);
        assert!(set_key(&d, Kind::Joint, &j, "Head", 31.0, Xf::ID, None).is_err());
    }

    #[test]
    fn frame_rate_changes_keep_instants_and_retiming_moves_markers() {
        let (s, mut d) = keyed(&[("Head", 0.0, 0.0), ("Head", 15.0, 50.0), ("Head", 30.0, 0.0)]);
        let (_, c) = add_marker(&d, 15.0, "Impacto", "x").unwrap();
        run(&mut d, c);
        let j = joint(&s, &d, "Head");
        let value = |d: &Document, sec: f64| {
            let c = Clip::read(d).unwrap();
            c.transforms(sec * c.fps)[&j]
        };
        let was: Vec<Xf> = (0..10).map(|i| value(&d, i as f64 / 10.0)).collect();
        for (fps, off) in [(60.0, 0), (25.0, 2), (30.0, 0)] {
            let (o, c) = set_fps(&d, fps).unwrap();
            assert_eq!(o, off, "{fps}");
            run(&mut d, c);
            let clip = Clip::read(&d).unwrap();
            assert!((clip.seconds() - 1.0).abs() < 1e-9 && (clip.markers[0].frame / clip.fps - 0.5).abs() < 1e-9);
            for (i, w) in was.iter().enumerate() {
                assert!(value(&d, i as f64 / 10.0).q.angle_between(w.q) < 1e-3);
            }
        }
        let c = retime(&d, 60.0).unwrap();
        run(&mut d, c);
        assert_eq!((Clip::read(&d).unwrap().markers[0].frame, at(&d, "Head")), (30.0, vec![0.0, 30.0, 60.0]));
        assert!(set_length(&d, 40.0).unwrap_err().contains("60"));
        let c = set_length(&d, 91.0).unwrap();
        run(&mut d, c);
        let (_, c) = set_fps(&d, 25.0).unwrap();
        run(&mut d, c);
        let c = add_marker(&d, 12.4, "Medio", "").unwrap().1;
        run(&mut d, c);
        let (worst, c) = to_whole_frames(&d).unwrap();
        run(&mut d, c);
        assert!(worst > 0.0 && worst <= 0.02 && at(&d, "Head").iter().all(|f| f.fract() == 0.0));
        assert_eq!(Clip::read(&d).unwrap().length, 76.0);
    }

    #[test]
    fn mirroring_lands_on_the_mirrored_places_of_both_rigs() {
        for (name, arm, part) in [("R15", "RightUpperArm", "RightHand"), ("R6", "Right Arm", "Right Arm")] {
            let mut s = Document::new_scene(ProjectId::new(), "t");
            let (m, c) = template::rig(name).unwrap();
            c.apply(&mut s).unwrap();
            let mut d = new_clip(&s, &m, "c", 30.0, 1.0).unwrap();
            let rest = d.clone();
            let j = joint(&s, &d, arm);
            let x = Xf::new(Vec3::new(0.1, 0.2, -0.3), Quat::from_euler(EulerRot::YXZ, 0.4, -0.9, 0.7));
            let c = set_key(&d, Kind::Joint, &j, arm, 0.0, x, None).unwrap();
            run(&mut d, c);
            let find = |n: &str| s.nodes.values().find(|x| x.name == n && x.class == "Part").unwrap().id.clone();
            let pose = |d: &Document, n: &str| Bound::new(d, &s).unwrap().local_pose(0.0)[&find(n)];
            let right = pose(&d, part);
            let c = mirror_pose(&d, &Bound::new(&d, &s).unwrap(), None, 0.0).unwrap();
            run(&mut d, c);
            let (left, want) = (pose(&d, &other_side(part).unwrap()), reflect(right));
            assert!(left.p.distance(want.p) < 1e-3 && left.q.angle_between(want.q) < 1e-2, "{name}: {left:?} {want:?}");
            assert!(pose(&d, part).p.distance(pose(&rest, part).p) < 1e-3, "the other arm went back");
        }
        assert_eq!(other_side("Hand_L").as_deref(), Some("Hand_R"));
        assert_eq!(other_side("Head"), None);
    }

    #[test]
    fn copy_paste_and_saved_poses_keep_values_and_curves() {
        let (s, mut d) = keyed(&[("RightUpperArm", 0.0, 30.0), ("RightUpperArm", 6.0, 60.0)]);
        let ids: Vec<NodeId> = [0.0, 6.0].map(|f| id(&d, "RightUpperArm", f)).to_vec();
        let c = set_ease(&d, &ids, "Bounce", "Out");
        run(&mut d, c);
        let (mk, c) = add_marker(&d, 6.0, "Golpe", "").unwrap();
        run(&mut d, c);
        let what = copy(&d, &[ids[0].clone(), ids[1].clone(), mk]).unwrap();
        let what: Copied = serde_json::from_str(&serde_json::to_string(&what).unwrap()).unwrap();
        let (new, c) = paste(&d, &what, 12.0, None).unwrap();
        run(&mut d, c);
        assert_eq!((new.len(), at(&d, "RightUpperArm")), (3, vec![0.0, 6.0, 12.0, 18.0]));
        assert_eq!(get(&d.nodes[&new[0]], "Ease"), "Bounce");
        let m = Mirror::new(&s, &Bound::new(&d, &s).unwrap().rig);
        let (_, c) = paste(&d, &what, 0.0, Some(&m)).unwrap();
        run(&mut d, c);
        assert_eq!(at(&d, "LeftUpperArm"), [0.0, 6.0]);
        assert!(paste(&d, &what, 29.0, None).is_err());

        let (p, c) = save_pose(&d, &Bound::new(&d, &s).unwrap(), 6.0, "Arriba", &[]).unwrap();
        run(&mut d, c);
        let c = apply_pose(&d, &Bound::new(&d, &s).unwrap(), None, &p, 24.0, false).unwrap();
        run(&mut d, c);
        let j = joint(&s, &d, "RightUpperArm");
        let c = Clip::read(&d).unwrap();
        assert!(c.transforms(24.0)[&j].q.angle_between(c.transforms(6.0)[&j].q) < 1e-3);
        assert_eq!(c.tracks.len(), 15);
    }

    #[test]
    fn a_new_rig_version_is_accepted_by_name_or_refused() {
        let (mut s, mut d) = keyed(&[("Head", 3.0, 10.0)]);
        // The neck moves: same joint, other rest pose.
        let neck = joint(&s, &d, "Head");
        set(&neck, "C0", cf(Xf::at(Vec3::new(0.0, 0.9, 0.0)))).apply(&mut s).unwrap();
        assert!(Bound::new(&d, &s).is_err());
        let m = s.roots[0].clone();
        let r = relink(&d, &s, &m).unwrap();
        assert_eq!(r.summary.len(), 1);
        run(&mut d, r.command);
        assert!(Bound::new(&d, &s).is_ok());
        // Another R15, with other ids.
        let (m2, c) = template::rig("R15").unwrap();
        c.apply(&mut s).unwrap();
        let r = relink(&d, &s, &m2).unwrap();
        run(&mut d, r.command);
        assert!(Bound::new(&d, &s).is_ok());
        let (m3, c) = template::rig("R6").unwrap();
        c.apply(&mut s).unwrap();
        let j = joint(&s, &d, "LeftFoot");
        let c = set_key(&d, Kind::Joint, &j, "LeftFoot", 0.0, Xf::ID, None).unwrap();
        run(&mut d, c);
        assert!(relink(&d, &s, &m3).unwrap_err().contains("LeftFoot"));
        assert!(record_published(&d, "hola").is_err());
        let c = record_published(&d, "rbxassetid://123").unwrap();
        run(&mut d, c);
        assert_eq!(get(root(&d).unwrap(), "PublishedId"), "123");
    }
}
