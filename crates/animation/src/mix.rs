//! Editing layers, constraints, used clips and actors, as commands.

use crate::clip::{blend, Bound, Clip, Kind, Rule, SAME};
use crate::fit;
use crate::ops::{cf, chain, clip_id, group, n, push, put, set, R};
use creativity_commands::Command;
use creativity_core::{NodeId, Value};
use creativity_document::{Document, Node};
use creativity_scene::rig;
use creativity_scene::xf::{vector3, Vec3, Xf};

fn create(node: Node, parent: NodeId) -> (NodeId, Command) {
    (node.id.clone(), Command::CreateNode { node, parent: Some(parent), index: None })
}

fn named(name: &str, or: &str) -> String {
    if name.trim().is_empty() {
        or.into()
    } else {
        name.trim().into()
    }
}

fn s(v: impl ToString) -> Value {
    Value::String(v.to_string())
}

// ---- layers -------------------------------------------------------------------

pub fn add_layer(doc: &Document, name: &str, additive: bool) -> R<(NodeId, Command)> {
    let node = Node::new("Layer", &named(name, "Capa")).prop("Mode", Value::enum_item("AnmBlend", if additive { "Additive" } else { "Override" }));
    Ok(create(node, clip_id(doc)?))
}

/// What the key of a joint has to be, in a layer or in the clip itself, for the
/// joint to have this transform.
pub fn key_for(b: &Bound, layer: Option<&NodeId>, joint: &NodeId, frame: f64, x: Xf) -> R<Xf> {
    let c = &b.clip;
    let at = match layer {
        Some(l) => Some(c.layers.iter().position(|k| &k.id == l).ok_or("esa capa ya no existe")?),
        None => None,
    };
    let over = |l: &crate::clip::Layer| l.tracks.iter().find(|t| t.enabled && &t.target == joint).filter(|_| l.enabled).and_then(|t| t.at(frame)).map(|v| v.0);
    let mut x = x;
    for l in c.layers.iter().skip(at.map_or(0, |i| i + 1)).rev() {
        let Some(v) = over(l) else { continue };
        x = match l.additive {
            true => x * blend(Xf::ID, v, l.weight as f32).inv(),
            false if l.weight > 0.999 => return Err(format!("la capa «{}» decide esa unión: edítala ahí o bájale el peso", l.name)),
            false => blend(v, x, (1.0 / (1.0 - l.weight)) as f32),
        };
    }
    let Some(i) = at else { return Ok(x) };
    let l = &c.layers[i];
    if l.weight < 1e-3 {
        return Err(format!("la capa «{}» tiene peso cero", l.name));
    }
    let mut lower = c.clone();
    lower.layers.truncate(i);
    let under = lower.transforms_over(b.used_here(frame), frame).get(joint).copied().unwrap_or(Xf::ID);
    let k = (1.0 / l.weight) as f32;
    Ok(if l.additive { blend(Xf::ID, under.inv() * x, k) } else { blend(under, x, k) })
}

/// Key of joints in a layer (or the clip), given how they have to end up.
pub fn set_layered(doc: &Document, b: &Bound, layer: Option<&NodeId>, label: &str, frame: f64, pose: &[(NodeId, String, Xf)]) -> R<Command> {
    chain(doc, label, |d, out| {
        for (j, name, x) in pose {
            let x = key_for(b, layer, j, frame, *x)?;
            put(d, out, layer, Kind::Joint, j, name, frame, x, None)?;
        }
        Ok(())
    })
}

// ---- constraints ----------------------------------------------------------------

/// A limb that bends forward, like a leg, or backward, like an arm.
fn pole_for(part: &str) -> Vec3 {
    let p = part.to_lowercase();
    if ["foot", "leg", "pie", "pierna", "toe", "ankle"].iter().any(|w| p.contains(w)) {
        Vec3::NEG_Z
    } else if ["hand", "arm", "mano", "brazo", "wrist"].iter().any(|w| p.contains(w)) {
        Vec3::Z
    } else {
        Vec3::ZERO
    }
}

