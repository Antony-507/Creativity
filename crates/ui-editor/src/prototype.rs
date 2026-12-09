//! Prototypes: objects that react to a click, the pointer, a key or time by
//! going to another screen, opening one on top or showing and hiding
//! something, with an animated transition. Played inside the editor by
//! [`Player`] and written by [`luau`] as a Roblox LocalScript that does the
//! same with TweenService.
//!
//! A screen is a direct child of a ScreenGui. The screens a navigation goes
//! to or from take turns, one at a time, with overlays on top; the others
//! (a health bar, a button that is always there) stay as designed. While an
//! overlay is open only it reacts, as a modal.

use crate::layout::default_size;
use crate::luau::quote;
use creativity_commands::Command;
use creativity_core::{Color3, NodeId, UDim, UDim2, Value, Vector2};
use creativity_document::{Action, Document, Easing, Edge, Interaction, Motion, Transition, Trigger};
use std::collections::HashMap;
use std::fmt::Write;

// ---- screens and editing ----------------------------------------------------

/// Every screen, in document order.
pub fn screens(doc: &Document) -> Vec<NodeId> {
    doc.roots
        .iter()
        .filter_map(|r| doc.get(r))
        .filter(|r| r.class == "ScreenGui")
        .flat_map(|r| r.children.iter())
        .filter(|c| doc.get(c).is_some_and(|n| creativity_roblox::is_gui_object(&n.class)))
        .cloned()
        .collect()
}

/// The screen an object is on (itself, for a screen).
pub fn screen_of(doc: &Document, id: &NodeId) -> Option<NodeId> {
    let mut cur = doc.get(id)?;
    loop {
        let parent = doc.get(cur.parent.as_ref()?)?;
        if parent.class == "ScreenGui" && parent.parent.is_none() {
            return creativity_roblox::is_gui_object(&cur.class).then(|| cur.id.clone());
        }
        cur = parent;
    }
}

/// Screens that take turns: where navigations and overlays go, and where
/// navigations start; the chosen start screen too.
pub fn managed(doc: &Document) -> Vec<NodeId> {
    let all = screens(doc);
    let mut out: Vec<NodeId> = Vec::new();
    let mut put = |id: Option<NodeId>| {
        if let Some(id) = id.filter(|id| all.contains(id) && !out.contains(id)) {
            out.push(id);
        }
    };
    put(doc.design.start.clone());
    for i in &doc.design.interactions {
        match &i.action {
            Action::Navigate { to } => {
                put(Some(to.clone()));
                put(screen_of(doc, &i.node));
            }
            Action::OpenOverlay { to } => put(Some(to.clone())),
            _ => {}
        }
    }
    screens(doc).into_iter().filter(|s| out.contains(s)).collect()
}

/// Where the prototype starts: the chosen screen, else the first shown of
/// the screens that take turns, else the first shown.
pub fn start(doc: &Document) -> Option<NodeId> {
    let all = screens(doc);
    if let Some(s) = doc.design.start.as_ref().filter(|s| all.contains(s)) {
        return Some(s.clone());
    }
    let turns = managed(doc);
    // A hidden screen that only opens on top is not where it starts.
    turns.iter().find(|s| visible(doc, s)).or_else(|| all.iter().find(|s| visible(doc, s))).or(turns.first()).or(all.first()).cloned()
}

fn visible(doc: &Document, id: &NodeId) -> bool {
    doc.get(id).and_then(|n| n.get("Visible")).and_then(Value::as_bool) != Some(false)
}

fn edit(doc: &Document, label: &str, f: impl FnOnce(&mut Vec<Interaction>, &mut Option<NodeId>)) -> Command {
    let mut design = doc.design.clone();
    f(&mut design.interactions, &mut design.start);
    Command::Group { label: label.into(), commands: vec![Command::SetDesign { design }] }
}

pub fn add(doc: &Document, i: Interaction) -> Command {
    edit(doc, "Añadir interacción", |list, _| list.push(i))
}

pub fn replace(doc: &Document, index: usize, i: Interaction) -> Command {
    edit(doc, "Cambiar interacción", |list, _| {
        if let Some(slot) = list.get_mut(index) {
            *slot = i;
        }
    })
}

pub fn remove(doc: &Document, index: usize) -> Command {
    edit(doc, "Quitar interacción", |list, _| {
        if index < list.len() {
            list.remove(index);
        }
    })
}

pub fn set_start(doc: &Document, screen: Option<NodeId>) -> Command {
    edit(doc, "Pantalla de inicio", |_, start| *start = screen)
}

/// The interactions of one object, with their index in the list.
pub fn on<'a>(doc: &'a Document, node: &NodeId) -> Vec<(usize, &'a Interaction)> {
    doc.design.interactions.iter().enumerate().filter(|(_, i)| i.node == *node).collect()
}

/// A click that goes to `to`: the usual first connection.
pub fn connect(doc: &Document, node: &NodeId, to: &NodeId) -> Command {
    let action = if screen_of(doc, node).as_ref() == Some(to) { Action::Back } else { Action::Navigate { to: to.clone() } };
    add(doc, Interaction { node: node.clone(), trigger: Trigger::Click, action, transition: Transition::default() })
}

/// What will not work: objects or screens that are gone, objects outside a screen.
pub fn problems(doc: &Document) -> Vec<String> {
    let all = screens(doc);
    let name = |id: &NodeId| doc.get(id).map(|n| n.name.clone()).unwrap_or_else(|| "un objeto borrado".into());
    let mut out = Vec::new();
    for i in &doc.design.interactions {
        if doc.get(&i.node).is_none() {
            out.push("Una interacción es de un objeto que ya no existe".into());
            continue;
        }
        if screen_of(doc, &i.node).is_none() {
            out.push(format!("{} no está dentro de una pantalla (hijo directo de una ScreenGui)", name(&i.node)));
        }
        match &i.action {
            Action::Navigate { to } | Action::OpenOverlay { to } if !all.contains(to) => out.push(format!("{}: el destino ya no es una pantalla", name(&i.node))),
            Action::Toggle { target } if doc.get(target).is_none() => out.push(format!("{}: el objeto que muestra u oculta ya no existe", name(&i.node))),
            _ => {}
        }
        if let Trigger::Key { key } = &i.trigger {
            if key_code(key).is_none() {
                out.push(format!("{}: la tecla «{key}» no existe en Roblox", name(&i.node)));
            }
        }
    }
    out.dedup();
    out
}

// ---- names ------------------------------------------------------------------

pub fn trigger_label(t: &Trigger) -> String {
    match t {
        Trigger::Click => "Al hacer clic".into(),
        Trigger::PointerEnter => "Al entrar el puntero".into(),
        Trigger::PointerLeave => "Al salir el puntero".into(),
        Trigger::AfterDelay { secs } => format!("Tras {secs} s en pantalla"),
        Trigger::Key { key } => format!("Al pulsar {key}"),
    }
}

pub fn action_label(doc: &Document, a: &Action) -> String {
    let name = |id: &NodeId| doc.get(id).map(|n| n.name.clone()).unwrap_or_else(|| "(borrado)".into());
    match a {
        Action::Navigate { to } => format!("Ir a {}", name(to)),
        Action::Back => "Volver atrás".into(),
        Action::OpenOverlay { to } => format!("Abrir {} encima", name(to)),
        Action::CloseOverlay => "Cerrar lo de encima".into(),
        Action::Toggle { target } => format!("Mostrar u ocultar {}", name(target)),
    }
}

