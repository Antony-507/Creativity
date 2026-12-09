//! A clip on its rig: clips it uses, its own keys, layers and constraints, in
//! that order, down to one transform per joint.

use crate::clip::{check, mixed, Actor, Clip, ClipRef, Constraint, Kind, Marker, Rule, SAME};
use crate::ik;
use creativity_core::{NodeId, Value};
use creativity_document::Document;
use creativity_graphics::schema::flag;
use creativity_scene::rig::{self, RigDocument};
use creativity_scene::scene::{self, local, target, world};
use creativity_scene::xf::Xf;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

type Pose = BTreeMap<NodeId, Xf>;

/// A clip together with the rig it was made for.
pub struct Bound<'a> {
    pub clip: Clip,
    pub rig: RigDocument,
    pub scene: &'a Document,
    /// Clips it uses, by document.
    pub sources: BTreeMap<String, Bound<'a>>,
    /// Rigs of its actors, by actor.
    pub cast: BTreeMap<NodeId, RigDocument>,
    broken: Vec<(NodeId, String)>,
}

impl<'a> Bound<'a> {
    /// Refuses a rig whose joints or rest pose are not the ones animated.
    pub fn new(doc: &Document, scene: &'a Document) -> Result<Self, String> {
        Self::strict(doc, scene, &[])
    }

    /// Whatever still matches, to look at it.
    pub fn loose(doc: &Document, scene: &'a Document) -> Result<Self, String> {
        Self::open(doc, scene, &[])
    }

    /// [`Self::new`], with the documents the clip may use.
    pub fn strict(doc: &Document, scene: &'a Document, library: &[&Document]) -> Result<Self, String> {
        let b = Self::open(doc, scene, library)?;
        if b.clip.fingerprint != b.rig.fingerprint {
            return Err("el rig cambió desde que se animó: revisa el clip y acepta la versión nueva".into());
        }
        if let Some((_, why)) = check(doc).into_iter().chain(b.problems()).next() {
            return Err(why);
        }
        Ok(b)
    }

    /// [`Self::loose`], with the documents the clip may use.
    pub fn open(doc: &Document, scene: &'a Document, library: &[&Document]) -> Result<Self, String> {
        let clip = Clip::read(doc)?;
        if clip.scene != scene.document_id.to_string() {
            return Err("el clip es de otra escena".into());
        }
        if !scene.contains(&clip.rig) {
            return Err("el rig del clip ya no está en su escena".into());
        }
        let rig = rig::read(scene, &clip.rig)?;
        let (mut sources, mut cast, mut broken) = (BTreeMap::new(), BTreeMap::new(), Vec::new());
        for r in clip.refs.iter().chain(clip.actors.iter().flat_map(|a| &a.refs)) {
            if sources.contains_key(&r.source) {
                continue;
            }
            match library.iter().find(|d| d.document_id.to_string() == r.source) {
                Some(d) if d.document_id == doc.document_id => broken.push((r.id.clone(), format!("«{}» es este mismo clip", r.name))),
                Some(d) => match Self::open(d, scene, &[]) {
                    Ok(b) => {
                        sources.insert(r.source.clone(), b);
                    }
                    Err(e) => broken.push((r.id.clone(), format!("«{}» no se puede usar: {e}", r.name))),
                },
                None => broken.push((r.id.clone(), format!("el clip «{}» ya no está en el proyecto", r.name))),
            }
        }
        for a in &clip.actors {
            match rig::read(scene, &a.rig) {
                Ok(r) => {
                    cast.insert(a.id.clone(), r);
                }
                Err(e) => broken.push((a.id.clone(), format!("el actor «{}» no tiene rig: {e}", a.name))),
            }
        }
        Ok(Self { clip, rig, scene, sources, cast, broken })
    }