/// A constraint on a joint. It starts where the part already is, so adding it
/// changes nothing until its goal moves.
pub fn add_constraint(doc: &Document, b: &Bound, rule: Rule, joint: &NodeId, frame: f64, follows: Option<&NodeId>) -> R<(NodeId, Command)> {
    let j = b.joint(joint).ok_or("elige una unión del rig")?;
    let part = b.part_name(j);
    let above = std::iter::successors(j.parent.clone(), |p| b.joint(p).and_then(|x| x.parent.clone())).count();
    let (label, kind) = match rule {
        Rule::Ik => ("IK", "IK"),
        Rule::Aim => ("Mirar", "Aim"),
        Rule::Limit => ("Límite", "Limit"),
    };
    if rule == Rule::Ik && above == 0 {
        return Err(format!("«{part}» no tiene uniones por encima que doblar"));
    }
    let node = Node::new("Constraint", &format!("{label} {part}"))
        .prop("Type", Value::enum_item("AnmConstraint", kind))
        .prop("Target", s(joint))
        .prop("Part", s(&part))
        .prop("Chain", n(above.min(2) as f64))
        .prop("Pole", Value::Vector3(vector3(pole_for(&part))))
        .prop("GoalNode", s(follows.map_or("", NodeId::as_str)));
    let (id, first) = create(node, clip_id(doc)?);
    if rule == Rule::Limit {
        return Ok((id, first));
    }
    if follows.is_some_and(|f| !b.scene.contains(f)) {
        return Err("eso ya no está en la escena".into());
    }
    let c = chain(doc, &format!("{label} en {part}"), |d, out| {
        push(d, out, first)?;
        let pose = b.pose(frame);
        let at = pose[&j.part1];
        // Aimed things look at a point in front of them.
        let at = if rule == Rule::Aim { at * Xf::at(Vec3::NEG_Z * 5.0) } else { at };
        match (follows, Clip::read(d)?.constraints.iter().find(|c| c.id == id)) {
            // Looking at something needs no offset; holding it does.
            (Some(_), _) if rule == Rule::Aim => {}
            (_, Some(c)) => {
                let x = b.goal_base(c, frame, &pose).inv() * at;
                put(d, out, None, Kind::Goal, &id, &format!("Objetivo {part}"), frame, x, None)?;
            }
            _ => {}
        }
        Ok(())
    })?;
    Ok((id, c))
}

/// Keep a part where it is at `from` until `to`, easing in and out.
pub fn lock(doc: &Document, b: &Bound, joint: &NodeId, from: f64, to: f64, fade: f64) -> R<Command> {
    let j = b.joint(joint).ok_or("elige una unión del rig")?;
    let part = b.part_name(j);
    let len = b.clip.length;
    if !(from.is_finite() && to.is_finite() && fade >= 0.0) || from < -SAME || to > len + SAME || to - from < SAME {
        return Err(format!("el tramo {from}–{to} no cabe en el clip"));
    }
    let name = format!("Fijar {part}");
    chain(doc, &name.clone(), |d, out| {
        let have = b.clip.constraints.iter().find(|c| &c.target == joint && c.rule == Rule::Ik && c.name == name);
        let id = match have {
            Some(c) => c.id.clone(),
            None => {
                let (id, c) = add_constraint(d, b, Rule::Ik, joint, from, None)?;
                push(d, out, c)?;
                push(d, out, Command::Rename { id: id.clone(), name: name.clone() })?;
                push(d, out, set(&id, "Orient", Value::Bool(true)))?;
                id
            }
        };
        let x = b.root_at_rest().inv() * b.pose(from)[&j.part1];
        // What was locked inside the stretch is replaced.
        let (a, z) = ((from - fade).max(0.0), (to + fade).min(len));
        let old: Vec<NodeId> = have.and_then(|c| c.goal.as_ref()).map(|g| g.keys.iter().filter(|k| k.frame > a - SAME && k.frame < z + SAME).map(|k| k.id.clone()).collect()).unwrap_or_default();
        let target = format!("Objetivo {part}");
        for (f, w) in [(from - fade, 0.0), (from, 1.0), (to, 1.0), (to + fade, 0.0)] {
            if f < -SAME || f > len + SAME || (w == 0.0 && fade < SAME) {
                continue;
            }
            let k = put(d, out, None, Kind::Goal, &id, &target, f, x, None)?;
            push(d, out, set(&k, "Weight", n(w)))?;
        }
        let kept: Vec<f64> = [from - fade, from, to, to + fade].to_vec();
        for k in old {
            if d.get(&k).is_some_and(|x| !kept.iter().any(|f| (creativity_graphics::schema::num(x, "Frame") - f).abs() < SAME)) {
                push(d, out, Command::DeleteNode { id: k })?;
            }
        }
        // Outside the stretch the part is free.
        if fade < SAME && have.is_none() {
            for (f, edge) in [(from - 1.0, from > SAME), (to + 1.0, to < len - SAME)] {
                if edge && (0.0..=len).contains(&f) {
                    let k = put(d, out, None, Kind::Goal, &id, &target, f, x, None)?;
                    push(d, out, set(&k, "Weight", n(0.0)))?;
                }
            }
        }
        Ok(())
    })
}

