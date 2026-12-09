//! Responsive rehearsal: lay the document out on every screen, in every
//! simulated state and with longer text, and report what breaks.

use crate::layout::{layout, R};
use crate::ops::scenario_view;
use creativity_core::{Color3, NodeId, Value};
use creativity_document::{Document, Node};
use serde::Serialize;
use std::collections::BTreeMap;

pub const SCREENS: &[(&str, f32, f32)] =
    &[("PC 1920×1080", 1920.0, 1080.0), ("PC 1366×768", 1366.0, 768.0), ("Tablet 1024×768", 1024.0, 768.0), ("Teléfono horizontal 844×390", 844.0, 390.0), ("Teléfono vertical 390×844", 390.0, 844.0)];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    OffScreen,
    TextOverflow,
    Contrast,
    ButtonsOverlap,
    TouchTarget,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::OffScreen => "Fuera de pantalla",
            Kind::TextOverflow => "Texto cortado",
            Kind::Contrast => "Poco contraste",
            Kind::ButtonsOverlap => "Botones superpuestos",
            Kind::TouchTarget => "Botón pequeño para el dedo",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Finding {
    pub kind: Kind,
    pub node: NodeId,
    pub name: String,
    pub detail: String,
    /// Where it happens: screen, state and language.
    pub cases: Vec<String>,
}

/// Accented and about 40 % longer, like a German or Portuguese translation.
pub fn pseudo(text: &str) -> String {
    let mut s: String = text
        .chars()
        .map(|c| match c {
            'a' => 'á',
            'e' => 'é',
            'i' => 'í',
            'o' => 'ö',
            'u' => 'ü',
            'n' => 'ñ',
            c => c,
        })
        .collect();
    if text.chars().any(char::is_alphabetic) {
        s.push_str(&"~".repeat((text.chars().count() * 2).div_ceil(5)));
    }
    s
}

pub fn pseudo_view(doc: &Document) -> Document {
    let mut d = doc.clone();
    for n in d.nodes.values_mut() {
        if let Some(Value::String(t)) = n.properties.get_mut("Text") {
            *t = pseudo(t);
        }
    }
    d
}

fn num(n: &Node, p: &str, d: f64) -> f64 {
    n.get(p).and_then(Value::as_f64).unwrap_or(d)
}

fn flag(n: &Node, p: &str, d: bool) -> bool {
    n.get(p).and_then(Value::as_bool).unwrap_or(d)
}