    /// What does not match the scene or the other clips, as (node, message).
    pub fn problems(&self) -> Vec<(NodeId, String)> {
        let mut out = self.broken.clone();
        let mut add = |id: &NodeId, why: String| out.push((id.clone(), why));
        let has = |j: &NodeId| self.rig.joints.iter().any(|x| &x.id == j);
        for (_, _, t) in self.clip.all() {
            let ok = match t.kind {
                Kind::Joint => has(&t.target),
                Kind::Prop => self.scene.contains(&t.target),
                _ => true,
            };
            if !ok {
                add(&t.id, format!("la pista «{}» ya no tiene a quién animar", t.name));
            }
        }
        for c in &self.clip.constraints {
            let chain = self.chain(c);
            if !has(&c.target) {
                add(&c.id, format!("«{}» ya no tiene unión", c.name));
                continue;
            }
            if c.rule == Rule::Limit {
                continue;
            }
            if c.rule == Rule::Ik && chain.is_none() {
                add(&c.id, format!("«{}» dobla {} uniones y por encima no hay tantas", c.name, c.chain));
            }
            match &c.follows {
                None if c.goal.as_ref().is_none_or(|g| g.keys.is_empty()) => add(&c.id, format!("«{}» no tiene objetivo: ponle una clave o algo que seguir", c.name)),
                Some(n) if !self.scene.contains(n) => add(&c.id, format!("lo que sigue «{}» ya no está en la escena", c.name)),
                Some(n) => {
                    let top = chain.as_ref().and_then(|c| c.first().copied()).or(self.rig.joints.iter().position(|j| j.id == c.target));
                    let moved = top.map(|t| self.below(t)).unwrap_or_default();
                    if std::iter::once(n.clone()).chain(scene::ancestors(self.scene, n)).any(|x| moved.contains(&x)) {
                        add(&c.id, format!("«{}» sigue a algo que se mueve con ella", c.name));
                    }
                }
                None => {}
            }
        }
        for r in &self.clip.refs {
            self.check_ref(r, &self.clip.rig, &self.rig, &mut add);
        }
        let mut seen = BTreeSet::from([&self.clip.rig]);
        for a in &self.clip.actors {
            if !seen.insert(&a.rig) {
                add(&a.id, format!("el rig de «{}» ya tiene otro papel", a.name));
            }
            let Some(r) = self.cast.get(&a.id) else {
                continue;
            };
            if r.fingerprint != a.fingerprint {
                add(&a.id, format!("el rig de «{}» cambió desde que entró en la escena", a.name));
            }
            for x in &a.refs {
                self.check_ref(x, &a.rig, r, &mut add);
            }
        }
        out
    }

    fn check_ref(&self, r: &ClipRef, model: &NodeId, rig: &RigDocument, add: &mut impl FnMut(&NodeId, String)) {
        let Some(s) = self.sources.get(&r.source) else {
            return;
        };
        if &s.clip.rig != model {
            add(&r.id, format!("«{}» es de otro rig: adáptalo antes de usarlo aquí", r.name));
        } else if s.clip.fingerprint != rig.fingerprint {
            add(&r.id, format!("«{}» se hizo con otra versión del rig", r.name));
        }
        if !s.clip.refs.is_empty() || !s.clip.actors.is_empty() {
            add(&r.id, format!("«{}» ya usa otros clips: hornéalo antes", r.name));
        }
        if let Some((_, why)) = s.problems().into_iter().next() {
            add(&r.id, format!("«{}»: {why}", r.name));
        }
        if r.offset >= s.clip.length {
            add(&r.id, format!("el recorte de «{}» no deja nada", r.name));
        }
    }

    /// Name of the part or bone a joint moves.
    pub fn part_name(&self, j: &rig::Joint) -> String {
        self.scene.get(&j.part1).map_or(String::new(), |n| n.name.clone())
    }

    pub fn joint(&self, id: &NodeId) -> Option<&rig::Joint> {
        self.rig.joints.iter().find(|j| &j.id == id)
    }

    pub fn root_at_rest(&self) -> Xf {
        world(self.scene, &self.rig.root)
    }

