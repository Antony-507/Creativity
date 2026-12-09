//! Relations between models (Creativity.md, part 2): typed joints with
//! sockets, axes and limits, presets, collision groups, chain resolution,
//! cycle/conflict checks, a joining assistant and Roblox equivalences.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub type Vec3 = [f32; 3];
pub type ObjectId = String;

/// Meters per Roblox stud (same value as creativity-scene).
pub const STUD: f32 = 0.28;

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn len(a: Vec3) -> f32 {
    dot(a, a).sqrt()
}
fn norm(a: Vec3) -> Vec3 {
    let l = len(a);
    if l < 1e-6 {
        up()
    } else {
        [a[0] / l, a[1] / l, a[2] / l]
    }
}
fn up() -> Vec3 {
    [0.0, 1.0, 0.0]
}
fn pair(a: &str, b: &str) -> (String, String) {
    if a <= b {
        (a.into(), b.into())
    } else {
        (b.into(), a.into())
    }
}

/// Named attachment point of an object, in its local space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Socket {
    pub name: String,
    pub position: Vec3,
    /// Outward direction; two sockets align when they face each other.
    pub normal: Vec3,
    /// Joint kinds this socket accepts (empty: any).
    #[serde(default)]
    pub accepts: Vec<JointKind>,
}

/// What the engine needs to know about an object.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Body {
    pub id: ObjectId,
    pub position: Vec3,
    #[serde(default)]
    pub anchored: bool,
    #[serde(default)]
    pub sockets: Vec<Socket>,
    #[serde(default)]
    pub group: Option<String>,
}

impl Body {
    pub fn socket(&self, name: &str) -> Option<&Socket> {
        self.sockets.iter().find(|s| s.name == name)
    }
    fn world(&self, s: &Socket) -> Vec3 {
        add(self.position, s.position)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JointKind {
    Weld,
    Hinge,
    Ball,
    Slider,
    Spring,
    Rope,
}

impl JointKind {
    pub fn label(self) -> &'static str {
        match self {
            JointKind::Weld => "soldadura",
            JointKind::Hinge => "bisagra",
            JointKind::Ball => "rótula",
            JointKind::Slider => "deslizante",
            JointKind::Spring => "resorte",
            JointKind::Rope => "cuerda",
        }
    }
    /// Rigid joints fix the relative pose completely.
    pub fn rigid(self) -> bool {
        self == JointKind::Weld
    }
}

/// Range (degrees for angles, meters for distances).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Limits {
    pub min: f32,
    pub max: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Joint {
    pub id: String,
    pub kind: JointKind,
    /// (object, socket) on each side; `a` is the parent in chains.
    pub a: (ObjectId, String),
    pub b: (ObjectId, String),
    #[serde(default = "up")]
    pub axis: Vec3,
    #[serde(default)]
    pub limits: Option<Limits>,
    #[serde(default)]
    pub stiffness: Option<f32>,
    #[serde(default)]
    pub damping: Option<f32>,
    /// Rest length (spring) or max length (rope), meters.
    #[serde(default)]
    pub length: Option<f32>,
    /// Joined objects collide with each other.
    #[serde(default)]
    pub collide: bool,
    /// Driven by animation (Motor6D in Roblox).
    #[serde(default)]
    pub animated: bool,
}

/// Ready-made joint settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    Door,
    Wheel,
    Shoulder,
    Drawer,
    Suspension,
    Chain,
    Glue,
    Limb,
}

impl Preset {
    pub const ALL: [Preset; 8] =
        [Preset::Door, Preset::Wheel, Preset::Shoulder, Preset::Drawer, Preset::Suspension, Preset::Chain, Preset::Glue, Preset::Limb];

