//! Clip → Roblox data. A KeyframeSequence only interpolates linearly with
//! certainty, so eased segments are baked and the error is measured.
//!
//! Three separate things (plan §7.4): this editable data, the temporary id
//! Studio makes to preview it, and publishing, which the user does in Studio.

use crate::clip::{Actor, Bound, Clip, ClipRef, Kind, Marker, Track, SAME};
use crate::ease::Ease;
use crate::fit;
use crate::studio::{rig_spec, spec_of};
use creativity_core::{CFrame, DocumentId, NodeId};
use creativity_document::{write_atomic, Document, Project};
use creativity_scene::rig::{self, RigDocument};
use creativity_scene::xf::{Quat, Xf};
use creativity_sync::protocol::{RigSpec, Sequence, SequenceFrame, SequenceMarker, SequencePose};
use rbx_dom_weak::{InstanceBuilder, WeakDom};
use rbx_types::{Enum, Variant};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

type Pose = BTreeMap<NodeId, Xf>;

/// Keyframes the plugin takes.
pub const MAX_FRAMES: usize = 20_000;

/// Fixed tolerances of a faithful export, on the world place of each part.
pub const TOL_STUDS: f32 = 0.01;
pub const TOL_DEGREES: f32 = 0.5;

#[derive(Clone, Debug, PartialEq)]
pub struct JointError {
    pub part: String,
    pub studs: f32,
    pub degrees: f32,
}

impl JointError {
    /// Within the fixed tolerances of comparing with Studio.
    pub fn ok(&self) -> bool {
        self.within((TOL_STUDS, TOL_DEGREES))
    }
    pub fn within(&self, (studs, degrees): (f32, f32)) -> bool {
        self.studs <= studs && self.degrees <= degrees
    }
}

#[derive(Clone, Debug)]
pub struct Baked {
    pub sequence: Sequence,
    /// What its rig in Studio must be.
    pub rig: RigSpec,
    /// Stretches between keys that became denser.
    pub baked: usize,
    /// Worst difference of each part between frames.
    pub errors: Vec<JointError>,
    /// What the clip allows.
    pub tolerance: (f32, f32),
    /// What does not travel inside a character animation.
    pub notes: Vec<String>,
}

impl Baked {
    pub fn out_of_tolerance(&self) -> Vec<&JointError> {
        self.errors.iter().filter(|e| !e.within(self.tolerance)).collect()
    }
}

/// One rig of a clip, ready to be sampled.
struct Subject<'b> {
    rig: &'b RigDocument,
    scene: &'b Document,
    at: Box<dyn Fn(f64) -> Pose + 'b>,
    /// Instants that cannot be skipped.
    instants: Vec<f64>,
    markers: Vec<Marker>,
    /// Tracks to send as they are, when there is nothing else.
    plain: Option<&'b Clip>,
}

impl Subject<'_> {
    fn name(&self, link: &NodeId) -> String {
        self.scene.get(link).map_or(String::new(), |n| n.name.clone())
    }

    /// Joints that hold their value until the next key.
    fn held(&self, frame: f64) -> BTreeSet<&NodeId> {
        let Some(c) = self.plain else {
            return BTreeSet::new();
        };
        let held = |t: &&Track| {
            let i = t.keys.partition_point(|k| k.frame <= frame + SAME);
            i > 0 && i < t.keys.len() && t.keys[i - 1].ease == Ease::Constant
        };
        c.tracks.iter().filter(|t| t.kind == Kind::Joint && t.enabled).filter(held).map(|t| &t.target).collect()
    }

    /// Worst error between two instants if a line joined them.
    fn error(&self, a: f64, b: f64, tol: (f32, f32)) -> f32 {
        let (x, y) = ((self.at)(a), (self.at)(b));
        let held = self.held(a);
        let n = ((b - a) * 4.0).ceil().clamp(4.0, 64.0) as usize;
        (1..n)
            .map(|i| {
                let t = i as f64 / n as f64;
                let line: Pose = x
                    .iter()
                    .map(|(j, v)| {
                        let w = y.get(j).copied().unwrap_or(Xf::ID);
                        (j.clone(), if held.contains(j) { *v } else { rig::mix(*v, w, t as f32) })
                    })
                    .collect();
                let (p, q) = (rig::pose(self.rig, Xf::ID, &line), rig::pose(self.rig, Xf::ID, &(self.at)(a + (b - a) * t)));
                p.iter().map(|(i, p)| (p.p.distance(q[i].p) / tol.0).max(angle(p.q, q[i].q) / tol.1)).fold(0.0, f32::max)
            })
            .fold(0.0, f32::max)
    }
}