    // ---- other clips ----------------------------------------------------------

    /// Where in its source a use is at a frame, how much it counts, and how
    /// many times it has gone round.
    fn local(&self, r: &ClipRef, frame: f64) -> Option<(&Bound<'a>, f64, f64, f64)> {
        let s = self.sources.get(&r.source)?;
        let (used, end) = self.span(r)?;
        if !r.enabled || frame < r.start - SAME || frame > end + SAME {
            return None;
        }
        let at = ((frame - r.start) / self.clip.fps * r.speed * s.clip.fps).max(0.0);
        let turns = ((at / used + 1e-9).floor()).min(r.repeat - 1.0);
        let up = if r.fade_in > 0.0 { ((frame - r.start) / r.fade_in).clamp(0.0, 1.0) } else { 1.0 };
        let down = if r.fade_out > 0.0 { ((end - frame) / r.fade_out).clamp(0.0, 1.0) } else { 1.0 };
        Some((s, r.offset + (at - turns * used).clamp(0.0, used), r.weight * up.min(down), turns))
    }

    /// Frames of the source a use takes each time, and the frame it ends at.
    pub fn span(&self, r: &ClipRef) -> Option<(f64, f64)> {
        let s = self.sources.get(&r.source)?;
        let left = (s.clip.length - r.offset).max(1e-3);
        let used = if r.duration > 0.0 { r.duration.min(left) } else { left };
        Some((used, r.start + used * r.repeat / s.clip.fps / r.speed * self.clip.fps))
    }

    fn used(&self, refs: &[ClipRef], frame: f64) -> Pose {
        let mut out = Pose::new();
        for (r, (s, f, w, _)) in refs.iter().filter_map(|r| Some((r, self.local(r, frame)?))) {
            for (j, x) in s.transforms(f) {
                let was = out.get(&j).copied().unwrap_or(Xf::ID);
                out.insert(j, mixed(was, x, w, r.additive));
            }
        }
        out
    }

    /// What the clips in use say, before anything else.
    pub fn used_here(&self, frame: f64) -> Pose {
        self.used(&self.clip.refs, frame)
    }

    /// How far the used clips have carried the model. One that ended leaves it
    /// where it took it.
    // ponytail: clips that overlap both carry it; ease the overlap out with
    // FadeIn on clips without displacement.
    fn carried(&self, refs: &[ClipRef], frame: f64) -> Xf {
        let mut out = Xf::ID;
        for r in refs.iter().filter(|r| r.enabled && !r.additive) {
            let Some((used, end)) = self.span(r) else {
                continue;
            };
            let Some((s, f, _, turns)) = self.local(r, frame.min(end)).filter(|l| l.0.clip.controlled) else {
                continue;
            };
            let from = s.clip.displacement(r.offset).inv();
            let lap = from * s.clip.displacement(r.offset + used);
            for _ in 0..turns as usize {
                out = out * lap;
            }
            out = out * from * s.clip.displacement(f);
        }
        out
    }

    /// Own markers and those of the clips in use, at the frame they fall on.
    pub fn markers(&self) -> Vec<Marker> {
        let mut out = self.clip.markers.clone();
        out.extend(self.markers_of(&self.clip.refs));
        out.sort_by(|a, b| a.frame.total_cmp(&b.frame));
        out
    }

    pub fn markers_of(&self, refs: &[ClipRef]) -> Vec<Marker> {
        let mut out = Vec::new();
        for r in refs.iter().filter(|r| r.enabled) {
            let (Some(s), Some((used, _))) = (self.sources.get(&r.source), self.span(r)) else {
                continue;
            };
            for turn in 0..r.repeat as usize {
                for m in s.clip.markers.iter().filter(|m| m.frame >= r.offset - SAME && m.frame <= r.offset + used + SAME) {
                    let at = r.start + (m.frame - r.offset + turn as f64 * used) / s.clip.fps / r.speed * self.clip.fps;
                    if at <= self.clip.length + SAME {
                        out.push(Marker { frame: at, ..m.clone() });
                    }
                }
            }
        }
        out
    }

