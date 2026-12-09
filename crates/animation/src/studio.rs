//! What travels to and from Studio: rigs, poses, sequences and comparisons.

use crate::clip::Bound;
use crate::export::{self, JointError};
use creativity_commands::Command;
use creativity_core::{CFrame, NodeId, Value};
use creativity_document::{Document, Node};
use creativity_scene::ops::{cf, set};
use creativity_scene::rig::{self, would_cycle};
use creativity_scene::scene::{under, world};
use creativity_scene::xf::Xf;
use creativity_sync::protocol::{AnimationResult, JointSpec, RigReport, RigSpec};
use std::collections::{BTreeMap, BTreeSet};

const MAX_PARTS: usize = 300;

pub fn rig_spec(b: &Bound) -> RigSpec {
    spec_of(b.scene, &b.clip.rig, &b.rig)
}

pub fn spec_of(scene: &Document, model: &NodeId, r: &rig::RigDocument) -> RigSpec {
    let name = |i: &NodeId| scene.get(i).map_or(String::new(), |n| n.name.clone());
    RigSpec {
        model: name(model),
        root: name(&r.root),
        fingerprint: r.fingerprint.clone(),
        joints: r.joints.iter().map(|j| JointSpec { name: j.name.clone(), part0: name(&j.part0), part1: name(&j.part1), c0: j.c0, c1: j.c1, bone: j.id == j.part1 }).collect(),
    }
}

/// Joint transforms at a frame, by part name.
pub fn transforms(b: &Bound, frame: f64) -> BTreeMap<String, CFrame> {
    let now = b.transforms(frame);
    b.rig.joints.iter().filter_map(|j| Some((b.part_name(j), CFrame::from(*now.get(&j.id)?)))).collect()
}

/// Ten instants, from the start and evenly apart. The end is left out: a
/// track that reaches it stops.
pub fn instants(b: &Bound) -> Vec<f64> {
    (0..10).map(|i| b.clip.seconds() * i as f64 / 10.0).collect()
}

// ---- importing a rig ----------------------------------------------------------

#[derive(Debug)]
pub struct Imported {
    pub model: NodeId,
    pub command: Command,
    pub notes: Vec<String>,
}

fn finite(c: &CFrame) -> bool {
    let q = [c.qx, c.qy, c.qz, c.qw];
    [c.x, c.y, c.z].iter().chain(&q).all(|n| n.is_finite()) && (q.iter().map(|n| n * n).sum::<f32>() - 1.0).abs() < 1e-2
}

fn validate(r: &RigReport) -> Result<(), String> {
    if r.parts.is_empty() || r.parts.len() > MAX_PARTS || r.joints.is_empty() {
        return Err(format!("«{}» no es un rig: hacen falta piezas (hasta {MAX_PARTS}) y Motor6D o huesos", r.model));
    }
    let mut names = BTreeSet::new();
    for p in &r.parts {
        if !names.insert(p.name.as_str()) {
            return Err(format!("el rig tiene dos piezas llamadas «{}»: Roblox las confundiría", p.name));
        }
        if !finite(&p.cframe) || !p.size.to_array().iter().all(|v| v.is_finite() && *v > 0.0) || !p.transparency.is_finite() {
            return Err(format!("la pieza «{}» no tiene un tamaño o un sitio válidos", p.name));
        }
    }
    for j in r.joints.iter().filter(|j| j.bone) {
        if !names.insert(j.part1.as_str()) {
            return Err(format!("el rig tiene dos cosas llamadas «{}»: Roblox las confundiría", j.part1));
        }
        if Xf::from(j.c1) != Xf::ID {
            return Err(format!("el hueso «{}» no es válido", j.part1));
        }
    }
    for j in &r.joints {
        if !names.contains(j.part0.as_str()) || !names.contains(j.part1.as_str()) || !finite(&j.c0) || !finite(&j.c1) {
            return Err(format!("la unión «{}» no es válida", j.name));
        }
    }
    Ok(())
}