/// Shortest stretch that is split, in frames.
const FINEST: f64 = 0.125;

/// The sequence of the clip's rig. Between keys there are more only where a
/// line would not be faithful.
pub fn bake(doc: &Document, b: &Bound) -> Result<Baked, String> {
    let c = &b.clip;
    let s = Subject { rig: &b.rig, scene: b.scene, at: Box::new(|f| b.transforms(f)), instants: fit::instants(b), markers: b.markers(), plain: c.plain().then_some(c) };
    let mut k = bake_subject(doc, b, &s, doc.document_id.clone(), doc.name.clone(), rig_spec(b))?;
    k.sequence.published = crate::clip::root(doc).and_then(|n| creativity_graphics::schema::get(n, "PublishedId").parse().ok());
    let other = |k: Kind| c.tracks.iter().any(|t| t.kind == k && t.enabled && !t.keys.is_empty());
    let moved = other(Kind::Model) || c.refs.iter().any(|r| b.sources.get(&r.source).is_some_and(|s| s.clip.controlled));
    if moved {
        k.notes.push(if c.controlled { "El desplazamiento del modelo va en el controlador aparte".into() } else { "El clip es en el sitio: el desplazamiento del modelo no se exporta".into() });
    }
    if other(Kind::Camera) || other(Kind::Prop) {
        k.notes.push("Cámara y objetos van en el controlador aparte, no en la animación del personaje".into());
    }
    if !c.cues.is_empty() {
        k.notes.push("Los avisos de efectos, sonido, luz y foco van en el controlador aparte".into());
    }
    if !c.actors.is_empty() {
        k.notes.push(match c.actors.len() {
            1 => "Otro actor, con su secuencia".into(),
            n => format!("{n} actores más, cada uno con su secuencia"),
        });
    }
    Ok(k)
}

/// The sequence of an actor.
pub fn bake_actor(doc: &Document, b: &Bound, a: &Actor) -> Result<Baked, String> {
    let rig = b.cast.get(&a.id).ok_or_else(|| format!("el actor «{}» no tiene rig", a.name))?;
    let s = Subject { rig, scene: b.scene, at: Box::new(|f| b.actor_transforms(a, f)), instants: fit::actor_instants(b, a), markers: b.markers_of(&a.refs), plain: None };
    let spec = spec_of(b.scene, &a.rig, rig);
    bake_subject(doc, b, &s, DocumentId::from_raw(format!("{}.{}", doc.document_id, a.id)), format!("{} - {}", doc.name, a.name), spec)
}

/// Every sequence of a clip: its own and those of its actors.
pub fn bake_all(doc: &Document, b: &Bound) -> Result<Vec<Baked>, String> {
    let mut out = match bake(doc, b) {
        Ok(k) => vec![k],
        // The main rig may only be standing there.
        Err(e) if b.clip.actors.is_empty() => return Err(e),
        Err(_) => Vec::new(),
    };
    for a in b.clip.actors.iter().filter(|a| a.enabled && a.refs.iter().any(|r| r.enabled)) {
        out.push(bake_actor(doc, b, a)?);
    }
    if out.is_empty() {
        return Err("ningún rig de la escena se mueve".into());
    }
    Ok(out)
}

