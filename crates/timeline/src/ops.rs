//! Editing a sequence, as commands. Nothing overlaps in a lane: what is put
//! over something cuts it. A ripple moves every unlocked lane and the markers
//! together, so what was in sync stays so.

use crate::seq::{check, Item, Prop, Sequence, What};
use crate::time::{self, Rate, Ticks, MAX};
use creativity_commands::Command;
use creativity_core::{NodeId, Value, Vector2};
use creativity_document::{Document, Node};
use creativity_graphics::schema::get;
use std::collections::BTreeMap;

pub type R<T> = Result<T, String>;

pub fn set(id: &NodeId, p: &str, v: Value) -> Command {
    Command::SetProperty { id: id.clone(), property: p.into(), value: Some(v) }
}

fn n(v: Ticks) -> Value {
    Value::Number(v as f64)
}

fn pair(v: [f64; 2]) -> Value {
    Value::Vector2(Vector2 { x: v[0] as f32, y: v[1] as f32 })
}

/// Several steps as one command, each seeing the ones before.
struct Edit {
    d: Document,
    out: Vec<Command>,
}

impl Edit {
    fn new(doc: &Document) -> Self {
        Self { d: doc.clone(), out: Vec::new() }
    }
    fn run(&mut self, c: Command) -> R<()> {
        c.clone().apply(&mut self.d).map_err(|e| e.to_string())?;
        self.out.push(c);
        Ok(())
    }
    fn set(&mut self, id: &NodeId, p: &str, v: Value) -> R<()> {
        self.run(set(id, p, v))
    }
    fn seq(&self) -> R<Sequence> {
        Sequence::read(&self.d)
    }
    fn item(&self, id: &NodeId) -> R<Item> {
        self.seq()?.item(id).map(|(_, i)| i.clone()).ok_or_else(|| "elige un elemento de la línea de tiempo".into())
    }
    /// The command, unless the result would be invalid.
    fn done(self, before: &Document, label: &str) -> R<Command> {
        if self.out.is_empty() {
            return Err("no hay nada que cambiar".into());
        }
        let was = check(before);
        match check(&self.d).into_iter().find(|p| !was.contains(p)) {
            Some((_, why)) => Err(why),
            None => Ok(Command::Group { label: label.into(), commands: self.out }),
        }
    }

    /// Cut an item in two; the right part is new.
    fn split(&mut self, id: &NodeId, t: Ticks) -> R<Option<NodeId>> {
        let i = self.item(id)?;
        if t <= i.start || t >= i.end() {
            return Ok(None);
        }
        let left = t - i.start;
        let node = self.d.nodes[id].clone();
        let at = self.d.children_of(node.parent.as_ref()).iter().position(|c| c == id).map(|p| p + 1);
        let mut right = Node { id: NodeId::new(), children: Vec::new(), ..node.clone() };
        let mut put = |p: &str, v: Value| right.properties.insert(p.into(), v);
        put("Start", n(t));
        put("Duration", n(i.duration - left));
        if i.what.sourced() {
            put("Offset", n(i.source(t)));
        }
        for (a, b) in [("TransitionIn", "TransitionOut"), ("FadeIn", "FadeOut")] {
            right.properties.remove(a);
            if self.d.nodes[id].properties.contains_key(b) {
                self.run(Command::SetProperty { id: id.clone(), property: b.into(), value: None })?;
            }
        }
        let rid = right.id.clone();
        self.run(Command::CreateNode { node: right, parent: node.parent, index: at })?;
        self.set(id, "Duration", n(left))?;
        // Each half keeps the keys around it, so both look as before.
        for keys in i.keys.values() {
            let after = keys.iter().position(|k| k.time >= left);
            for k in keys.iter().skip(after.unwrap_or(keys.len()).saturating_sub(1)) {
                let mut c = Node { id: NodeId::new(), parent: None, children: Vec::new(), ..self.d.nodes[&k.id].clone() };
                c.properties.insert("Time".into(), n(k.time - left));
                self.run(Command::CreateNode { node: c, parent: Some(rid.clone()), index: None })?;
            }
            // One after the cut, for the curve that reaches it.
            for k in keys.iter().skip(after.unwrap_or(keys.len()) + 1) {
                self.run(Command::DeleteNode { id: k.id.clone() })?;
            }
        }
        Ok(Some(rid))
    }