/// Identities by part name.
type Ids = BTreeMap<String, NodeId>;

/// The model a report was imported into before: same name, and every joint
/// hangs the same part from the same part.
fn known(doc: &Document, r: &RigReport) -> Option<(NodeId, Ids, Ids)> {
    doc.roots.iter().filter(|i| doc.nodes[*i].name == r.model).find_map(|m| {
        let have = rig::read(doc, m).ok()?;
        let name = |i: &NodeId| doc.nodes[i].name.clone();
        let parts: Ids = std::iter::once(&have.root).chain(have.joints.iter().map(|j| &j.part1)).map(|i| (name(i), i.clone())).collect();
        let joints: Ids = have.joints.iter().map(|j| (name(&j.part1), j.id.clone())).collect();
        let same = have.joints.len() == r.joints.len()
            && have.joints.iter().all(|j| r.joints.iter().any(|k| k.part0 == name(&j.part0) && k.part1 == name(&j.part1)))
            && r.joints.iter().all(|j| have.joints.iter().any(|k| name(&k.part1) == j.part1 && (k.id == k.part1) == j.bone))
            && r.parts.iter().all(|p| parts.contains_key(&p.name));
        same.then(|| (m.clone(), parts, joints))
    })
}

/// A rig sent from Studio, as a model of the scene. Sent again with the same
/// joints, it updates the one it made: identities and clips survive.
pub fn import(doc: &Document, r: &RigReport) -> Result<Imported, String> {
    validate(r)?;
    let mut notes = Vec::new();
    let meshes = r.parts.iter().filter(|p| p.mesh).count();
    if meshes > 0 {
        notes.push(format!("{meshes} piezas con malla se muestran como bloques; su malla sigue en Studio"));
    }
    let look = |p: &creativity_sync::protocol::RigPart| vec![("Size", Value::Vector3(p.size)), ("Color", Value::Color3(p.color)), ("Transparency", Value::Number(p.transparency.clamp(0.0, 1.0)))];
    if let Some((m, parts, joints)) = known(doc, r) {
        // Place the parts where the joints say, hung from where the root is.
        let first = r.parts.iter().find(|p| !r.joints.iter().any(|j| j.part1 == p.name)).ok_or("el rig no tiene raíz")?;
        let root = &parts[&first.name];
        let shift = world(doc, root) * Xf::from(first.cframe).inv();
        let mut d = doc.clone();
        let mut out = Vec::new();
        let mut push = |d: &mut Document, c: Command| -> Result<(), String> {
            c.clone().apply(d).map_err(|e| e.to_string())?;
            out.push(c);
            Ok(())
        };
        for id in doc.walk() {
            let Some(p) = r.parts.iter().find(|p| parts.get(&p.name) == Some(&id)) else {
                continue;
            };
            let x = under(&d, d.nodes[&id].parent.as_ref(), shift * Xf::from(p.cframe));
            push(&mut d, set(&id, "CFrame", cf(x)))?;
            for (k, v) in look(p) {
                push(&mut d, set(&id, k, v))?;
            }
        }
        for j in &r.joints {
            if j.bone {
                push(&mut d, set(&joints[&j.part1], "CFrame", cf(j.c0.into())))?;
                continue;
            }
            for (k, v) in [("C0", j.c0), ("C1", j.c1)] {
                push(&mut d, set(&joints[&j.part1], k, cf(v.into())))?;
            }
        }
        notes.insert(0, format!("Se actualizó «{}»", r.model));
        return Ok(Imported { model: m, command: Command::Group { label: "Actualizar rig de Studio".into(), commands: out }, notes });
    }
    let first = Xf::from(r.parts.iter().find(|p| !r.joints.iter().any(|j| j.part1 == p.name)).ok_or("los motores forman un ciclo")?.cframe);
    // Standing at the origin, facing -Z, whatever it did in the place.
    let low = r.parts.iter().map(|p| (first.inv() * Xf::from(p.cframe)).p.y - p.size.y / 2.0).fold(f32::MAX, f32::min);
    let model = Node::new("Model", &r.model).prop("CFrame", cf(Xf::at(creativity_scene::xf::Vec3::new(0.0, -low, 0.0))));
    let m = model.id.clone();
    let mut d = doc.clone();
    let mut out = Vec::new();
    let mut push = |d: &mut Document, c: Command| -> Result<(), String> {
        c.clone().apply(d).map_err(|e| e.to_string())?;
        out.push(c);
        Ok(())
    };
    push(&mut d, Command::CreateNode { node: model, parent: None, index: None })?;
    let mut ids = BTreeMap::new();
    for p in &r.parts {
        let mut n = Node::new("Part", &p.name).prop("CFrame", cf(first.inv() * Xf::from(p.cframe))).prop("CanCollide", Value::Bool(false));
        for (k, v) in look(p) {
            n = n.prop(k, v);
        }
        if let Some(s) = p.shape.as_deref().filter(|s| creativity_graphics::spatial::SHAPES.contains(s)) {
            n = n.prop("Shape", Value::enum_item("PartType", s));
        }
        n = n.prop("Anchored", Value::Bool(!r.joints.iter().any(|j| j.part1 == p.name)));
        ids.insert(p.name.clone(), n.id.clone());
        push(&mut d, Command::CreateNode { node: n, parent: Some(m.clone()), index: None })?;
    }
    // A bone hangs from another: the one above first.
    let mut todo: Vec<&JointSpec> = r.joints.iter().filter(|j| j.bone).collect();
    while !todo.is_empty() {
        let (now, later): (Vec<_>, Vec<_>) = todo.iter().copied().partition(|j| ids.contains_key(&j.part0));
        if now.is_empty() {
            return Err("los huesos forman un ciclo".into());
        }
        for j in now {
            let n = Node::new("Bone", &j.part1).prop("CFrame", cf(j.c0.into()));
            let up = ids[&j.part0].clone();
            ids.insert(j.part1.clone(), n.id.clone());
            push(&mut d, Command::CreateNode { node: n, parent: Some(up), index: None })?;
        }
        todo = later;
    }
    for j in r.joints.iter().filter(|j| !j.bone) {
        let (a, b) = (&ids[&j.part0], &ids[&j.part1]);
        if would_cycle(&d, a, b) {
            return Err(format!("la unión «{}» cerraría un ciclo o «{}» cuelga de dos", j.name, j.part1));
        }
        let n = Node::new("Motor6D", &j.name).prop("Part0", Value::Ref(a.clone())).prop("Part1", Value::Ref(b.clone())).prop("C0", cf(j.c0.into())).prop("C1", cf(j.c1.into()));
        push(&mut d, Command::CreateNode { node: n, parent: Some(a.clone()), index: None })?;
    }
    let made = rig::read(&d, &m)?;
    let off = rig::off_rest(&d, &made);
    if !off.is_empty() {
        notes.push(format!("{} piezas no estaban en su pose base en Studio", off.len()));
    }
    Ok(Imported { model: m, command: Command::Group { label: format!("Rig {} de Studio", r.model), commands: out }, notes })
}