fn bake_subject(doc: &Document, b: &Bound, s: &Subject, id: DocumentId, name: String, rig: RigSpec) -> Result<Baked, String> {
    let c = &b.clip;
    let joints: BTreeSet<NodeId> = s.instants.iter().flat_map(|f| (s.at)(*f).into_keys()).collect();
    if joints.is_empty() {
        return Err("el clip no tiene claves de ninguna unión".into());
    }
    let mut at = s.instants.clone();
    let mut baked = 0;
    for w in s.instants.windows(2) {
        let before = at.len();
        let mut todo = vec![(w[0], w[1])];
        while let Some((x, y)) = todo.pop() {
            if y - x < FINEST * 1.5 || s.error(x, y, c.tolerance) <= 1.0 {
                continue;
            }
            // On whole frames while there are some.
            let mid = (x + y) / 2.0;
            let m = if y - x > 2.0 { mid.round() } else { mid };
            at.push(m);
            if at.len() > MAX_FRAMES {
                return Err(format!("la secuencia necesita más de {MAX_FRAMES} fotogramas clave: sube la tolerancia de horneado o acorta el clip"));
            }
            todo.extend([(x, m), (m, y)]);
        }
        baked += usize::from(at.len() > before);
    }
    at.sort_by(f64::total_cmp);
    let frames: Vec<SequenceFrame> = at
        .iter()
        .map(|f| {
            let (now, held) = ((s.at)(*f), s.held(*f));
            SequenceFrame {
                time: f / c.fps,
                poses: s
                    .rig
                    .joints
                    .iter()
                    .filter(|j| joints.contains(&j.id))
                    .map(|j| SequencePose { part: s.name(&j.part1), cframe: now.get(&j.id).copied().unwrap_or(Xf::ID).into(), constant: held.contains(&j.id) })
                    .collect(),
                markers: s.markers.iter().filter(|m| (m.frame - f).abs() < SAME).map(|m| SequenceMarker { name: m.name.clone(), value: m.value.clone() }).collect(),
            }
        })
        .collect();
    let sequence = Sequence { clip: id, revision: doc.revision, name, length: c.seconds(), looped: c.looped, priority: c.priority.clone(), published: None, frames };
    let errors = measure(s, c.fps, &sequence);
    Ok(Baked { sequence, rig, baked, errors, tolerance: c.tolerance, notes: Vec::new() })
}

/// Degrees between two rotations. The dot product of two close quaternions is
/// too coarse for acos.
pub fn angle(a: Quat, b: Quat) -> f32 {
    let d = (a.conjugate() * b).normalize();
    (2.0 * d.xyz().length().atan2(d.w.abs())).to_degrees()
}

/// What linear interpolation of the sequence gives at a time, by part name.
pub fn sample(s: &Sequence, time: f64) -> BTreeMap<String, Xf> {
    let i = s.frames.partition_point(|f| f.time <= time + 1e-9);
    let Some(a) = i.checked_sub(1).and_then(|i| s.frames.get(i)).or(s.frames.first()) else {
        return BTreeMap::new();
    };
    let next = s.frames.get(i.max(1));
    a.poses
        .iter()
        .map(|p| {
            let x = Xf::from(p.cframe);
            let y = next.and_then(|n| n.poses.iter().find(|q| q.part == p.part).map(|q| (n.time, Xf::from(q.cframe))));
            let v = match y {
                Some((t, y)) if !p.constant => rig::mix(x, y, (((time - a.time) / (t - a.time)) as f32).clamp(0.0, 1.0)),
                _ => x,
            };
            (p.part.clone(), v)
        })
        .collect()
}

/// Place of each part given joint transforms by part name.
pub fn places(b: &Bound, transforms: &BTreeMap<String, Xf>) -> BTreeMap<String, Xf> {
    let by_id = b.rig.joints.iter().filter_map(|j| Some((j.id.clone(), *transforms.get(&b.part_name(j))?))).collect();
    let pose = rig::pose(&b.rig, Xf::ID, &by_id);
    b.rig.joints.iter().map(|j| (b.part_name(j), pose[&j.part1])).collect()
}

/// Difference of each part between two poses.
pub fn differences(a: &BTreeMap<String, Xf>, b: &BTreeMap<String, Xf>) -> Vec<JointError> {
    a.iter()
        .filter_map(|(part, x)| {
            let y = b.get(part)?;
            let degrees = angle(x.q, y.q);
            Some(JointError { part: part.clone(), studs: x.p.distance(y.p), degrees })
        })
        .collect()
}

pub fn worst(into: &mut BTreeMap<String, JointError>, v: Vec<JointError>) {
    for e in v {
        let w = into.entry(e.part.clone()).or_insert_with(|| JointError { part: e.part.clone(), studs: 0.0, degrees: 0.0 });
        w.studs = w.studs.max(e.studs);
        w.degrees = w.degrees.max(e.degrees);
    }
}