fn luminance(c: Color3) -> f32 {
    let f = |v: f32| {
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
}

pub fn contrast(a: Color3, b: Color3) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Solid colour behind a node, if it is known.
// ponytail: looks at ancestors only; a sibling drawn underneath is not seen.
fn backdrop(doc: &Document, id: &NodeId) -> Option<Color3> {
    let mut cur = Some(id.clone());
    while let Some(c) = cur {
        let n = doc.get(&c)?;
        if n.class.starts_with("Image") {
            return None;
        }
        if creativity_roblox::is_gui_object(&n.class) {
            let t = num(n, "BackgroundTransparency", 0.0);
            if t < 0.3 {
                return Some(n.get("BackgroundColor3").and_then(Value::as_color3).unwrap_or(Color3::rgb8(163, 162, 165)));
            }
            if t < 0.95 {
                return None; // blends with the game world
            }
        }
        cur = n.parent.clone();
    }
    None
}

fn visible(doc: &Document, id: &NodeId) -> bool {
    let mut cur = Some(id.clone());
    while let Some(c) = cur {
        let Some(n) = doc.get(&c) else { return false };
        if !flag(n, "Visible", true) || !flag(n, "Enabled", true) {
            return false;
        }
        cur = n.parent.clone();
    }
    true
}

/// Estimated width of a line.
// ponytail: average glyph width instead of Roblox font metrics; errs a few
// percent either way. Use real metrics if it gives false alarms.
fn line_width(text: &str, size: f32, bold: bool) -> f32 {
    text.chars().count() as f32 * size * if bold { 0.55 } else { 0.5 }
}

fn text_problem(n: &Node, r: R) -> Option<String> {
    let text = n.get("Text").and_then(Value::as_str).unwrap_or("Label");
    if text.is_empty() || r.w <= 0.0 || num(n, "TextTransparency", 0.0) >= 1.0 {
        return None;
    }
    let bold = matches!(n.get("Font"), Some(Value::Enum { item, .. }) if item.contains("Bold") || item.contains("Black"));
    let size = num(n, "TextSize", 14.0) as f32;
    if flag(n, "TextScaled", false) {
        let longest = text.lines().map(|l| line_width(l, 1.0, bold)).fold(0.01, f32::max);
        let fit = (r.w / longest).min(r.h / text.lines().count() as f32);
        return (fit < 9.0).then(|| format!("el texto escalado queda en unos {fit:.0} px"));
    }
    let wrapped = flag(n, "TextWrapped", false);
    let mut lines = 0.0;
    for l in text.lines() {
        let w = line_width(l, size, bold);
        if wrapped {
            lines += (w / r.w).ceil().max(1.0);
        } else {
            lines += 1.0;
            if w > r.w + 1.0 {
                return Some(format!("necesita unos {w:.0} px y tiene {:.0}", r.w));
            }
        }
    }
    let h = lines * size;
    (h > r.h + 1.0).then(|| format!("necesita unos {h:.0} px de alto y tiene {:.0}", r.h))
}

/// Check one laid-out document.
fn check(doc: &Document, w: f32, h: f32, add: &mut dyn FnMut(Kind, &NodeId, String)) {
    let placed = layout(doc, R { x: 0.0, y: 0.0, w, h });
    let touch = w.min(h) < 600.0;
    let mut buttons: Vec<(&NodeId, R)> = Vec::new();
    for (id, p) in &placed {
        let n = &doc.nodes[id];
        if !visible(doc, id) {
            continue;
        }
        let r = p.rect;
        // Clipped or off-screen children of an off-screen parent are one problem.
        let parent_out = n.parent.as_ref().and_then(|p| placed.get(p)).is_some_and(|p| out_by(p.rect, w, h) > 1.0);
        let out = out_by(r, w, h);
        if out > 1.0 && !parent_out && r.w > 0.0 && r.h > 0.0 {
            add(Kind::OffScreen, id, format!("sobresale {out:.0} px"));
        }
        if n.class.starts_with("Text") {
            if let Some(d) = text_problem(n, r) {
                add(Kind::TextOverflow, id, d);
            }
            let fg = n.get("TextColor3").and_then(Value::as_color3).unwrap_or(Color3::rgb8(27, 42, 53));
            if let Some(bg) = backdrop(doc, id).filter(|_| num(n, "TextTransparency", 0.0) < 1.0 && n.get("Text").and_then(Value::as_str) != Some("")) {
                let (c, min) = (contrast(fg, bg), if num(n, "TextSize", 14.0) >= 24.0 { 3.0 } else { 4.5 });
                if c < min {
                    add(Kind::Contrast, id, format!("{c:.1}:1, mínimo {min}:1"));
                }
            }
        }
        if n.class.ends_with("Button") {
            if touch && (r.w < 44.0 || r.h < 44.0) {
                add(Kind::TouchTarget, id, format!("{:.0}×{:.0} px, mínimo 44×44", r.w, r.h));
            }
            buttons.push((id, r));
        }
    }
    buttons.sort_by(|a, b| a.0.cmp(b.0));
    for (i, (a, ra)) in buttons.iter().enumerate() {
        for (b, rb) in &buttons[i + 1..] {
            let x = (ra.x + ra.w).min(rb.x + rb.w) - ra.x.max(rb.x);
            let y = (ra.y + ra.h).min(rb.y + rb.h) - ra.y.max(rb.y);
            if x > 1.0 && y > 1.0 && !doc.is_ancestor(a, b) && !doc.is_ancestor(b, a) {
                add(Kind::ButtonsOverlap, a, format!("con «{}»", doc.nodes[*b].name));
            }
        }
    }
}

fn out_by(r: R, w: f32, h: f32) -> f32 {
    (-r.x).max(-r.y).max(r.x + r.w - w).max(r.y + r.h - h)
}

/// Every screen × (as designed, each state) × (original text, long text).
pub fn rehearse(doc: &Document) -> Vec<Finding> {
    let mut found: BTreeMap<(Kind, NodeId), Finding> = BTreeMap::new();
    let states = std::iter::once(None).chain(doc.design.scenarios.iter().map(|s| Some(s.name.as_str())));
    for state in states {
        let base = state.map_or_else(|| doc.clone(), |s| scenario_view(doc, s));
        for long in [false, true] {
            let view = if long { pseudo_view(&base) } else { base.clone() };
            for (screen, w, h) in SCREENS {
                let mut case = screen.to_string();
                if let Some(s) = state {
                    case.push_str(&format!(", {s}"));
                }
                if long {
                    case.push_str(", texto largo");
                }
                check(&view, *w, *h, &mut |kind, id, detail| {
                    let f = found.entry((kind, id.clone())).or_insert_with(|| Finding { kind, node: id.clone(), name: view.nodes[id].name.clone(), detail, cases: vec![] });
                    if !f.cases.contains(&case) {
                        f.cases.push(case.clone());
                    }
                });
            }
        }
    }
    found.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use creativity_core::{ProjectId, UDim2};

    fn doc(nodes: Vec<Node>) -> Document {
        let mut d = Document::new_ui(ProjectId::new(), "t");
        let g = Node::new("ScreenGui", "G");
        let gid = g.id.clone();
        d.insert(g, None, None).unwrap();
        for n in nodes {
            d.insert(n, Some(gid.clone()), None).unwrap();
        }
        d
    }
    fn at(class: &str, name: &str, x: i32, y: i32, w: i32, h: i32) -> Node {
        Node::new(class, name).prop("Position", Value::UDim2(UDim2::from_offset(x, y))).prop("Size", Value::UDim2(UDim2::from_offset(w, h)))
    }

    #[test]
    fn finds_each_kind_once_and_lists_its_cases() {
        let d = doc(vec![
            at("Frame", "Wide", 0, 0, 900, 10),
            at("TextLabel", "Ok largo", 0, 40, 60, 30).prop("Text", Value::String("Comprar".into())).prop("TextColor3", Value::Color3(Color3::rgb8(0, 0, 0))),
            at("TextButton", "A", 0, 100, 100, 50).prop("Text", Value::String("".into())),
            at("TextButton", "B", 90, 100, 100, 30).prop("Text", Value::String("x".into())).prop("TextColor3", Value::Color3(Color3::rgb8(160, 160, 160))),
        ]);
        let f = rehearse(&d);
        let get = |k: Kind, n: &str| f.iter().find(|f| f.kind == k && f.name == n);
        assert_eq!(get(Kind::OffScreen, "Wide").unwrap().cases.len(), 4, "two phones, two languages: {f:?}");
        let t = get(Kind::TextOverflow, "Ok largo").unwrap();
        assert!(t.cases.iter().all(|c| c.ends_with("texto largo")), "{t:?}");
        assert!(get(Kind::Contrast, "B").is_some() && get(Kind::Contrast, "A").is_none() && get(Kind::Contrast, "Ok largo").is_none());
        assert!(get(Kind::TouchTarget, "B").is_some() && get(Kind::TouchTarget, "A").is_none());
        assert_eq!(f.iter().filter(|f| f.kind == Kind::ButtonsOverlap).count(), 1);
    }

    #[test]
    fn states_are_rehearsed_too() {
        let mut d = doc(vec![at("TextLabel", "L", 0, 0, 100, 30).prop("Text", Value::String("ok".into())).prop("TextColor3", Value::Color3(Color3::rgb8(0, 0, 0)))]);
        assert!(rehearse(&d).is_empty());
        let id = d.find_by_name("L").unwrap().id.clone();
        d.design
            .scenarios
            .push(creativity_document::Scenario { name: "Lleno".into(), overrides: vec![creativity_document::Override { node: id, property: "Text".into(), value: Value::String("un texto muy largo".into()) }] });
        assert!(rehearse(&d).iter().all(|f| f.kind == Kind::TextOverflow && f.cases.iter().all(|c| c.contains("Lleno"))));
        assert!(!rehearse(&d).is_empty());
    }
}