pub fn motion_label(m: Motion) -> String {
    let edge = |e: Edge| match e {
        Edge::Right => "desde la derecha",
        Edge::Left => "desde la izquierda",
        Edge::Bottom => "desde abajo",
        Edge::Top => "desde arriba",
    };
    match m {
        Motion::Instant => "Al instante".into(),
        Motion::Dissolve => "Fundido".into(),
        Motion::SlideIn { from } => format!("Deslizar encima {}", edge(from)),
        Motion::Push { from } => format!("Empujar {}", edge(from)),
        Motion::SmartAnimate => "Animación inteligente".into(),
    }
}

pub fn easing_label(e: Easing) -> &'static str {
    match e {
        Easing::EaseOut => "Frenando al final",
        Easing::EaseIn => "Arrancando despacio",
        Easing::EaseInOut => "Suave en los dos extremos",
        Easing::Linear => "Lineal",
        Easing::Back => "Se pasa y vuelve",
        Easing::Bounce => "Rebote",
        Easing::Elastic => "Elástico",
    }
}

/// Every motion, for menus.
pub fn motions() -> Vec<Motion> {
    let mut m = vec![Motion::Instant, Motion::Dissolve, Motion::SmartAnimate];
    m.extend(Edge::ALL.map(|from| Motion::SlideIn { from }));
    m.extend(Edge::ALL.map(|from| Motion::Push { from }));
    m
}

/// Keys a prototype can react to, as the editor names them.
pub const KEYS: &[&str] = &[
    "Space", "Enter", "Escape", "Tab", "Backspace", "Left", "Right", "Up", "Down", "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z", "0", "1", "2", "3", "4", "5", "6", "7", "8",
    "9",
];