    pub fn label(self) -> &'static str {
        match self {
            Preset::Door => "Puerta",
            Preset::Wheel => "Rueda",
            Preset::Shoulder => "Hombro",
            Preset::Drawer => "Cajón",
            Preset::Suspension => "Suspensión",
            Preset::Chain => "Cadena",
            Preset::Glue => "Pegado",
            Preset::Limb => "Extremidad animada",
        }
    }

    pub fn joint(self, id: &str, a: (&str, &str), b: (&str, &str)) -> Joint {
        let mut j = Joint {
            id: id.into(),
            kind: JointKind::Weld,
            a: (a.0.into(), a.1.into()),
            b: (b.0.into(), b.1.into()),
            axis: up(),
            limits: None,
            stiffness: None,
            damping: None,
            length: None,
            collide: false,
            animated: false,
        };
        match self {
            Preset::Door => {
                j.kind = JointKind::Hinge;
                j.limits = Some(Limits { min: 0.0, max: 110.0 });
            }
            Preset::Wheel => {
                j.kind = JointKind::Hinge;
                j.axis = [1.0, 0.0, 0.0];
            }
            Preset::Shoulder => {
                j.kind = JointKind::Ball;
                j.limits = Some(Limits { min: 0.0, max: 90.0 });
            }
            Preset::Drawer => {
                j.kind = JointKind::Slider;
                j.axis = [0.0, 0.0, 1.0];
                j.limits = Some(Limits { min: 0.0, max: 0.5 });
            }
            Preset::Suspension => {
                j.kind = JointKind::Spring;
                j.stiffness = Some(2000.0);
                j.damping = Some(80.0);
                j.length = Some(0.4);
            }
            Preset::Chain => {
                j.kind = JointKind::Rope;
                j.length = Some(1.0);
                j.collide = true;
            }
            Preset::Glue => {}
            Preset::Limb => j.animated = true,
        }
        j
    }
}

/// Who collides with whom; pairs not listed collide.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CollisionGroups {
    pub groups: BTreeSet<String>,
    /// Unordered pairs that do not collide.
    pub ignore: BTreeSet<(String, String)>,
}

impl CollisionGroups {
    pub fn add(&mut self, g: &str) {
        self.groups.insert(g.into());
    }
    pub fn set(&mut self, a: &str, b: &str, collide: bool) {
        self.add(a);
        self.add(b);
        if collide {
            self.ignore.remove(&pair(a, b));
        } else {
            self.ignore.insert(pair(a, b));
        }
    }
    pub fn collide(&self, a: &str, b: &str) -> bool {
        !self.ignore.contains(&pair(a, b))
    }
}

/// Problem found when validating; `message` is for the user.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Issue {
    pub joint: Option<String>,
    pub error: bool,
    pub message: String,
}

impl Issue {
    fn err(j: Option<&str>, m: String) -> Self {
        Issue { joint: j.map(String::from), error: true, message: m }
    }
    fn warn(j: Option<&str>, m: String) -> Self {
        Issue { joint: j.map(String::from), error: false, message: m }
    }
}

/// All relations of a scene; this is what is saved.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Relations {
    pub joints: Vec<Joint>,
    #[serde(default)]
    pub collisions: CollisionGroups,
}