    // ---- poses ----------------------------------------------------------------

    /// How far the model is from its place.
    pub fn displacement(&self, frame: f64) -> Xf {
        if !self.clip.controlled {
            return Xf::ID;
        }
        match self.clip.tracks.iter().any(|t| t.kind == Kind::Model && t.enabled && !t.keys.is_empty()) {
            true => self.clip.displacement(frame),
            false => self.carried(&self.clip.refs, frame),
        }
    }

    fn root_at(&self, frame: f64) -> Xf {
        self.root_at_rest() * self.displacement(frame)
    }

    /// Transforms before the constraints.
    pub fn keyed(&self, frame: f64) -> Pose {
        self.clip.transforms_over(self.used_here(frame), frame)
    }

    /// Joint transforms at a frame, with everything resolved.
    pub fn transforms(&self, frame: f64) -> Pose {
        let mut t = self.keyed(frame);
        let rules: Vec<&Constraint> = self.clip.constraints.iter().filter(|c| c.enabled && self.joint(&c.target).is_some()).collect();
        if rules.is_empty() {
            return t;
        }
        let others = self.actors_at(frame);
        let root = self.root_at(frame);
        for c in rules {
            if c.rule == Rule::Limit {
                ik::limit(&mut t, c);
                continue;
            }
            let mut pose = others.clone();
            pose.extend(rig::pose(&self.rig, root, &t));
            let Some((goal, w)) = self.goal(c, frame, &pose).filter(|g| g.1 > 0.0) else {
                continue;
            };
            match c.rule {
                Rule::Aim => ik::aim(&self.rig, root, &mut t, c, goal, w),
                _ => {
                    if let Some(chain) = self.chain(c) {
                        ik::reach(&self.rig, root, &mut t, c, &chain, goal, w);
                    }
                }
            }
        }
        t
    }

    /// Joints a constraint bends, top first, as positions in the rig.
    pub fn chain(&self, c: &Constraint) -> Option<Vec<usize>> {
        let mut out = Vec::new();
        let mut cur = self.joint(&c.target)?.parent.clone();
        while out.len() < c.chain {
            let i = self.rig.joints.iter().position(|j| Some(&j.id) == cur.as_ref())?;
            cur = self.rig.joints[i].parent.clone();
            out.push(i);
        }
        out.reverse();
        Some(out)
    }

    /// What a joint carries.
    fn below(&self, joint: usize) -> BTreeSet<NodeId> {
        let mut out = BTreeSet::from([self.rig.joints[joint].part1.clone()]);
        for j in &self.rig.joints {
            if out.contains(&j.part0) {
                out.insert(j.part1.clone());
            }
        }
        out
    }

    /// Place the goal keys of a constraint are relative to.
    pub fn goal_base(&self, c: &Constraint, frame: f64, pose: &Pose) -> Xf {
        match &c.follows {
            Some(n) => self.place(n, frame, pose),
            None => self.root_at_rest(),
        }
    }

    fn goal(&self, c: &Constraint, frame: f64, pose: &Pose) -> Option<(Xf, f64)> {
        let key = c.goal.as_ref().filter(|g| g.enabled);
        let x = key.and_then(|g| g.at(frame)).map(|v| v.0);
        if x.is_none() && c.follows.is_none() {
            return None;
        }
        let w = c.weight * key.map_or(1.0, |g| g.weight(frame));
        Some((self.goal_base(c, frame, pose) * x.unwrap_or(Xf::ID), w))
    }

    /// Where the goal of a constraint is.
    pub fn goal_at(&self, c: &Constraint, frame: f64) -> Option<Xf> {
        self.goal(c, frame, &self.pose(frame)).map(|g| g.0)
    }