pub fn expected(b: &Bound, frame: f64) -> BTreeMap<String, Xf> {
    let pose = b.local_pose(frame);
    b.rig.joints.iter().map(|j| (b.part_name(j), pose[&j.part1])).collect()
}

fn measure(s: &Subject, fps: f64, seq: &Sequence) -> Vec<JointError> {
    let places = |by: &dyn Fn(&rig::Joint) -> Xf| -> BTreeMap<String, Xf> {
        let t = s.rig.joints.iter().map(|j| (j.id.clone(), by(j))).collect();
        let pose = rig::pose(s.rig, Xf::ID, &t);
        s.rig.joints.iter().map(|j| (s.name(&j.part1), pose[&j.part1])).collect()
    };
    let mut out = BTreeMap::new();
    // Between keyframes, where it can differ. A jump has no between.
    for w in seq.frames.windows(2).filter(|w| (w[1].time - w[0].time) * fps > fit::HOLD * 1.5) {
        for k in [0.0, 0.25, 0.5, 0.75] {
            let t = w[0].time + (w[1].time - w[0].time) * k;
            let (want, got) = ((s.at)(t * fps), sample(seq, t));
            let of = |j: &rig::Joint| got.get(&s.name(&j.part1)).copied().unwrap_or(Xf::ID);
            worst(&mut out, differences(&places(&|j| want.get(&j.id).copied().unwrap_or(Xf::ID)), &places(&of)));
        }
    }
    out.into_values().collect()
}

// ---- files ------------------------------------------------------------------

fn priority(name: &str) -> u32 {
    match name {
        "Idle" => 0,
        "Movement" => 1,
        "Action2" => 3,
        "Action3" => 4,
        "Action4" => 5,
        "Core" => 1000,
        _ => 2,
    }
}

fn pose_instance(rig: &RigSpec, part: &str, f: &SequenceFrame) -> InstanceBuilder {
    let p = f.poses.iter().find(|p| p.part == part);
    let x = Xf::from(p.map_or(CFrame::default(), |p| p.cframe));
    let m = creativity_scene::xf::Mat3::from_quat(x.q).transpose();
    let row = |v: creativity_scene::xf::Vec3| rbx_types::Vector3::new(v.x, v.y, v.z);
    let cf = rbx_types::CFrame::new(row(x.p), rbx_types::Matrix3::new(row(m.x_axis), row(m.y_axis), row(m.z_axis)));
    let mut out = InstanceBuilder::new("Pose")
        .with_name(part)
        .with_property("CFrame", Variant::CFrame(cf))
        // A part without keys only holds its place in the hierarchy.
        .with_property("Weight", Variant::Float32(if p.is_some() { 1.0 } else { 0.0 }))
        .with_property("EasingStyle", Variant::Enum(Enum::from_u32(u32::from(p.is_some_and(|p| p.constant)))));
    for j in rig.joints.iter().filter(|j| j.part0 == part) {
        out = out.with_child(pose_instance(rig, &j.part1, f));
    }
    out
}

fn sequence_instance(rig: &RigSpec, s: &Sequence) -> InstanceBuilder {
    let mut seq = InstanceBuilder::new("KeyframeSequence").with_name(s.name.as_str()).with_property("Loop", Variant::Bool(s.looped)).with_property("Priority", Variant::Enum(Enum::from_u32(priority(&s.priority))));
    for f in &s.frames {
        let mut k = InstanceBuilder::new("Keyframe").with_property("Time", Variant::Float32(f.time as f32)).with_child(pose_instance(rig, &rig.root, f));
        for m in &f.markers {
            k = k.with_child(InstanceBuilder::new("KeyframeMarker").with_name(m.name.as_str()).with_property("Value", Variant::String(m.value.clone())));
        }
        seq = seq.with_child(k);
    }
    seq
}

fn xml(what: InstanceBuilder) -> Result<Vec<u8>, String> {
    let dom = WeakDom::new(InstanceBuilder::new("Folder").with_child(what));
    let mut out = Vec::new();
    rbx_xml::to_writer_default(&mut out, &dom, dom.root().children()).map_err(|e| e.to_string())?;
    Ok(out)
}