impl Relations {
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("serializable")
    }
    pub fn from_json(s: &str) -> Result<Self, String> {
        serde_json::from_str(s).map_err(|e| format!("relaciones no válidas: {e}"))
    }

    /// Add after validating; refuses if any error appears (returns warnings otherwise).
    pub fn add(&mut self, j: Joint, bodies: &[Body]) -> Result<Vec<Issue>, Vec<Issue>> {
        let mut next = self.clone();
        next.joints.push(j);
        let issues = next.validate(bodies);
        if issues.iter().any(|i| i.error) {
            return Err(issues);
        }
        *self = next;
        Ok(issues)
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let n = self.joints.len();
        self.joints.retain(|j| j.id != id);
        n != self.joints.len()
    }

    /// Checks references, sockets, limits, parameters, conflicts and cycles.
    pub fn validate(&self, bodies: &[Body]) -> Vec<Issue> {
        let by: HashMap<&str, &Body> = bodies.iter().map(|b| (b.id.as_str(), b)).collect();
        let mut out = vec![];
        let mut ids = BTreeSet::new();
        let mut pairs: BTreeMap<(String, String), Vec<&Joint>> = BTreeMap::new();
        let mut parents: HashMap<&str, usize> = HashMap::new();
        for j in &self.joints {
            let id = Some(j.id.as_str());
            if !ids.insert(&j.id) {
                out.push(Issue::err(id, format!("la unión «{}» está repetida", j.id)));
            }
            if j.a.0 == j.b.0 {
                out.push(Issue::err(id, format!("«{}» no puede unirse consigo mismo", j.a.0)));
            }
            for (o, s) in [&j.a, &j.b] {
                match by.get(o.as_str()) {
                    None => out.push(Issue::err(id, format!("no existe el objeto «{o}»"))),
                    Some(b) => match b.socket(s) {
                        None if !s.is_empty() => out.push(Issue::err(id, format!("«{o}» no tiene el ancla «{s}»"))),
                        Some(sk) if !sk.accepts.is_empty() && !sk.accepts.contains(&j.kind) => {
                            out.push(Issue::err(id, format!("el ancla «{s}» de «{o}» no admite {}", j.kind.label())))
                        }
                        _ => {}
                    },
                }
            }
            if let Some(l) = j.limits {
                if l.min > l.max {
                    out.push(Issue::err(id, format!("límites invertidos en «{}» ({} > {})", j.id, l.min, l.max)));
                }
                if matches!(j.kind, JointKind::Weld | JointKind::Rope | JointKind::Spring) {
                    out.push(Issue::warn(id, format!("la {} no usa límites; se ignoran", j.kind.label())));
                }
            }
            if len(j.axis) < 1e-6 && matches!(j.kind, JointKind::Hinge | JointKind::Slider) {
                out.push(Issue::err(id, format!("«{}» ({}) necesita un eje", j.id, j.kind.label())));
            }
            if matches!(j.kind, JointKind::Spring | JointKind::Rope) && j.length.is_none_or(|l| l <= 0.0) {
                out.push(Issue::err(id, format!("«{}» ({}) necesita una longitud positiva", j.id, j.kind.label())));
            }
            if j.stiffness.is_some_and(|k| k < 0.0) || j.damping.is_some_and(|d| d < 0.0) {
                out.push(Issue::err(id, "rigidez y amortiguación no pueden ser negativas".into()));
            }
            *parents.entry(&j.b.0).or_default() += 1;
            pairs.entry(pair(&j.a.0, &j.b.0)).or_default().push(j);
        }
        for ((a, b), js) in &pairs {
            if js.len() > 1 && js.iter().any(|j| j.kind.rigid()) {
                out.push(Issue::err(
                    Some(&js[1].id),
                    format!("conflicto: «{a}» y «{b}» ya están soldados; otra unión entre ellos no tiene efecto"),
                ));
            }
        }
        for (o, n) in parents {
            if n > 1 {
                out.push(Issue::warn(None, format!("«{o}» depende de {n} uniones; la cadena toma la primera como padre")));
            }
        }
        for c in self.cycles() {
            let inside = |j: &&Joint| c.contains(&j.a.0) && c.contains(&j.b.0);
            let rigid = self.joints.iter().filter(inside).all(|j| j.kind.rigid());
            let m = format!("ciclo de uniones: {}", c.join(" → "));
            out.push(if rigid {
                Issue::warn(None, format!("{m} (todo soldado: redundante)"))
            } else {
                Issue::err(None, format!("{m}; rompe una unión o hazla soldadura"))
            });
        }
        out
    }

    fn count(&self, a: &str, b: &str) -> usize {
        self.joints.iter().filter(|j| pair(&j.a.0, &j.b.0) == pair(a, b)).count()
    }

    /// Undirected cycles, each as a list of objects (parallel joints count).
    pub fn cycles(&self) -> Vec<Vec<String>> {
        // Union-find over joints: a joint closing two already-connected nodes closes a cycle.
        let mut parent: HashMap<String, String> = HashMap::new();
        fn find(p: &mut HashMap<String, String>, x: &str) -> String {
            let up = p.get(x).cloned().unwrap_or_else(|| x.to_string());
            if up == x {
                return up;
            }
            let r = find(p, &up);
            p.insert(x.into(), r.clone());
            r
        }
        let mut tree: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut out = vec![];
        for j in &self.joints {
            let (a, b) = (&j.a.0, &j.b.0);
            if a == b {
                continue;
            }
            let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
            if ra == rb {
                let mut path = tree_path(&tree, a, b);
                if path.is_empty() {
                    path = vec![a.clone(), b.clone()];
                }
                out.push(path);
            } else {
                parent.insert(ra, rb);
                tree.entry(a.clone()).or_default().push(b.clone());
                tree.entry(b.clone()).or_default().push(a.clone());
            }
        }
        out
    }

    /// Parent of an object (the `a` side of the first joint where it is `b`).
    pub fn parent(&self, id: &str) -> Option<&str> {
        self.joints.iter().find(|j| j.b.0 == id).map(|j| j.a.0.as_str())
    }

    /// Topmost ancestor, or None if the chain loops.
    pub fn root_of(&self, id: &str) -> Option<String> {
        let mut c = id.to_string();
        let mut seen = BTreeSet::new();
        while let Some(p) = self.parent(&c) {
            if !seen.insert(c.clone()) {
                return None;
            }
            c = p.to_string();
        }
        Some(c)
    }

    /// Joined objects with no parent; anchored ones first.
    pub fn roots(&self, bodies: &[Body]) -> Vec<String> {
        let mut all = BTreeSet::new();
        for j in &self.joints {
            all.insert(j.a.0.clone());
            all.insert(j.b.0.clone());
        }
        let mut r: Vec<String> = all.into_iter().filter(|n| self.parent(n).is_none()).collect();
        r.sort_by_key(|id| !bodies.iter().any(|b| &b.id == id && b.anchored));
        r
    }

    /// Chain from the root down to `id`.
    pub fn chain(&self, id: &str) -> Vec<String> {
        let mut out = vec![id.to_string()];
        let mut c = id.to_string();
        while let Some(p) = self.parent(&c) {
            if out.iter().any(|o| o == p) {
                break;
            }
            out.push(p.to_string());
            c = p.to_string();
        }
        out.reverse();
        out
    }

    /// Groups of objects welded together (one rigid assembly each).
    pub fn assemblies(&self) -> Vec<BTreeSet<String>> {
        let mut out: Vec<BTreeSet<String>> = vec![];
        for j in self.joints.iter().filter(|j| j.kind.rigid()) {
            let ia = out.iter().position(|s| s.contains(&j.a.0));
            let ib = out.iter().position(|s| s.contains(&j.b.0));
            match (ia, ib) {
                (Some(x), Some(y)) if x != y => {
                    let s = out.remove(x.max(y));
                    out[x.min(y)].extend(s);
                }
                (Some(x), None) => {
                    out[x].insert(j.b.0.clone());
                }
                (None, Some(y)) => {
                    out[y].insert(j.a.0.clone());
                }
                (None, None) => out.push(BTreeSet::from([j.a.0.clone(), j.b.0.clone()])),
                _ => {}
            }
        }
        out
    }

    /// Whether two objects collide, given joints and groups.
    pub fn collide(&self, a: &Body, b: &Body) -> bool {
        if let Some(j) = self.joints.iter().find(|j| pair(&j.a.0, &j.b.0) == pair(&a.id, &b.id)) {
            if !j.collide {
                return false;
            }
        }
        match (&a.group, &b.group) {
            (Some(x), Some(y)) => self.collisions.collide(x, y),
            _ => true,
        }
    }
}