    /// Cut several; the right halves stay linked to each other only.
    fn split_all<'a>(&mut self, items: impl Iterator<Item = &'a Item>, t: Ticks) -> R<()> {
        let mut links: BTreeMap<&str, String> = BTreeMap::new();
        for i in items {
            if let (Some(r), false) = (self.split(&i.id, t)?, i.link.is_empty()) {
                let l = links.entry(&i.link).or_insert_with(|| NodeId::new().to_string()).clone();
                self.set(&r, "Link", Value::String(l))?;
            }
        }
        Ok(())
    }

    /// Empty a stretch of a lane.
    fn carve(&mut self, lane: &NodeId, a: Ticks, b: Ticks, skip: &[NodeId]) -> R<()> {
        let items: Vec<Item> = self.seq()?.lane(lane).map(|l| l.items.clone()).unwrap_or_default();
        for i in items.iter().filter(|i| !skip.contains(&i.id) && i.start < b && i.end() > a) {
            let mut id = i.id.clone();
            if i.end() > b {
                // What is left after is on its own.
                if let (Some(r), true) = (self.split(&id, b)?, i.start < a && !i.link.is_empty()) {
                    self.set(&r, "Link", Value::String(String::new()))?;
                }
            }
            if i.start < a {
                let Some(right) = self.split(&id, a)? else {
                    continue;
                };
                id = right;
            }
            self.run(Command::DeleteNode { id })?;
        }
        Ok(())
    }

    fn free(&self, lane: &NodeId) -> R<()> {
        match self.seq()?.lane(lane) {
            Some(l) if l.locked => Err(format!("la pista «{}» está bloqueada", l.name)),
            Some(_) => Ok(()),
            None => Err("esa pista ya no existe".into()),
        }
    }

    /// Move in time, with the markers that follow.
    fn shift(&mut self, i: &Item, by: Ticks) -> R<()> {
        self.set(&i.id, "Start", n(i.start + by))?;
        for m in self.seq()?.markers.into_iter().filter(|m| m.follows.as_ref() == Some(&i.id)) {
            self.set(&m.id, "Time", n((m.time + by).max(0)))?;
        }
        Ok(())
    }

    /// Move whatever starts at or after a time, in every unlocked lane.
    fn ripple(&mut self, from: Ticks, by: Ticks, skip: &[NodeId]) -> R<()> {
        if by == 0 {
            return Ok(());
        }
        let s = self.seq()?;
        let moved: Vec<Item> = s.lanes.iter().filter(|l| !l.locked).flat_map(|l| &l.items).filter(|i| i.start >= from && !skip.contains(&i.id)).cloned().collect();
        for i in &moved {
            self.set(&i.id, "Start", n(i.start + by))?;
        }
        for m in &s.markers {
            let with = m.follows.as_ref();
            let goes = match with.and_then(|f| s.item(f)) {
                Some((_, f)) => moved.iter().any(|i| i.id == f.id),
                None => m.time >= from,
            };
            if goes {
                self.set(&m.id, "Time", n((m.time + by).max(0)))?;
            }
        }
        // Closing a gap must not push something onto what stays.
        for l in self.seq()?.lanes {
            for w in l.items.windows(2) {
                if w[1].start < w[0].end() {
                    return Err(format!("en «{}», «{}» chocaría con «{}»: recórtalo o bloquea la pista", l.name, w[1].name, w[0].name));
                }
            }
        }
        Ok(())
    }

    /// Put a new node at its start in a lane.
    fn place(&mut self, lane: &NodeId, mut node: Node, start: Ticks, duration: Ticks, gap: Option<Ticks>) -> R<NodeId> {
        self.free(lane)?;
        let start = start.clamp(0, MAX);
        if let Some(gap) = gap {
            // Cut whatever is under the playhead in every lane that will move.
            let s = self.seq()?;
            self.split_all(s.lanes.iter().filter(|l| !l.locked).flat_map(|l| &l.items), start)?;
            self.ripple(start, gap, &[])?;
        }
        self.carve(lane, start, start + duration, &[])?;
        node.properties.insert("Start".into(), n(start));
        node.properties.insert("Duration".into(), n(duration));
        let id = node.id.clone();
        self.run(Command::CreateNode { node, parent: Some(lane.clone()), index: None })?;
        Ok(id)
    }

    /// A lane with room, the given one or the first of its kind, or a new one.
    fn room(&mut self, audio: bool, want: Option<&NodeId>, start: Ticks, duration: Ticks) -> R<NodeId> {
        let s = self.seq()?;
        if let Some(l) = want.and_then(|w| s.lane(w)).filter(|l| l.audio == audio) {
            return Ok(l.id.clone());
        }
        let fits = |l: &&crate::seq::Lane| l.audio == audio && !l.locked && l.items.iter().all(|i| i.end() <= start || i.start >= start + duration);
        if let Some(l) = s.lanes.iter().find(fits) {
            return Ok(l.id.clone());
        }
        let (id, c) = add_lane(&self.d, audio)?;
        self.run(c)?;
        Ok(id)
    }
}

