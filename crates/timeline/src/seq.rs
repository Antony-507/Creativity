//! A sequence read from its document, and what makes one invalid.

use crate::time::{self, Rate, Ticks, MAX};
use creativity_animation::ease::{ease, Dir, Ease};
use creativity_core::{Color3, NodeId, ProjectId, Value};
use creativity_document::{Document, DocumentKind, Node};
use creativity_graphics::editorial::{can_hold, is_editorial, is_item};
use creativity_graphics::schema::{check_property, color, flag, get, num, vec2};
use std::collections::BTreeMap;

pub const MAX_ITEMS: usize = 5000;
pub const MAX_KEYS: usize = 20_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum What {
    Video,
    Image,
    Text,
    Graphic,
    Scene,
    Anim,
    Audio,
}

impl What {
    pub fn named(class: &str) -> Option<Self> {
        Some(match class {
            "VideoItem" => What::Video,
            "ImageItem" => What::Image,
            "TextItem" => What::Text,
            "GraphicItem" => What::Graphic,
            "SceneItem" => What::Scene,
            "AnimItem" => What::Anim,
            "AudioItem" => What::Audio,
            _ => return None,
        })
    }
    pub fn class(self) -> &'static str {
        match self {
            What::Video => "VideoItem",
            What::Image => "ImageItem",
            What::Text => "TextItem",
            What::Graphic => "GraphicItem",
            What::Scene => "SceneItem",
            What::Anim => "AnimItem",
            What::Audio => "AudioItem",
        }
    }
    /// Plays something that has its own time.
    pub fn sourced(self) -> bool {
        matches!(self, What::Video | What::Anim | What::Audio)
    }
    /// Ends when its file does.
    pub fn limited(self) -> bool {
        matches!(self, What::Video | What::Audio)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Prop {
    Position,
    Scale,
    Rotation,
    Opacity,
    Volume,
}

impl Prop {
    pub const ALL: [Prop; 5] = [Prop::Position, Prop::Scale, Prop::Rotation, Prop::Opacity, Prop::Volume];
    pub fn named(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == s)
    }
    pub fn name(self) -> &'static str {
        match self {
            Prop::Position => "Position",
            Prop::Scale => "Scale",
            Prop::Rotation => "Rotation",
            Prop::Opacity => "Opacity",
            Prop::Volume => "Volume",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Prop::Position => "Posición",
            Prop::Scale => "Escala",
            Prop::Rotation => "Giro",
            Prop::Opacity => "Opacidad",
            Prop::Volume => "Volumen",
        }
    }
    pub fn pair(self) -> bool {
        matches!(self, Prop::Position | Prop::Scale)
    }
    /// Can an item have it?
    pub fn of(self, w: What) -> bool {
        (self == Prop::Volume) == (w == What::Audio)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cut {
    None,
    Dissolve,
    FadeBlack,
    FadeWhite,
    WipeLeft,
    WipeRight,
    SlideLeft,
    SlideRight,
    WipeUp,
    WipeDown,
    SlideUp,
    SlideDown,
    /// Opens from the middle outwards.
    Split,
    /// Grows from the centre as it appears.
    Zoom,
}

impl Cut {
    fn named(s: &str) -> Self {
        match s {
            "Dissolve" => Cut::Dissolve,
            "FadeBlack" => Cut::FadeBlack,
            "FadeWhite" => Cut::FadeWhite,
            "WipeLeft" => Cut::WipeLeft,
            "WipeRight" => Cut::WipeRight,
            "SlideLeft" => Cut::SlideLeft,
            "SlideRight" => Cut::SlideRight,
            "WipeUp" => Cut::WipeUp,
            "WipeDown" => Cut::WipeDown,
            "SlideUp" => Cut::SlideUp,
            "SlideDown" => Cut::SlideDown,
            "Split" => Cut::Split,
            "Zoom" => Cut::Zoom,
            _ => Cut::None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ItemKey {
    pub id: NodeId,
    /// From the start of the item.
    pub time: Ticks,
    pub value: [f64; 2],
    pub ease: Ease,
    pub dir: Dir,
    pub handles: [f32; 4],
}

#[derive(Clone, Debug)]
pub struct Item {
    pub id: NodeId,
    pub name: String,
    pub what: What,
    pub start: Ticks,
    pub duration: Ticks,
    pub enabled: bool,
    pub link: String,
    pub offset: Ticks,
    /// Thousandths.
    pub speed: i64,
    pub file: String,
    pub hash: String,
    /// Of the source; 0 if it has none.
    pub length: Ticks,
    pub natural: [f64; 2],
    pub document: String,
    pub target: String,
    pub tin: (Cut, Ticks),
    pub tout: (Cut, Ticks),
    pub muted: bool,
    pub fade_in: Ticks,
    pub fade_out: Ticks,
    pub crop: ([f64; 2], [f64; 2]),
    pub fit: String,
    pub keys: BTreeMap<Prop, Vec<ItemKey>>,
    still: BTreeMap<Prop, [f64; 2]>,
    /// Expressions that read, by property; one that does not read is left
    /// out and the keyed value shows.
    pub exprs: BTreeMap<Prop, crate::expr::Expr>,
    seed: u64,
}

impl Item {
    fn read(doc: &Document, n: &Node) -> Option<Self> {
        let what = What::named(&n.class)?;
        let t = |p: &str| num(n, p).round() as Ticks;
        let v = |p: &str| {
            let v = vec2(n, p);
            [v.x as f64, v.y as f64]
        };
        let mut keys: BTreeMap<Prop, Vec<ItemKey>> = BTreeMap::new();
        for k in n.children.iter().filter_map(|c| doc.get(c)).filter(|c| c.class == "ItemKey") {
            let Some(p) = Prop::named(&get(k, "Property")) else {
                continue;
            };
            let (o, i, val) = (vec2(k, "HandleOut"), vec2(k, "HandleIn"), vec2(k, "Value"));
            keys.entry(p).or_default().push(ItemKey {
                id: k.id.clone(),
                time: num(k, "Time").round() as Ticks,
                value: [val.x as f64, val.y as f64],
                ease: Ease::named(&get(k, "Ease")),
                dir: Dir::named(&get(k, "Direction")),
                handles: [o.x, o.y, i.x, i.y],
            });
        }
        keys.values_mut().for_each(|k| k.sort_by_key(|k| k.time));
        let still = Prop::ALL.into_iter().filter(|p| p.of(what)).map(|p| (p, if p.pair() { v(p.name()) } else { [num(n, p.name()), 0.0] })).collect();
        let (crop, fit) = crate::stage::framing(n);
        let exprs = Prop::ALL
            .into_iter()
            .filter(|p| p.of(what))
            .filter_map(|p| {
                let s = get(n, &format!("Expr{}", p.name()));
                (!s.trim().is_empty()).then(|| crate::expr::parse(&s).ok().map(|e| (p, e))).flatten()
            })
            .collect();
        let seed = crate::expr::hash64(n.id.as_str().bytes().fold(0u64, |h, b| h.wrapping_mul(131).wrapping_add(b as u64)));
        Some(Self {
            id: n.id.clone(),
            name: n.name.clone(),
            what,
            crop,
            fit,
            start: t("Start"),
            duration: t("Duration").max(1),
            enabled: flag(n, "Enabled"),
            link: get(n, "Link"),
            offset: if what.sourced() { t("Offset") } else { 0 },
            speed: if what.sourced() { time::speed_milli(num(n, "Speed")) } else { 1000 },
            file: get(n, "File"),
            hash: get(n, "Hash"),
            length: t("Length"),
            natural: v("Natural"),
            document: get(n, "Document"),
            target: get(n, "Target"),
            tin: (Cut::named(&get(n, "TransitionIn")), t("TransitionInTicks")),
            tout: (Cut::named(&get(n, "TransitionOut")), t("TransitionOutTicks")),
            muted: flag(n, "Muted"),
            fade_in: t("FadeIn"),
            fade_out: t("FadeOut"),
            keys,
            still,
            exprs,
            seed,
        })
    }

    pub fn end(&self) -> Ticks {
        self.start + self.duration
    }
    pub fn covers(&self, t: Ticks) -> bool {
        t >= self.start && t < self.end()
    }
    /// Source time shown at a time of the sequence.
    pub fn source(&self, t: Ticks) -> Ticks {
        self.offset + time::scale(t - self.start, self.speed, 1000)
    }
    /// How much of the source a stretch of the item plays.
    pub fn played(&self, d: Ticks) -> Ticks {
        time::scale(d, self.speed, 1000)
    }
    /// What is left of the source after the item, in sequence time.
    pub fn spare(&self) -> Ticks {
        if !self.what.limited() {
            return MAX;
        }
        time::scale_down((self.length - self.source(self.end())).max(0), 1000, self.speed)
    }
    /// What is left of the source before the item, in sequence time.
    pub fn lead(&self) -> Ticks {
        if !self.what.limited() {
            return MAX;
        }
        time::scale_down(self.offset, 1000, self.speed)
    }
    /// Value of a property at a time of the sequence, after its expression.
    pub fn value(&self, p: Prop, t: Ticks) -> [f64; 2] {
        let base = self.keyed(p, t);
        let Some(e) = self.exprs.get(&p) else { return base };
        let wrap = |v: [f64; 2]| if p.pair() { crate::expr::Val::P(v) } else { crate::expr::Val::N(v[0]) };
        let at = |s: f64| wrap(self.keyed(p, self.start + time::ticks(s)));
        let c = crate::expr::Ctx { time: time::seconds(t - self.start), value: wrap(base), duration: time::seconds(self.duration), seed: self.seed ^ p as u64, at: &at };
        e.eval(&c).map_or(base, |v| v.to_pair(p.pair()))
    }
    /// What an expression on a property says is wrong, if it has one that
    /// does not read or does not give a number now.
    pub fn expr_error(&self, n: &Node, p: Prop, t: Ticks) -> Option<String> {
        let s = get(n, &format!("Expr{}", p.name()));
        if s.trim().is_empty() {
            return None;
        }
        let e = match crate::expr::parse(&s) {
            Ok(e) => e,
            Err(e) => return Some(e),
        };
        let base = self.keyed(p, t);
        let wrap = |v: [f64; 2]| if p.pair() { crate::expr::Val::P(v) } else { crate::expr::Val::N(v[0]) };
        let at = |s: f64| wrap(self.keyed(p, self.start + time::ticks(s)));
        e.eval(&crate::expr::Ctx { time: time::seconds(t - self.start), value: wrap(base), duration: time::seconds(self.duration), seed: self.seed, at: &at }).err()
    }
    /// Value from the keys alone, before any expression: what is edited.
    pub fn keyed(&self, p: Prop, t: Ticks) -> [f64; 2] {
        let (t, k) = (t - self.start, self.keys.get(&p).map_or(&[][..], |k| k));
        let Some(first) = k.first() else {
            return self.still.get(&p).copied().unwrap_or_default();
        };
        let i = k.partition_point(|k| k.time <= t);
        if i == 0 {
            return first.value;
        }
        let a = &k[i - 1];
        let Some(b) = k.get(i) else { return a.value };
        let u = ease(a.ease, a.dir, a.handles, (t - a.time) as f64 / (b.time - a.time) as f64);
        std::array::from_fn(|i| a.value[i] + (b.value[i] - a.value[i]) * u)
    }
    /// Gain of the fades at a time, equal power.
    pub fn fade(&self, t: Ticks) -> f64 {
        let side = |d: Ticks, len: Ticks| {
            if len > 0 {
                (d as f64 / len as f64).clamp(0.0, 1.0)
            } else {
                1.0
            }
        };
        let k = side(t - self.start, self.fade_in) * side(self.end() - t, self.fade_out);
        (k * std::f64::consts::FRAC_PI_2).sin()
    }
}

#[derive(Clone, Debug)]
pub struct Lane {
    pub id: NodeId,
    pub name: String,
    pub audio: bool,
    pub enabled: bool,
    pub locked: bool,
    pub muted: bool,
    pub solo: bool,
    pub gain: f64,
    /// By start.
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub id: NodeId,
    pub name: String,
    pub time: Ticks,
    /// Meant for the game, not only for editing.
    pub game: bool,
    pub value: String,
    pub follows: Option<NodeId>,
}

#[derive(Clone, Debug)]
pub struct Sequence {
    pub id: NodeId,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rate: Rate,
    pub sample_rate: u32,
    pub background: Color3,
    pub background_alpha: f64,
    pub gain: f64,
    /// Video from the bottom up, and audio, in the order of the document.
    pub lanes: Vec<Lane>,
    pub markers: Vec<Marker>,
}

pub fn root(doc: &Document) -> Option<&Node> {
    doc.roots.iter().filter_map(|i| doc.get(i)).find(|n| n.class == "Sequence")
}

impl Sequence {
    pub fn read(doc: &Document) -> Result<Self, String> {
        let n = root(doc).ok_or("el documento no tiene secuencia")?;
        let rate = Rate::new(num(n, "FpsNum").round() as i64, num(n, "FpsDen").round() as i64);
        if !rate.valid() {
            return Err("los fotogramas por segundo van de 1 a 240".into());
        }
        let kids = |n: &Node| n.children.iter().filter_map(|c| doc.get(c)).collect::<Vec<_>>();
        let lanes = kids(n)
            .into_iter()
            .filter(|c| c.class == "Lane")
            .map(|l| {
                let mut items: Vec<Item> = kids(l).into_iter().filter_map(|i| Item::read(doc, i)).collect();
                items.sort_by_key(|i| i.start);
                Lane {
                    id: l.id.clone(),
                    name: l.name.clone(),
                    audio: get(l, "Kind") == "Audio",
                    enabled: flag(l, "Enabled"),
                    locked: flag(l, "Locked"),
                    muted: flag(l, "Muted"),
                    solo: flag(l, "Solo"),
                    gain: num(l, "Volume"),
                    items,
                }
            })
            .collect();
        let mut markers: Vec<Marker> = kids(n)
            .into_iter()
            .filter(|c| c.class == "TimeMarker")
            .map(|m| {
                let f = get(m, "Follows");
                Marker { id: m.id.clone(), name: m.name.clone(), time: num(m, "Time").round() as Ticks, game: get(m, "Kind") == "Game", value: get(m, "Value"), follows: (!f.is_empty()).then(|| NodeId::from_raw(f)) }
            })
            .collect();
        markers.sort_by_key(|m| m.time);
        Ok(Self {
            id: n.id.clone(),
            name: n.name.clone(),
            width: num(n, "Width").round() as u32,
            height: num(n, "Height").round() as u32,
            rate,
            sample_rate: num(n, "SampleRate").round() as u32,
            background: color(n, "Background"),
            background_alpha: 1.0 - num(n, "BackgroundTransparency"),
            gain: num(n, "Volume"),
            lanes,
            markers,
        })
    }

    pub fn items(&self) -> impl Iterator<Item = (&Lane, &Item)> {
        self.lanes.iter().flat_map(|l| l.items.iter().map(move |i| (l, i)))
    }
    pub fn item(&self, id: &NodeId) -> Option<(&Lane, &Item)> {
        self.items().find(|(_, i)| &i.id == id)
    }
    pub fn lane(&self, id: &NodeId) -> Option<&Lane> {
        self.lanes.iter().find(|l| &l.id == id)
    }
    /// End of the last item.
    pub fn length(&self) -> Ticks {
        self.items().map(|(_, i)| i.end()).max().unwrap_or(0)
    }
    /// Frames of the whole sequence.
    pub fn frames(&self) -> i64 {
        self.rate.count(self.length())
    }
    /// Samples that last exactly as long as the frames.
    pub fn samples(&self) -> i64 {
        time::sample(self.rate.at(self.frames()), self.sample_rate)
    }
    /// Lanes that sound.
    pub fn audible(&self) -> Vec<&Lane> {
        let solo = self.lanes.iter().any(|l| l.audio && l.solo);
        self.lanes.iter().filter(|l| l.audio && l.enabled && !l.muted && (!solo || l.solo)).collect()
    }
    /// Places worth snapping to.
    pub fn edges(&self, skip: &[NodeId]) -> Vec<Ticks> {
        let items = self.items().filter(|(_, i)| !skip.contains(&i.id)).flat_map(|(_, i)| [i.start, i.end()]);
        let mut v: Vec<Ticks> = items.chain(self.markers.iter().filter(|m| !skip.contains(&m.id)).map(|m| m.time)).chain([0]).collect();
        v.sort_unstable();
        v.dedup();
        v
    }
    /// Items linked to these, themselves included.
    pub fn linked(&self, ids: &[NodeId]) -> Vec<NodeId> {
        let links: Vec<&str> = self.items().filter(|(_, i)| ids.contains(&i.id) && !i.link.is_empty()).map(|(_, i)| i.link.as_str()).collect();
        self.items().filter(|(_, i)| ids.contains(&i.id) || links.contains(&i.link.as_str())).map(|(_, i)| i.id.clone()).collect()
    }
}

/// A new sequence with two lanes of each kind.
pub fn new(project: ProjectId, name: &str, width: u32, height: u32, rate: Rate) -> Document {
    let mut d = Document::new_video(project, name);
    let n = |v: f64| Value::Number(v);
    let root = Node::new("Sequence", name).prop("Width", n(width as f64)).prop("Height", n(height as f64)).prop("FpsNum", n(rate.num as f64)).prop("FpsDen", n(rate.den as f64));
    let id = root.id.clone();
    d.insert(root, None, None).expect("empty document");
    for (name, kind) in [("Vídeo 1", "Video"), ("Vídeo 2", "Video"), ("Audio 1", "Audio"), ("Audio 2", "Audio")] {
        d.insert(Node::new("Lane", name).prop("Kind", Value::enum_item("VidLane", kind)), Some(id.clone()), None).expect("new lane");
    }
    d
}

/// What makes a sequence invalid by itself, as (node, message).
pub fn check(doc: &Document) -> Vec<(NodeId, String)> {
    let mut out = Vec::new();
    if doc.kind != DocumentKind::Video {
        return out;
    }
    if doc.roots.len() != 1 {
        out.push((doc.roots.get(1).cloned().unwrap_or_else(|| NodeId::from_raw("")), "un documento de vídeo tiene una sola secuencia".into()));
    }
    let mut keys = 0;
    for n in doc.nodes.values() {
        let mut add = |why: String| out.push((n.id.clone(), why));
        let parent = n.parent.as_ref().and_then(|p| doc.get(p));
        if !is_editorial(&n.class) {
            add(format!("la clase {} no existe en un vídeo", n.class));
            continue;
        }
        if !can_hold(parent.map(|p| p.class.as_str()), &n.class) {
            add(format!("{} no puede estar en {}", n.class, parent.map_or("la raíz", |p| p.class.as_str())));
        }
        for (k, v) in &n.properties {
            if let Err(e) = check_property(&n.class, k, v) {
                add(e);
            }
            // Times are whole: anything else would drift.
            let time = matches!(k.as_str(), "Start" | "Duration" | "Offset" | "Time" | "Length" | "FadeIn" | "FadeOut" | "TransitionInTicks" | "TransitionOutTicks" | "FpsNum" | "FpsDen");
            if let (true, Value::Number(x)) = (time, v) {
                if x.fract() != 0.0 || x.abs() > MAX as f64 || (*x < 0.0 && k != "Time") {
                    add(format!("{} tiene un tiempo que no es válido en {k}", n.name));
                }
            }
        }
        if is_item(&n.class) {
            let audio = parent.is_some_and(|p| get(p, "Kind") == "Audio");
            if audio != (n.class == "AudioItem") {
                add(format!("«{}» no va en una pista de {}", n.name, if audio { "audio" } else { "vídeo" }));
            }
        }
        if n.class == "ItemKey" {
            keys += 1;
            if let (Some(p), Some(w)) = (Prop::named(&get(n, "Property")), parent.and_then(|p| What::named(&p.class))) {
                if !p.of(w) {
                    add(format!("{} no tiene {}", parent.map_or("", |p| p.name.as_str()), p.label()));
                }
            }
        }
    }
    if keys > MAX_KEYS {
        out.push((doc.roots[0].clone(), format!("hay más de {MAX_KEYS} claves")));
    }
    let s = match Sequence::read(doc) {
        Ok(s) => s,
        Err(e) => {
            out.push((doc.roots.first().cloned().unwrap_or_else(|| NodeId::from_raw("")), e));
            return out;
        }
    };
    if !(16..=4096).contains(&s.width) || !(16..=4096).contains(&s.height) {
        out.push((s.id.clone(), "el tamaño va de 16 a 4096 píxeles".into()));
    }
    if s.items().count() > MAX_ITEMS {
        out.push((s.id.clone(), format!("hay más de {MAX_ITEMS} elementos")));
    }
    for l in &s.lanes {
        for w in l.items.windows(2) {
            if w[1].start < w[0].end() {
                out.push((w[1].id.clone(), format!("en «{}», «{}» empieza antes de que acabe «{}»", l.name, w[1].name, w[0].name)));
            }
        }
        for i in &l.items {
            let mut add = |why: String| out.push((i.id.clone(), why));
            if i.end() > MAX {
                add(format!("«{}» pasa de las dos horas", i.name));
            }
            // A file may end a frame before what it says.
            if i.what.limited() && i.source(i.end()) > i.length + time::PER_SECOND / 1000 {
                add(format!("«{}» usa más de lo que dura su archivo", i.name));
            }
            let t = |c: &(Cut, Ticks)| if c.0 == Cut::None { 0 } else { c.1 };
            if t(&i.tin) + t(&i.tout) > i.duration {
                add(format!("las transiciones de «{}» duran más que él", i.name));
            }
            if i.fade_in + i.fade_out > i.duration {
                add(format!("las entradas y salidas graduales de «{}» duran más que él", i.name));
            }
            for (p, k) in &i.keys {
                if k.windows(2).any(|w| w[0].time == w[1].time) {
                    add(format!("«{}» tiene dos claves de {} en el mismo instante", i.name, p.label()));
                }
            }
        }
    }
    out
}

/// Refuse commands that would leave a sequence malformed.
pub fn accept(doc: &Document, c: &creativity_commands::Command) -> Result<(), String> {
    let mut after = doc.clone();
    c.clone().apply(&mut after).map_err(|e| e.to_string())?;
    let before = check(doc);
    match check(&after).into_iter().find(|p| !before.contains(p)) {
        Some((_, why)) => Err(why),
        None => Ok(()),
    }
}
