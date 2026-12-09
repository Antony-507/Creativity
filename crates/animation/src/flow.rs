//! Clips of a project, for the command line and MCP.

use crate::clip::{Bound, Clip, Kind, Rule};
use crate::{diagnose, export, mix, ops, retarget};
use creativity_commands::Command;
use creativity_core::{DocumentId, NodeId, Value as V, Vector3};
use creativity_document::{Document, Project};
use creativity_graphics::temporal::{DIRECTIONS, EASES};
use creativity_scene::xf::{from_euler, to_euler, Xf};
use serde::Deserialize;
use serde_json::{json, Value};

/// Instants one call may ask for.
pub const MAX_TIMES: usize = 1000;

pub fn find(p: &Project, name: &str) -> Result<DocumentId, String> {
    p.animations().find(|a| a.name == name || a.document_id.to_string() == name).map(|a| a.document_id.clone()).ok_or_else(|| format!("no hay ninguna animación «{name}»"))
}

pub fn load(p: &Project, name: &str) -> Result<Document, String> {
    p.load_document(&find(p, name)?).map_err(|e| e.to_string())
}

/// The scene a clip was made in.
pub fn scene_of(p: &Project, clip: &Document) -> Result<Document, String> {
    let c = Clip::read(clip)?;
    let r = p.scenes().find(|s| s.document_id.to_string() == c.scene).ok_or("la escena del clip ya no está en el proyecto")?;
    p.load_document(&r.document_id).map_err(|e| e.to_string())
}

/// Every clip of the project: those that others may use.
pub fn library(p: &Project) -> Vec<Document> {
    p.animations().filter_map(|a| p.load_document(&a.document_id).ok()).collect()
}

/// What a clip has, with what keeps it from being exported.
pub fn inspect(doc: &Document, scene: &Document, lib: &[&Document]) -> Result<Value, String> {
    let b = Bound::open(doc, scene, lib)?;
    let c = &b.clip;
    let problem = Bound::strict(doc, scene, lib).err();
    let joints: Vec<Value> = b.rig.joints.iter().map(|j| json!({ "id": j.id, "part": b.part_name(j), "joint": j.name, "parent": j.parent })).collect();
    let tracks: Vec<Value> = c
        .all()
        .into_iter()
        .map(|(owner, _, t)| {
            let keys: Vec<Value> = t
                .keys
                .iter()
                .map(|k| json!({ "id": k.id, "frame": k.frame, "position": k.x.p.to_array(), "rotation": to_euler(k.x.into()), "fov": (t.kind == Kind::Camera).then_some(k.fov), "ease": format!("{:?}", k.ease), "direction": format!("{:?}", k.dir), "handles": k.handles, "weight": k.weight }))
                .collect();
            json!({ "id": t.id, "name": t.name, "kind": t.kind.name(), "target": t.target, "enabled": t.enabled, "owner": owner, "keys": keys })
        })
        .collect();
    let markers: Vec<Value> = c.markers.iter().map(|m| json!({ "id": m.id, "name": m.name, "frame": m.frame, "value": m.value })).collect();
    let uses = |refs: &[crate::clip::ClipRef]| -> Vec<Value> {
        refs.iter().map(|r| json!({ "id": r.id, "name": r.name, "source": r.source, "start": r.start, "end": b.span(r).map(|s| s.1), "speed": r.speed, "repeat": r.repeat, "additive": r.additive, "fade_in": r.fade_in, "fade_out": r.fade_out, "weight": r.weight, "enabled": r.enabled })).collect()
    };
    let part = |id: &NodeId| b.joint(id).map(|j| b.part_name(j));
    let layers: Vec<Value> = c.layers.iter().map(|l| json!({ "id": l.id, "name": l.name, "additive": l.additive, "weight": l.weight, "enabled": l.enabled })).collect();
    let rules: Vec<Value> =
        c.constraints.iter().map(|k| json!({ "id": k.id, "name": k.name, "type": format!("{:?}", k.rule), "part": part(&k.target), "follows": k.follows, "weight": k.weight, "enabled": k.enabled })).collect();
    let actors: Vec<Value> = c.actors.iter().map(|a| json!({ "id": a.id, "name": a.name, "rig": a.rig, "enabled": a.enabled, "uses": uses(&a.refs) })).collect();
    let cues: Vec<Value> = c.cues.iter().map(|q| json!({ "id": q.id, "frame": q.frame, "kind": q.kind, "target": q.target, "value": q.value, "duration": q.duration })).collect();
    Ok(json!({
        "layers": layers, "constraints": rules, "uses": uses(&c.refs), "actors": actors, "cues": cues, "retarget_of": retarget::origin(doc).map(|o| o.0),
        "problems": b.problems().into_iter().map(|p| p.1).collect::<Vec<_>>(),
        "id": doc.document_id, "name": doc.name, "revision": doc.revision, "clip": c.id,
        "scene": c.scene, "rig": c.rig, "fingerprint": c.fingerprint, "rig_fingerprint": b.rig.fingerprint,
        "fps": c.fps, "length": c.length, "seconds": c.seconds(), "loop": c.looped, "priority": c.priority, "controls_model": c.controlled,
        "joints": joints, "tracks": tracks, "markers": markers, "problem": problem,
    }))
}