pub fn add_lane(doc: &Document, audio: bool) -> R<(NodeId, Command)> {
    let s = Sequence::read(doc)?;
    if s.lanes.len() >= 64 {
        return Err("hay 64 pistas como máximo".into());
    }
    let k = s.lanes.iter().filter(|l| l.audio == audio).count() + 1;
    let node = Node::new("Lane", &format!("{} {k}", if audio { "Audio" } else { "Vídeo" })).prop("Kind", Value::enum_item("VidLane", if audio { "Audio" } else { "Video" }));
    Ok((node.id.clone(), Command::CreateNode { node, parent: Some(s.id), index: None }))
}

/// What an item is made of, before it has a place.
#[derive(Clone, Debug)]
pub struct New {
    pub what: What,
    pub name: String,
    pub duration: Ticks,
    pub props: Vec<(&'static str, Value)>,
}

impl New {
    pub fn text(words: &str, seconds: f64) -> Self {
        Self { what: What::Text, name: words.lines().next().unwrap_or("Texto").chars().take(24).collect(), duration: time::ticks(seconds), props: vec![("Text", Value::String(words.into()))] }
    }
    /// A graphic, scene or animation of the project; `target` is the artboard
    /// or the camera.
    pub fn document(what: What, name: &str, document: &str, target: &str, duration: Ticks) -> Self {
        Self { what, name: name.into(), duration, props: vec![("Document", Value::String(document.into())), ("Target", Value::String(target.into()))] }
    }
    fn node(&self) -> Node {
        self.props.iter().fold(Node::new(self.what.class(), &self.name), |x, (k, v)| x.prop(k, v.clone()))
    }
}

/// Add items that belong together, in free lanes or in `lane`. `insert` pushes
/// what comes after in every lane; otherwise what is under is cut.
pub fn add(doc: &Document, what: &[New], lane: Option<&NodeId>, at: Ticks, insert: bool) -> R<(Vec<NodeId>, Command)> {
    let mut e = Edit::new(doc);
    let link = if what.len() > 1 { NodeId::new().to_string() } else { String::new() };
    let longest = what.iter().map(|w| w.duration).max().ok_or("no hay nada que añadir")?;
    let mut ids = Vec::new();
    for (k, w) in what.iter().enumerate() {
        if w.duration <= 0 {
            return Err(format!("«{}» no dura nada", w.name));
        }
        let mut node = w.node();
        if !link.is_empty() {
            node = node.prop("Link", Value::String(link.clone()));
        }
        // Only the first pushes: the others arrive at the gap it left.
        let l = e.room(w.what == What::Audio, lane, at, longest)?;
        ids.push(e.place(&l, node, at, w.duration, (insert && k == 0).then_some(longest))?);
    }
    Ok((ids, e.done(doc, "Añadir a la línea de tiempo")?))
}

/// Cut items where the time is; every item there if none is given.
pub fn split(doc: &Document, ids: &[NodeId], t: Ticks) -> R<Command> {
    let mut e = Edit::new(doc);
    let s = e.seq()?;
    e.split_all(s.lanes.iter().filter(|l| !l.locked).flat_map(|l| &l.items).filter(|i| ids.is_empty() || ids.contains(&i.id)), t)?;
    e.done(doc, "Cortar").map_err(|w| if w.starts_with("no hay nada") { "no hay nada que cortar en este instante".into() } else { w })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Start,
    End,
}

/// Move an end of an item. With `ripple`, what comes after moves as well, in
/// every unlocked lane.
pub fn trim(doc: &Document, id: &NodeId, edge: Edge, to: Ticks, ripple: bool) -> R<Command> {
    let mut e = Edit::new(doc);
    let s = e.seq()?;
    let (lane, i) = s.item(id).ok_or("elige un elemento de la línea de tiempo")?;
    e.free(&lane.id)?;
    let small = s.rate.at(1).max(1);
    // Linked items share the ends that match.
    let same = |o: &Item| match edge {
        Edge::Start => o.start == i.start,
        Edge::End => o.end() == i.end(),
    };
    let group: Vec<Item> = s.linked(std::slice::from_ref(id)).iter().filter_map(|x| s.item(x)).filter(|(l, o)| !l.locked && same(o)).map(|(_, o)| o.clone()).collect();
    let by = match edge {
        Edge::Start => group.iter().fold(to - i.start, |by, o| by.clamp(-o.lead().min(if ripple { MAX } else { o.start }), (o.duration - small).max(0))),
        Edge::End => group.iter().fold(to - i.end(), |by, o| by.clamp(-(o.duration - small).max(0), o.spare())),
    };
    if by == 0 {
        return Err("no se puede estirar más: no queda original".into());
    }
    let ids: Vec<NodeId> = group.iter().map(|o| o.id.clone()).collect();
    let (from, delta) = match edge {
        Edge::Start => (i.end(), -by),
        Edge::End => (i.end(), by),
    };
    // First make room, then grow.
    if ripple && delta > 0 {
        e.ripple(from, delta, &ids)?;
    }
    for o in &group {
        let lane = e.seq()?.item(&o.id).map(|(l, _)| l.id.clone()).unwrap();
        match edge {
            Edge::Start => {
                let start = if ripple { o.start } else { o.start + by };
                if !ripple && by < 0 {
                    e.carve(&lane, start, o.start, &ids)?;
                }
                if o.what.sourced() {
                    e.set(&o.id, "Offset", n((o.offset + o.played(by)).max(0)))?;
                }
                e.set(&o.id, "Start", n(start))?;
                e.set(&o.id, "Duration", n(o.duration - by))?;
                // Keys stay on what they were over.
                for k in o.keys.values().flatten() {
                    e.set(&k.id, "Time", n(k.time - by))?;
                }
            }
            Edge::End => {
                if !ripple && by > 0 {
                    e.carve(&lane, o.end(), o.end() + by, &ids)?;
                }
                e.set(&o.id, "Duration", n(o.duration + by))?;
            }
        }
        shorten(&mut e, &o.id)?;
    }
    if ripple && delta < 0 {
        e.ripple(from, delta, &ids)?;
    }
    e.done(doc, if ripple { "Recortar y arrastrar el resto" } else { "Recortar" })
}

// Slip, slide and roll are adapted from FilmCraft's `filmcraft-edit`
// (storytold/filmcraft, MIT OR Apache-2.0, commit 524efb6): the same limits
// (each item keeps at least one frame and never runs past its source), on
// Creativity's items, linked items moving together.

/// The neighbours of an item in its lane: the ones that touch it, and where
/// the free room before and after it ends.
fn around(lane: &crate::seq::Lane, i: &Item) -> (Option<Item>, Option<Item>, Ticks, Ticks) {
    let prev = lane.items.iter().filter(|o| o.id != i.id && o.end() <= i.start).max_by_key(|o| o.end());
    let next = lane.items.iter().filter(|o| o.id != i.id && o.start >= i.end()).min_by_key(|o| o.start);
    let (room_before, room_after) = (prev.map_or(0, |p| p.end()), next.map_or(MAX, |n| n.start));
    (prev.filter(|p| p.end() == i.start).cloned(), next.filter(|n| n.start == i.end()).cloned(), room_before, room_after)
}

/// Move the start of an item keeping what it shows where it was.
fn move_start(e: &mut Edit, o: &Item, by: Ticks) -> R<()> {
    if o.what.sourced() {
        e.set(&o.id, "Offset", n((o.offset + o.played(by)).max(0)))?;
    }
    e.set(&o.id, "Start", n(o.start + by))?;
    e.set(&o.id, "Duration", n(o.duration - by))?;
    for k in o.keys.values().flatten() {
        e.set(&k.id, "Time", n(k.time - by))?;
    }
    Ok(())
}

/// `by` kept within `lo..=hi`; zero when the limits point the other way.
fn within(by: Ticks, lo: Ticks, hi: Ticks) -> Ticks {
    let k = by.max(lo).min(hi);
    if k.signum() == by.signum() { k } else { 0 }
}

/// Slip: show another part of the source without moving the item (`by` in
/// sequence time; positive shows later material).
pub fn slip(doc: &Document, id: &NodeId, by: Ticks) -> R<Command> {
    let mut e = Edit::new(doc);
    let s = e.seq()?;
    s.item(id).ok_or("elige un elemento de la línea de tiempo")?;
    let group: Vec<(NodeId, Item)> = s.linked(std::slice::from_ref(id)).iter().filter_map(|x| s.item(x)).filter(|(_, o)| o.what.sourced()).map(|(l, o)| (l.id.clone(), o.clone())).collect();
    if group.is_empty() {
        return Err("solo se desliza el contenido de un vídeo, una animación o un sonido".into());
    }
    let mut k = by;
    for (lane, o) in &group {
        e.free(lane)?;
        k = within(k, -time::scale_down(o.offset, 1000, o.speed), o.spare());
    }
    if k == 0 {
        return Err("no queda más original hacia ese lado".into());
    }
    for (_, o) in &group {
        e.set(&o.id, "Offset", n(o.offset + o.played(k)))?;
    }
    e.done(doc, "Deslizar el contenido")
}

/// Roll: move the cut between an item and the one right after it; one grows
/// as much as the other shrinks, and nothing else moves.
pub fn roll(doc: &Document, id: &NodeId, by: Ticks) -> R<Command> {
    let mut e = Edit::new(doc);
    let s = e.seq()?;
    let (_, l) = s.item(id).ok_or("elige un elemento de la línea de tiempo")?;
    let small = s.rate.at(1).max(1);
    let mut pairs = Vec::new();
    for (lane, o) in s.linked(std::slice::from_ref(id)).iter().filter_map(|x| s.item(x)).filter(|(_, o)| o.end() == l.end()) {
        e.free(&lane.id)?;
        let r = around(lane, o).1.ok_or_else(|| format!("«{}» no tiene otro elemento justo después", o.name))?;
        pairs.push((o.clone(), r));
    }
    let mut k = by;
    for (o, r) in &pairs {
        k = within(k, -(o.duration - small).max(0), (r.duration - small).max(0));
        k = within(k, -r.lead(), o.spare());
    }
    if k == 0 {
        return Err("el corte no puede moverse más hacia ese lado".into());
    }
    for (o, r) in &pairs {
        e.set(&o.id, "Duration", n(o.duration + k))?;
        move_start(&mut e, r, k)?;
        shorten(&mut e, &o.id)?;
        shorten(&mut e, &r.id)?;
    }
    e.done(doc, "Mover el corte")
}

/// Slide: move an item between its neighbours; the one before grows and the
/// one after shrinks (or the other way), so the lane keeps its length.
pub fn slide(doc: &Document, id: &NodeId, by: Ticks) -> R<Command> {
    let mut e = Edit::new(doc);
    let s = e.seq()?;
    s.item(id).ok_or("elige un elemento de la línea de tiempo")?;
    let small = s.rate.at(1).max(1);
    let mut moved = Vec::new();
    let mut k = by;
    for (lane, o) in s.linked(std::slice::from_ref(id)).iter().filter_map(|x| s.item(x)) {
        e.free(&lane.id)?;
        let (prev, next, room_before, room_after) = around(lane, o);
        match &prev {
            Some(p) => k = within(within(k, -(p.duration - small).max(0), MAX), -MAX, p.spare()),
            None => k = within(k, room_before - o.start, MAX),
        }
        match &next {
            Some(nx) => k = within(within(k, -MAX, (nx.duration - small).max(0)), -nx.lead(), MAX),
            None => k = within(k, -MAX, room_after - o.end()),
        }
        moved.push((o.clone(), prev, next));
    }
    if k == 0 {
        return Err("no queda sitio ni original para deslizarlo hacia ese lado".into());
    }
    for (o, prev, next) in &moved {
        if let Some(p) = prev {
            e.set(&p.id, "Duration", n(p.duration + k))?;
            shorten(&mut e, &p.id)?;
        }
        if let Some(nx) = next {
            move_start(&mut e, nx, k)?;
            shorten(&mut e, &nx.id)?;
        }
        e.shift(o, k)?;
    }
    e.done(doc, "Deslizar entre los vecinos")
}

/// Fades and transitions that no longer fit take what there is.
fn shorten(e: &mut Edit, id: &NodeId) -> R<()> {
    let i = e.item(id)?;
    let t = |c: (crate::seq::Cut, Ticks)| if c.0 == crate::seq::Cut::None { 0 } else { c.1 };
    for (a, b, x, y) in [("TransitionInTicks", "TransitionOutTicks", t(i.tin), t(i.tout)), ("FadeIn", "FadeOut", i.fade_in, i.fade_out)] {
        if x + y > i.duration {
            let x2 = time::scale_down(i.duration, x, x + y);
            let y2 = i.duration - x2;
            if x > 0 {
                e.set(id, a, n(x2.max(1)))?;
            }
            if y > 0 {
                e.set(id, b, n(y2.max(1)))?;
            }
        }
    }
    Ok(())
}

/// Move items in time and, if they all can, across lanes of their kind.
pub fn shift(doc: &Document, ids: &[NodeId], by: Ticks, lanes: i64) -> R<Command> {
    let mut e = Edit::new(doc);
    let s = e.seq()?;
    let ids = s.linked(ids);
    let moved: Vec<(NodeId, Item)> = s.items().filter(|(_, i)| ids.contains(&i.id)).map(|(l, i)| (l.id.clone(), i.clone())).collect();
    let first = moved.iter().map(|(_, i)| i.start).min().ok_or("elige un elemento de la línea de tiempo")?;
    let by = by.max(-first);
    let mut to = Vec::new();
    for (l, i) in &moved {
        e.free(l)?;
        let kind: Vec<&crate::seq::Lane> = s.lanes.iter().filter(|x| x.audio == (i.what == What::Audio)).collect();
        let at = kind.iter().position(|x| &x.id == l).unwrap_or(0) as i64 + if i.what == What::Audio && moved.iter().any(|m| m.1.what != What::Audio) { 0 } else { lanes };
        let l = kind.get(usize::try_from(at).unwrap_or(usize::MAX)).ok_or("no hay otra pista ahí")?;
        e.free(&l.id)?;
        to.push(l.id.clone());
    }
    for ((_, i), l) in moved.iter().zip(&to) {
        e.carve(l, i.start + by, i.end() + by, &ids)?;
    }
    for ((from, i), l) in moved.iter().zip(&to) {
        if from != l {
            e.run(Command::Reparent { id: i.id.clone(), parent: Some(l.clone()), index: None })?;
        }
        if by != 0 {
            e.shift(i, by)?;
        }
    }
    e.done(doc, "Mover en la línea de tiempo")
}

/// Delete items, markers or keys. With `ripple`, the gap is closed in every
/// unlocked lane.
pub fn delete(doc: &Document, ids: &[NodeId], ripple: bool) -> R<Command> {
    let mut e = Edit::new(doc);
    let s = e.seq()?;
    let all = s.linked(ids);
    let mut gone: Vec<(Ticks, Ticks)> = Vec::new();
    for (l, i) in s.items().filter(|(_, i)| all.contains(&i.id)) {
        e.free(&l.id)?;
        gone.push((i.start, i.end()));
    }
    for id in ids.iter().chain(&all) {
        if e.d.contains(id) {
            e.run(Command::DeleteNode { id: id.clone() })?;
        }
    }
    let left = e.seq()?;
    for m in left.markers.iter().filter(|m| m.follows.as_ref().is_some_and(|f| all.contains(f))) {
        e.set(&m.id, "Follows", Value::String(String::new()))?;
    }
    if ripple {
        gone.sort_unstable();
        let mut merged: Vec<(Ticks, Ticks)> = Vec::new();
        for (a, b) in gone {
            match merged.last_mut() {
                Some(l) if a <= l.1 => l.1 = l.1.max(b),
                _ => merged.push((a, b)),
            }
        }
        for (a, b) in merged.into_iter().rev() {
            e.ripple(b, a - b, &[])?;
        }
    }
    e.done(doc, if ripple { "Eliminar y cerrar el hueco" } else { "Eliminar" })
}

/// Play the same part of the source faster or slower. Keys and the markers
/// that follow stay on what they were over.
pub fn set_speed(doc: &Document, id: &NodeId, speed: f64, ripple: bool) -> R<Command> {
    if !(0.05..=20.0).contains(&speed) {
        return Err("la velocidad va de 0,05 a 20".into());
    }
    let mut e = Edit::new(doc);
    let s = e.seq()?;
    let new = time::speed_milli(speed);
    let (_, main) = s.item(id).ok_or("elige un elemento de la línea de tiempo")?;
    let group: Vec<(NodeId, Item)> = s.linked(std::slice::from_ref(id)).iter().filter_map(|x| s.item(x)).filter(|(_, i)| i.what.sourced()).map(|(l, i)| (l.id.clone(), i.clone())).collect();
    if group.is_empty() {
        return Err(format!("«{}» no tiene velocidad", main.name));
    }
    let ids: Vec<NodeId> = group.iter().map(|g| g.1.id.clone()).collect();
    let dur = |i: &Item| time::scale_down(i.duration, i.speed, new).max(1);
    let delta = dur(main) - main.duration;
    let after = main.end();
    if ripple && delta > 0 {
        e.ripple(after, delta, &ids)?;
    }
    for (lane, i) in &group {
        e.free(lane)?;
        let d = dur(i);
        let at = |t: Ticks| time::scale(t, i.speed, new);
        if !ripple && d > i.duration {
            e.carve(lane, i.end(), i.start + d, &ids)?;
        }
        e.set(&i.id, "Speed", Value::Number(new as f64 / 1000.0))?;
        e.set(&i.id, "Duration", n(d))?;
        for k in i.keys.values().flatten() {
            e.set(&k.id, "Time", n(at(k.time)))?;
        }
        for m in s.markers.iter().filter(|m| m.follows.as_ref() == Some(&i.id)) {
            e.set(&m.id, "Time", n(i.start + at(m.time - i.start)))?;
        }
        shorten(&mut e, &i.id)?;
    }
    if ripple && delta < 0 {
        e.ripple(after, delta, &ids)?;
    }
    e.done(doc, "Cambiar la velocidad")
}

/// Change the frame rate. Nothing moves in time; returns how many cuts and
/// markers are no longer at the start of a frame.
pub fn set_rate(doc: &Document, rate: Rate) -> R<(usize, Command)> {
    if !rate.valid() {
        return Err("los fotogramas por segundo van de 1 a 240".into());
    }
    let mut e = Edit::new(doc);
    let s = e.seq()?;
    e.set(&s.id, "FpsNum", n(rate.num))?;
    e.set(&s.id, "FpsDen", n(rate.den))?;
    let off = off_grid(&e.seq()?);
    Ok((off, e.done(doc, &format!("{rate} fotogramas por segundo"))?))
}

/// Cuts and markers that are not at the start of a frame.
pub fn off_grid(s: &Sequence) -> usize {
    s.items().flat_map(|(_, i)| [i.start, i.end()]).chain(s.markers.iter().map(|m| m.time)).filter(|t| !s.rate.on_grid(*t)).count()
}

/// Round the cuts to whole frames. Markers of the game stay where they are.
pub fn snap_all(doc: &Document) -> R<Command> {
    let mut e = Edit::new(doc);
    let s = e.seq()?;
    for (_, i) in s.items() {
        let (a, mut b) = (s.rate.snap(i.start), s.rate.snap(i.end()));
        if b <= a {
            b = s.rate.at(s.rate.nearest(a) + 1);
        }
        // Never past the source.
        if b - a > i.duration + i.spare() {
            b = s.rate.at(s.rate.frame(b) - 1).max(a + 1);
        }
        if (a, b) != (i.start, i.end()) {
            e.set(&i.id, "Start", n(a))?;
            e.set(&i.id, "Duration", n(b - a))?;
            shorten(&mut e, &i.id)?;
        }
    }
    for m in s.markers.iter().filter(|m| !m.game && !s.rate.on_grid(m.time)) {
        e.set(&m.id, "Time", n(s.rate.snap(m.time)))?;
    }
    e.done(doc, "Ajustar a fotogramas")
}

/// A transition where an item starts or ends. `None` takes it away.
pub fn transition(doc: &Document, id: &NodeId, edge: Edge, kind: &str, ticks: Ticks) -> R<Command> {
    let mut e = Edit::new(doc);
    let i = e.item(id)?;
    if i.what == What::Audio {
        return Err("un audio usa entradas y salidas graduales".into());
    }
    let (p, t) = if edge == Edge::Start { ("TransitionIn", "TransitionInTicks") } else { ("TransitionOut", "TransitionOutTicks") };
    e.set(id, p, Value::enum_item("VidTransition", kind))?;
    if kind != "None" {
        e.set(id, t, n(ticks.clamp(1, i.duration)))?;
    }
    shorten(&mut e, id)?;
    e.done(doc, "Transición")
}

/// Change a property at a time: a key if it has any, or the value itself.
pub fn set_value(doc: &Document, id: &NodeId, p: Prop, t: Ticks, v: [f64; 2]) -> R<Command> {
    let i = Edit::new(doc).item(id)?;
    if !p.of(i.what) {
        return Err(format!("«{}» no tiene {}", i.name, p.label()));
    }
    if i.keys.get(&p).is_some_and(|k| !k.is_empty()) {
        return set_key(doc, id, p, t, v).map(|x| x.1);
    }
    let mut e = Edit::new(doc);
    e.set(id, p.name(), if p.pair() { pair(v) } else { Value::Number(v[0]) })?;
    e.done(doc, &format!("Cambiar {}", p.label()))
}

/// A key at a time of the sequence.
pub fn set_key(doc: &Document, id: &NodeId, p: Prop, t: Ticks, v: [f64; 2]) -> R<(NodeId, Command)> {
    let mut e = Edit::new(doc);
    let i = e.item(id)?;
    if !p.of(i.what) {
        return Err(format!("«{}» no tiene {}", i.name, p.label()));
    }
    if t < i.start || t > i.end() {
        return Err(format!("lleva el cursor encima de «{}»", i.name));
    }
    let at = t - i.start;
    let k = i.keys.get(&p).and_then(|k| k.iter().find(|k| k.time == at)).map(|k| k.id.clone());
    let id = match k {
        Some(k) => {
            e.set(&k, "Value", pair(v))?;
            k
        }
        None => {
            let node = Node::new("ItemKey", p.label()).prop("Property", Value::enum_item("VidProp", p.name())).prop("Time", n(at)).prop("Value", pair(v));
            let k = node.id.clone();
            e.run(Command::CreateNode { node, parent: Some(id.clone()), index: None })?;
            k
        }
    };
    Ok((id, e.done(doc, &format!("Clave de {}", p.label()))?))
}

pub fn set_ease(doc: &Document, keys: &[NodeId], ease: &str, dir: &str) -> R<Command> {
    let mut e = Edit::new(doc);
    for k in keys.iter().filter(|k| doc.get(k).is_some_and(|x| x.class == "ItemKey")) {
        e.set(k, "Ease", Value::enum_item("AnmEase", ease))?;
        e.set(k, "Direction", Value::enum_item("AnmDirection", dir))?;
    }
    e.done(doc, &format!("Aceleración {ease}"))
}

/// A marker; with `follows`, it goes wherever that item does.
pub fn add_marker(doc: &Document, t: Ticks, name: &str, game: bool, value: &str, follows: Option<&NodeId>) -> R<(NodeId, Command)> {
    if name.trim().is_empty() {
        return Err("el marcador necesita un nombre".into());
    }
    let s = Sequence::read(doc)?;
    if let Some(f) = follows {
        s.item(f).ok_or("el elemento al que sigue ya no existe")?;
    }
    let mut node = Node::new("TimeMarker", name.trim()).prop("Time", n(t.clamp(0, MAX))).prop("Kind", Value::enum_item("VidMarker", if game { "Game" } else { "Edit" })).prop("Value", Value::String(value.into()));
    if let Some(f) = follows {
        node = node.prop("Follows", Value::String(f.to_string()));
    }
    Ok((node.id.clone(), Command::CreateNode { node, parent: Some(s.id), index: None }))
}

/// Tie items together, or free them if they already are.
pub fn link(doc: &Document, ids: &[NodeId]) -> R<Command> {
    let mut e = Edit::new(doc);
    let s = e.seq()?;
    let items: Vec<&Item> = s.items().filter(|(_, i)| ids.contains(&i.id)).map(|(_, i)| i).collect();
    let tied = items.iter().any(|i| !i.link.is_empty());
    if !tied && items.len() < 2 {
        return Err("elige al menos dos elementos".into());
    }
    let link = if tied { String::new() } else { NodeId::new().to_string() };
    for i in items {
        e.set(&i.id, "Link", Value::String(link.clone()))?;
    }
    e.done(doc, if tied { "Desenlazar" } else { "Enlazar" })
}

/// Items with their keys, to be pasted elsewhere.
#[derive(Clone, Debug)]
pub struct Copied(Vec<(String, Node, Vec<Node>)>);

pub fn copy(doc: &Document, ids: &[NodeId]) -> R<Copied> {
    let s = Sequence::read(doc)?;
    let ids = s.linked(ids);
    let v: Vec<_> = s.items().filter(|(_, i)| ids.contains(&i.id)).map(|(l, i)| (l.name.clone(), doc.nodes[&i.id].clone(), doc.nodes[&i.id].children.iter().filter_map(|c| doc.get(c)).cloned().collect())).collect();
    if v.is_empty() {
        return Err("elige un elemento de la línea de tiempo".into());
    }
    Ok(Copied(v))
}

/// Paste where the time is, each in the lane with the name of the one it came
/// from if there is one.
pub fn paste(doc: &Document, what: &Copied, t: Ticks) -> R<(Vec<NodeId>, Command)> {
    let mut e = Edit::new(doc);
    let start = |x: &Node| creativity_graphics::schema::num(x, "Start") as Ticks;
    let first = what.0.iter().map(|(_, x, _)| start(x)).min().unwrap_or(0);
    let mut links: BTreeMap<String, String> = BTreeMap::new();
    let mut ids = Vec::new();
    for (lane, node, keys) in &what.0 {
        let audio = node.class == "AudioItem";
        let s = e.seq()?;
        let duration = creativity_graphics::schema::num(node, "Duration") as Ticks;
        let at = t + start(node) - first;
        let want = s.lanes.iter().find(|l| &l.name == lane && l.audio == audio).map(|l| l.id.clone());
        let l = e.room(audio, want.as_ref(), at, duration)?;
        let mut x = Node { id: NodeId::new(), parent: None, children: Vec::new(), ..node.clone() };
        let old = get(node, "Link");
        if !old.is_empty() {
            x = x.prop("Link", Value::String(links.entry(old).or_insert_with(|| NodeId::new().to_string()).clone()));
        }
        let id = e.place(&l, x, at, duration, None)?;
        for k in keys {
            e.run(Command::CreateNode { node: Node { id: NodeId::new(), parent: None, children: Vec::new(), ..k.clone() }, parent: Some(id.clone()), index: None })?;
        }
        ids.push(id);
    }
    Ok((ids, e.done(doc, "Pegar")?))
}

/// The id Roblox gave the uploaded video.
pub fn record_published(doc: &Document, id: &str) -> R<Command> {
    let digits = id.trim().trim_start_matches("rbxassetid://");
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err("escribe el número del vídeo, por ejemplo 1234567890".into());
    }
    let mut e = Edit::new(doc);
    let s = e.seq()?;
    e.set(&s.id, "PublishedId", Value::String(format!("rbxassetid://{digits}")))?;
    e.set(&s.id, "PublishedRevision", Value::Number(doc.revision as f64 + 1.0))?;
    e.done(doc, "Anotar el vídeo publicado")
}