// ---- clips in use -----------------------------------------------------------------

/// Use another clip on the rig, or on an actor, without copying it.
pub fn add_ref(doc: &Document, b: &Bound, actor: Option<&NodeId>, source: &Document, frame: f64) -> R<(NodeId, Command)> {
    let c = Clip::read(source)?;
    let (rig, who) = match actor {
        Some(a) => b.clip.actors.iter().find(|x| &x.id == a).map(|x| (x.rig.clone(), x.name.clone())).ok_or("ese actor ya no existe")?,
        None => (b.clip.rig.clone(), b.scene.get(&b.clip.rig).map_or(String::new(), |x| x.name.clone())),
    };
    if source.document_id == doc.document_id {
        return Err("un clip no puede usarse a sí mismo".into());
    }
    if c.scene != b.clip.scene || c.rig != rig {
        return Err(format!("«{}» es de otro rig: adáptalo a «{who}» antes de usarlo", source.name));
    }
    if !c.refs.is_empty() || !c.actors.is_empty() {
        return Err(format!("«{}» ya usa otros clips: hornéalo antes", source.name));
    }
    let node = Node::new("ClipRef", &source.name).prop("Source", s(&source.document_id)).prop("Start", n(frame));
    Ok(create(node, actor.cloned().map_or_else(|| clip_id(doc), Ok)?))
}

/// Cross-fade a clip in use with the one before it.
pub fn crossfade(b: &Bound, id: &NodeId, frames: f64) -> R<Command> {
    let lists = std::iter::once(&b.clip.refs).chain(b.clip.actors.iter().map(|a| &a.refs));
    let list = lists.into_iter().find(|l| l.iter().any(|r| &r.id == id)).ok_or("elige un clip usado")?;
    let i = list.iter().position(|r| &r.id == id).unwrap();
    let prev = i.checked_sub(1).map(|i| &list[i]).ok_or("no hay otro clip antes")?;
    let (_, end) = b.span(prev).ok_or("el clip de antes ya no está en el proyecto")?;
    if frames <= 0.0 || !frames.is_finite() || frames > end - prev.start {
        return Err("la mezcla no cabe en el clip de antes".into());
    }
    Ok(group("Mezclar clips", vec![set(id, "Start", n(end - frames)), set(id, "FadeIn", n(frames))]))
}

pub fn add_actor(doc: &Document, b: &Bound, model: &NodeId) -> R<(NodeId, Command)> {
    let name = b.scene.get(model).map(|x| x.name.clone()).ok_or("ese modelo ya no está en la escena")?;
    if model == &b.clip.rig || b.clip.actors.iter().any(|a| &a.rig == model) {
        return Err(format!("«{name}» ya tiene un papel en esta escena"));
    }
    let r = rig::read(b.scene, model)?;
    crate::ops::unique_names(b.scene, &r)?;
    Ok(create(Node::new("Actor", &name).prop("Rig", s(model)).prop("Fingerprint", s(r.fingerprint)), clip_id(doc)?))
}

/// Key of where an actor is, relative to its place.
pub fn set_path(doc: &Document, b: &Bound, actor: &NodeId, frame: f64, x: Xf) -> R<Command> {
    let a = b.clip.actors.iter().find(|a| &a.id == actor).ok_or("ese actor ya no existe")?;
    crate::ops::set_key_in(doc, actor, Kind::Model, &a.rig, &a.name, frame, x)
}