/// The Roblox `Enum.KeyCode` item for a key.
pub fn key_code(key: &str) -> Option<String> {
    const DIGITS: [&str; 10] = ["Zero", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine"];
    let k = key.trim();
    Some(match k {
        "Enter" | "Return" => "Return".into(),
        "Space" | "Escape" | "Tab" | "Backspace" | "Left" | "Right" | "Up" | "Down" => k.into(),
        _ if k.len() == 1 && k.chars().all(|c| c.is_ascii_alphabetic()) => k.to_ascii_uppercase(),
        _ if k.len() == 1 && k.chars().all(|c| c.is_ascii_digit()) => DIGITS[k.parse::<usize>().ok()?].into(),
        _ => return None,
    })
}

// ---- easing -------------------------------------------------------------------

/// Progress along the curve, as Roblox's TweenService computes it.
pub fn ease(e: Easing, p: f32) -> f32 {
    let p = p.clamp(0.0, 1.0);
    let bounce = |p: f32| {
        let (n, d) = (7.5625, 2.75);
        if p < 1.0 / d {
            n * p * p
        } else if p < 2.0 / d {
            let p = p - 1.5 / d;
            n * p * p + 0.75
        } else if p < 2.5 / d {
            let p = p - 2.25 / d;
            n * p * p + 0.9375
        } else {
            let p = p - 2.625 / d;
            n * p * p + 0.984375
        }
    };
    match e {
        Easing::Linear => p,
        Easing::EaseIn => p * p,
        Easing::EaseOut => 1.0 - (1.0 - p) * (1.0 - p),
        Easing::EaseInOut if p < 0.5 => 2.0 * p * p,
        Easing::EaseInOut => 1.0 - (-2.0 * p + 2.0).powi(2) / 2.0,
        Easing::Back => {
            let (c1, c3) = (1.70158, 2.70158);
            1.0 + c3 * (p - 1.0).powi(3) + c1 * (p - 1.0).powi(2)
        }
        Easing::Bounce => bounce(p),
        Easing::Elastic if p == 0.0 || p == 1.0 => p,
        Easing::Elastic => 2f32.powf(-10.0 * p) * ((p * 10.0 - 0.75) * std::f32::consts::TAU / 3.0).sin() + 1.0,
    }
}

/// `Enum.EasingStyle` and `Enum.EasingDirection` items.
pub fn roblox_easing(e: Easing) -> (&'static str, &'static str) {
    match e {
        Easing::Linear => ("Linear", "Out"),
        Easing::EaseIn => ("Quad", "In"),
        Easing::EaseOut => ("Quad", "Out"),
        Easing::EaseInOut => ("Quad", "InOut"),
        Easing::Back => ("Back", "Out"),
        Easing::Bounce => ("Bounce", "Out"),
        Easing::Elastic => ("Elastic", "Out"),
    }
}

// ---- player -----------------------------------------------------------------

#[derive(Clone, Debug)]
struct Anim {
    /// The screen being left; none for an overlay.
    from: Option<NodeId>,
    to: NodeId,
    tr: Transition,
    t: f32,
    /// Going back: the leaving screen plays the transition in reverse.
    back: bool,
    /// An overlay going away.
    closing: bool,
}

/// A prototype being played: which screen is shown, what is on top and the
/// transition in progress.
#[derive(Clone, Debug)]
pub struct Player {
    pub screen: NodeId,
    /// Screens that take turns; the rest stay as designed.
    managed: Vec<NodeId>,
    history: Vec<(NodeId, Transition)>,
    overlays: Vec<(NodeId, Transition)>,
    anim: Option<Anim>,
    /// Seconds since the active screen or overlay appeared.
    since: f32,
    fired: Vec<usize>,
    hovered: Vec<NodeId>,
    toggled: HashMap<NodeId, bool>,
}

impl Player {
    pub fn new(doc: &Document) -> Option<Self> {
        Some(Self { screen: start(doc)?, managed: managed(doc), history: Vec::new(), overlays: Vec::new(), anim: None, since: 0.0, fired: Vec::new(), hovered: Vec::new(), toggled: HashMap::new() })
    }

    /// Overlays open, bottom first.
    pub fn overlays(&self) -> Vec<NodeId> {
        self.overlays.iter().map(|o| o.0.clone()).collect()
    }

    pub fn animating(&self) -> bool {
        self.anim.is_some()
    }

    /// Whether going back does something.
    pub fn can_go_back(&self) -> bool {
        !self.history.is_empty() || !self.overlays.is_empty()
    }

    /// Whether a screen reacts: the overlay on top, or with no overlay open,
    /// the screen shown or one that is always there.
    fn can(&self, screen: &NodeId) -> bool {
        match self.overlays.last() {
            Some(top) => top.0 == *screen,
            None => *screen == self.screen || !self.managed.contains(screen),
        }
    }

    fn in_scope(&self, doc: &Document, node: &NodeId) -> bool {
        screen_of(doc, node).is_some_and(|s| self.can(&s))
    }

    fn finish(&mut self) {
        if let Some(a) = self.anim.take() {
            if a.closing {
                self.overlays.retain(|o| o.0 != a.to);
            }
        }
    }

    fn arrive(&mut self) {
        self.since = 0.0;
        self.fired.clear();
    }

    /// Runs one interaction. Returns whether anything changed.
    pub fn run(&mut self, doc: &Document, index: usize) -> bool {
        let Some(i) = doc.design.interactions.get(index) else { return false };
        self.finish();
        let tr = i.transition;
        let all = screens(doc);
        let instant = matches!(tr.motion, Motion::Instant) || tr.secs <= 0.0;
        match &i.action {
            Action::Navigate { to } => {
                if *to == self.screen || !all.contains(to) {
                    return false;
                }
                self.overlays.clear();
                self.history.push((self.screen.clone(), tr));
                let from = std::mem::replace(&mut self.screen, to.clone());
                self.anim = (!instant).then(|| Anim { from: Some(from), to: to.clone(), tr, t: 0.0, back: false, closing: false });
            }
            Action::Back => return self.back(),
            Action::OpenOverlay { to } => {
                if !all.contains(to) || *to == self.screen || self.overlays.iter().any(|o| o.0 == *to) {
                    return false;
                }
                self.overlays.push((to.clone(), tr));
                self.anim = (!instant).then(|| Anim { from: None, to: to.clone(), tr, t: 0.0, back: false, closing: false });
            }
            Action::CloseOverlay => {
                let Some((top, tr)) = self.overlays.last().cloned() else { return false };
                return self.close(top, tr);
            }
            Action::Toggle { target } => {
                if doc.get(target).is_none() {
                    return false;
                }
                let now = self.toggled.get(target).copied().unwrap_or_else(|| visible(doc, target));
                self.toggled.insert(target.clone(), !now);
                return true;
            }
        }
        self.arrive();
        true
    }

    /// Closes the overlay on top, or returns to the screen shown before with
    /// its transition reversed.
    pub fn back(&mut self) -> bool {
        self.finish();
        if let Some((top, tr)) = self.overlays.last().cloned() {
            return self.close(top, tr);
        }
        let Some((prev, tr)) = self.history.pop() else { return false };
        let instant = matches!(tr.motion, Motion::Instant) || tr.secs <= 0.0;
        let from = std::mem::replace(&mut self.screen, prev.clone());
        self.anim = (!instant).then_some(Anim { from: Some(from), to: prev, tr, t: 0.0, back: true, closing: false });
        self.arrive();
        true
    }

    fn close(&mut self, top: NodeId, tr: Transition) -> bool {
        if matches!(tr.motion, Motion::Instant) || tr.secs <= 0.0 {
            self.overlays.pop();
        } else {
            self.anim = Some(Anim { from: None, to: top, tr, t: 0.0, back: false, closing: true });
        }
        self.arrive();
        true
    }

    fn fire(&mut self, doc: &Document, node: &NodeId, matches: impl Fn(&Trigger) -> bool) -> bool {
        let found = doc.design.interactions.iter().position(|i| i.node == *node && matches(&i.trigger));
        found.is_some_and(|i| self.run(doc, i))
    }

    /// Objects from `hit` up to its screen, nearest first.
    fn chain(doc: &Document, hit: &NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut cur = doc.get(hit);
        while let Some(n) = cur {
            if n.class == "ScreenGui" {
                break;
            }
            out.push(n.id.clone());
            cur = n.parent.as_ref().and_then(|p| doc.get(p));
        }
        out
    }

    /// A click on `hit` (the topmost object under the pointer): the nearest
    /// object with a click interaction, going up, runs it.
    pub fn click(&mut self, doc: &Document, hit: Option<&NodeId>) -> bool {
        let Some(hit) = hit else { return false };
        for id in Self::chain(doc, hit) {
            if self.in_scope(doc, &id) && self.fire(doc, &id, |t| matches!(t, Trigger::Click)) {
                return true;
            }
        }
        false
    }

    /// The pointer is now over `hit`: objects it leaves and enters react.
    pub fn hover(&mut self, doc: &Document, hit: Option<&NodeId>) -> bool {
        let now = hit.map(|h| Self::chain(doc, h)).unwrap_or_default();
        let left: Vec<NodeId> = self.hovered.iter().filter(|id| !now.contains(id)).cloned().collect();
        let entered: Vec<NodeId> = now.iter().filter(|id| !self.hovered.contains(id)).cloned().collect();
        self.hovered = now;
        let mut changed = false;
        for id in left {
            if self.in_scope(doc, &id) {
                changed |= self.fire(doc, &id, |t| matches!(t, Trigger::PointerLeave));
            }
        }
        for id in entered {
            if self.in_scope(doc, &id) {
                changed |= self.fire(doc, &id, |t| matches!(t, Trigger::PointerEnter));
            }
        }
        changed
    }

    /// A key went down.
    pub fn key(&mut self, doc: &Document, key: &str) -> bool {
        let Some(code) = key_code(key) else { return false };
        let found = doc.design.interactions.iter().position(|i| matches!(&i.trigger, Trigger::Key { key } if key_code(key).as_deref() == Some(code.as_str())) && self.in_scope(doc, &i.node));
        found.is_some_and(|i| self.run(doc, i))
    }

    /// Time passes. Returns whether the window should keep drawing (a
    /// transition plays or a timed interaction is waiting).
    pub fn tick(&mut self, doc: &Document, dt: f32) -> bool {
        if let Some(a) = &mut self.anim {
            a.t += dt;
            if a.t >= a.tr.secs {
                self.finish();
            }
            return true;
        }
        self.since += dt;
        let mut waiting = false;
        for (index, i) in doc.design.interactions.iter().enumerate() {
            let Trigger::AfterDelay { secs } = i.trigger else { continue };
            if self.fired.contains(&index) || !self.in_scope(doc, &i.node) {
                continue;
            }
            if self.since >= secs {
                self.fired.push(index);
                self.run(doc, index);
                return true;
            }
            waiting = true;
        }
        waiting
    }

    /// The document as the prototype shows it now, on a device of `size`.
    pub fn view(&self, doc: &Document, size: (f32, f32)) -> Document {
        let mut d = doc.clone();
        let overlays = self.overlays();
        for s in &self.managed {
            let on = *s == self.screen || overlays.contains(s);
            set(&mut d, s, "Visible", Value::Bool(on));
        }
        for (id, on) in &self.toggled {
            set(&mut d, id, "Visible", Value::Bool(*on));
        }
        // Overlays draw over the screen, in the order they opened.
        for o in &overlays {
            raise(&mut d, o);
        }
        let Some(a) = &self.anim else { return d };
        let p = ease(a.tr.easing, a.t / a.tr.secs.max(1e-3));
        let Some(from) = &a.from else {
            // An overlay opening or closing over the screen.
            let q = if a.closing { 1.0 - p } else { p };
            match a.tr.motion {
                Motion::SlideIn { from: e } | Motion::Push { from: e } => shift(&mut d, &a.to, e, 1.0 - q, size),
                Motion::Dissolve | Motion::SmartAnimate => fade(&mut d, &a.to, q),
                Motion::Instant => {}
            }
            return d;
        };
        set(&mut d, from, "Visible", Value::Bool(true));
        // The screen that moves draws on top.
        raise(&mut d, if a.back && !matches!(a.tr.motion, Motion::Push { .. }) { from } else { &a.to });
        match a.tr.motion {
            Motion::Instant => {}
            Motion::Dissolve if a.back => fade(&mut d, from, 1.0 - p),
            Motion::Dissolve => fade(&mut d, &a.to, p),
            Motion::SlideIn { from: e } if a.back => shift(&mut d, from, e, p, size),
            Motion::SlideIn { from: e } => shift(&mut d, &a.to, e, 1.0 - p, size),
            Motion::Push { from: e } => {
                let k = if a.back { -1.0 } else { 1.0 };
                shift(&mut d, &a.to, e, k * (1.0 - p), size);
                shift(&mut d, from, e, -k * p, size);
            }
            Motion::SmartAnimate => smart(doc, &mut d, from, &a.to, p),
        }
        d
    }
}

fn set(d: &mut Document, id: &NodeId, prop: &str, v: Value) {
    if let Some(n) = d.nodes.get_mut(id) {
        n.properties.insert(prop.into(), v);
    }
}

/// Moves a screen to the end of its parent's children, so it draws last.
fn raise(d: &mut Document, id: &NodeId) {
    let Some(parent) = d.get(id).and_then(|n| n.parent.clone()) else { return };
    if let Some(p) = d.nodes.get_mut(&parent) {
        p.children.retain(|c| c != id);
        p.children.push(id.clone());
    }
}

fn subtree(doc: &Document, id: &NodeId) -> Vec<NodeId> {
    let mut out = vec![id.clone()];
    let mut i = 0;
    while i < out.len() {
        if let Some(n) = doc.get(&out[i]) {
            out.extend(n.children.iter().cloned());
        }
        i += 1;
    }
    out
}

/// Transparency properties a class draws with, and their designed default.
fn fade_props(class: &str) -> Vec<(&'static str, f64)> {
    let mut v = Vec::new();
    if creativity_roblox::is_gui_object(class) {
        v.push(("BackgroundTransparency", 0.0));
    }
    if class.starts_with("Text") {
        v.push(("TextTransparency", 0.0));
    }
    if class.starts_with("Image") {
        v.push(("ImageTransparency", 0.0));
    }
    if class == "UIStroke" {
        v.push(("Transparency", 0.0));
    }
    v
}

/// Everything in `root` at `alpha` of its designed opacity.
fn fade(d: &mut Document, root: &NodeId, alpha: f32) {
    for id in subtree(d, root) {
        let Some(n) = d.nodes.get_mut(&id) else { continue };
        for (p, def) in fade_props(&n.class) {
            let t = n.get(p).and_then(Value::as_f64).unwrap_or(def);
            n.properties.insert(p.into(), Value::Number(1.0 - (1.0 - t) * alpha as f64));
        }
    }
}

/// `amount` device widths or heights toward `edge`.
fn shift(d: &mut Document, id: &NodeId, edge: Edge, amount: f32, (w, h): (f32, f32)) {
    let Some(n) = d.nodes.get_mut(id) else { return };
    let mut pos = n.get("Position").and_then(Value::as_udim2).unwrap_or(UDim2::from_offset(0, 0));
    let (dx, dy) = match edge {
        Edge::Left => (-w, 0.0),
        Edge::Right => (w, 0.0),
        Edge::Top => (0.0, -h),
        Edge::Bottom => (0.0, h),
    };
    pos.x.offset += (dx * amount).round() as i32;
    pos.y.offset += (dy * amount).round() as i32;
    n.properties.insert("Position".into(), Value::UDim2(pos));
}

/// Properties that change smoothly from one screen to the other.
const MORPH: &[&str] = &["Position", "Size", "AnchorPoint", "Rotation", "BackgroundColor3", "BackgroundTransparency", "TextColor3", "TextTransparency", "ImageColor3", "ImageTransparency"];

/// The value a property has as designed, its default when unset.
fn designed(n: &creativity_document::Node, p: &str) -> Option<Value> {
    if let Some(v) = n.get(p) {
        return Some(v.clone());
    }
    Some(match p {
        "Position" => Value::UDim2(UDim2::from_offset(0, 0)),
        "Size" => Value::UDim2(default_size(&n.class)),
        "AnchorPoint" => Value::Vector2(Vector2 { x: 0.0, y: 0.0 }),
        "Rotation" | "BackgroundTransparency" | "TextTransparency" | "ImageTransparency" => Value::Number(0.0),
        "BackgroundColor3" => Value::Color3(Color3::rgb8(163, 162, 165)),
        "TextColor3" => Value::Color3(Color3::rgb8(27, 42, 53)),
        "ImageColor3" => Value::Color3(Color3::rgb8(255, 255, 255)),
        _ => return None,
    })
}

fn mix(a: &Value, b: &Value, p: f32) -> Option<Value> {
    let f = |x: f32, y: f32| x + (y - x) * p;
    let u = |x: UDim, y: UDim| UDim { scale: f(x.scale, y.scale), offset: f(x.offset as f32, y.offset as f32).round() as i32 };
    Some(match (a, b) {
        (Value::Number(x), Value::Number(y)) => Value::Number(x + (y - x) * p as f64),
        (Value::UDim2(x), Value::UDim2(y)) => Value::UDim2(UDim2 { x: u(x.x, y.x), y: u(x.y, y.y) }),
        (Value::Vector2(x), Value::Vector2(y)) => Value::Vector2(Vector2 { x: f(x.x, y.x), y: f(x.y, y.y) }),
        (Value::Color3(x), Value::Color3(y)) => Value::Color3(Color3 { r: f(x.r, y.r), g: f(x.g, y.g), b: f(x.b, y.b) }),
        _ => return None,
    })
}

/// Names from `root` down to `id`.
fn path(doc: &Document, root: &NodeId, id: &NodeId) -> Option<Vec<String>> {
    let mut names = Vec::new();
    let mut cur = doc.get(id)?;
    while cur.id != *root {
        names.push(cur.name.clone());
        cur = doc.get(cur.parent.as_ref()?)?;
    }
    names.reverse();
    Some(names)
}

fn follow(doc: &Document, root: &NodeId, names: &[String]) -> Option<NodeId> {
    let mut cur = root.clone();
    for name in names {
        cur = doc.get(&cur)?.children.iter().find(|c| doc.get(c).is_some_and(|n| n.name == *name))?.clone();
    }
    Some(cur)
}

/// Objects named alike in both screens go from their old look to their new
/// one; the rest of the new screen fades in and of the old one fades out.
fn smart(doc: &Document, d: &mut Document, from: &NodeId, to: &NodeId, p: f32) {
    let mut matched = Vec::new();
    for id in subtree(doc, to) {
        let other = path(doc, to, &id).and_then(|names| follow(doc, from, &names));
        let (Some(other), Some(n)) = (other, doc.get(&id)) else {
            if id != *to {
                fade(d, &id, p);
            }
            continue;
        };
        let o = &doc.nodes[&other];
        for prop in MORPH {
            if let (Some(a), Some(b)) = (designed(o, prop), designed(n, prop)) {
                if let Some(v) = mix(&a, &b, p) {
                    set(d, &id, prop, v);
                }
            }
        }
        matched.push(other);
    }
    for id in subtree(doc, from) {
        if matched.contains(&id) {
            set(d, &id, "Visible", Value::Bool(false));
        } else if let Some(n) = d.nodes.get_mut(&id) {
            for (prop, def) in fade_props(&n.class) {
                let t = n.get(prop).and_then(Value::as_f64).unwrap_or(def);
                n.properties.insert(prop.into(), Value::Number(1.0 - (1.0 - t) * (1.0 - p) as f64));
            }
        }
    }
    // The old screen itself stays, so its unmatched parts can fade.
    set(d, from, "Visible", Value::Bool(true));
}

// ---- Luau ---------------------------------------------------------------------

/// A LocalScript that plays the prototype in Roblox.
pub struct Script {
    pub source: String,
    /// The ScreenGui it goes in.
    pub host: NodeId,
    pub warnings: Vec<String>,
}

const RUNTIME: &str = r#"local TweenService = game:GetService("TweenService")
local UserInputService = game:GetService("UserInputService")
local root = script.Parent.Parent

local function find(path)
	local o = root
	for _, name in ipairs(path) do
		o = o:WaitForChild(name)
	end
	return o
end

local FADE = { "BackgroundTransparency", "TextTransparency", "ImageTransparency", "Transparency" }
local MORPH = { "Position", "Size", "AnchorPoint", "Rotation", "BackgroundColor3", "BackgroundTransparency", "TextColor3", "TextTransparency", "ImageColor3", "ImageTransparency" }

-- Each object's values as designed, to fade and move back to.
local base = {}
local function read(o, p)
	local ok, v = pcall(function()
		return o[p]
	end)
	if ok and typeof(v) ~= "Instance" then
		return v
	end
	return nil
end
local function each(o, f)
	f(o)
	for _, d in ipairs(o:GetDescendants()) do
		f(d)
	end
end
local function remember(screen)
	each(screen, function(o)
		local b = {}
		for _, p in ipairs(MORPH) do
			b[p] = read(o, p)
		end
		b.Transparency = read(o, "Transparency")
		b.Visible = read(o, "Visible")
		base[o] = b
	end)
end
local function restore(screen)
	each(screen, function(o)
		local b = base[o]
		if b then
			for _, p in ipairs(FADE) do
				if b[p] ~= nil then
					o[p] = b[p]
				end
			end
			if b.Position ~= nil then
				o.Position = b.Position
			end
			if b.Visible ~= nil and o ~= screen then
				o.Visible = b.Visible
			end
		end
	end)
end

local function info(tr)
	return TweenInfo.new(tr.secs, Enum.EasingStyle[tr.style], Enum.EasingDirection[tr.dir])
end
local function tween(o, tr, goal)
	if next(goal) ~= nil then
		TweenService:Create(o, info(tr), goal):Play()
	end
end
-- From `a` to `b` of each object's designed opacity.
local function fade(screen, tr, a, b)
	each(screen, function(o)
		local d = base[o]
		if d then
			local goal = {}
			for _, p in ipairs(FADE) do
				if d[p] ~= nil then
					o[p] = 1 - (1 - d[p]) * a
					goal[p] = 1 - (1 - d[p]) * b
				end
			end
			tween(o, tr, goal)
		end
	end)
end
-- The designed position, `k` screens toward `edge`.
local function toward(o, edge, k)
	local size = root.AbsoluteSize
	local x, y = 0, 0
	if edge == "Left" then
		x = -size.X
	elseif edge == "Right" then
		x = size.X
	elseif edge == "Top" then
		y = -size.Y
	else
		y = size.Y
	end
	return base[o].Position + UDim2.fromOffset(x * k, y * k)
end
local function names(top, o)
	local path = {}
	while o ~= top do
		table.insert(path, 1, o.Name)
		o = o.Parent
	end
	return path
end
local function follow(top, path)
	local o = top
	for _, n in ipairs(path) do
		o = o:FindFirstChild(n)
		if not o then
			return nil
		end
	end
	return o
end
local function smart(from, to, tr)
	local matched = {}
	each(to, function(o)
		local other = follow(from, names(to, o))
		local b = base[o]
		if other and b and base[other] then
			matched[other] = true
			local goal = {}
			for _, p in ipairs(MORPH) do
				local a = read(other, p)
				if a ~= nil and b[p] ~= nil then
					o[p] = a
					goal[p] = b[p]
				end
			end
			tween(o, tr, goal)
		elseif b and o ~= to then
			local goal = {}
			for _, p in ipairs(FADE) do
				if b[p] ~= nil then
					o[p] = 1
					goal[p] = b[p]
				end
			end
			tween(o, tr, goal)
		end
	end)
	each(from, function(o)
		local b = base[o]
		if matched[o] then
			o.Visible = false
		elseif b and o ~= from then
			local goal = {}
			for _, p in ipairs(FADE) do
				if b[p] ~= nil then
					goal[p] = 1
				end
			end
			tween(o, tr, goal)
		end
	end)
end

local current, history, overlays = nil, {}, {}
local shown = {}
-- Screens that take turns; the rest stay as designed.
local managed = {}
-- Whether a screen reacts: the overlay on top, or with none open, the
-- screen shown or one that is always there.
local function can(s)
	local top = overlays[#overlays]
	if top then
		return top.screen == s
	end
	return s == current or not managed[s]
end
local function isOpen(s)
	for _, o in ipairs(overlays) do
		if o.screen == s then
			return true
		end
	end
	return false
end
local arrive

-- Hide `s` once the transition ends, unless it came back meanwhile.
local function hideLater(s, tr)
	task.delay(tr.secs, function()
		if s ~= current and not isOpen(s) then
			s.Visible = false
			restore(s)
		end
	end)
end

local function play(from, to, tr, back)
	to.Visible = true
	if tr.motion == "Instant" or tr.secs <= 0 then
		if from then
			from.Visible = false
			restore(from)
		end
		return
	end
	if tr.motion == "Dissolve" or (tr.motion == "SmartAnimate" and not from) then
		if back and from then
			fade(from, tr, 1, 0)
		else
			fade(to, tr, 0, 1)
		end
	elseif tr.motion == "SlideIn" then
		if back and from then
			tween(from, tr, { Position = toward(from, tr.edge, 1) })
		else
			to.Position = toward(to, tr.edge, 1)
			tween(to, tr, { Position = base[to].Position })
		end
	elseif tr.motion == "Push" then
		local k = back and -1 or 1
		to.Position = toward(to, tr.edge, k)
		tween(to, tr, { Position = base[to].Position })
		if from then
			tween(from, tr, { Position = toward(from, tr.edge, -k) })
		end
	elseif tr.motion == "SmartAnimate" then
		smart(from, to, tr)
	end
	if from then
		hideLater(from, tr)
	end
end

local function closeOverlay()
	local top = table.remove(overlays)
	if not top then
		return
	end
	local s, tr = top.screen, top.tr
	if tr.motion == "Instant" or tr.secs <= 0 then
		s.Visible = false
		restore(s)
	elseif tr.motion == "SlideIn" or tr.motion == "Push" then
		tween(s, tr, { Position = toward(s, tr.edge, 1) })
		hideLater(s, tr)
	else
		fade(s, tr, 1, 0)
		hideLater(s, tr)
	end
	local top = overlays[#overlays]
	arrive(top and top.screen or current)
end

local actions = {}
function actions.Navigate(to, tr)
	if to == current then
		return
	end
	while #overlays > 0 do
		local top = table.remove(overlays)
		top.screen.Visible = false
		restore(top.screen)
	end
	table.insert(history, { screen = current, tr = tr })
	local from = current
	current = to
	play(from, to, tr, false)
	arrive(to)
end
function actions.Back()
	if #overlays > 0 then
		closeOverlay()
		return
	end
	local last = table.remove(history)
	if not last then
		return
	end
	local from = current
	current = last.screen
	play(from, last.screen, last.tr, true)
	arrive(current)
end
function actions.OpenOverlay(to, tr)
	if to == current or isOpen(to) then
		return
	end
	table.insert(overlays, { screen = to, tr = tr })
	play(nil, to, tr, false)
	arrive(to)
end
function actions.CloseOverlay()
	closeOverlay()
end
function actions.Toggle(target)
	target.Visible = not target.Visible
end

-- Screens' timed interactions start again each time the screen appears.
local timed = {}
arrive = function(s)
	shown[s] = (shown[s] or 0) + 1
	local visit = shown[s]
	for _, t in ipairs(timed[s] or {}) do
		task.delay(t.secs, function()
			if shown[s] == visit and can(s) then
				t.run()
			end
		end)
	end
end

local function on(screen, run)
	return function()
		if can(screen) then
			run()
		end
	end
end
local function click(o, screen, run)
	local f = on(screen, run)
	if o:IsA("GuiButton") then
		o.Activated:Connect(f)
	else
		o.InputBegan:Connect(function(input)
			if input.UserInputType == Enum.UserInputType.MouseButton1 or input.UserInputType == Enum.UserInputType.Touch then
				f()
			end
		end)
	end
end
local keys = {}
UserInputService.InputBegan:Connect(function(input, processed)
	if processed then
		return
	end
	for _, k in ipairs(keys) do
		if input.KeyCode == Enum.KeyCode[k.key] and can(k.screen) then
			k.run()
			return
		end
	end
end)
"#;

fn lua_path(doc: &Document, id: &NodeId) -> Option<String> {
    let mut names = Vec::new();
    let mut cur = doc.get(id)?;
    loop {
        names.push(quote(&cur.name));
        match cur.parent.as_ref() {
            Some(p) => cur = doc.get(p)?,
            None => break,
        }
    }
    names.reverse();
    Some(format!("find({{ {} }})", names.join(", ")))
}

/// Siblings sharing a name make a path ambiguous in Roblox.
fn ambiguous(doc: &Document, id: &NodeId) -> bool {
    let mut cur = doc.get(id);
    while let Some(n) = cur {
        let siblings = doc.children_of(n.parent.as_ref());
        if siblings.iter().filter(|s| doc.get(s).is_some_and(|m| m.name == n.name)).count() > 1 {
            return true;
        }
        cur = n.parent.as_ref().and_then(|p| doc.get(p));
    }
    false
}

/// The prototype as a LocalScript for the ScreenGui that holds the start
/// screen. Interactions that cannot work are left out and listed.
pub fn luau(doc: &Document) -> Result<Script, String> {
    let first = start(doc).ok_or("el diseño no tiene pantallas: hijos directos de una ScreenGui")?;
    let host = doc.get(&first).and_then(|n| n.parent.clone()).ok_or("la pantalla de inicio no está en una ScreenGui")?;
    let mut warnings = problems(doc);
    let mut refs: Vec<NodeId> = screens(doc);
    let mut body = String::new();
    let index_of = |refs: &mut Vec<NodeId>, id: &NodeId| match refs.iter().position(|r| r == id) {
        Some(i) => i + 1,
        None => {
            refs.push(id.clone());
            refs.len()
        }
    };
    for i in &doc.design.interactions {
        let Some(screen) = screen_of(doc, &i.node) else { continue };
        let all = screens(doc);
        let action = match &i.action {
            Action::Navigate { to } if all.contains(to) => format!("actions.Navigate(ref[{}], tr)", index_of(&mut refs, to)),
            Action::OpenOverlay { to } if all.contains(to) => format!("actions.OpenOverlay(ref[{}], tr)", index_of(&mut refs, to)),
            Action::Toggle { target } if doc.get(target).is_some() => format!("actions.Toggle(ref[{}])", index_of(&mut refs, target)),
            Action::Back => "actions.Back()".into(),
            Action::CloseOverlay => "actions.CloseOverlay()".into(),
            _ => continue,
        };
        for id in [&i.node, &screen] {
            if ambiguous(doc, id) {
                let w = format!("{}: hay objetos hermanos con el mismo nombre; en Roblox se encontrará el primero", doc.nodes[id].name);
                if !warnings.contains(&w) {
                    warnings.push(w);
                }
            }
        }
        let t = i.transition;
        let (style, dir) = roblox_easing(t.easing);
        let (motion, edge) = match t.motion {
            Motion::Instant => ("Instant", None),
            Motion::Dissolve => ("Dissolve", None),
            Motion::SmartAnimate => ("SmartAnimate", None),
            Motion::SlideIn { from } => ("SlideIn", Some(from)),
            Motion::Push { from } => ("Push", Some(from)),
        };
        let edge = edge.map(|e| format!(", edge = \"{e:?}\"")).unwrap_or_default();
        let node = index_of(&mut refs, &i.node);
        let scr = index_of(&mut refs, &screen);
        let _ = writeln!(body, "do\n\tlocal tr = {{ motion = \"{motion}\", secs = {}, style = \"{style}\", dir = \"{dir}\"{edge} }}", t.secs.max(0.0));
        let _ = writeln!(body, "\tlocal function run()\n\t\t{action}\n\tend");
        match &i.trigger {
            Trigger::Click => {
                let _ = writeln!(body, "\tclick(ref[{node}], ref[{scr}], run)");
            }
            Trigger::PointerEnter => {
                let _ = writeln!(body, "\tref[{node}].MouseEnter:Connect(on(ref[{scr}], run))");
            }
            Trigger::PointerLeave => {
                let _ = writeln!(body, "\tref[{node}].MouseLeave:Connect(on(ref[{scr}], run))");
            }
            Trigger::AfterDelay { secs } => {
                let _ = writeln!(body, "\ttimed[ref[{scr}]] = timed[ref[{scr}]] or {{}}\n\ttable.insert(timed[ref[{scr}]], {{ secs = {}, run = run }})", secs.max(0.0));
            }
            Trigger::Key { key } => {
                let Some(code) = key_code(key) else {
                    body.push_str("end\n");
                    continue;
                };
                let _ = writeln!(body, "\ttable.insert(keys, {{ key = \"{code}\", screen = ref[{scr}], run = run }})");
            }
        }
        body.push_str("end\n");
    }
    let mut src = format!("-- Generado por Creativity: prototipo de «{}». Se reescribe en cada exportación.\n-- LocalScript dentro de la ScreenGui «{}».\n", doc.name.replace('\n', " "), doc.nodes[&host].name.replace('\n', " "));
    src.push_str(RUNTIME);
    src.push_str("\nlocal ref = {\n");
    for r in &refs {
        match lua_path(doc, r) {
            Some(p) => {
                let _ = writeln!(src, "\t{p},");
            }
            None => src.push_str("\tnil,\n"),
        }
    }
    src.push_str("}\n");
    let count = screens(doc).len();
    let _ = writeln!(src, "for i = 1, {count} do\n\tremember(ref[i])\nend");
    src.push_str(&body);
    let all = screens(doc);
    let s = all.iter().position(|s| *s == first).map(|i| i + 1).unwrap_or(1);
    let turns = managed(doc);
    let _ = writeln!(src, "current = ref[{s}]");
    for (i, id) in all.iter().enumerate() {
        if turns.contains(id) {
            let _ = writeln!(src, "managed[ref[{n}]] = true\nref[{n}].Visible = ref[{n}] == current", n = i + 1);
        } else {
            let _ = writeln!(src, "arrive(ref[{}])", i + 1);
        }
    }
    src.push_str("arrive(current)\n");
    Ok(Script { source: src, host, warnings })
}

#[cfg(test)]
mod tests {
    use super::*;
    use creativity_core::ProjectId;
    use creativity_document::Node;

    fn pos(x: i32, y: i32) -> Value {
        Value::UDim2(UDim2::from_offset(x, y))
    }

    /// A menu, a game screen and a settings overlay, with ids by name.
    fn game() -> (Document, impl Fn(&Document, &str) -> NodeId) {
        let mut d = Document::new_ui(ProjectId::new(), "Juego");
        let hud = Node::new("ScreenGui", "HUD");
        let h = hud.id.clone();
        d.insert(hud, None, None).unwrap();
        let add = |d: &mut Document, n: Node, parent: &NodeId| {
            let id = n.id.clone();
            d.insert(n, Some(parent.clone()), None).unwrap();
            id
        };
        let full = Value::UDim2(UDim2 { x: UDim { scale: 1.0, offset: 0 }, y: UDim { scale: 1.0, offset: 0 } });
        let menu = add(&mut d, Node::new("Frame", "Menu").prop("Size", full.clone()), &h);
        add(&mut d, Node::new("TextButton", "Jugar").prop("Position", pos(100, 100)), &menu);
        add(&mut d, Node::new("TextButton", "Opciones").prop("Position", pos(100, 200)), &menu);
        add(&mut d, Node::new("Frame", "Tarjeta").prop("Position", pos(0, 0)).prop("BackgroundColor3", Value::Color3(Color3::rgb8(255, 0, 0))), &menu);
        let juego = add(&mut d, Node::new("Frame", "Juego").prop("Size", full.clone()).prop("Visible", Value::Bool(false)), &h);
        add(&mut d, Node::new("TextButton", "Pausa"), &juego);
        add(&mut d, Node::new("Frame", "Tarjeta").prop("Position", pos(800, 400)).prop("BackgroundColor3", Value::Color3(Color3::rgb8(0, 0, 255))), &juego);
        let ajustes = add(&mut d, Node::new("Frame", "Ajustes").prop("Visible", Value::Bool(false)), &h);
        add(&mut d, Node::new("TextButton", "Cerrar"), &ajustes);
        // Always there, over every screen.
        let vida = add(&mut d, Node::new("Frame", "Vida"), &h);
        add(&mut d, Node::new("TextButton", "Tienda"), &vida);
        let id = |d: &Document, name: &str| d.nodes.values().find(|n| n.name == name).unwrap().id.clone();
        let tr = |motion, secs| Transition { motion, secs, easing: Easing::Linear };
        let list = vec![
            Interaction { node: id(&d, "Jugar"), trigger: Trigger::Click, action: Action::Navigate { to: juego.clone() }, transition: tr(Motion::Push { from: Edge::Right }, 1.0) },
            Interaction { node: id(&d, "Pausa"), trigger: Trigger::Key { key: "Escape".into() }, action: Action::Back, transition: Transition::default() },
            Interaction { node: id(&d, "Opciones"), trigger: Trigger::Click, action: Action::OpenOverlay { to: ajustes.clone() }, transition: tr(Motion::Dissolve, 1.0) },
            Interaction { node: id(&d, "Cerrar"), trigger: Trigger::Click, action: Action::CloseOverlay, transition: Transition::default() },
            Interaction { node: id(&d, "Tienda"), trigger: Trigger::Click, action: Action::OpenOverlay { to: ajustes.clone() }, transition: tr(Motion::Instant, 0.0) },
        ];
        for i in list {
            add_and_apply(&mut d, i);
        }
        (d, id)
    }

    fn add_and_apply(d: &mut Document, i: Interaction) {
        add(d, i).apply(d).unwrap();
    }

    fn x(d: &Document, id: &NodeId) -> i32 {
        d.nodes[id].get("Position").and_then(Value::as_udim2).map(|p| p.x.offset).unwrap_or(0)
    }

    fn shown(d: &Document, id: &NodeId) -> bool {
        visible(d, id)
    }

    #[test]
    fn a_click_pushes_the_next_screen_in_and_escape_brings_the_menu_back() {
        let (d, id) = game();
        let (menu, juego) = (id(&d, "Menu"), id(&d, "Juego"));
        let size = (1920.0, 1080.0);
        let mut p = Player::new(&d).unwrap();
        assert_eq!(p.screen, menu, "starts on the screen that is shown");
        assert!(!p.click(&d, Some(&id(&d, "Pausa"))), "objects of other screens do nothing");
        assert!(p.click(&d, Some(&id(&d, "Jugar"))));
        p.tick(&d, 0.5);
        let mid = p.view(&d, size);
        assert!(shown(&mid, &menu) && shown(&mid, &juego), "both screens during the push");
        assert!(x(&mid, &juego) > 0 && x(&mid, &juego) < 1920 && x(&mid, &menu) < 0, "the new one comes from the right and pushes the menu left");
        p.tick(&d, 0.6);
        let end = p.view(&d, size);
        assert!(!shown(&end, &menu) && shown(&end, &juego) && x(&end, &juego) == 0);
        assert!(shown(&end, &id(&d, "Vida")), "what is always there stays");
        assert!(p.click(&d, Some(&id(&d, "Tienda"))), "and reacts on any screen");
        assert!(p.overlays().len() == 1 && p.back() && p.overlays().is_empty(), "going back closes the overlay first");
        assert!(p.key(&d, "Escape"));
        p.tick(&d, 0.15);
        let back = p.view(&d, size);
        assert!(shown(&back, &juego) && shown(&back, &menu), "going back plays the dissolve over the menu");
        p.tick(&d, 1.0);
        assert_eq!(p.screen, menu);
        assert!(!p.can_go_back());
    }

    #[test]
    fn an_overlay_fades_in_blocks_the_screen_below_and_closes() {
        let (d, id) = game();
        let (ajustes, cerrar) = (id(&d, "Ajustes"), id(&d, "Cerrar"));
        let mut p = Player::new(&d).unwrap();
        assert!(p.click(&d, Some(&id(&d, "Opciones"))));
        p.tick(&d, 0.5);
        let mid = p.view(&d, (1920.0, 1080.0));
        let t = mid.nodes[&cerrar].get("TextTransparency").and_then(Value::as_f64).unwrap();
        assert!(t > 0.1 && t < 0.9, "half faded: {t}");
        assert!(shown(&mid, &ajustes) && shown(&mid, &id(&d, "Menu")), "the menu stays below");
        p.tick(&d, 0.6);
        assert!(!p.click(&d, Some(&id(&d, "Jugar"))), "the screen below does not react while the overlay is open");
        assert!(p.click(&d, Some(&cerrar)));
        p.tick(&d, 1.0);
        assert!(p.overlays().is_empty() && !shown(&p.view(&d, (1920.0, 1080.0)), &ajustes));
    }

    #[test]
    fn smart_animate_moves_the_same_object_and_a_delay_goes_on_by_itself() {
        let (mut d, id) = game();
        let (menu, juego) = (id(&d, "Menu"), id(&d, "Juego"));
        let cards: Vec<NodeId> = d.nodes.values().filter(|n| n.name == "Tarjeta").map(|n| n.id.clone()).collect();
        let (old, new) = if screen_of(&d, &cards[0]) == Some(menu.clone()) { (cards[0].clone(), cards[1].clone()) } else { (cards[1].clone(), cards[0].clone()) };
        add_and_apply(&mut d, Interaction { node: old.clone(), trigger: Trigger::Click, action: Action::Navigate { to: juego.clone() }, transition: Transition { motion: Motion::SmartAnimate, secs: 1.0, easing: Easing::EaseInOut } });
        add_and_apply(&mut d, Interaction { node: juego.clone(), trigger: Trigger::AfterDelay { secs: 3.0 }, action: Action::Navigate { to: menu.clone() }, transition: Transition { motion: Motion::Instant, secs: 0.0, easing: Easing::Linear } });
        let mut p = Player::new(&d).unwrap();
        assert!(p.click(&d, Some(&old)));
        p.tick(&d, 0.5);
        let mid = p.view(&d, (1920.0, 1080.0));
        assert!(x(&mid, &new) > 0 && x(&mid, &new) < 800, "the card is on its way: {}", x(&mid, &new));
        let c = mid.nodes[&new].get("BackgroundColor3").and_then(Value::as_color3).unwrap();
        assert!(c.r > 0.1 && c.b > 0.1, "and changing colour");
        assert!(!shown(&mid, &old), "the old card hands over to the new one");
        p.tick(&d, 0.6);
        assert!(p.tick(&d, 2.0), "waiting for the timed interaction");
        assert_eq!(p.screen, juego);
        p.tick(&d, 1.5);
        assert_eq!(p.screen, menu, "three seconds later it goes back by itself");
    }

    #[test]
    fn broken_references_are_reported_and_keys_map_to_roblox() {
        let (mut d, id) = game();
        let ajustes = id(&d, "Ajustes");
        d.nodes.remove(&ajustes);
        assert!(problems(&d).iter().any(|p| p.contains("ya no es una pantalla")));
        assert_eq!(key_code("Enter").as_deref(), Some("Return"));
        assert_eq!(key_code("7").as_deref(), Some("Seven"));
        assert_eq!(key_code("q").as_deref(), Some("Q"));
        assert!(key_code("Ñ").is_none());
        for e in Easing::ALL {
            assert!(ease(e, 0.0).abs() < 1e-4 && (ease(e, 1.0) - 1.0).abs() < 1e-4, "{e:?} starts at 0 and ends at 1");
        }
        assert!(ease(Easing::Back, 0.8) > 1.0, "back overshoots");
    }

    /// Just enough of Roblox for the generated script: instances, signals,
    /// tweens that land at once and a clock for task.delay.
    const ROBLOX: &str = r#"
UDim2 = {}
UDim2.__index = UDim2
UDim2.new = function(xs, xo, ys, yo) return setmetatable({ xs = xs, xo = xo, ys = ys, yo = yo }, UDim2) end
UDim2.fromOffset = function(x, y) return UDim2.new(0, x, 0, y) end
UDim2.__add = function(a, b) return UDim2.new(a.xs + b.xs, a.xo + b.xo, a.ys + b.ys, a.yo + b.yo) end
UDim2.__eq = function(a, b) return a.xs == b.xs and a.xo == b.xo and a.ys == b.ys and a.yo == b.yo end
local function signal()
	local s = { fns = {} }
	function s:Connect(f) table.insert(self.fns, f) return {} end
	function s:Fire(...) for _, f in ipairs(self.fns) do f(...) end end
	return s
end
local methods = {}
function methods:FindFirstChild(n) for _, k in ipairs(self._kids) do if k.Name == n then return k end end return nil end
function methods:WaitForChild(n) return self:FindFirstChild(n) or error("no child " .. n) end
function methods:GetDescendants()
	local out = {}
	local function walk(o) for _, k in ipairs(o._kids) do table.insert(out, k) walk(k) end end
	walk(self)
	return out
end
function methods:IsA(c)
	if c == "GuiButton" then return self.ClassName == "TextButton" or self.ClassName == "ImageButton" end
	return self.ClassName == c
end
local meta = {
	__index = function(o, k)
		if methods[k] then return methods[k] end
		local v = rawget(o, "_props")[k]
		if v == nil then error("no property " .. tostring(k)) end
		return v
	end,
	__newindex = function(o, k, v) rawget(o, "_props")[k] = v end,
}
I = {}
function new(class, name, props, parent)
	local o = setmetatable({ ClassName = class, Name = name, Parent = parent, _kids = {}, _props = props,
		Activated = signal(), MouseEnter = signal(), MouseLeave = signal(), InputBegan = signal() }, meta)
	if parent then table.insert(parent._kids, o) end
	I[name] = o
	return o
end
local now, pending = 0, {}
task = { delay = function(t, f) table.insert(pending, { at = now + t, f = f }) end }
function advance(dt)
	now = now + dt
	local again = true
	while again do
		again = false
		for i, p in ipairs(pending) do
			if p.at <= now then table.remove(pending, i) p.f() again = true break end
		end
	end
end
Enum = setmetatable({}, { __index = function(_, e) return setmetatable({}, { __index = function(_, item) return e .. "." .. item end }) end })
TweenInfo = { new = function(...) return { ... } end }
local services = {
	TweenService = { Create = function(_, o, _, goal) return { Play = function() for k, v in pairs(goal) do o[k] = v end end } end },
	UserInputService = { InputBegan = signal() },
}
game = { GetService = function(_, n) return services[n] end }
UIS = services.UserInputService
"#;

    fn lua_tree(d: &Document, host: &NodeId) -> String {
        let mut s = String::from("local player = new(\"PlayerGui\", \"PlayerGui\", { AbsoluteSize = { X = 1920, Y = 1080 } }, nil)\nlocal v = {}\n");
        let mut stack: Vec<(NodeId, String)> = d.roots.iter().map(|r| (r.clone(), "player".to_string())).collect();
        let mut n = 0;
        while let Some((id, parent)) = stack.pop() {
            let node = &d.nodes[&id];
            n += 1;
            let p = node.get("Position").and_then(Value::as_udim2).unwrap_or(UDim2::from_offset(0, 0));
            let mut props = format!("Visible = {}, Position = UDim2.new({}, {}, {}, {})", visible(d, &id), p.x.scale, p.x.offset, p.y.scale, p.y.offset);
            if creativity_roblox::is_gui_object(&node.class) {
                props.push_str(", BackgroundTransparency = 0, Size = UDim2.new(0, 100, 0, 100)");
            }
            if node.class.starts_with("Text") {
                props.push_str(", TextTransparency = 0");
            }
            let _ = writeln!(s, "v[{n}] = new({}, {}, {{ {props} }}, {parent})", quote(&node.class), quote(&node.name));
            if id == *host {
                let _ = writeln!(s, "script = {{ Parent = v[{n}] }}");
            }
            for c in node.children.iter().rev() {
                stack.push((c.clone(), format!("v[{n}]")));
            }
        }
        s
    }

    #[test]
    fn the_luau_script_plays_the_same_prototype_in_a_simulated_roblox() {
        let (mut d, id) = game();
        let (menu, juego) = (id(&d, "Menu"), id(&d, "Juego"));
        let card = d.nodes.values().find(|n| n.name == "Tarjeta" && screen_of(&d, &n.id) == Some(menu.clone())).unwrap().id.clone();
        add_and_apply(&mut d, Interaction { node: card, trigger: Trigger::Click, action: Action::Navigate { to: juego }, transition: Transition { motion: Motion::SmartAnimate, secs: 0.5, easing: Easing::Back } });
        let script = luau(&d).unwrap();
        assert!(script.warnings.is_empty(), "{:?}", script.warnings);
        let lua = mlua::Lua::new();
        lua.load(ROBLOX).exec().unwrap();
        lua.load(lua_tree(&d, &script.host)).exec().unwrap();
        lua.load(&script.source).exec().unwrap_or_else(|e| panic!("{e}\n{}", script.source));
        let check = |code: &str| lua.load(code).exec().unwrap_or_else(|e| panic!("{e}\n{code}"));
        check("assert(I.Menu.Visible and not I.Juego.Visible and not I.Ajustes.Visible, 'starts on the menu')");
        check("I.Jugar.Activated:Fire() advance(1.1)");
        check("assert(I.Juego.Visible and not I.Menu.Visible and I.Vida.Visible, 'the click went to the game; the health bar stays')");
        check("I.Tienda.Activated:Fire() assert(I.Ajustes.Visible, 'always-there buttons react') I.Cerrar.Activated:Fire() advance(1)");
        check("assert(not I.Ajustes.Visible and I.Juego.Visible, 'closed again')");
        check("assert(I.Juego.Position == UDim2.new(0, 0, 0, 0) and I.Menu.Position == UDim2.new(0, 0, 0, 0), 'positions come back to the design')");
        check("UIS.InputBegan:Fire({ KeyCode = 'KeyCode.Escape', UserInputType = 'UserInputType.Keyboard' }, true) advance(1)");
        check("assert(I.Juego.Visible, 'a key the game already used is ignored')");
        check("UIS.InputBegan:Fire({ KeyCode = 'KeyCode.Escape', UserInputType = 'UserInputType.Keyboard' }, false) advance(1)");
        check("assert(I.Menu.Visible and not I.Juego.Visible, 'Escape went back')");
        check("I.Opciones.Activated:Fire() advance(1.1)");
        check("assert(I.Ajustes.Visible and I.Menu.Visible and I.Cerrar.TextTransparency == 0, 'the overlay opened over the menu, fully shown')");
        check("I.Jugar.Activated:Fire() advance(1.1)");
        check("assert(not I.Juego.Visible, 'the menu below does not react')");
        check("I.Cerrar.Activated:Fire() advance(1)");
        check("assert(not I.Ajustes.Visible and I.Menu.Visible, 'closed')");
        // A frame is not a button: its click comes through InputBegan.
        check("I.Menu:FindFirstChild('Tarjeta').InputBegan:Fire({ UserInputType = 'UserInputType.MouseButton1' }) advance(1)");
        check("assert(I.Juego.Visible and not I.Menu.Visible, 'smart animate went to the game')");
        check("assert(I.Juego:FindFirstChild('Tarjeta').Position == UDim2.new(0, 800, 0, 400), 'the card ends where it was designed')");
        check("assert(I.Menu:FindFirstChild('Tarjeta').Visible, 'and the menu card is shown again for next time')");
    }
}