    /// World place of any node, given the links already placed.
    fn place(&self, id: &NodeId, frame: f64, pose: &Pose) -> Xf {
        if let Some(x) = pose.get(id) {
            return *x;
        }
        let Some(n) = self.scene.get(id) else {
            return Xf::ID;
        };
        let up = n.parent.as_ref().map_or(Xf::ID, |p| self.place(p, frame, pose));
        let prop = self.clip.tracks.iter().find(|t| t.kind == Kind::Prop && t.enabled && &t.target == id).and_then(|t| t.at(frame));
        up * prop.map_or_else(|| local(n), |v| v.0)
    }

    /// Transforms of an actor.
    pub fn actor_transforms(&self, a: &Actor, frame: f64) -> Pose {
        self.used(&a.refs, frame)
    }

    /// How far an actor is from its place.
    pub fn actor_displacement(&self, a: &Actor, frame: f64) -> Xf {
        let path = a.path.as_ref().filter(|t| t.enabled).and_then(|t| t.at(frame)).map_or(Xf::ID, |v| v.0);
        path * self.carried(&a.refs, frame)
    }

    fn actors_at(&self, frame: f64) -> Pose {
        let mut out = Pose::new();
        for a in self.clip.actors.iter().filter(|a| a.enabled) {
            let Some(r) = self.cast.get(&a.id) else {
                continue;
            };
            out.extend(rig::pose(r, world(self.scene, &r.root) * self.actor_displacement(a, frame), &self.actor_transforms(a, frame)));
        }
        out
    }

    /// World place of each link of the rig, and of the actors'.
    pub fn pose(&self, frame: f64) -> Pose {
        let mut out = self.actors_at(frame);
        out.extend(rig::pose(&self.rig, self.root_at(frame), &self.transforms(frame)));
        out
    }

    /// Each link relative to the rig's root.
    pub fn local_pose(&self, frame: f64) -> Pose {
        rig::pose(&self.rig, Xf::ID, &self.transforms(frame))
    }

    /// Where a joint turns, in the world, at a frame: Part0 * C0.
    pub fn pivot(&self, joint: &NodeId, frame: f64) -> Option<Xf> {
        let j = self.joint(joint)?;
        Some(*self.pose(frame).get(&j.part0)? * Xf::from(j.c0))
    }

    /// The scene as it looks at a frame, with props and whatever is welded to
    /// the rigs carried along.
    pub fn scene_at(&self, frame: f64) -> Document {
        let mut to = self.pose(frame);
        let mut doc = self.scene.clone();
        for t in self.clip.tracks.iter().filter(|t| t.kind == Kind::Prop && t.enabled) {
            if let (Some((x, _)), Some(n)) = (t.at(frame), doc.nodes.get_mut(&t.target)) {
                n.properties.insert("CFrame".into(), Value::CFrame(x.into()));
            }
        }
        let welds: Vec<(NodeId, NodeId)> = doc.nodes.values().filter(|n| n.class == "WeldConstraint" && flag(n, "Enabled")).filter_map(|n| Some((target(&doc, n, "Part0")?, target(&doc, n, "Part1")?))).collect();
        let mut todo: VecDeque<NodeId> = to.keys().cloned().collect();
        while let Some(p) = todo.pop_front() {
            let by = to[&p] * world(self.scene, &p).inv();
            for o in welds.iter().filter_map(|(a, b)| {
                if a == &p {
                    Some(b)
                } else if b == &p {
                    Some(a)
                } else {
                    None
                }
            }) {
                if !to.contains_key(o) {
                    to.insert(o.clone(), by * world(self.scene, o));
                    todo.push_back(o.clone());
                }
            }
        }
        // Parents first: a child is placed against its parent's new place.
        for id in doc.walk() {
            if let Some(w) = to.get(&id) {
                let x = scene::under(&doc, doc.nodes[&id].parent.as_ref(), *w);
                doc.nodes.get_mut(&id).unwrap().properties.insert("CFrame".into(), Value::CFrame(x.into()));
            }
        }
        doc
    }
}