/// The KeyframeSequence as a model file.
pub fn rbxmx(rig: &RigSpec, s: &Sequence) -> Result<Vec<u8>, String> {
    xml(sequence_instance(rig, s))
}

/// Everything of a cinematic in one model file: the sequence of each rig and
/// the controller of the rest.
pub fn package(name: &str, all: &[Baked], controller: Option<&str>) -> Result<Vec<u8>, String> {
    let mut f = InstanceBuilder::new("Folder").with_name(name);
    for k in all {
        f = f.with_child(sequence_instance(&k.rig, &k.sequence));
    }
    if let Some(lua) = controller {
        f = f.with_child(InstanceBuilder::new("ModuleScript").with_name("Controlador").with_property("Source", Variant::String(lua.into())));
    }
    xml(f)
}

/// One value of a controller over time.
struct Channel<'b> {
    name: String,
    kind: &'static str,
    at: Box<dyn Fn(f64) -> (Xf, f64) + 'b>,
    /// Whether the value stays until the next frame: a cut, not a move.
    held: Box<dyn Fn(f64) -> bool + 'b>,
}

fn holds(t: &Track, frame: f64) -> bool {
    let i = t.keys.partition_point(|k| k.frame <= frame + SAME);
    i > 0 && t.keys[i - 1].ease == Ease::Constant
}

fn channels<'b>(b: &'b Bound) -> Vec<Channel<'b>> {
    let c = &b.clip;
    let mut out: Vec<Channel> = Vec::new();
    for t in c.tracks.iter().filter(|t| t.enabled && !t.keys.is_empty() && matches!(t.kind, Kind::Camera | Kind::Prop)) {
        out.push(Channel { name: t.name.clone(), kind: t.kind.name(), at: Box::new(|f| t.at(f).expect("has keys")), held: Box::new(|f| holds(t, f)) });
    }
    let walks = |refs: &[ClipRef]| refs.iter().any(|r| r.enabled && b.sources.get(&r.source).is_some_and(|s| s.clip.controlled));
    let own = c.tracks.iter().find(|t| t.kind == Kind::Model && t.enabled && !t.keys.is_empty());
    if c.controlled && (own.is_some() || walks(&c.refs)) {
        let name = own.map(|t| t.name.clone()).or_else(|| b.scene.get(&c.rig).map(|n| n.name.clone())).unwrap_or_default();
        out.push(Channel { name, kind: Kind::Model.name(), at: Box::new(|f| (b.displacement(f), 70.0)), held: Box::new(move |f| own.is_some_and(|t| holds(t, f))) });
    }
    for a in c.actors.iter().filter(|a| a.enabled) {
        let path = a.path.as_ref().filter(|t| t.enabled && !t.keys.is_empty());
        if path.is_some() || walks(&a.refs) {
            out.push(Channel { name: a.name.clone(), kind: Kind::Model.name(), at: Box::new(|f| (b.actor_displacement(a, f), 70.0)), held: Box::new(move |f| path.is_some_and(|t| holds(t, f))) });
        }
    }
    // Two things with a name keep both.
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for c in &mut out {
        let n = seen.entry(c.name.clone()).or_insert(0);
        *n += 1;
        if *n > 1 {
            c.name = format!("{} {n}", c.name);
        }
    }
    out
}