/// Pose at some seconds: each joint's transform and where its part ends up,
/// relative to the rig's root.
pub fn sample(doc: &Document, scene: &Document, lib: &[&Document], times: &[f64]) -> Result<Value, String> {
    if times.is_empty() || times.len() > MAX_TIMES {
        return Err(format!("pide entre 1 y {MAX_TIMES} instantes"));
    }
    let b = Bound::open(doc, scene, lib)?;
    if let Some(t) = times.iter().find(|t| !(0.0..=b.clip.seconds() + 1e-6).contains(*t)) {
        return Err(format!("{t} s está fuera del clip, que dura {} s", b.clip.seconds()));
    }
    let at = |x: Xf| json!({ "position": x.p.to_array(), "rotation": to_euler(x.into()) });
    let out: Vec<Value> = times
        .iter()
        .map(|t| {
            let f = t * b.clip.fps;
            let (now, pose) = (b.transforms(f), b.local_pose(f));
            let joints: serde_json::Map<String, Value> =
                b.rig.joints.iter().map(|j| (b.part_name(j), json!({ "transform": at(now.get(&j.id).copied().unwrap_or(Xf::ID)), "part": pose.get(&j.part1).map(|x| at(*x)) }))).collect();
            let camera = b.clip.camera(f).map(|(x, fov)| json!({ "at": at(x), "fov": fov }));
            json!({ "time": t, "frame": f, "model": at(b.displacement(f)), "joints": joints, "camera": camera })
        })
        .collect();
    Ok(json!({ "samples": out }))
}

/// A key by the name of its part, in degrees.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeySpec {
    /// Part that moves; `Modelo` and `Cámara` with their `kind`.
    #[serde(default)]
    pub part: String,
    /// `Joint` (default), `Model`, `Camera`, `Prop`, or `Goal` of the constraint
    /// named in `part`.
    #[serde(default)]
    pub kind: Option<String>,
    pub frame: f64,
    /// Layer the key goes to, by name or id.
    #[serde(default)]
    pub layer: Option<String>,
    /// How much a goal pulls.
    #[serde(default)]
    pub weight: Option<f64>,
    #[serde(default)]
    pub position: Option<[f32; 3]>,
    #[serde(default)]
    pub rotation: Option<[f32; 3]>,
    #[serde(default)]
    pub fov: Option<f64>,
    #[serde(default)]
    pub ease: Option<String>,
    #[serde(default)]
    pub direction: Option<String>,
}

