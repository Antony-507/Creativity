//! Edited HTML/CSS or TSX -> commands on the document.
//!
//! Only declarations that differ from what the exporter would write now are
//! read, so untouched code never changes the document. The result is checked
//! by applying it to a copy and importing again (plan §5.4, rule 5).

use crate::markup::{self, Attr, El};
use crate::style::{self, kebab, norm, parse_color, parse_px, parse_udim, Decls, Layout, MODIFIERS};
use creativity_commands::Command;
use creativity_core::{NodeId, UDim, UDim2, Value, Vector2};
use creativity_document::{Document, Node};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Change {
    pub node: NodeId,
    pub name: String,
    pub property: String,
    pub from: Option<Value>,
    pub to: Option<Value>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Import {
    /// One undoable group, or `None` when nothing changed.
    pub command: Option<Command>,
    pub changes: Vec<Change>,
    /// What the code says but the document cannot take, in Spanish.
    pub unreflected: Vec<String>,
    /// Re-importing the same code after applying `command` gives no changes.
    pub verified: bool,
}

#[derive(Clone, Debug)]
struct Found {
    id: NodeId,
    parent: Option<NodeId>,
    decls: Decls,
    text: String,
    name: Option<String>,
}

const UI_TAGS: &[&str] = &["div", "span", "button", "img", "p", "input", "a", "label", "section", "h1", "h2", "h3"];

fn collect(el: &El, parent: Option<&NodeId>, styles: &dyn Fn(&El, &NodeId) -> Decls, out: &mut Vec<Found>, notes: &mut Vec<String>) {
    let id = el.attr_str("data-creativity-id").map(NodeId::from_raw);
    match &id {
        Some(id) => out.push(Found { id: id.clone(), parent: parent.cloned(), decls: styles(el, id), text: el.text.clone(), name: el.attr_str("data-creativity-name").map(str::to_string) }),
        None if parent.is_some() && UI_TAGS.contains(&el.tag.to_ascii_lowercase().as_str()) => {
            notes.push(format!("elemento <{}> nuevo sin data-creativity-id: no se crea; añádelo desde el editor", el.tag));
        }
        None => {}
    }
    let next = id.as_ref().or(parent);
    for c in &el.children {
        collect(c, next, styles, out, notes);
    }
}

fn css_rules(css: &str) -> BTreeMap<NodeId, Decls> {
    let mut out: BTreeMap<NodeId, Decls> = BTreeMap::new();
    let mut s = String::new();
    let mut rest = css;
    while let Some(i) = rest.find("/*") {
        s.push_str(&rest[..i]);
        rest = rest[i..].find("*/").map(|e| &rest[i + e + 2..]).unwrap_or("");
    }
    s.push_str(rest);
    for rule in s.split('}') {
        let Some((sel, body)) = rule.split_once('{') else { continue };
        for one in sel.split(',') {
            let one = one.trim();
            let Some(start) = one.find("data-creativity-id") else { continue };
            let v = one[start..].split_once('=').map(|x| x.1).unwrap_or("");
            let v = v.trim().trim_end_matches(']').trim().trim_matches(['"', '\'']);
            let e = out.entry(NodeId::from_raw(v)).or_default();
            for (k, val) in style::parse_decls(body) {
                e.retain(|(o, _)| *o != k);
                e.push((k, val));
            }
        }
    }
    out
}

/// HTML plus its stylesheet (may be empty; `<style>` blocks and inline
/// `style` attributes are read too, the inline ones last).
pub fn import_html(doc: &Document, html: &str, css: &str) -> Result<Import, String> {
    let roots = markup::parse(html, false)?;
    let mut sheet = css.to_string();
    fn styles_in(el: &El, out: &mut String) {
        if el.tag == "style" {
            out.push_str(&el.text);
        }
        el.children.iter().for_each(|c| styles_in(c, out));
    }
    roots.iter().for_each(|r| styles_in(r, &mut sheet));
    let rules = css_rules(&sheet);
    let styles = |el: &El, id: &NodeId| {
        let mut d = rules.get(id).cloned().unwrap_or_default();
        if let Some(inline) = el.attr_str("style") {
            for (k, v) in style::parse_decls(inline) {
                d.retain(|(o, _)| *o != k);
                d.push((k, v));
            }
        }
        d
    };
    let (mut found, mut notes) = (Vec::new(), Vec::new());
    roots.iter().for_each(|r| collect(r, None, &styles, &mut found, &mut notes));
    Ok(diff(doc, &found, notes, "Importar desde HTML"))
}

/// React style object `{ left: "4px", zIndex: 2 }` -> declarations.
fn style_object(expr: &str) -> Result<Decls, String> {
    let inner = expr.trim().strip_prefix('{').and_then(|s| s.strip_suffix('}')).ok_or("el estilo debe ser un objeto literal")?;
    let mut parts = Vec::new();
    let (mut depth, mut start, mut i) = (0i32, 0usize, 0usize);
    let b = inner.as_bytes();
    while i < b.len() {
        match b[i] {
            b'"' | b'\'' | b'`' => i += markup::js_string(&inner[i..]).ok_or("cadena sin cerrar en el estilo")?.1 - 1,
            b'(' | b'{' | b'[' => depth += 1,
            b')' | b'}' | b']' => depth -= 1,
            b',' if depth == 0 => {
                parts.push(&inner[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(&inner[start..]);
    let unitless = ["z-index", "order", "opacity", "aspect-ratio", "font-weight", "flex-shrink", "flex-grow", "line-height"];
    let mut out = Decls::new();
    for p in parts.into_iter().map(str::trim).filter(|p| !p.is_empty()) {
        let (k, v) = p.split_once(':').ok_or_else(|| format!("no entiendo «{p}» en el estilo"))?;
        let k = k.trim();
        let k = markup::js_string(k).map(|x| x.0).unwrap_or_else(|| k.to_string());
        let k = if k.contains('-') { k } else { kebab(&k) };
        let v = v.trim();
        let v = match markup::js_string(v) {
            Some((s, _)) => s,
            None if v.parse::<f64>().is_ok() => {
                if unitless.contains(&k.as_str()) || v == "0" {
                    v.to_string()
                } else {
                    format!("{v}px")
                }
            }
            None => return Err(format!("«{k}» usa una expresión; solo se leen valores literales")),
        };
        out.retain(|(o, _)| *o != k);
        out.push((k, v));
    }
    Ok(out)
}

/// TSX files written by [`crate::export_tsx`] (one per screen, edited or not).
pub fn import_tsx(doc: &Document, sources: &[&str]) -> Result<Import, String> {
    let (mut found, mut notes) = (Vec::new(), Vec::new());
    let errors = std::cell::RefCell::new(Vec::new());
    for src in sources {
        let mut rest = *src;
        while let Some(i) = rest.find("return (") {
            let part = &rest[i + "return (".len()..];
            let roots = markup::parse(part, true)?;
            let styles = |el: &El, id: &NodeId| match el.attr("style") {
                Some(Attr::Expr(e)) => style_object(e).unwrap_or_else(|err| {
                    errors.borrow_mut().push(format!("{}: {err}", id.as_str()));
                    Decls::new()
                }),
                Some(Attr::Str(s)) => style::parse_decls(s),
                _ => Decls::new(),
            };
            roots.iter().for_each(|r| collect(r, None, &styles, &mut found, &mut notes));
            rest = &part[1.min(part.len())..];
        }
    }
    let errors = errors.into_inner();
    if !errors.is_empty() {
        return Err(format!("no se puede leer el estilo: {}", errors.join("; ")));
    }
    Ok(diff(doc, &found, notes, "Importar desde TSX"))
}

struct Ctx<'a> {
    doc: &'a Document,
    cmds: Vec<Command>,
    changes: Vec<Change>,
    notes: Vec<String>,
}

fn same(a: Option<&Value>, b: Option<&Value>) -> bool {
    let near = |x: f32, y: f32| (x - y).abs() < 1e-3;
    let udim = |x: &UDim, y: &UDim| near(x.scale, y.scale) && x.offset == y.offset;
    match (a, b) {
        (None, None) => true,
        (Some(Value::Number(x)), Some(Value::Number(y))) => (x - y).abs() < 1e-3,
        (Some(Value::Color3(x)), Some(Value::Color3(y))) => x.to_rgb8() == y.to_rgb8(),
        (Some(Value::UDim(x)), Some(Value::UDim(y))) => udim(x, y),
        (Some(Value::UDim2(x)), Some(Value::UDim2(y))) => udim(&x.x, &y.x) && udim(&x.y, &y.y),
        (Some(Value::Vector2(x)), Some(Value::Vector2(y))) => near(x.x, y.x) && near(x.y, y.y),
        (Some(Value::String(x) | Value::Content(x)), Some(Value::String(y) | Value::Content(y))) => x == y,
        (a, b) => a == b,
    }
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

impl Ctx<'_> {
    fn node(&self, id: &NodeId) -> &Node {
        &self.doc.nodes[id]
    }
    /// Set unless equal; `default` is what an unset property means.
    fn set(&mut self, id: &NodeId, prop: &str, to: Option<Value>, default: Option<Value>) {
        let n = self.node(id);
        let cur = n.get(prop).cloned();
        if same(cur.as_ref(), to.as_ref()) || (cur.is_none() && default.is_some() && same(to.as_ref(), default.as_ref())) {
            return;
        }
        self.changes.push(Change { node: id.clone(), name: n.name.clone(), property: prop.into(), from: cur, to: to.clone() });
        self.cmds.push(Command::SetProperty { id: id.clone(), property: prop.into(), value: to });
    }
    /// Create, edit or delete a modifier child.
    fn modifier(&mut self, parent: &NodeId, class: &str, props: Vec<(&str, Option<Value>)>, remove: bool) {
        match style::modifier(self.doc, parent, class).map(|m| m.id.clone()) {
            Some(m) if remove => {
                let n = self.node(&m);
                self.changes.push(Change { node: m.clone(), name: n.name.clone(), property: "(quitar)".into(), from: None, to: None });
                self.cmds.push(Command::DeleteNode { id: m });
            }
            Some(m) => props.into_iter().for_each(|(p, v)| self.set(&m, p, v, None)),
            None if remove => {}
            None => {
                let mut node = Node::new(class, class);
                for (p, v) in props {
                    if let Some(v) = v {
                        node.properties.insert(p.into(), v);
                    }
                }
                self.changes.push(Change { node: node.id.clone(), name: class.into(), property: "(crear)".into(), from: None, to: None });
                self.cmds.push(Command::CreateNode { node, parent: Some(parent.clone()), index: None });
            }
        }
    }
    fn note(&mut self, n: &str, msg: String) {
        self.notes.push(format!("«{n}»: {msg}"));
    }
}

fn parse_transform(s: &str) -> Option<(Vector2, f64)> {
    let (mut anchor, mut rot) = (Vector2 { x: 0.0, y: 0.0 }, 0.0);
    let mut rest = s.trim();
    while !rest.is_empty() {
        let open = rest.find('(')?;
        let close = rest.find(')')?;
        let (f, args) = (rest[..open].trim(), &rest[open + 1..close]);
        let a: Vec<&str> = args.split(',').map(str::trim).collect();
        match f {
            "translate" => {
                let pct = |v: &str| v.strip_suffix('%').and_then(|x| x.parse::<f64>().ok());
                anchor = Vector2 { x: (-pct(a.first()?)? / 100.0) as f32, y: (-pct(a.get(1).unwrap_or(&"0%"))? / 100.0) as f32 };
            }
            "rotate" => rot = a.first()?.strip_suffix("deg")?.parse().ok()?,
            _ => return None,
        }
        rest = rest[close + 1..].trim();
    }
    Some((anchor, rot))
}

fn parse_stroke(s: &str) -> Option<(f64, creativity_core::Color3, f64)> {
    let s = s.trim();
    let (w, rest) = s.split_once(' ')?;
    let rest = rest.trim();
    let rest = rest.strip_prefix("solid").unwrap_or(rest).trim();
    let (c, a) = parse_color(rest)?;
    Some((parse_px(w)?, c, a))
}

fn diff(doc: &Document, found: &[Found], notes: Vec<String>, label: &str) -> Import {
    let mut imp = diff_once(doc, found, notes, label);
    if let Some(cmd) = &imp.command {
        let mut copy = doc.clone();
        match cmd.clone().apply(&mut copy) {
            Ok(_) => {
                let again = diff_once(&copy, found, Vec::new(), label);
                imp.verified = again.command.is_none();
                if !imp.verified {
                    let props: BTreeSet<String> = again.changes.iter().map(|c| format!("«{}» {}", c.name, c.property)).collect();
                    imp.unreflected.push(format!("la vuelta no es estable en: {}", props.into_iter().collect::<Vec<_>>().join(", ")));
                }
            }
            Err(e) => {
                imp.unreflected.push(format!("los cambios no se pueden aplicar: {e}"));
                imp.command = None;
            }
        }
    } else {
        imp.verified = true;
    }
    imp
}

fn diff_once(doc: &Document, found: &[Found], notes: Vec<String>, label: &str) -> Import {
    let mut cx = Ctx { doc, cmds: Vec::new(), changes: Vec::new(), notes };
    let mut seen = BTreeSet::new();
    for f in found {
        let Some(n) = doc.get(&f.id) else {
            cx.notes.push(format!("el id «{}» no está en el documento: no se crea", f.id.as_str()));
            continue;
        };
        if !seen.insert(f.id.clone()) {
            cx.note(&n.name, "aparece dos veces; solo se lee la primera".into());
            continue;
        }
        let id = &f.id;
        // Hierarchy.
        if f.parent != n.parent {
            match &f.parent {
                Some(p) if doc.contains(p) && !doc.is_ancestor(id, p) => {
                    let from_name = n.parent.as_ref().and_then(|p| doc.get(p)).map(|p| p.name.clone()).unwrap_or_default();
                    cx.changes.push(Change { node: id.clone(), name: n.name.clone(), property: "(padre)".into(), from: Some(Value::String(from_name)), to: Some(Value::String(doc.nodes[p].name.clone())) });
                    cx.cmds.push(Command::Reparent { id: id.clone(), parent: Some(p.clone()), index: None });
                }
                _ => cx.note(&n.name, "se movió fuera de su pantalla; no se refleja".into()),
            }
        }
        if let Some(name) = &f.name {
            if name != &n.name && !name.trim().is_empty() {
                cx.changes.push(Change { node: id.clone(), name: n.name.clone(), property: "(nombre)".into(), from: Some(Value::String(n.name.clone())), to: Some(Value::String(name.clone())) });
                cx.cmds.push(Command::Rename { id: id.clone(), name: name.clone() });
            }
        }
        if let Some(t) = style::node_text(n) {
            if f.text != t {
                cx.set(id, "Text", Some(Value::String(f.text.clone())), None);
            }
        } else if !f.text.trim().is_empty() {
            cx.note(&n.name, format!("{} no muestra texto; se ignora «{}»", n.class, f.text.trim()));
        }
        style_diff(&mut cx, f);
    }
    // Nodes the code no longer has: never deleted from here.
    let exported: Vec<NodeId> = doc.walk().into_iter().filter(|i| !MODIFIERS.contains(&doc.nodes[i].class.as_str())).collect();
    for i in exported {
        if !seen.contains(&i) && found.iter().any(|f| doc.is_ancestor(&f.id, &i) || doc.is_ancestor(&i, &f.id)) {
            let n = &doc.nodes[&i];
            if matches!(n.class.as_str(), "ScreenGui" | "Frame" | "ScrollingFrame" | "TextLabel" | "TextButton" | "TextBox" | "ImageLabel" | "ImageButton") {
                cx.note(&n.name, "no aparece en el código; no se borra (bórralo en el editor si quieres)".into());
            }
        }
    }
    let Ctx { cmds, changes, notes, .. } = cx;
    let command = (!cmds.is_empty()).then(|| Command::Group { label: label.into(), commands: cmds });
    Import { command, changes, unreflected: notes, verified: false }
}

fn style_diff(cx: &mut Ctx, f: &Found) {
    let doc = cx.doc;
    let id = &f.id;
    let n = &doc.nodes[id];
    let name = n.name.clone();
    let base: BTreeMap<String, String> = style::node_decls(doc, id, None).into_iter().collect();
    let new: BTreeMap<String, String> = f.decls.iter().cloned().collect();
    let changed: BTreeSet<String> = base.keys().chain(new.keys()).filter(|k| base.get(*k).map(|v| norm(v)) != new.get(*k).map(|v| norm(v))).cloned().collect();
    if changed.is_empty() {
        return;
    }
    let g = |k: &str| new.get(k).map(String::as_str);
    let has = |k: &str| changed.contains(k);
    let mut done: BTreeSet<&str> = BTreeSet::new();
    let screen = n.class == "ScreenGui";
    let parent_layout = n.parent.as_ref().map(|p| style::layout_of(doc, p)).unwrap_or(Layout::Free);
    let own = style::layout_of(doc, id);
    let text = style::is_text(&n.class);
    let bad = |cx: &mut Ctx, k: &str, v: Option<&str>| cx.note(&name, format!("no entiendo «{k}: {}»", v.unwrap_or("")));

    macro_rules! udim_of {
        ($k:expr, $fallback:expr) => {
            match g($k) {
                None => Some($fallback),
                Some(v) => match parse_udim(v) {
                    Some(u) => Some(u),
                    None => {
                        bad(cx, $k, Some(v));
                        None
                    }
                },
            }
        };
    }
    let zero = UDim { scale: 0.0, offset: 0 };

    if screen {
        if has("display") {
            done.insert("display");
            cx.set(id, "Enabled", Some(Value::Bool(g("display") != Some("none"))), Some(Value::Bool(true)));
        }
        if has("z-index") {
            done.insert("z-index");
            match g("z-index").map(|v| v.trim().parse::<f64>()) {
                None => cx.set(id, "DisplayOrder", None, None),
                Some(Ok(z)) => cx.set(id, "DisplayOrder", Some(Value::Number(z)), Some(Value::Number(0.0))),
                Some(Err(_)) => bad(cx, "z-index", g("z-index")),
            }
        }
    } else {
        if has("left") || has("top") {
            done.extend(["left", "top"]);
            if parent_layout != Layout::Free {
                cx.note(&name, "la lista o rejilla decide su posición; left/top no se reflejan".into());
            } else if let (Some(x), Some(y)) = (udim_of!("left", zero), udim_of!("top", zero)) {
                cx.set(id, "Position", Some(Value::UDim2(UDim2 { x, y })), Some(Value::UDim2(UDim2 { x: zero, y: zero })));
            }
        }
        if has("width") || has("height") {
            done.extend(["width", "height"]);
            if parent_layout == Layout::Grid {
                cx.note(&name, "la rejilla decide su tamaño; width/height no se reflejan".into());
            } else if g("width").is_none() && g("height").is_none() {
                cx.set(id, "Size", None, None);
            } else {
                let cur = n.get("Size").and_then(Value::as_udim2).unwrap_or(UDim2 { x: zero, y: zero });
                if let (Some(x), Some(y)) = (udim_of!("width", cur.x), udim_of!("height", cur.y)) {
                    cx.set(id, "Size", Some(Value::UDim2(UDim2 { x, y })), None);
                }
            }
        }
        if has("transform") {
            done.insert("transform");
            match g("transform").map(parse_transform) {
                None => {
                    cx.set(id, "AnchorPoint", None, None);
                    cx.set(id, "Rotation", None, None);
                }
                Some(Some((a, r))) => {
                    cx.set(id, "AnchorPoint", Some(Value::Vector2(a)), Some(Value::Vector2(Vector2 { x: 0.0, y: 0.0 })));
                    cx.set(id, "Rotation", Some(Value::Number(r)), Some(Value::Number(0.0)));
                }
                Some(None) => bad(cx, "transform", g("transform")),
            }
        }
        if has("background-color") {
            done.insert("background-color");
            match g("background-color").map(parse_color) {
                None => {
                    cx.set(id, "BackgroundColor3", None, None);
                    cx.set(id, "BackgroundTransparency", None, None);
                }
                Some(Some((c, a))) => {
                    cx.set(id, "BackgroundColor3", Some(Value::Color3(c)), None);
                    cx.set(id, "BackgroundTransparency", Some(Value::Number(round3(1.0 - a))), Some(Value::Number(0.0)));
                }
                Some(None) => bad(cx, "background-color", g("background-color")),
            }
        }
        if has("display") {
            done.insert("display");
            let vis = g("display") != Some("none");
            let was = n.get("Visible").and_then(Value::as_bool) != Some(false);
            if vis != was {
                cx.set(id, "Visible", Some(Value::Bool(vis)), Some(Value::Bool(true)));
            } else {
                cx.note(&name, "cambiar «display» no altera el diseño; usa una lista o rejilla en el editor".into());
            }
        }
        for (k, p, d) in [("z-index", "ZIndex", 1.0), ("order", "LayoutOrder", 0.0)] {
            if has(k) {
                done.insert(k);
                match g(k).map(|v| v.trim().parse::<f64>()) {
                    None => cx.set(id, p, None, None),
                    Some(Ok(z)) => cx.set(id, p, Some(Value::Number(z)), Some(Value::Number(d))),
                    Some(Err(_)) => bad(cx, k, g(k)),
                }
            }
        }
        if has("overflow") {
            done.insert("overflow");
            cx.set(id, "ClipsDescendants", Some(Value::Bool(g("overflow") == Some("hidden"))), Some(Value::Bool(false)));
        }
    }

    if text {
        if has("color") {
            done.insert("color");
            match g("color").map(parse_color) {
                None => {
                    cx.set(id, "TextColor3", None, None);
                    cx.set(id, "TextTransparency", None, None);
                }
                Some(Some((c, a))) => {
                    cx.set(id, "TextColor3", Some(Value::Color3(c)), None);
                    cx.set(id, "TextTransparency", Some(Value::Number(round3(1.0 - a))), Some(Value::Number(0.0)));
                }
                Some(None) => bad(cx, "color", g("color")),
            }
        }
        if has("font-size") {
            done.insert("font-size");
            match g("font-size").map(parse_px) {
                None => cx.set(id, "TextSize", None, None),
                Some(Some(s)) => cx.set(id, "TextSize", Some(Value::Number(s)), None),
                Some(None) => bad(cx, "font-size", g("font-size")),
            }
        }
        if has("font-family") || has("font-weight") {
            done.extend(["font-family", "font-weight"]);
            let bold = g("font-weight").is_some_and(|w| w == "bold" || w.parse::<f64>().is_ok_and(|v| v >= 600.0));
            match g("font-family") {
                None => cx.set(id, "Font", None, None),
                Some(fam) => match style::font_from_css(fam, bold) {
                    Some(item) => cx.set(id, "Font", Some(Value::enum_item("Font", item)), None),
                    None => cx.note(&name, format!("la fuente «{fam}» no existe en Roblox")),
                },
            }
        }
        if has("justify-content") || has("text-align") {
            done.extend(["justify-content", "text-align"]);
            let v = if has("justify-content") { g("justify-content") } else { g("text-align") };
            match v.map(|v| style::align_item(v, true)) {
                Some(Some(a)) => cx.set(id, "TextXAlignment", Some(Value::enum_item("TextXAlignment", a)), Some(Value::enum_item("TextXAlignment", "Center"))),
                _ => bad(cx, "justify-content", v),
            }
        }
        if has("align-items") {
            done.insert("align-items");
            match g("align-items").map(|v| style::align_item(v, false)) {
                Some(Some(a)) => cx.set(id, "TextYAlignment", Some(Value::enum_item("TextYAlignment", a)), Some(Value::enum_item("TextYAlignment", "Center"))),
                _ => bad(cx, "align-items", g("align-items")),
            }
        }
        if has("white-space") {
            done.insert("white-space");
            let w = matches!(g("white-space"), Some("pre-wrap" | "normal" | "pre-line" | "break-spaces"));
            cx.set(id, "TextWrapped", Some(Value::Bool(w)), Some(Value::Bool(false)));
        }
    }
    if style::is_image(&n.class) {
        if has("background-image") {
            done.insert("background-image");
            match g("background-image").map(style::parse_url) {
                None => cx.set(id, "Image", None, None),
                Some(Some(u)) => cx.set(id, "Image", Some(Value::Content(u)), None),
                Some(None) => bad(cx, "background-image", g("background-image")),
            }
        }
        if has("background-size") {
            done.insert("background-size");
            let item = match g("background-size").map(norm).as_deref() {
                Some("contain") => Some("Fit"),
                Some("cover") => Some("Crop"),
                Some("100% 100%") | None => Some("Stretch"),
                _ => None,
            };
            match item {
                Some(i) => cx.set(id, "ScaleType", Some(Value::enum_item("ScaleType", i)), Some(Value::enum_item("ScaleType", "Stretch"))),
                None => bad(cx, "background-size", g("background-size")),
            }
        }
        if has("opacity") {
            done.insert("opacity");
            match g("opacity").map(|v| v.trim().parse::<f64>()) {
                None => cx.set(id, "ImageTransparency", None, None),
                Some(Ok(o)) => cx.set(id, "ImageTransparency", Some(Value::Number(round3(1.0 - o))), Some(Value::Number(0.0))),
                Some(Err(_)) => bad(cx, "opacity", g("opacity")),
            }
        }
    }

    // Modifiers.
    if has("border-radius") && !screen {
        done.insert("border-radius");
        match g("border-radius").map(parse_udim) {
            None => cx.modifier(id, "UICorner", vec![], true),
            Some(Some(u)) => cx.modifier(id, "UICorner", vec![("CornerRadius", Some(Value::UDim(u)))], false),
            Some(None) => bad(cx, "border-radius", g("border-radius")),
        }
    }
    if (has("outline") || has("-webkit-text-stroke")) && !screen {
        done.extend(["outline", "-webkit-text-stroke"]);
        let (key, mode) = if g("-webkit-text-stroke").is_some() { ("-webkit-text-stroke", "Contextual") } else { ("outline", "Border") };
        match g(key).map(parse_stroke) {
            None => cx.modifier(id, "UIStroke", vec![], true),
            Some(Some((t, c, a))) => {
                let mut props = vec![("Thickness", Some(Value::Number(t))), ("Color", Some(Value::Color3(c))), ("Transparency", Some(Value::Number(round3(1.0 - a))))];
                let cur_mode = style::modifier(doc, id, "UIStroke").and_then(|m| style::enum_item(m, "ApplyStrokeMode")).unwrap_or("Contextual");
                if text && cur_mode != mode {
                    props.push(("ApplyStrokeMode", Some(Value::enum_item("ApplyStrokeMode", mode))));
                }
                cx.modifier(id, "UIStroke", props, false)
            }
            Some(None) => bad(cx, key, g(key)),
        }
    }
    let pads = [("padding-top", "PaddingTop"), ("padding-bottom", "PaddingBottom"), ("padding-left", "PaddingLeft"), ("padding-right", "PaddingRight")];
    if pads.iter().any(|(k, _)| has(k)) && !screen {
        let mut props = Vec::new();
        let mut ok = true;
        for (k, p) in pads {
            done.insert(k);
            match g(k).map(parse_udim) {
                None => props.push((p, None)),
                Some(Some(u)) => props.push((p, Some(Value::UDim(u)))),
                Some(None) => {
                    bad(cx, k, g(k));
                    ok = false;
                }
            }
        }
        if ok {
            let none = props.iter().all(|p| p.1.is_none());
            cx.modifier(id, "UIPadding", props, none);
        }
    }
    if has("aspect-ratio") && !screen {
        done.insert("aspect-ratio");
        match g("aspect-ratio").map(|v| v.split('/').map(|x| x.trim().parse::<f64>()).collect::<Result<Vec<_>, _>>()) {
            None => cx.modifier(id, "UIAspectRatioConstraint", vec![], true),
            Some(Ok(v)) if !v.is_empty() => {
                let r = if v.len() == 2 && v[1] != 0.0 { v[0] / v[1] } else { v[0] };
                cx.modifier(id, "UIAspectRatioConstraint", vec![("AspectRatio", Some(Value::Number(round3(r))))], false)
            }
            _ => bad(cx, "aspect-ratio", g("aspect-ratio")),
        }
    }
    if own == Layout::List && !text {
        let list = style::modifier(doc, id, "UIListLayout").map(|m| m.id.clone()).unwrap();
        let vertical = g("flex-direction").map(str::trim) != Some("row");
        if has("flex-direction") {
            done.insert("flex-direction");
            cx.set(&list, "FillDirection", Some(Value::enum_item("FillDirection", if vertical { "Vertical" } else { "Horizontal" })), Some(Value::enum_item("FillDirection", "Vertical")));
        }
        if has("gap") {
            done.insert("gap");
            match g("gap").map(parse_udim) {
                None => cx.set(&list, "Padding", None, None),
                Some(Some(u)) => cx.set(&list, "Padding", Some(Value::UDim(u)), None),
                Some(None) => bad(cx, "gap", g("gap")),
            }
        }
        if has("justify-content") || has("align-items") {
            done.extend(["justify-content", "align-items"]);
            let (hk, vk) = if vertical { ("align-items", "justify-content") } else { ("justify-content", "align-items") };
            for (k, p, horiz, def) in [(hk, "HorizontalAlignment", true, "Left"), (vk, "VerticalAlignment", false, "Top")] {
                match style::align_item(g(k).unwrap_or("flex-start"), horiz) {
                    Some(a) => cx.set(&list, p, Some(Value::enum_item(p, a)), Some(Value::enum_item(p, def))),
                    None => bad(cx, k, g(k)),
                }
            }
        }
    }
    if own == Layout::Grid {
        let grid = style::modifier(doc, id, "UIGridLayout").map(|m| m.id.clone()).unwrap();
        if has("grid-template-columns") || has("grid-auto-rows") {
            done.extend(["grid-template-columns", "grid-auto-rows"]);
            let col = g("grid-template-columns").and_then(|v| v.trim().strip_prefix("repeat(")?.strip_suffix(')')?.split_once(',').map(|x| x.1.trim().to_string()));
            match (col.as_deref().and_then(parse_udim), g("grid-auto-rows").and_then(parse_udim)) {
                (Some(x), Some(y)) => cx.set(&grid, "CellSize", Some(Value::UDim2(UDim2 { x, y })), None),
                _ => cx.note(&name, "el tamaño de celda debe ser «repeat(auto-fill, X)» y «grid-auto-rows: Y»".into()),
            }
        }
        if has("gap") {
            done.insert("gap");
            let parts: Vec<Option<UDim>> = g("gap").unwrap_or("0").split_whitespace().map(parse_udim).collect();
            match parts.as_slice() {
                [Some(a)] => cx.set(&grid, "CellPadding", Some(Value::UDim2(UDim2 { x: *a, y: *a })), None),
                [Some(r), Some(c)] => cx.set(&grid, "CellPadding", Some(Value::UDim2(UDim2 { x: *c, y: *r })), None),
                _ => bad(cx, "gap", g("gap")),
            }
        }
        if has("grid-auto-flow") {
            done.insert("grid-auto-flow");
            let v = if g("grid-auto-flow") == Some("column") { "Vertical" } else { "Horizontal" };
            cx.set(&grid, "FillDirection", Some(Value::enum_item("FillDirection", v)), Some(Value::enum_item("FillDirection", "Horizontal")));
        }
    }

    for k in changed.iter().filter(|k| !done.contains(k.as_str())) {
        let fixed = ["box-sizing", "position", "flex-shrink", "background-position", "background-repeat", "width", "height", "overflow", "text-align"];
        if fixed.contains(&k.as_str()) && base.contains_key(k) {
            cx.note(&name, format!("«{k}» lo fija el exportador; el cambio no se refleja"));
        } else {
            cx.note(&name, format!("la propiedad CSS «{k}» no tiene equivalente en Roblox; no se refleja"));
        }
    }
}