/// Explicit controller for what is not a character animation: displacements,
/// camera, props and cues, baked per frame, with the sequences that play
/// together. `None` without any.
pub fn controller(b: &Bound, all: &[Baked]) -> Option<String> {
    let c = &b.clip;
    let list = channels(b);
    if list.is_empty() && c.cues.is_empty() && all.len() < 2 {
        return None;
    }
    let n = c.length.ceil() as usize;
    let num = |v: f32| format!("{}", (v as f64 * 1e5).round() / 1e5 + 0.0);
    let mut s = format!(
        "--!strict\n-- {} — generado por Creativity. No forma parte de la animación del personaje.\n-- Lo aplica tu código: M.sample(M.tracks[...], segundos) devuelve CFrame y campo de visión, y\n-- M.start(config) lo lleva todo a la vez; llama a run:step(dt) en cada RunService.Heartbeat.\nlocal M = {{ fps = {}, length = {}, looped = {}, tracks = {{}} :: {{ [string]: any }}, sequences = {{}} :: {{ any }}, cues = {{}} :: {{ any }} }}\n\n",
        c.name.replace(['\n', '\r'], " "),
        c.fps,
        c.seconds(),
        c.looped
    );
    for k in all {
        s += &format!("table.insert(M.sequences, {{ name = {}, rig = {} }})\n", lua_string(&k.sequence.name), lua_string(&k.rig.model));
    }
    for q in &c.cues {
        s += &format!("table.insert(M.cues, {{ time = {}, kind = {}, target = {}, value = {}, duration = {} }})\n", q.frame / c.fps, lua_string(&q.kind), lua_string(&q.target), q.value, q.duration / c.fps);
    }
    for t in list {
        s += &format!("M.tracks[{}] = {{ kind = \"{}\", frames = {{\n", lua_string(&t.name), t.kind);
        for f in 0..=n {
            let f = (f as f64).min(c.length);
            let (x, fov) = (t.at)(f);
            let held = if (t.held)(f) { 1.0 } else { 0.0 };
            let v = [x.p.x, x.p.y, x.p.z, x.q.x, x.q.y, x.q.z, x.q.w, fov as f32, held].map(num);
            s += &format!("\t{{ {} }},\n", v.join(", "));
        }
        s += "} }\n";
    }
    s += CONTROLLER;
    Some(s)
}