pub fn keys(doc: &Document, scene: &Document, specs: &[KeySpec]) -> Result<Command, String> {
    let b = Bound::open(doc, scene, &[])?;
    let mut d = doc.clone();
    let mut out = Vec::new();
    for k in specs {
        let kind = k.kind.as_deref().map_or(Kind::Joint, Kind::named);
        if k.kind.as_ref().is_some_and(|n| n != kind.name()) {
            return Err(format!("no existe la pista «{}»: usa Joint, Model, Camera, Prop o Goal", k.kind.as_ref().unwrap()));
        }
        let (target, name) = match kind {
            Kind::Joint => {
                b.rig.joints.iter().find(|j| b.part_name(j) == k.part || j.id.as_str() == k.part).map(|j| (j.id.clone(), b.part_name(j))).ok_or_else(|| format!("el rig no tiene ninguna pieza «{}»", k.part))?
            }
            Kind::Model if !b.clip.controlled => return Err("el clip no mueve el modelo: pon RootMotion en Controlled".into()),
            Kind::Model => (b.clip.rig.clone(), scene.nodes[&b.clip.rig].name.clone()),
            Kind::Camera => (NodeId::from_raw(""), "Cámara".into()),
            Kind::Goal => b
                .clip
                .constraints
                .iter()
                .find(|c| c.name == k.part || c.id.as_str() == k.part)
                .map(|c| (c.id.clone(), format!("Objetivo {}", c.name)))
                .ok_or_else(|| format!("el clip no tiene ninguna restricción «{}»", k.part))?,
            Kind::Prop => scene.nodes.values().find(|n| n.name == k.part || n.id.as_str() == k.part).map(|n| (n.id.clone(), n.name.clone())).ok_or_else(|| format!("la escena no tiene «{}»", k.part))?,
        };
        let layer = match &k.layer {
            Some(_) if kind != Kind::Joint => return Err("solo las uniones van en una capa".into()),
            Some(l) => Some(b.clip.layers.iter().find(|x| &x.name == l || x.id.as_str() == l).map(|x| x.id.clone()).ok_or_else(|| format!("el clip no tiene ninguna capa «{l}»"))?),
            None => None,
        };
        if k.weight.is_some_and(|w| kind != Kind::Goal || !(0.0..=1.0).contains(&w)) {
            return Err("el peso va de 0 a 1 y solo en los objetivos".into());
        }
        let numbers = k.position.iter().chain(&k.rotation).flatten();
        if !k.frame.is_finite() || numbers.copied().any(|v| !v.is_finite() || v.abs() > 1e6) {
            return Err(format!("la clave de «{name}» tiene un número inválido"));
        }
        // What is not said stays as it is at that frame.
        let now = Clip::read(&d)?.track_in(layer.as_ref(), kind, &target).and_then(|t| t.at(k.frame)).map(|v| v.0);
        let now = now.unwrap_or_else(|| if kind == Kind::Prop { creativity_graphics::schema::cframe(&scene.nodes[&target], "CFrame").into() } else { Xf::ID });
        let Vector3 { x, y, z } = creativity_scene::xf::vector3(now.p);
        let x: Xf = from_euler(k.position.unwrap_or([x, y, z]), k.rotation.unwrap_or_else(|| to_euler(now.into()))).into();
        let mut step = vec![match &layer {
            Some(l) => ops::set_key_in(&d, l, kind, &target, &name, k.frame, x)?,
            None => ops::set_key(&d, kind, &target, &name, k.frame, x, k.fov)?,
        }];
        step[0].clone().apply(&mut d).map_err(|e| e.to_string())?;
        let id = Clip::read(&d)?.track_in(layer.as_ref(), kind, &target).and_then(|t| t.key_at(k.frame)).map(|k| k.id.clone()).ok_or("la clave no se creó")?;
        if let Some(w) = k.weight {
            let c = ops::set(&id, "Weight", V::Number(w));
            c.clone().apply(&mut d).map_err(|e| e.to_string())?;
            step.push(c);
        }
        for (p, e, v, known) in [("Ease", "AnmEase", &k.ease, EASES), ("Direction", "AnmDirection", &k.direction, DIRECTIONS)] {
            let Some(v) = v else { continue };
            if !known.contains(&v.as_str()) {
                return Err(format!("{p} no puede ser «{v}»: {}", known.join(", ")));
            }
            let c = ops::set(&id, p, V::enum_item(e, v));
            c.clone().apply(&mut d).map_err(|e| e.to_string())?;
            step.push(c);
        }
        out.extend(step);
    }
    if out.is_empty() {
        return Err("no hay claves".into());
    }
    Ok(ops::group(format!("{} claves", specs.len()), out))
}

/// What exporting gives: keyframes, baked segments and differences.
/// A tolerance as it was typed.
fn round(v: f32) -> f64 {
    (v as f64 * 1e5).round() / 1e5
}

pub fn report(k: &export::Baked) -> Value {
    let off: Vec<Value> = k.out_of_tolerance().iter().map(|e| json!({ "part": e.part, "studs": e.studs, "degrees": e.degrees })).collect();
    let worst = k.errors.iter().max_by(|a, b| a.degrees.total_cmp(&b.degrees)).map(|e| json!({ "part": e.part, "studs": e.studs, "degrees": e.degrees }));
    json!({ "rig": k.rig.model, "keyframes": k.sequence.frames.len(), "seconds": k.sequence.length, "loop": k.sequence.looped, "priority": k.sequence.priority, "baked_segments": k.baked, "worst": worst, "out_of_tolerance": off, "tolerance": { "studs": round(k.tolerance.0), "degrees": round(k.tolerance.1) }, "notes": k.notes })
}