pub fn add_cue(doc: &Document, frame: f64, kind: &str, target: &str, value: f64) -> R<(NodeId, Command)> {
    if !creativity_graphics::temporal::CUES.contains(&kind) {
        return Err(format!("no hay avisos «{kind}»: usa {}", creativity_graphics::temporal::CUES.join(", ")));
    }
    if !frame.is_finite() || !value.is_finite() {
        return Err("el aviso tiene un número inválido".into());
    }
    let node = Node::new("Cue", kind).prop("Frame", n(frame)).prop("Kind", Value::enum_item("AnmCue", kind)).prop("Target", s(target)).prop("Value", n(value));
    Ok(create(node, clip_id(doc)?))
}

// ---- one clip again -----------------------------------------------------------------

/// A track to write: what it moves, its name and its keys.
pub type Written = (Kind, NodeId, String, Vec<(f64, Xf)>);

/// Turn layers, constraints and used clips into the clip's own keys, as few as
/// its tolerance allows.
pub fn flatten(doc: &Document, b: &Bound) -> R<Command> {
    if b.clip.plain() {
        return Err("el clip ya son solo sus claves".into());
    }
    if let Some((_, why)) = b.problems().into_iter().next() {
        return Err(why);
    }
    let keys = fit::rig_keys(&b.rig, &fit::instants(b), |f| b.transforms(f), b.clip.tolerance);
    let markers = b.markers_of(&b.clip.refs);
    let moved = b.clip.controlled && !b.clip.tracks.iter().any(|t| t.kind == Kind::Model && t.enabled && !t.keys.is_empty()) && !b.clip.refs.is_empty();
    let path = moved.then(|| fit::keys(&fit::instants(b), |f| b.displacement(f), b.clip.tolerance));
    chain(doc, "Hornear a claves", |d, out| {
        let gone =
            b.clip.tracks.iter().filter(|t| t.kind == Kind::Joint).map(|t| &t.id).chain(b.clip.layers.iter().map(|l| &l.id)).chain(b.clip.constraints.iter().map(|c| &c.id)).chain(b.clip.refs.iter().map(|r| &r.id));
        for id in gone.cloned().collect::<Vec<_>>() {
            push(d, out, Command::DeleteNode { id })?;
        }
        let root = clip_id(d)?;
        let mut tracks: Vec<Written> = keys.into_iter().map(|(j, k)| (Kind::Joint, j.clone(), b.joint(&j).map_or(String::new(), |j| b.part_name(j)), k)).collect();
        if let Some(p) = path {
            tracks.push((Kind::Model, b.clip.rig.clone(), b.scene.get(&b.clip.rig).map_or(String::new(), |x| x.name.clone()), p));
        }
        for (kind, target, name, keys) in tracks {
            write_track(d, out, &root, kind, &target, &name, &keys)?;
        }
        for m in markers {
            let node = Node::new("Marker", &m.name).prop("Frame", n(m.frame)).prop("Value", Value::String(m.value));
            push(d, out, Command::CreateNode { node, parent: Some(root.clone()), index: None })?;
        }
        Ok(())
    })
}