fn tree_path(tree: &BTreeMap<String, Vec<String>>, from: &str, to: &str) -> Vec<String> {
    let mut prev: HashMap<String, String> = HashMap::new();
    let mut queue = std::collections::VecDeque::from([from.to_string()]);
    let mut seen = BTreeSet::from([from.to_string()]);
    while let Some(n) = queue.pop_front() {
        if n == to {
            let mut path = vec![n.clone()];
            let mut c = n;
            while let Some(p) = prev.get(&c) {
                path.push(p.clone());
                c = p.clone();
            }
            path.reverse();
            return path;
        }
        for m in tree.get(&n).into_iter().flatten() {
            if seen.insert(m.clone()) {
                prev.insert(m.clone(), n.clone());
                queue.push_back(m.clone());
            }
        }
    }
    vec![]
}

/// A joint proposed by the assistant, with its reason.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Suggestion {
    pub joint: Joint,
    pub distance: f32,
    /// 1 = sockets face each other exactly.
    pub alignment: f32,
    pub score: f32,
    pub reason: String,
}

/// Visual joining assistant: propose, check, accept.
#[derive(Clone, Debug)]
pub struct Assistant {
    /// Max distance between sockets (meters).
    pub reach: f32,
    /// Min alignment (cosine) to propose.
    pub min_alignment: f32,
}

impl Default for Assistant {
    fn default() -> Self {
        Assistant { reach: 0.25, min_alignment: 0.5 }
    }
}