const CONTROLLER: &str = r#"
function M.sample(track: any, seconds: number): (CFrame, number)
	local t = if M.looped then seconds % M.length else math.clamp(seconds, 0, M.length)
	local f = t * M.fps
	local i = math.floor(f + 1e-6)
	local frames = track.frames
	local a = frames[math.min(i + 1, #frames)]
	local b = frames[math.min(i + 2, #frames)]
	local ca = CFrame.new(a[1], a[2], a[3], a[4], a[5], a[6], a[7])
	if a[9] == 1 then
		return ca, a[8]
	end
	local cb = CFrame.new(b[1], b[2], b[3], b[4], b[5], b[6], b[7])
	local k = math.clamp(f - i, 0, 1)
	return ca:Lerp(cb, k), a[8] + (b[8] - a[8]) * k
end

-- config.tracks = { [nombre de la secuencia] = AnimationTrack }
-- config.set = function(nombre, tipo, cframe, campoDeVision)
-- config.cue = function(aviso)  -- { time, kind, target, value, duration }
function M.start(config: any): any
	local run = { time = 0, playing = true }
	for _, track in config.tracks or {} do
		track:Play(0, 1, 1)
	end
	local function fire(from: number, to: number)
		for _, cue in M.cues do
			if config.cue and cue.time >= from and cue.time < to then
				config.cue(cue)
			end
		end
	end
	function run:stop()
		if run.playing then
			run.playing = false
			for _, track in config.tracks or {} do
				track:Stop()
			end
		end
	end
	function run:step(dt: number)
		if not run.playing or not (dt > 0) then
			return
		end
		local before = run.time
		local after = before + math.min(dt, M.length)
		if M.looped and after >= M.length then
			fire(before, math.huge)
			before = 0
			after -= M.length
		end
		local ended = not M.looped and after >= M.length
		fire(before, if ended then math.huge else after)
		run.time = math.min(after, M.length)
		if config.set then
			for name, track in M.tracks do
				local cf, fov = M.sample(track, run.time)
				config.set(name, track.kind, cf, fov)
			end
		end
		if ended then
			run:stop()
		end
	end
	return run
end

return M
"#;

/// A name as a Luau literal: nothing in it can end the string.
pub fn lua_string(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => {
                o.push('\\');
                o.push(c);
            }
            c if c.is_control() => o.push(' '),
            c => o.push(c),
        }
    }
    o + "\""
}

/// Files for Studio in the project's exports folder: a sequence per rig, the
/// controller, and all of it in one package when there is more than one thing.
pub fn save(project: &Project, doc: &Document, b: &Bound) -> Result<(Vec<Baked>, Vec<PathBuf>), String> {
    let all = bake_all(doc, b)?;
    let dir = project.root.join("exports");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = creativity_graphics::derive::clean(&doc.name);
    let mut out = Vec::new();
    let mut put = |file: String, bytes: &[u8]| -> Result<(), String> {
        let p = dir.join(file);
        if out.contains(&p) {
            return Err(format!("dos rigs darían el mismo archivo {}: cámbiales el nombre", p.display()));
        }
        write_atomic(&p, bytes).map_err(|e| e.to_string())?;
        out.push(p);
        Ok(())
    };
    for k in &all {
        let file = creativity_graphics::derive::clean(&k.sequence.name);
        put(format!("{file}.animacion.rbxmx"), &rbxmx(&k.rig, &k.sequence)?)?;
    }
    let lua = controller(b, &all);
    if let Some(lua) = &lua {
        put(format!("{name}.controlador.luau"), lua.as_bytes())?;
        put(format!("{name}.cinematica.rbxmx"), &package(&doc.name, &all, Some(lua))?)?;
    }
    Ok((all, out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::testing::*;
    use crate::{ops, Bound};
    use creativity_core::{NodeId, Value};
    use creativity_scene::xf::Vec3;

    fn clip(ease: &str) -> (Document, Document) {
        let (s, mut d) = r15();
        for (p, f, a) in [("RightUpperArm", 0.0, 0.0), ("RightUpperArm", 12.0, 80.0), ("RightUpperArm", 30.0, -20.0), ("UpperTorso", 7.0, 0.0), ("UpperTorso", 19.0, 25.0)] {
            let j = joint(&s, &d, p);
            let c = ops::set_key(&d, Kind::Joint, &j, p, f, turn(a), None).unwrap();
            run(&mut d, c);
        }
        let keys: Vec<NodeId> = d.nodes.values().filter(|n| n.class == "Key").map(|n| n.id.clone()).collect();
        let c = ops::set_ease(&d, &keys, ease, "Out");
        run(&mut d, c);
        let (_, c) = ops::add_marker(&d, 9.0, "Golpe", "fuerte").unwrap();
        run(&mut d, c);
        (s, d)
    }

    #[test]
    fn linear_and_constant_keys_travel_as_they_are_and_curves_are_baked() {
        for (ease, dense) in [("Linear", false), ("Constant", false), ("Cubic", true), ("Bounce", true), ("Elastic", true), ("Bezier", true)] {
            let (s, d) = clip(ease);
            let b = Bound::new(&d, &s).unwrap();
            let k = bake(&d, &b).unwrap();
            assert_eq!(k.baked > 0, dense, "{ease}");
            let worst = k.errors.iter().map(|e| e.degrees).fold(0.0, f32::max);
            if !dense {
                assert_eq!(k.sequence.frames.len(), 6, "keys, marker and ends");
                assert!(worst < 0.05, "{ease}: {worst}");
            } else {
                assert!(k.sequence.frames.len() > 25 && worst < 1.5, "{ease}: {worst}");
            }
            assert_eq!(k.sequence.length, 1.0);
            let m: Vec<_> = k.sequence.frames.iter().filter(|f| !f.markers.is_empty()).collect();
            assert_eq!((m.len(), m[0].time), (1, 0.3));
        }
    }

    #[test]
    fn a_curve_too_fast_for_its_frame_rate_is_named() {
        let (s, mut d) = clip("Elastic");
        assert!(bake(&d, &Bound::new(&d, &s).unwrap()).unwrap().sequence.frames.len() > 60, "denser than its frames");
        let (_, c) = ops::set_fps(&d, 1.0).unwrap();
        run(&mut d, c);
        let k = bake(&d, &Bound::new(&d, &s).unwrap()).unwrap();
        assert!(k.out_of_tolerance().iter().any(|e| e.part == "RightHand"), "{:?}", k.errors);
    }

    #[test]
    fn the_file_has_the_hierarchy_loop_priority_and_markers() {
        let (s, mut d) = clip("Linear");
        let id = crate::clip::root(&d).unwrap().id.clone();
        run(&mut d, ops::set(&id, "Loop", Value::Bool(true)));
        run(&mut d, ops::set(&id, "Priority", Value::enum_item("AnmPriority", "Movement")));
        let b = Bound::new(&d, &s).unwrap();
        let k = bake(&d, &b).unwrap();
        let dom = rbx_xml::from_reader_default(rbxmx(&rig_spec(&b), &k.sequence).unwrap().as_slice()).unwrap();
        let seq = dom.get_by_ref(dom.root().children()[0]).unwrap();
        assert_eq!(seq.class, "KeyframeSequence");
        assert_eq!(seq.properties.get(&"Loop".into()), Some(&Variant::Bool(true)));
        assert_eq!(seq.properties.get(&"Priority".into()), Some(&Variant::Enum(Enum::from_u32(1))));
        let frame = dom.get_by_ref(seq.children()[1]).unwrap();
        let path = ["HumanoidRootPart", "LowerTorso", "UpperTorso", "RightUpperArm"];
        let mut at = frame;
        for p in path {
            at = at.children().iter().map(|c| dom.get_by_ref(*c).unwrap()).find(|c| c.name == p).unwrap();
            let w = at.properties.get(&"Weight".into());
            assert_eq!(w, Some(&Variant::Float32(if p.contains("Upper") { 1.0 } else { 0.0 })), "{p}");
        }
        let Some(Variant::CFrame(cf)) = at.properties.get(&"CFrame".into()) else { panic!() };
        // Turning around X by +a moves +Y towards +Z.
        assert!(cf.orientation.z.y > 0.5 && cf.orientation.y.z < -0.5, "{cf:?}");
        let marks = dom.descendants().filter(|i| i.class == "KeyframeMarker").count();
        assert_eq!(marks, 1);
    }

    #[test]
    fn the_controller_is_separate_and_cannot_be_injected() {
        let (s, mut d) = clip("Linear");
        assert!(controller(&Bound::new(&d, &s).unwrap(), &[]).is_none());
        let c = ops::set_key(&d, Kind::Camera, &NodeId::from_raw(""), "Cam\"] = evil() --\n", 0.0, Xf::at(Vec3::new(0.0, 5.0, 10.0)), Some(50.0)).unwrap();
        run(&mut d, c);
        let b = Bound::new(&d, &s).unwrap();
        let lua = controller(&b, &bake_all(&d, &b).unwrap()).unwrap();
        assert!(lua.contains(r#"M.tracks["Cam\"] = evil() -- "]"#) && lua.contains("{ 0, 5, 10, 0, 0, 0, 1, 50, 0 }"), "{lua}");
        assert!(bake(&d, &b).unwrap().notes.len() == 1);
    }

    #[test]
    fn the_gate_clip_survives_saving_and_reopening_and_ten_instants_match() {
        // Five seconds of R15, as the phase asks for.
        let (s, _) = r15();
        let mut d = ops::new_clip(&s, &s.roots[0], "Ataque", 30.0, 5.0).unwrap();
        let parts: Vec<String> = Bound::new(&d, &s).map(|b| b.rig.joints.iter().map(|j| b.part_name(j)).collect()).unwrap();
        for (i, p) in parts.iter().enumerate() {
            let j = joint(&s, &d, p);
            for k in 0..6 {
                let a = ((i * 37 + k * 53) % 120) as f32 - 60.0;
                let c = ops::set_key(&d, Kind::Joint, &j, p, (k * 30) as f64, turn(a), None).unwrap();
                run(&mut d, c);
            }
        }
        let path = std::env::temp_dir().join(format!("crt-anm-{}", uuid::Uuid::new_v4())).join("a.json");
        creativity_document::save_document(&path, &d).unwrap();
        let back = creativity_document::load_document(&path).unwrap();
        assert_eq!(back, d);
        let b = Bound::new(&back, &s).unwrap();
        let k = bake(&back, &b).unwrap();
        assert!(k.out_of_tolerance().is_empty(), "{:?}", k.out_of_tolerance());
        for i in 0..10 {
            let t = b.clip.seconds() * i as f64 / 10.0;
            let diff = differences(&expected(&b, t * b.clip.fps), &places(&b, &sample(&k.sequence, t)));
            assert!(diff.len() == 15 && diff.iter().all(JointError::ok), "{t}: {diff:?}");
        }
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }
}