// ---- advanced edits ---------------------------------------------------------

fn yes() -> bool {
    true
}

/// One thing to do to a clip, by names.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    /// A layer over the clip; keys go to it with `layer`.
    Layer {
        name: String,
        #[serde(default = "yes")]
        additive: bool,
    },
    /// `IK`, `Aim` or `Limit` on the joint of a part.
    Constraint {
        rule: String,
        part: String,
        #[serde(default)]
        frame: f64,
        #[serde(default)]
        follow: Option<String>,
    },
    /// Hold a part where it is at `from`.
    Lock {
        part: String,
        from: f64,
        to: f64,
        #[serde(default)]
        fade: f64,
    },
    /// Use another animation without copying it.
    Use {
        animation: String,
        #[serde(default)]
        frame: f64,
        #[serde(default)]
        actor: Option<String>,
    },
    /// Cross-fade a used clip with the one before it.
    Crossfade { clip: String, frames: f64 },
    /// Another rig of the scene.
    Actor { model: String },
    /// Where an actor is, from its place.
    Path {
        actor: String,
        frame: f64,
        position: [f32; 3],
        #[serde(default)]
        rotation: [f32; 3],
    },
    /// `Vfx`, `Sound`, `Light` or `Focus` at a frame.
    Cue {
        kind: String,
        frame: f64,
        target: String,
        #[serde(default)]
        value: f64,
        #[serde(default)]
        duration: f64,
    },
    /// Layers, constraints and used clips become keys.
    Flatten {},
    /// Bring the changes of the clip this one was adapted from.
    Refresh {},
    /// Correct what `diagnose` listed at a position.
    Fix { index: usize },
}

fn joint_of(b: &Bound, part: &str) -> Result<NodeId, String> {
    b.rig.joints.iter().find(|j| b.part_name(j) == part || j.id.as_str() == part).map(|j| j.id.clone()).ok_or_else(|| format!("el rig no tiene ninguna pieza «{part}»"))
}

fn actor_of(b: &Bound, name: &str) -> Result<NodeId, String> {
    b.clip.actors.iter().find(|a| a.name == name || a.id.as_str() == name).map(|a| a.id.clone()).ok_or_else(|| format!("el clip no tiene ningún actor «{name}»"))
}

fn one(doc: &Document, scene: &Document, lib: &[&Document], e: &Edit) -> Result<Command, String> {
    let b = Bound::open(doc, scene, lib)?;
    let node = |name: &str| creativity_scene::flow::find(scene, name);
    match e {
        Edit::Layer { name, additive } => Ok(mix::add_layer(doc, name, *additive)?.1),
        Edit::Constraint { rule, part, frame, follow } => {
            let rule = match rule.as_str() {
                "IK" => Rule::Ik,
                "Aim" => Rule::Aim,
                "Limit" => Rule::Limit,
                r => return Err(format!("no existe la restricción «{r}»: usa IK, Aim o Limit")),
            };
            let follow = follow.as_deref().map(node).transpose()?;
            Ok(mix::add_constraint(doc, &b, rule, &joint_of(&b, part)?, *frame, follow.as_ref())?.1)
        }
        Edit::Lock { part, from, to, fade } => mix::lock(doc, &b, &joint_of(&b, part)?, *from, *to, *fade),
        Edit::Use { animation, frame, actor } => {
            let from = lib.iter().find(|d| d.name == *animation || d.document_id.to_string() == *animation).ok_or_else(|| format!("no hay ninguna animación «{animation}»"))?;
            let actor = actor.as_deref().map(|a| actor_of(&b, a)).transpose()?;
            Ok(mix::add_ref(doc, &b, actor.as_ref(), from, *frame)?.1)
        }
        Edit::Crossfade { clip, frames } => {
            let refs = b.clip.refs.iter().chain(b.clip.actors.iter().flat_map(|a| &a.refs));
            let id = refs.into_iter().rfind(|r| r.name == *clip || r.id.as_str() == clip).map(|r| r.id.clone()).ok_or_else(|| format!("el clip no usa «{clip}»"))?;
            mix::crossfade(&b, &id, *frames)
        }
        Edit::Actor { model } => Ok(mix::add_actor(doc, &b, &node(model)?)?.1),
        Edit::Path { actor, frame, position, rotation } => {
            if position.iter().chain(rotation).any(|v| !v.is_finite() || v.abs() > 1e6) {
                return Err("el sitio del actor tiene un número inválido".into());
            }
            mix::set_path(doc, &b, &actor_of(&b, actor)?, *frame, from_euler(*position, *rotation).into())
        }
        Edit::Cue { kind, frame, target, value, duration } => {
            let (id, c) = mix::add_cue(doc, *frame, kind, target, *value)?;
            Ok(ops::group("Aviso", vec![c, ops::set(&id, "Duration", V::Number(*duration))]))
        }
        Edit::Flatten {} => mix::flatten(doc, &b),
        Edit::Refresh {} => {
            let (of, _) = retarget::origin(doc).ok_or("el clip no se adaptó de otro")?;
            let from = lib.iter().find(|d| d.document_id.to_string() == of).ok_or("el clip del que se adaptó ya no está en el proyecto")?;

            let source = Bound::open(from, scene, lib)?;
            Ok(retarget::refresh(doc, &b, from, &source)?.0)
        }
        Edit::Fix { index } => {
            let all = diagnose::diagnose(doc, &b);
            diagnose::fix(doc, &b, all.get(*index).ok_or_else(|| format!("el diagnóstico tiene {} avisos", all.len()))?)
        }
    }
}