impl Assistant {
    /// Proposals for joining `moving` to the other bodies, best first.
    pub fn suggest(&self, moving: &Body, bodies: &[Body], rel: &Relations) -> Vec<Suggestion> {
        let mut out = vec![];
        for other in bodies.iter().filter(|b| b.id != moving.id) {
            if rel.count(&moving.id, &other.id) > 0 {
                continue;
            }
            for sa in &other.sockets {
                for sb in &moving.sockets {
                    let d = len(sub(other.world(sa), moving.world(sb)));
                    let al = -dot(norm(sa.normal), norm(sb.normal));
                    if d > self.reach || al < self.min_alignment {
                        continue;
                    }
                    let kind = sa
                        .accepts
                        .iter()
                        .find(|k| sb.accepts.is_empty() || sb.accepts.contains(k))
                        .or_else(|| sb.accepts.first())
                        .copied()
                        .unwrap_or(JointKind::Weld);
                    let mut j = Preset::Glue.joint(&format!("{}_{}", other.id, moving.id), (&other.id, &sa.name), (&moving.id, &sb.name));
                    j.kind = kind;
                    j.axis = norm(sa.normal);
                    if matches!(kind, JointKind::Spring | JointKind::Rope) {
                        j.length = Some(d.max(0.1));
                    }
                    out.push(Suggestion {
                        reason: format!(
                            "«{}» de {} está a {:.0} cm de «{}» de {} y alineado al {:.0} %: {}",
                            sb.name,
                            moving.id,
                            d * 100.0,
                            sa.name,
                            other.id,
                            al * 100.0,
                            kind.label()
                        ),
                        joint: j,
                        distance: d,
                        alignment: al,
                        score: al * (1.0 - d / self.reach.max(1e-6)),
                    });
                }
            }
        }
        out.sort_by(|a, b| b.score.total_cmp(&a.score));
        out
    }

    /// Validate and apply a suggestion; warnings on success, blocking issues otherwise.
    pub fn accept(&self, s: &Suggestion, bodies: &[Body], rel: &mut Relations) -> Result<Vec<Issue>, Vec<Issue>> {
        rel.add(s.joint.clone(), bodies)
    }

    /// Position the `b` body must take so its socket lands on the `a` socket.
    pub fn snap(&self, s: &Suggestion, bodies: &[Body]) -> Option<Vec3> {
        let a = bodies.iter().find(|b| b.id == s.joint.a.0)?;
        let b = bodies.iter().find(|b| b.id == s.joint.b.0)?;
        Some(sub(a.world(a.socket(&s.joint.a.1)?), b.socket(&s.joint.b.1)?.position))
    }
}

/// How a joint becomes a Roblox instance.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RobloxJoint {
    pub joint: String,
    pub class: String,
    pub properties: BTreeMap<String, serde_json::Value>,
    pub lost: Vec<String>,
}

pub fn roblox_class(j: &Joint) -> &'static str {
    match j.kind {
        JointKind::Weld if j.animated => "Motor6D",
        JointKind::Weld => "WeldConstraint",
        JointKind::Hinge => "HingeConstraint",
        JointKind::Ball => "BallSocketConstraint",
        JointKind::Slider => "PrismaticConstraint",
        JointKind::Spring => "SpringConstraint",
        JointKind::Rope => "RopeConstraint",
    }
}