/// A whole track with linear keys.
pub fn write_track(d: &mut Document, out: &mut Vec<Command>, owner: &NodeId, kind: Kind, target: &NodeId, name: &str, keys: &[(f64, Xf)]) -> R<()> {
    let (t, c) = create(Node::new("Track", name).prop("Kind", Value::enum_item("AnmKind", kind.name())).prop("Target", s(target)), owner.clone());
    push(d, out, c)?;
    for (f, x) in keys {
        push(d, out, create(Node::new("Key", "Clave").prop("Frame", n(*f)).prop("CFrame", cf(*x)), t.clone()).1)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::testing::*;
    use crate::ops;
    use creativity_core::Vector3;
    use creativity_scene::xf::Quat;

    fn key(s: &Document, d: &mut Document, part: &str, f: f64, deg: f32) {
        let j = joint(s, d, part);
        let c = ops::set_key(d, Kind::Joint, &j, part, f, turn(deg), None).unwrap();
        run(d, c);
    }
    fn deg(x: Xf) -> f32 {
        creativity_scene::xf::to_euler(x.into())[0]
    }
    fn at(d: &Document, s: &Document, part: &str, f: f64) -> Xf {
        Bound::new(d, s).unwrap().transforms(f)[&joint(s, d, part)]
    }

    #[test]
    fn layers_add_or_replace_and_editing_one_lands_where_it_is_put() {
        let (s, mut d) = r15();
        key(&s, &mut d, "Head", 0.0, 20.0);
        let j = joint(&s, &d, "Head");
        let (add, c) = add_layer(&d, "", true).unwrap();
        run(&mut d, c);
        let c = ops::set_key_in(&d, &add, Kind::Joint, &j, "Head", 0.0, turn(10.0)).unwrap();
        run(&mut d, c);
        assert!((deg(at(&d, &s, "Head", 5.0)) - 30.0).abs() < 1e-2);
        run(&mut d, set(&add, "Weight", n(0.5)));
        assert!((deg(at(&d, &s, "Head", 5.0)) - 25.0).abs() < 1e-2);
        let (over, c) = add_layer(&d, "Encima", false).unwrap();
        run(&mut d, c);
        let c = ops::set_key_in(&d, &over, Kind::Joint, &j, "Head", 0.0, turn(-40.0)).unwrap();
        run(&mut d, c);
        assert!((deg(at(&d, &s, "Head", 5.0)) + 40.0).abs() < 1e-2);
        // The one on top hides the others; half of it does not.
        let b = Bound::new(&d, &s).unwrap();
        assert!(key_for(&b, Some(&add), &j, 0.0, turn(5.0)).unwrap_err().contains("Encima"));
        run(&mut d, set(&over, "Weight", n(0.5)));
        for l in [None, Some(&add), Some(&over)] {
            let mut e = d.clone();
            let c = set_layered(&e, &Bound::new(&e, &s).unwrap(), l, "x", 0.0, &[(j.clone(), "Head".into(), turn(17.0))]).unwrap();
            run(&mut e, c);
            assert!((deg(at(&e, &s, "Head", 0.0)) - 17.0).abs() < 0.05, "{l:?} {}", deg(at(&e, &s, "Head", 0.0)));
        }
        run(&mut d, set(&over, "Enabled", Value::Bool(false)));
        assert!((deg(at(&d, &s, "Head", 5.0)) - 25.0).abs() < 1e-2);
    }

    #[test]
    fn a_leg_reaches_bends_forward_and_stays_out_of_reach_gracefully() {
        let (s, mut d) = r15();
        key(&s, &mut d, "UpperTorso", 0.0, 12.0);
        let j = joint(&s, &d, "RightFoot");
        let b = Bound::new(&d, &s).unwrap();
        let rest = b.pose(0.0);
        let part = |n: &str| s.nodes.values().find(|x| x.name == n && x.class == "Part").unwrap().id.clone();
        let (ik, c) = add_constraint(&d, &b, Rule::Ik, &j, 0.0, None).unwrap();
        run(&mut d, c);
        let same = Bound::new(&d, &s).unwrap().pose(0.0);
        assert!(same.iter().all(|(i, x)| x.p.distance(rest[i].p) < 0.02), "adding it moves nothing");
        let base = Bound::new(&d, &s).unwrap().root_at_rest();
        let goal = Xf::at(rest[&part("RightFoot")].p + Vec3::new(0.2, 0.8, -0.6));
        let c = ops::set_key(&d, Kind::Goal, &ik, "Objetivo", 0.0, base.inv() * goal, None).unwrap();
        run(&mut d, c);
        run(&mut d, set(&ik, "Orient", Value::Bool(true)));
        let b = Bound::new(&d, &s).unwrap();
        let p = b.pose(0.0);
        assert!(p[&part("RightFoot")].p.distance(goal.p) < 1e-3, "{}", p[&part("RightFoot")].p.distance(goal.p));
        assert!(p[&part("RightFoot")].q.angle_between(goal.q) < 1e-2);
        let knee = p[&part("RightLowerLeg")].p;
        let line = (p[&part("RightUpperLeg")].p + p[&part("RightFoot")].p) / 2.0;
        assert!(knee.z < line.z - 0.1, "the knee goes forward: {knee} {line}");
        assert!(p[&part("LeftFoot")].p.distance(rest[&part("LeftFoot")].p) < 1e-3);
        // Half the weight, half the way round.
        run(&mut d, set(&ik, "Weight", n(0.0)));
        assert!(Bound::new(&d, &s).unwrap().pose(0.0)[&part("RightFoot")].p.distance(rest[&part("RightFoot")].p) < 1e-3);
        run(&mut d, set(&ik, "Weight", n(1.0)));
        let c = ops::set_key(&d, Kind::Goal, &ik, "Objetivo", 0.0, base.inv() * Xf::at(goal.p + Vec3::new(0.0, -30.0, 0.0)), None).unwrap();
        run(&mut d, c);
        assert!(Bound::new(&d, &s).unwrap().pose(0.0).values().all(|x| x.p.is_finite() && x.q.is_finite()));
    }

    #[test]
    fn chains_of_other_lengths_aim_limits_and_followed_things_work() {
        let (mut s, _) = r15();
        let rig_root = s.roots[0].clone();
        let (ball, c) = creativity_scene::ops::create(&s, None, Node::new("Part", "Balón"), Xf::at(Vec3::new(1.2, 3.4, -1.2))).unwrap();
        c.apply(&mut s).unwrap();
        let mut d = ops::new_clip(&s, &rig_root, "c", 30.0, 1.0).unwrap();
        let part = |n: &str| s.nodes.values().find(|x| x.name == n && x.class == "Part").unwrap().id.clone();
        // Three joints: waist, shoulder and elbow, towards a moving ball.
        let hand = joint(&s, &d, "RightHand");
        for (f, x) in [(0.0, 0.0), (30.0, 0.5)] {
            let c = ops::set_key(&d, Kind::Prop, &ball, "Balón", f, Xf::at(Vec3::new(1.2 + x, 3.4, -1.2)), None).unwrap();
            run(&mut d, c);
        }
        let (ik, c) = add_constraint(&d, &Bound::new(&d, &s).unwrap(), Rule::Ik, &hand, 0.0, Some(&ball)).unwrap();
        run(&mut d, c);
        run(&mut d, set(&ik, "Chain", n(3.0)));
        let g = Clip::read(&d).unwrap().constraints[0].goal.as_ref().unwrap().id.clone();
        run(&mut d, Command::DeleteNode { id: g });
        let b = Bound::new(&d, &s).unwrap();
        for (f, x) in [(0.0, 1.2), (30.0, 1.7)] {
            let h = b.pose(f)[&part("RightHand")].p;
            assert!(h.distance(Vec3::new(x, 3.4, -1.2)) < 0.01, "{f}: {h}");
        }
        let (look, c) = add_constraint(&d, &b, Rule::Aim, &joint(&s, &d, "Head"), 0.0, Some(&ball)).unwrap();
        run(&mut d, c);
        let p = Bound::new(&d, &s).unwrap().pose(30.0)[&part("Head")];
        let at = Vec3::new(1.7, 3.4, -1.2);
        assert!((p.q * Vec3::NEG_Z).dot((at - p.p).normalize()) > 0.9);
        let (lim, c) = add_constraint(&d, &b, Rule::Limit, &joint(&s, &d, "Head"), 0.0, None).unwrap();
        run(&mut d, c);
        run(&mut d, set(&lim, "Max", Value::Vector3(Vector3::new(5.0, 5.0, 5.0))));
        run(&mut d, set(&lim, "Min", Value::Vector3(Vector3::new(-5.0, -5.0, -5.0))));
        let e = creativity_scene::xf::to_euler(Bound::new(&d, &s).unwrap().transforms(30.0)[&joint(&s, &d, "Head")].into());
        assert!(e.iter().all(|v| v.abs() < 5.01), "{e:?}");
        assert!(crate::clip::accept(&d, &set(&lim, "Min", Value::Vector3(Vector3::new(9.0, 0.0, 0.0)))).is_err());
        // Following its own hand, or a chain that is not there, is refused.
        run(&mut d, set(&look, "GoalNode", s_(&part("Head"))));
        assert!(Bound::new(&d, &s).err().unwrap().contains("se mueve con ella"));
        run(&mut d, set(&look, "GoalNode", s_(&ball)));
        run(&mut d, set(&ik, "Chain", n(9.0)));
        assert!(Bound::new(&d, &s).err().unwrap().contains("no hay tantas"));
    }
    fn s_(v: &NodeId) -> Value {
        s(v)
    }

    #[test]
    fn a_locked_foot_stays_while_the_body_moves_and_bakes_to_plain_keys() {
        let (s, mut d) = r15();
        let id = crate::clip::root(&d).unwrap().id.clone();
        run(&mut d, set(&id, "RootMotion", Value::enum_item("AnmRootMotion", "Controlled")));
        for (f, z) in [(0.0, 0.0), (30.0, -1.0)] {
            let c = ops::set_key(&d, Kind::Model, &NodeId::from_raw(""), "Modelo", f, Xf::new(Vec3::new(0.0, z * 0.3, z), Quat::IDENTITY), None).unwrap();
            run(&mut d, c);
        }
        let foot = joint(&s, &d, "RightFoot");
        let part = s.nodes.values().find(|x| x.name == "RightFoot").unwrap().id.clone();
        let slide = |d: &Document| {
            let b = Bound::new(d, &s).unwrap();
            let p: Vec<Vec3> = (5..=20).map(|f| b.pose(f as f64)[&part].p).collect();
            p.iter().map(|x| x.distance(p[0])).fold(0.0, f32::max)
        };
        assert!(slide(&d) > 0.4);
        let c = lock(&d, &Bound::new(&d, &s).unwrap(), &foot, 5.0, 20.0, 3.0).unwrap();
        run(&mut d, c);
        assert!(slide(&d) < 2e-3, "{}", slide(&d));
        // Outside, it goes back to what the keys say.
        let free = |d: &Document, f: f64| Bound::new(d, &s).unwrap().pose(f)[&part].p;
        let mut none = d.clone();
        let k = Clip::read(&d).unwrap().constraints[0].id.clone();
        run(&mut none, Command::DeleteNode { id: k });
        assert!(free(&d, 1.0).distance(free(&none, 1.0)) < 1e-4 && free(&d, 24.0).distance(free(&none, 24.0)) < 1e-4);
        assert!(lock(&d, &Bound::new(&d, &s).unwrap(), &foot, 20.0, 5.0, 0.0).is_err());

        let (_, c) = ops::add_marker(&d, 12.0, "Paso", "").unwrap();
        run(&mut d, c);
        let was: Vec<Vec3> = (0..=60).map(|i| free(&d, i as f64 / 2.0)).collect();
        let c = flatten(&d, &Bound::new(&d, &s).unwrap()).unwrap();
        run(&mut d, c);
        let clip = Clip::read(&d).unwrap();
        assert!(clip.plain() && clip.markers.len() == 1 && clip.markers[0].frame == 12.0);
        for (i, w) in was.iter().enumerate() {
            assert!(free(&d, i as f64 / 2.0).distance(*w) < 0.012, "{i}: {}", free(&d, i as f64 / 2.0).distance(*w));
        }
        assert!(flatten(&d, &Bound::new(&d, &s).unwrap()).is_err());
    }

    #[test]
    fn clips_are_used_without_copying_them_and_their_markers_follow() {
        let (s, mut a) = r15();
        key(&s, &mut a, "Head", 0.0, 0.0);
        key(&s, &mut a, "Head", 30.0, 30.0);
        let (_, c) = ops::add_marker(&a, 15.0, "Golpe", "x").unwrap();
        run(&mut a, c);
        let mut d = ops::new_clip(&s, &s.roots[0], "Escena", 60.0, 4.0).unwrap();
        let lib = a.clone();
        let open = |d: &Document| Bound::strict(d, &s, &[&lib]);
        let (r, c) = add_ref(&d, &open(&d).unwrap(), None, &a, 60.0).unwrap();
        run(&mut d, c);
        assert!(Bound::new(&d, &s).err().unwrap().contains("ya no está"), "without the library it is named");
        let b = open(&d).unwrap();
        let head = joint(&s, &d, "Head");
        let at = |b: &Bound, f: f64| b.transforms(f).get(&head).map(|x| deg(*x));
        assert_eq!(at(&b, 30.0), None);
        assert!((at(&b, 90.0).unwrap() - 15.0).abs() < 1e-2, "half a second in, at another frame rate");
        assert_eq!(b.markers()[0].frame, 90.0);
        // Twice as fast, twice: the marker stays on its pose.
        run(&mut d, set(&r, "Speed", n(2.0)));
        run(&mut d, set(&r, "Repeat", n(2.0)));
        let b = open(&d).unwrap();
        assert_eq!(b.markers().iter().map(|m| m.frame).collect::<Vec<_>>(), [75.0, 105.0]);
        for m in b.markers() {
            assert!((at(&b, m.frame).unwrap() - 15.0).abs() < 1e-2);
        }
        // Stretching the scene takes the clip and its markers along.
        let c = ops::retime(&d, 480.0).unwrap();
        run(&mut d, c);
        let b = open(&d).unwrap();
        assert_eq!(b.markers().iter().map(|m| m.frame).collect::<Vec<_>>(), [150.0, 210.0]);
        assert!((at(&b, 150.0).unwrap() - 15.0).abs() < 1e-2);
        // Own keys go over it, and fading mixes.
        run(&mut d, set(&r, "FadeIn", n(60.0)));
        let half = at(&open(&d).unwrap(), 135.0).unwrap();
        assert!((half - 7.5 / 4.0).abs() < 0.05, "{half}");
        let c = ops::set_key(&d, Kind::Joint, &head, "Head", 0.0, turn(-9.0), None).unwrap();
        run(&mut d, c);
        assert!((at(&open(&d).unwrap(), 150.0).unwrap() + 9.0).abs() < 1e-2);
        assert!(add_ref(&d, &open(&d).unwrap(), None, &d, 0.0).is_err(), "not itself");
        // Baking keeps poses and markers.
        let t = Clip::read(&d).unwrap().tracks[0].id.clone();
        run(&mut d, set(&t, "Enabled", Value::Bool(false)));
        let b = open(&d).unwrap();
        let (want, marks) = (at(&b, 170.0).unwrap(), b.markers());
        let c = flatten(&d, &b).unwrap();
        run(&mut d, c);
        let b = Bound::new(&d, &s).unwrap();
        assert!((at(&b, 170.0).unwrap() - want).abs() < 0.5);
        assert_eq!(b.markers().iter().map(|m| (m.name.clone(), m.frame)).collect::<Vec<_>>(), marks.iter().map(|m| (m.name.clone(), m.frame)).collect::<Vec<_>>());
    }

    #[test]
    fn walking_in_a_loop_keeps_advancing() {
        let (s, mut a) = r15();
        let id = crate::clip::root(&a).unwrap().id.clone();
        run(&mut a, set(&id, "RootMotion", Value::enum_item("AnmRootMotion", "Controlled")));
        for (f, z) in [(0.0, 0.0), (30.0, -4.0)] {
            let c = ops::set_key(&a, Kind::Model, &NodeId::from_raw(""), "Modelo", f, Xf::at(Vec3::new(0.0, 0.0, z)), None).unwrap();
            run(&mut a, c);
        }
        let mut d = ops::new_clip(&s, &s.roots[0], "E", 30.0, 4.0).unwrap();
        let id = crate::clip::root(&d).unwrap().id.clone();
        run(&mut d, set(&id, "RootMotion", Value::enum_item("AnmRootMotion", "Controlled")));
        let (r, c) = add_ref(&d, &Bound::new(&d, &s).unwrap(), None, &a, 0.0).unwrap();
        run(&mut d, c);
        run(&mut d, set(&r, "Repeat", n(3.0)));
        let b = Bound::strict(&d, &s, &[&a]).unwrap();
        for (f, z) in [(0.0, 0.0), (15.0, -2.0), (45.0, -6.0), (90.0, -12.0), (120.0, -12.0)] {
            assert!((b.displacement(f).p.z - z).abs() < 1e-3, "{f}: {}", b.displacement(f).p.z);
        }
    }
}