/// Several edits, each one over what the ones before left.
pub fn edits(doc: &Document, scene: &Document, lib: &[&Document], list: &[Edit]) -> Result<Command, String> {
    if list.is_empty() || list.len() > 200 {
        return Err("pide entre 1 y 200 cambios".into());
    }
    let mut d = doc.clone();
    let mut out = Vec::new();
    for (i, e) in list.iter().enumerate() {
        let c = one(&d, scene, lib, e).map_err(|w| format!("cambio {}: {w}", i + 1))?;
        crate::clip::accept(&d, &c).map_err(|w| format!("cambio {}: {w}", i + 1))?;
        c.clone().apply(&mut d).map_err(|w| w.to_string())?;
        out.push(c);
    }
    Ok(ops::group(format!("{} cambios", list.len()), out))
}

/// A clip adapted to a model of any scene of the project, not saved yet.
pub fn adapt(p: &Project, from: &str, scene: &str, model: &str, name: &str, pairs: &[(String, String)]) -> Result<(Document, Value), String> {
    let d = load(p, from)?;
    let lib = library(p);
    let lib: Vec<&Document> = lib.iter().collect();
    let here = scene_of(p, &d)?;
    let there = match scene {
        "" => here.clone(),
        n => {
            let r = p.scenes().find(|s| s.name == n || s.document_id.to_string() == n).ok_or_else(|| format!("no hay ninguna escena «{n}»"))?;
            p.load_document(&r.document_id).map_err(|e| e.to_string())?
        }
    };
    if name.trim().is_empty() || p.animations().any(|a| a.name == name) {
        return Err(format!("ya hay una animación «{name}» o falta el nombre"));
    }
    let b = Bound::strict(&d, &here, &lib)?;
    let (out, map) = retarget::retarget(&d, &b, &there, &creativity_scene::flow::find(&there, model)?, name, pairs)?;
    Ok((out, json!({ "pairs": map.pairs.iter().map(|p| p.2.clone()).collect::<Vec<_>>(), "not_copied": map.lost, "at_rest": map.still })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::testing::*;

    #[test]
    fn edits_by_name_build_on_each_other_and_stop_at_the_first_wrong_one() {
        let (s, mut d) = r15();
        let mut other = ops::new_clip(&s, &s.roots[0], "Otro", 24.0, 1.0).unwrap();
        let k = ops::set_key(&other, Kind::Joint, &joint(&s, &d, "Head"), "Head", 24.0, turn(30.0), None).unwrap();
        run(&mut other, k);
        let lib = [&other];
        let list = |v: Value| -> Vec<Edit> { serde_json::from_value(v).unwrap() };
        let all = list(json!([
            { "do": "use", "animation": "Otro" },
            { "do": "layer", "name": "Capa" },
            { "do": "constraint", "rule": "IK", "part": "RightHand" },
            { "do": "lock", "part": "LeftFoot", "from": 5, "to": 20, "fade": 3 },
            { "do": "cue", "kind": "Vfx", "frame": 10, "target": "Polvo", "value": 3 }
        ]));
        let c = edits(&d, &s, &lib, &all).unwrap();
        run(&mut d, c);
        let k = keys(
            &d,
            &s,
            &serde_json::from_value::<Vec<KeySpec>>(
                json!([{ "part": "Head", "frame": 0, "layer": "Capa", "rotation": [5, 0, 0] }, { "part": "IK RightHand", "kind": "Goal", "frame": 15, "position": [0, 0, -1], "weight": 0.5 }]),
            )
            .unwrap(),
        )
        .unwrap();
        run(&mut d, k);
        let i = inspect(&d, &s, &lib).unwrap();
        assert!(i["problem"].is_null(), "{i}");
        assert_eq!((i["layers"].as_array().unwrap().len(), i["constraints"].as_array().unwrap().len(), i["uses"][0]["end"].as_f64(), i["cues"][0]["target"].as_str()), (1, 2, Some(30.0), Some("Polvo")));
        assert!(inspect(&d, &s, &[]).unwrap()["problem"].as_str().unwrap().contains("ya no está"), "without the other clip");
        let v = sample(&d, &s, &lib, &[1.0]).unwrap();
        assert!((v["samples"][0]["joints"]["Head"]["transform"]["rotation"][0].as_f64().unwrap() - 35.0).abs() < 0.1, "{v}");
        let c = edits(&d, &s, &lib, &list(json!([{ "do": "flatten" }]))).unwrap();
        run(&mut d, c);
        assert!(inspect(&d, &s, &[]).unwrap()["problem"].is_null());
        for bad in [
            json!([{ "do": "lock", "part": "Nariz", "from": 0, "to": 1 }]),
            json!([{ "do": "use", "animation": "Nada" }]),
            json!([{ "do": "refresh" }]),
            json!([{ "do": "fix", "index": 99 }]),
            json!([]),
            json!([{ "do": "actor", "model": "R15" }]),
        ] {
            assert!(edits(&d, &s, &lib, &list(bad.clone())).is_err(), "{bad}");
        }
        assert!(serde_json::from_value::<Vec<Edit>>(json!([{ "do": "lock", "part": "Head", "from": 0, "to": 1, "fad": 2 }])).is_err(), "typos are not ignored");
    }

    #[test]
    fn keys_by_name_are_checked_and_sampled() {
        let (s, mut d) = r15();
        let spec = |v: Value| -> Vec<KeySpec> { serde_json::from_value(v).unwrap() };
        let c = keys(&d, &s, &spec(json!([{ "part": "Head", "frame": 0, "rotation": [0, 0, 0], "ease": "Cubic", "direction": "Out" }, { "part": "Head", "frame": 30, "rotation": [40, 0, 0] }, { "kind": "Camera", "frame": 0, "position": [0, 5, 10], "fov": 50 }]))).unwrap();
        run(&mut d, c);
        let i = inspect(&d, &s, &[]).unwrap();
        assert_eq!(i["tracks"][0]["keys"][0]["ease"], "Cubic");
        assert!(i["problem"].is_null() && i["joints"].as_array().unwrap().len() == 15);
        let v = sample(&d, &s, &[], &[0.0, 1.0]).unwrap();
        assert!((v["samples"][1]["joints"]["Head"]["transform"]["rotation"][0].as_f64().unwrap() - 40.0).abs() < 1e-3, "{v}");
        assert_eq!(v["samples"][0]["camera"]["fov"], 50.0);
        // A key that only says its position keeps the rotation it had.
        let c = keys(&d, &s, &spec(json!([{ "part": "Head", "frame": 30, "position": [0, 1, 0] }]))).unwrap();
        run(&mut d, c);
        let x = Clip::read(&d).unwrap().transforms(30.0)[&joint(&s, &d, "Head")];
        assert!((to_euler(x.into())[0] - 40.0).abs() < 1e-3 && x.p.y == 1.0);
        for bad in [
            json!([{ "part": "Nariz", "frame": 0 }]),
            json!([{ "part": "Head", "frame": 999 }]),
            json!([{ "part": "Head", "frame": 0, "ease": "Raro" }]),
            json!([{ "kind": "Model", "frame": 0 }]),
            json!([{ "kind": "Nada", "frame": 0 }]),
            json!([]),
        ] {
            assert!(keys(&d, &s, &spec(bad.clone())).is_err(), "{bad}");
        }
        assert!(sample(&d, &s, &[], &[]).is_err() && sample(&d, &s, &[], &[99.0]).is_err() && sample(&d, &s, &[], &[f64::NAN]).is_err());
        assert!(serde_json::from_value::<Vec<KeySpec>>(json!([{ "part": "Head", "frame": 0, "rotacion": [0, 0, 0] }])).is_err(), "typos are not ignored");
    }
}