/// Roblox equivalent of one joint, with what is lost.
pub fn to_roblox(j: &Joint) -> RobloxJoint {
    use serde_json::json;
    let mut p = BTreeMap::new();
    let mut lost = vec![];
    p.insert("Part0".into(), json!(j.a.0));
    p.insert("Part1".into(), json!(j.b.0));
    if j.kind != JointKind::Weld {
        p.insert("Attachment0".into(), json!(j.a.1));
        p.insert("Attachment1".into(), json!(j.b.1));
        p.insert("EnableCollision".into(), json!(j.collide));
    } else if j.collide {
        lost.push("la soldadura de Roblox no permite colisión entre las piezas unidas".into());
    }
    match (j.kind, j.limits) {
        (JointKind::Hinge, Some(l)) => {
            p.insert("LimitsEnabled".into(), json!(true));
            p.insert("LowerAngle".into(), json!(l.min));
            p.insert("UpperAngle".into(), json!(l.max));
        }
        (JointKind::Ball, Some(l)) => {
            p.insert("LimitsEnabled".into(), json!(true));
            p.insert("UpperAngle".into(), json!(l.max));
            if l.min != 0.0 {
                lost.push(format!("BallSocketConstraint no tiene ángulo mínimo; se pierde {}°", l.min));
            }
        }
        (JointKind::Slider, Some(l)) => {
            p.insert("LimitsEnabled".into(), json!(true));
            p.insert("LowerLimit".into(), json!(l.min / STUD));
            p.insert("UpperLimit".into(), json!(l.max / STUD));
        }
        _ => {}
    }
    match j.kind {
        JointKind::Spring => {
            p.insert("FreeLength".into(), json!(j.length.unwrap_or(1.0) / STUD));
            p.insert("Stiffness".into(), json!(j.stiffness.unwrap_or(0.0)));
            p.insert("Damping".into(), json!(j.damping.unwrap_or(0.0)));
        }
        JointKind::Rope => {
            p.insert("Length".into(), json!(j.length.unwrap_or(1.0) / STUD));
            if j.stiffness.is_some() {
                lost.push("RopeConstraint no tiene rigidez; se ignora".into());
            }
        }
        JointKind::Hinge | JointKind::Slider if len(sub(norm(j.axis), up())) > 1e-3 => {
            lost.push("el eje se lleva orientando los Attachment; revisa su rotación en Studio".into());
        }
        _ => {}
    }
    if j.animated && j.kind != JointKind::Weld {
        lost.push(format!("{} animada: Roblox solo anima Motor6D; queda como restricción física", j.kind.label()));
    }
    if j.damping.is_some() && j.kind != JointKind::Spring {
        lost.push("la amortiguación solo existe en SpringConstraint".into());
    }
    RobloxJoint { joint: j.id.clone(), class: roblox_class(j).into(), properties: p, lost }
}

/// Roblox export of all relations, with the loss report.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RobloxReport {
    pub joints: Vec<RobloxJoint>,
    pub collision_groups: Vec<String>,
    pub lost: Vec<String>,
}