// ---- comparing ----------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Instant {
    pub time: f64,
    /// Parts beyond the tolerances, worst first.
    pub off: Vec<JointError>,
    pub worst: JointError,
}

#[derive(Clone, Debug)]
pub struct Comparison {
    pub instants: Vec<Instant>,
    pub problems: Vec<String>,
    /// Markers Studio fired, of how many there are.
    pub markers: (usize, usize),
}

impl Comparison {
    pub fn ok(&self) -> bool {
        self.problems.is_empty() && !self.instants.is_empty() && self.instants.iter().all(|i| i.off.is_empty())
    }
    pub fn summary(&self) -> String {
        let good = self.instants.iter().filter(|i| i.off.is_empty()).count();
        format!("{good} de {} instantes dentro de {} studs y {}°", self.instants.len(), export::TOL_STUDS, export::TOL_DEGREES)
    }
}

/// What Studio's Animator did against what this clip says.
pub fn compare(b: &Bound, r: &AnimationResult) -> Result<Comparison, String> {
    if !r.ok {
        return Err(if r.message.is_empty() { "Studio no pudo comparar el clip".into() } else { r.message.clone() });
    }
    let want = instants(b);
    let mut instants = Vec::new();
    let mut problems = Vec::new();
    for t in &want {
        let Some(s) = r.samples.iter().find(|s| (s.time - t).abs() < 1e-4) else {
            problems.push(format!("Studio no midió el instante {t:.2} s"));
            continue;
        };
        if let Some(p) = s.transforms.iter().find(|(_, c)| !finite(c)) {
            return Err(format!("Studio devolvió una pose inválida para «{}»", p.0));
        }
        let got = s.transforms.iter().map(|(k, c)| (k.clone(), Xf::from(*c))).collect();
        let mut d = export::differences(&export::expected(b, t * b.clip.fps), &export::places(b, &got));
        d.sort_by(|a, b| (b.studs + b.degrees / 50.0).total_cmp(&(a.studs + a.degrees / 50.0)));
        let worst = d.first().cloned().ok_or("el rig no tiene uniones")?;
        instants.push(Instant { time: *t, off: d.into_iter().filter(|e| !e.ok()).collect(), worst });
    }
    if (r.length - b.clip.seconds()).abs() > 1e-3 {
        problems.push(format!("dura {:.3} s en Studio y {:.3} s aquí", r.length, b.clip.seconds()));
    }
    if r.looped != b.clip.looped {
        problems.push("el bucle no coincide".into());
    }
    if r.priority != b.clip.priority {
        problems.push(format!("la prioridad en Studio es {}", r.priority));
    }
    // Two markers at one instant fire twice; compare how many of each.
    let mut left = r.markers.clone();
    let expected = b.markers();
    let fired = expected.iter().filter(|m| left.iter().position(|n| n == &m.name).map(|i| left.remove(i)).is_some()).count();
    Ok(Comparison { instants, problems, markers: (fired, expected.len()) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::testing::*;
    use crate::clip::Kind;
    use crate::ops;
    use creativity_core::{Color3, Vector3};
    use creativity_scene::xf::Vec3;
    use creativity_sync::protocol::{AnimationSample, RigPart};

    /// What Studio would send for the R15 template, standing somewhere else.
    fn report() -> RigReport {
        let (s, d) = r15();
        let b = Bound::new(&d, &s).unwrap();
        let spec = rig_spec(&b);
        let away = Xf::new(Vec3::new(40.0, 3.0, -9.0), creativity_scene::xf::Quat::from_rotation_y(1.0));
        let pose = b.local_pose(0.0);
        let parts = pose
            .iter()
            .map(|(i, x)| RigPart { name: s.nodes[i].name.clone(), size: Vector3::new(1.0, 1.0, 1.0), cframe: (away * *x).into(), color: Color3::rgb8(1, 2, 3), transparency: 0.0, shape: None, mesh: i != &b.rig.root })
            .collect();
        RigReport { model: "Heroe".into(), parts, joints: spec.joints }
    }

    #[test]
    fn a_rig_from_studio_comes_upright_and_updates_in_place() {
        let mut d = Document::new_scene(creativity_core::ProjectId::new(), "t");
        let r = report();
        let i = import(&d, &r).unwrap();
        i.command.apply(&mut d).unwrap();
        assert!(creativity_scene::scene::check(&d).is_empty(), "{:?}", creativity_scene::scene::check(&d));
        let rig = rig::read(&d, &i.model).unwrap();
        assert_eq!((rig.joints.len(), rig::off_rest(&d, &rig).len()), (15, 0));
        assert!(world(&d, &rig.root).q.angle_between(creativity_scene::xf::Quat::IDENTITY) < 1e-3);
        let clip = ops::new_clip(&d, &i.model, "c", 30.0, 1.0).unwrap();

        // Same rig again: nothing that clips depend on changes.
        let again = import(&d, &r).unwrap();
        assert_eq!(again.model, i.model);
        again.command.apply(&mut d).unwrap();
        assert!(Bound::new(&clip, &d).is_ok());
        // Longer neck: same identities, another version.
        let mut longer = r.clone();
        longer.joints.iter_mut().find(|j| j.part1 == "Head").unwrap().c0.y += 0.3;
        let c = import(&d, &longer).unwrap();
        assert_eq!(c.model, i.model);
        c.command.apply(&mut d).unwrap();
        assert!(Bound::new(&clip, &d).err().unwrap().contains("rig cambió"));
        // One joint less is another rig.
        let mut other = r.clone();
        other.joints.retain(|j| j.part1 != "LeftHand");
        other.parts.retain(|p| p.name != "LeftHand");
        assert_ne!(import(&d, &other).unwrap().model, i.model);
    }

    #[test]
    fn bad_rigs_are_refused() {
        let d = Document::new_scene(creativity_core::ProjectId::new(), "t");
        let err = |f: &dyn Fn(&mut RigReport)| {
            let mut r = report();
            f(&mut r);
            import(&d, &r).unwrap_err()
        };
        assert!(err(&|r| r.joints.clear()).contains("no es un rig"));
        assert!(err(&|r| r.parts[1].name = r.parts[0].name.clone()).contains("dos piezas"));
        assert!(err(&|r| r.joints[0].part1 = "x".into()).contains("no es válida"));
        assert!(err(&|r| r.parts[0].size.x = f32::NAN).contains("tamaño"));
        assert!(err(&|r| r.joints[0].c0.qw = 9.0).contains("no es válida"));
        assert!(err(&|r| {
            let (a, b) = (r.joints[0].part0.clone(), r.joints[1].part1.clone());
            r.joints.push(JointSpec { name: "ciclo".into(), part0: b, part1: a, c0: CFrame::default(), c1: CFrame::default(), bone: false });
        })
        .contains("ciclo"));
    }

    #[test]
    fn a_comparison_names_the_parts_and_settings_that_differ() {
        let (s, mut d) = r15();
        let j = joint(&s, &d, "RightUpperArm");
        for (f, a) in [(0.0, 0.0), (30.0, 90.0)] {
            let c = ops::set_key(&d, Kind::Joint, &j, "RightUpperArm", f, turn(a), None).unwrap();
            run(&mut d, c);
        }
        let (_, c) = ops::add_marker(&d, 10.0, "Golpe", "").unwrap();
        run(&mut d, c);
        let b = Bound::new(&d, &s).unwrap();
        let mut r = AnimationResult {
            id: 1,
            ok: true,
            samples: instants(&b).into_iter().map(|t| AnimationSample { time: t, transforms: transforms(&b, t * 30.0) }).collect(),
            length: 1.0,
            looped: false,
            priority: "Action".into(),
            markers: vec!["Golpe".into()],
            ..Default::default()
        };
        let c = compare(&b, &r).unwrap();
        assert!(c.ok() && c.instants.len() == 10 && c.markers == (1, 1), "{c:?}");
        // Studio eased where we did not.
        r.samples[4].transforms.insert("RightUpperArm".into(), turn(40.0).into());
        r.looped = true;
        r.markers.clear();
        let c = compare(&b, &r).unwrap();
        assert!(!c.ok() && c.markers == (0, 1));
        assert_eq!(c.problems, ["el bucle no coincide"]);
        let bad: Vec<_> = c.instants.iter().filter(|i| !i.off.is_empty()).collect();
        assert_eq!(bad.len(), 1);
        assert!(bad[0].off.iter().any(|e| e.part == "RightHand" && e.studs > 0.1));
        r.samples.remove(0);
        assert!(compare(&b, &r).unwrap().problems.len() == 2);
        assert_eq!(compare(&b, &AnimationResult { message: "no hay rig".into(), ..Default::default() }).unwrap_err(), "no hay rig");
    }
}