pub fn export_roblox(rel: &Relations) -> RobloxReport {
    let joints: Vec<RobloxJoint> = rel.joints.iter().map(to_roblox).collect();
    let mut lost: Vec<String> = joints.iter().flat_map(|j| j.lost.iter().map(move |l| format!("{}: {l}", j.joint))).collect();
    if !rel.cycles().is_empty() {
        lost.push("hay ciclos de uniones: Roblox los resuelve, pero pueden temblar".into());
    }
    RobloxReport { joints, collision_groups: rel.collisions.groups.iter().cloned().collect(), lost }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sock(name: &str, p: Vec3, n: Vec3) -> Socket {
        Socket { name: name.into(), position: p, normal: n, accepts: vec![] }
    }
    fn body(id: &str, p: Vec3, s: Vec<Socket>) -> Body {
        Body { id: id.into(), position: p, anchored: false, sockets: s, group: None }
    }
    fn scene() -> Vec<Body> {
        let mut frame = body("marco", [0.0; 3], vec![sock("lado", [0.5, 0.0, 0.0], [1.0, 0.0, 0.0])]);
        frame.anchored = true;
        let door = body("puerta", [0.55, 0.0, 0.0], vec![sock("canto", [0.0; 3], [-1.0, 0.0, 0.0])]);
        let c = body("c", [5.0, 0.0, 0.0], vec![sock("x", [0.0; 3], [0.0, 1.0, 0.0])]);
        vec![frame, door, c]
    }

    #[test]
    fn presets_validate() {
        let b = scene();
        for p in Preset::ALL {
            let mut r = Relations::default();
            assert!(r.add(p.joint("j", ("marco", "lado"), ("puerta", "canto")), &b).is_ok(), "{}", p.label());
        }
    }

    #[test]
    fn bad_refs_and_limits() {
        let b = scene();
        let mut r = Relations::default();
        let mut j = Preset::Door.joint("j", ("marco", "nada"), ("fantasma", "canto"));
        j.limits = Some(Limits { min: 10.0, max: 0.0 });
        assert!(r.add(j, &b).unwrap_err().len() >= 3);
        assert!(r.joints.is_empty());
    }

    #[test]
    fn socket_accepts() {
        let mut b = scene();
        b[1].sockets[0].accepts = vec![JointKind::Hinge];
        let mut r = Relations::default();
        assert!(r.add(Preset::Glue.joint("j", ("marco", "lado"), ("puerta", "canto")), &b).is_err());
        assert!(r.add(Preset::Door.joint("j", ("marco", "lado"), ("puerta", "canto")), &b).is_ok());
    }

    #[test]
    fn chains_cycles_conflicts() {
        let b = scene();
        let mut r = Relations::default();
        r.joints.push(Preset::Door.joint("1", ("marco", "lado"), ("puerta", "canto")));
        r.joints.push(Preset::Glue.joint("2", ("puerta", "canto"), ("c", "x")));
        assert!(r.cycles().is_empty());
        assert_eq!(r.chain("c"), vec!["marco", "puerta", "c"]);
        assert_eq!(r.root_of("c").as_deref(), Some("marco"));
        assert_eq!(r.roots(&b), vec!["marco"]);
        let e = r.add(Preset::Door.joint("3", ("c", "x"), ("marco", "lado")), &b).unwrap_err();
        assert!(e.iter().any(|i| i.message.contains("ciclo")));
        let e = r.add(Preset::Door.joint("4", ("puerta", "canto"), ("c", "x")), &b).unwrap_err();
        assert!(e.iter().any(|i| i.message.contains("conflicto")));
        assert_eq!(r.joints.len(), 2);
    }

    #[test]
    fn welded_cycle_is_only_warning() {
        let b = scene();
        let mut r = Relations::default();
        for (id, a, c) in [("1", "marco", "puerta"), ("2", "puerta", "c")] {
            r.joints.push(Preset::Glue.joint(id, (a, ""), (c, "")));
        }
        let w = r.add(Preset::Glue.joint("3", ("c", ""), ("marco", "")), &b).unwrap();
        assert!(w.iter().any(|i| i.message.contains("redundante")));
        assert_eq!(r.assemblies().len(), 1);
    }

    #[test]
    fn assistant_suggests_and_accepts() {
        let b = scene();
        let a = Assistant::default();
        let mut r = Relations::default();
        let s = a.suggest(&b[1], &b, &r);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].joint.a.0, "marco");
        assert!(s[0].alignment > 0.99);
        assert_eq!(a.snap(&s[0], &b), Some([0.5, 0.0, 0.0]));
        assert!(a.accept(&s[0], &b, &mut r).is_ok());
        assert!(a.suggest(&b[1], &b, &r).is_empty());
        assert!(a.suggest(&b[2], &b, &r).is_empty());
    }

    #[test]
    fn roblox_equivalents() {
        let mk = |p: Preset| p.joint("j", ("a", "s"), ("b", "t"));
        let expect = [
            (Preset::Glue, "WeldConstraint"),
            (Preset::Limb, "Motor6D"),
            (Preset::Door, "HingeConstraint"),
            (Preset::Shoulder, "BallSocketConstraint"),
            (Preset::Drawer, "PrismaticConstraint"),
            (Preset::Suspension, "SpringConstraint"),
            (Preset::Chain, "RopeConstraint"),
        ];
        for (p, c) in expect {
            assert_eq!(roblox_class(&mk(p)), c);
        }
        let mut sh = mk(Preset::Shoulder);
        sh.limits = Some(Limits { min: 5.0, max: 60.0 });
        let rep = export_roblox(&Relations { joints: vec![sh, mk(Preset::Door)], collisions: Default::default() });
        assert_eq!(rep.joints.len(), 2);
        assert!(rep.lost.iter().any(|l| l.contains("mínimo")));
        assert_eq!(rep.joints[1].properties["UpperAngle"], serde_json::json!(110.0));
    }

    #[test]
    fn groups_and_serde() {
        let mut r = Relations::default();
        r.collisions.set("jugador", "puerta", false);
        let mut a = body("a", [0.0; 3], vec![]);
        let mut b = body("b", [0.0; 3], vec![]);
        a.group = Some("jugador".into());
        b.group = Some("puerta".into());
        assert!(!r.collide(&a, &b));
        r.collisions.set("jugador", "puerta", true);
        assert!(r.collide(&a, &b));
        r.joints.push(Preset::Wheel.joint("w", ("a", ""), ("b", "")));
        assert!(!r.collide(&a, &b));
        assert_eq!(Relations::from_json(&r.to_json()).unwrap(), r);
    }
}
