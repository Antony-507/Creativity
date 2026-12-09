//! Declarative Luau source for a UI document (plan §5.3–5.5), editable both
//! ways: the code builds the document, and canvas edits patch the code in
//! place, so comments and formatting survive.
//!
//! ```lua
//! return UI.ScreenGui({ id = "hud", Name = "HUD" }, {
//!     UI.TextButton({ id = "play", Name = "Play", Size = UDim2.fromOffset(220, 56) }),
//! })
//! ```

use crate::luau::{literal, quote};
use creativity_commands::Command;
use creativity_core::{Color3, NodeId, UDim, UDim2, Value, ValueKind, Vector2, Vector3};
use creativity_document::{Document, Node};
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write;

const HEADER: &str = "-- Interfaz en Luau declarativo de Creativity. Edita aquí o en el lienzo.\n";

#[derive(Clone, Debug, PartialEq)]
pub struct Diagnostic {
    /// 1-based line in the source.
    pub line: usize,
    pub message: String,
}

/// What the source asks of the document.
pub struct Synced {
    /// One undo step, or `None` when the document already matches.
    pub command: Option<Command>,
    /// The source with an `id` written into every node that lacked one.
    pub source: String,
}

// ---------------------------------------------------------------- emit

/// Properties the code cannot hold yet; the document keeps them untouched.
fn codeable(v: &Value) -> bool {
    !matches!(v, Value::Ref(_) | Value::CFrame(_))
}

fn lit(v: &Value) -> String {
    match v {
        Value::Color3(c) => {
            let [r, g, b] = c.to_rgb8();
            if Color3::rgb8(r, g, b) == *c {
                format!("Color3.fromRGB({r}, {g}, {b})")
            } else {
                format!("Color3.new({}, {}, {})", c.r, c.g, c.b)
            }
        }
        Value::UDim2(u) if u.x.scale == 0.0 && u.y.scale == 0.0 => {
            format!("UDim2.fromOffset({}, {})", u.x.offset, u.y.offset)
        }
        Value::UDim2(u) if u.x.offset == 0 && u.y.offset == 0 => {
            format!("UDim2.fromScale({}, {})", u.x.scale, u.y.scale)
        }
        v => literal(v),
    }
}

fn emit_node(doc: &Document, id: &NodeId, depth: usize, out: &mut String) {
    let n = &doc.nodes[id];
    let tab = "\t".repeat(depth);
    let _ = write!(out, "UI.{}({{\n{tab}\tid = {},\n{tab}\tName = {},\n", n.class, quote(id.as_str()), quote(&n.name));
    for (p, v) in n.properties.iter().filter(|(_, v)| codeable(v)) {
        let _ = writeln!(out, "{tab}\t{p} = {},", lit(v));
    }
    out.push_str(&tab);
    out.push('}');
    if !n.children.is_empty() {
        out.push_str(", {\n");
        for c in &n.children {
            let _ = write!(out, "{tab}\t");
            emit_node(doc, c, depth + 1, out);
            out.push_str(",\n");
        }
        let _ = write!(out, "{tab}}}");
    }
    out.push(')');
}

/// A single value as it is written in the code.
pub fn value_source(v: &Value) -> String {
    lit(v)
}

/// One object and its children, as they appear in the code.
pub fn node_source(doc: &Document, id: &NodeId) -> Option<String> {
    doc.contains(id).then(|| {
        let mut out = String::new();
        emit_node(doc, id, 0, &mut out);
        out
    })
}

/// The whole document as declarative Luau.
pub fn emit(doc: &Document) -> String {
    let mut out = format!("{HEADER}return ");
    match doc.roots.as_slice() {
        [one] => emit_node(doc, one, 0, &mut out),
        roots => {
            out.push_str("{\n");
            for r in roots {
                out.push('\t');
                emit_node(doc, r, 1, &mut out);
                out.push_str(",\n");
            }
            out.push('}');
        }
    }
    out.push('\n');
    out
}

// ---------------------------------------------------------------- parse

type Span = (usize, usize);

enum E {
    Str(String),
    Num(f64),
    Bool(bool),
    Path(Vec<String>),
    Call(Vec<String>, Vec<X>),
    Table(Vec<Field>),
}

struct X {
    e: E,
    span: Span,
}

struct Field {
    key: Option<String>,
    value: X,
    /// From the key (or value) to the separator, included when present.
    span: Span,
    sep: bool,
}

fn line_of(src: &str, at: usize) -> usize {
    src[..at.min(src.len())].matches('\n').count() + 1
}

struct P<'a> {
    s: &'a str,
    i: usize,
}

impl<'a> P<'a> {
    fn err<T>(&self, at: usize, message: impl Into<String>) -> Result<T, Diagnostic> {
        Err(Diagnostic { line: line_of(self.s, at), message: message.into() })
    }
    fn rest(&self) -> &'a str {
        &self.s[self.i..]
    }
    fn ws(&mut self) {
        loop {
            let r = self.rest();
            let t = r.trim_start();
            self.i += r.len() - t.len();
            if let Some(c) = t.strip_prefix("--") {
                let len = match c.strip_prefix("[[") {
                    Some(b) => b.find("]]").map_or(c.len(), |e| e + 4),
                    None => c.find('\n').unwrap_or(c.len()),
                };
                self.i += 2 + len;
            } else {
                return;
            }
        }
    }
    fn eat(&mut self, c: char) -> bool {
        self.ws();
        if self.rest().starts_with(c) {
            self.i += c.len_utf8();
            true
        } else {
            false
        }
    }
    fn ident(&mut self) -> Option<String> {
        self.ws();
        let r = self.rest();
        let len = r.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(r.len());
        if len == 0 || r.starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        self.i += len;
        Some(r[..len].to_string())
    }
    fn string(&mut self, q: char) -> Result<String, Diagnostic> {
        let start = self.i;
        self.i += 1;
        let mut out = String::new();
        let mut chars = self.rest().char_indices();
        while let Some((k, c)) = chars.next() {
            match c {
                c if c == q => {
                    self.i += k + 1;
                    return Ok(out);
                }
                '\n' => break,
                '\\' => match chars.next().map(|(_, c)| c) {
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('u') => {
                        let hex: String = chars.by_ref().map(|(_, c)| c).skip(1).take_while(|c| *c != '}').collect();
                        match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                            Some(c) => out.push(c),
                            None => return self.err(start, "escape \\u{…} inválido"),
                        }
                    }
                    Some(c @ ('"' | '\'' | '\\')) => out.push(c),
                    _ => return self.err(start, "escape no admitido en el texto"),
                },
                c => out.push(c),
            }
        }
        self.err(start, "texto sin cerrar: falta la comilla final")
    }
    fn expr(&mut self) -> Result<X, Diagnostic> {
        self.ws();
        let start = self.i;
        let r = self.rest();
        let e = if self.eat('{') {
            let mut fields = Vec::new();
            loop {
                if self.eat('}') {
                    break;
                }
                self.ws();
                let f0 = self.i;
                let save = self.i;
                let key = match self.ident() {
                    Some(k) if self.eat('=') => Some(k),
                    _ => {
                        self.i = save;
                        None
                    }
                };
                let value = self.expr()?;
                let sep = self.eat(',') || self.eat(';');
                fields.push(Field { key, value, span: (f0, self.i), sep });
                if !sep {
                    if self.eat('}') {
                        break;
                    }
                    return self.err(self.i, "falta una coma o la llave de cierre «}»");
                }
            }
            E::Table(fields)
        } else if let Some(q) = r.chars().next().filter(|c| *c == '"' || *c == '\'') {
            E::Str(self.string(q)?)
        } else if r.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.') {
            let len = r[1..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '.')).map_or(r.len(), |l| l + 1);
            match r[..len].parse::<f64>() {
                Ok(n) if n.is_finite() => {
                    self.i += len;
                    E::Num(n)
                }
                _ => return self.err(start, format!("número no válido: {}", &r[..len])),
            }
        } else if let Some(first) = self.ident() {
            let mut path = vec![first];
            while self.eat('.') {
                match self.ident() {
                    Some(p) => path.push(p),
                    None => return self.err(self.i, "falta un nombre después del punto"),
                }
            }
            if self.eat('(') {
                let mut args = Vec::new();
                if !self.eat(')') {
                    loop {
                        args.push(self.expr()?);
                        if self.eat(')') {
                            break;
                        }
                        if !self.eat(',') {
                            return self.err(self.i, "falta una coma o el paréntesis de cierre «)»");
                        }
                    }
                }
                E::Call(path, args)
            } else {
                match path.as_slice() {
                    [b] if b == "true" => E::Bool(true),
                    [b] if b == "false" => E::Bool(false),
                    _ => E::Path(path),
                }
            }
        } else {
            return self.err(start, "se esperaba un valor");
        };
        Ok(X { e, span: (start, self.i) })
    }
}

// ---------------------------------------------------------------- tree

struct PNode {
    id: Option<String>,
    class: String,
    name: String,
    /// Property -> value, the field's span and the value's span.
    props: BTreeMap<String, (Value, Span, Span)>,
    name_span: Option<Span>,
    /// Props table: its span and the end of its last field.
    table: Span,
    last: Option<(usize, bool)>,
    children: Vec<PNode>,
    at: usize,
    /// End of the `UI.Clase(…)` call.
    end: usize,
    /// Its entry in the parent's table (separator included) and whether it has one.
    field: Span,
    sep: bool,
    /// The children table, if written.
    kids: Option<Span>,
}

fn class_alias(c: &str) -> &str {
    match c {
        "Screen" => "ScreenGui",
        "Panel" => "Frame",
        "Label" => "TextLabel",
        "Button" => "TextButton",
        "Image" => "ImageLabel",
        c => c,
    }
}

fn nums<const N: usize>(p: &P, x: &X, args: &[X]) -> Result<[f64; N], Diagnostic> {
    let mut out = [0.0; N];
    if args.len() != N {
        return p.err(x.span.0, format!("se esperaban {N} números"));
    }
    for (o, a) in out.iter_mut().zip(args) {
        match a.e {
            E::Num(n) => *o = n,
            _ => return p.err(a.span.0, "solo se admiten números escritos (sin cálculos) por ahora"),
        }
    }
    Ok(out)
}

fn int(p: &P, x: &X, n: f64) -> Result<i32, Diagnostic> {
    if n.fract() == 0.0 && n.abs() < i32::MAX as f64 {
        Ok(n as i32)
    } else {
        p.err(x.span.0, format!("{n} debe ser un número entero de píxeles"))
    }
}

fn value(p: &P, class: &str, prop: &str, x: &X) -> Result<Value, Diagnostic> {
    let spec = creativity_roblox::class_spec(class).and_then(|c| c.property(prop));
    let Some(spec) = spec else {
        return p.err(x.span.0, format!("«{prop}» no es una propiedad de {class} que Creativity admita"));
    };
    let call = |name: &str| match &x.e {
        E::Call(path, args) if path.len() == 2 && path[1] == name => Some(args.as_slice()),
        _ => None,
    };
    let path0 = match &x.e {
        E::Call(path, _) | E::Path(path) => path.first().map(String::as_str),
        _ => None,
    };
    let v = match (spec.kind, &x.e) {
        (ValueKind::String, E::Str(s)) => Value::String(s.clone()),
        (ValueKind::Content, E::Str(s)) => Value::Content(s.clone()),
        (ValueKind::Number, E::Num(n)) => Value::Number(*n),
        (ValueKind::Bool, E::Bool(b)) => Value::Bool(*b),
        (ValueKind::Color3, _) if path0 == Some("Color3") => {
            if let Some(a) = call("fromRGB") {
                let [r, g, b] = nums::<3>(p, x, a)?;
                if [r, g, b].iter().any(|c| !(0.0..=255.0).contains(c) || c.fract() != 0.0) {
                    return p.err(x.span.0, "Color3.fromRGB usa enteros de 0 a 255");
                }
                Value::Color3(Color3::rgb8(r as u8, g as u8, b as u8))
            } else if let Some(a) = call("new") {
                let [r, g, b] = nums::<3>(p, x, a)?;
                Value::Color3(Color3 { r: r as f32, g: g as f32, b: b as f32 })
            } else {
                return p.err(x.span.0, "usa Color3.fromRGB(r, g, b) o Color3.new(r, g, b)");
            }
        }
        (ValueKind::UDim, _) if call("new").is_some() && path0 == Some("UDim") => {
            let [s, o] = nums::<2>(p, x, call("new").unwrap_or_default())?;
            Value::UDim(UDim { scale: s as f32, offset: int(p, x, o)? })
        }
        (ValueKind::UDim2, _) if path0 == Some("UDim2") => {
            if let Some(a) = call("new") {
                let [xs, xo, ys, yo] = nums::<4>(p, x, a)?;
                Value::UDim2(UDim2::new(xs as f32, int(p, x, xo)?, ys as f32, int(p, x, yo)?))
            } else if let Some(a) = call("fromOffset") {
                let [ox, oy] = nums::<2>(p, x, a)?;
                Value::UDim2(UDim2::from_offset(int(p, x, ox)?, int(p, x, oy)?))
            } else if let Some(a) = call("fromScale") {
                let [sx, sy] = nums::<2>(p, x, a)?;
                Value::UDim2(UDim2::from_scale(sx as f32, sy as f32))
            } else {
                return p.err(x.span.0, "usa UDim2.new, UDim2.fromOffset o UDim2.fromScale");
            }
        }
        (ValueKind::Vector2, _) if call("new").is_some() && path0 == Some("Vector2") => {
            let [a, b] = nums::<2>(p, x, call("new").unwrap_or_default())?;
            Value::Vector2(Vector2 { x: a as f32, y: b as f32 })
        }
        (ValueKind::Vector3, _) if call("new").is_some() && path0 == Some("Vector3") => {
            let [a, b, c] = nums::<3>(p, x, call("new").unwrap_or_default())?;
            Value::Vector3(Vector3::new(a as f32, b as f32, c as f32))
        }
        (ValueKind::Rect, _) if call("new").is_some() && path0 == Some("Rect") => {
            let [a, b, c, d] = nums::<4>(p, x, call("new").unwrap_or_default())?;
            Value::Rect(creativity_core::Rect { min: Vector2 { x: a as f32, y: b as f32 }, max: Vector2 { x: c as f32, y: d as f32 } })
        }
        (ValueKind::Enum, E::Path(path)) if path.len() == 3 && path[0] == "Enum" => Value::enum_item(&path[1], &path[2]),
        (kind, _) => {
            let want = match kind {
                ValueKind::Enum => format!("Enum.{}.…", spec.enum_type.unwrap_or("…")),
                ValueKind::String | ValueKind::Content => "un texto entre comillas".into(),
                ValueKind::Bool => "true o false".into(),
                ValueKind::Number => "un número".into(),
                k => format!("{k:?}"),
            };
            return p.err(x.span.0, format!("«{prop}» espera {want}"));
        }
    };
    creativity_roblox::validate_property(class, prop, &v).or_else(|e| p.err(x.span.0, e))?;
    Ok(v)
}

fn node(p: &P, x: &X, parent: Option<&str>) -> Result<PNode, Diagnostic> {
    let (E::Call(path, args), true) = (&x.e, true) else {
        return p.err(x.span.0, "se esperaba un objeto: UI.Clase({ … })");
    };
    if path.len() != 2 || path[0] != "UI" || args.is_empty() || args.len() > 2 {
        return p.err(x.span.0, "se esperaba UI.Clase({ propiedades }, { hijos })");
    }
    let class = class_alias(&path[1]).to_string();
    let spec = match creativity_roblox::class_spec(&class) {
        Some(s) if !creativity_roblox::is_spatial(&class) => s,
        _ => return p.err(x.span.0, format!("«{}» no es una clase de interfaz que Creativity admita", path[1])),
    };
    spec.check_parent(parent).or_else(|e| p.err(x.span.0, e))?;
    let E::Table(fields) = &args[0].e else {
        return p.err(args[0].span.0, "las propiedades van en una tabla { … }");
    };
    let mut n = PNode { id: None, name: class.clone(), class, props: BTreeMap::new(), name_span: None, table: args[0].span, last: fields.last().map(|f| (f.value.span.1, f.sep)), children: Vec::new(), at: x.span.0, end: x.span.1, field: x.span, sep: false, kids: args.get(1).map(|k| k.span) };
    for f in fields {
        let Some(k) = &f.key else {
            return p.err(f.value.span.0, "cada propiedad necesita un nombre: Propiedad = valor");
        };
        let text = |f: &Field| match &f.value.e {
            E::Str(s) => Ok(s.clone()),
            _ => p.err(f.value.span.0, format!("«{k}» espera un texto entre comillas")),
        };
        match k.as_str() {
            "id" => n.id = Some(text(f)?),
            "Name" => {
                n.name = text(f)?;
                n.name_span = Some(f.value.span);
            }
            _ => {
                let v = value(p, &n.class, k, &f.value)?;
                if n.props.insert(k.clone(), (v, f.span, f.value.span)).is_some() {
                    return p.err(f.span.0, format!("«{k}» aparece dos veces"));
                }
            }
        }
    }
    if let Some(kids) = args.get(1) {
        let E::Table(fields) = &kids.e else {
            return p.err(kids.span.0, "los hijos van en una tabla { … }");
        };
        for f in fields {
            if f.key.is_some() {
                return p.err(f.span.0, "en la tabla de hijos solo van objetos UI.Clase(…)");
            }
            let mut c = node(p, &f.value, Some(&n.class))?;
            (c.field, c.sep) = (f.span, f.sep);
            n.children.push(c);
        }
    }
    Ok(n)
}

fn parse(src: &str) -> Result<Vec<PNode>, Diagnostic> {
    parse_top(src).map(|(r, _)| r)
}

/// The roots and, when they are written as a list, that list's span.
fn parse_top(src: &str) -> Result<(Vec<PNode>, Option<Span>), Diagnostic> {
    let mut p = P { s: src, i: 0 };
    if p.ident().as_deref() != Some("return") {
        return p.err(p.i, "el código debe empezar con «return»");
    }
    let x = p.expr()?;
    p.ws();
    if p.i < src.len() {
        return p.err(p.i, "sobra código después del objeto devuelto");
    }
    match &x.e {
        E::Table(fields) => {
            let mut roots = Vec::new();
            for f in fields {
                let mut n = node(&p, &f.value, None)?;
                (n.field, n.sep) = (f.span, f.sep);
                roots.push(n);
            }
            Ok((roots, Some(x.span)))
        }
        _ => Ok((vec![node(&p, &x, None)?], None)),
    }
}

fn preorder(roots: &[PNode]) -> Vec<(&PNode, Option<&PNode>, usize)> {
    fn go<'a>(n: &'a PNode, parent: Option<&'a PNode>, i: usize, out: &mut Vec<(&'a PNode, Option<&'a PNode>, usize)>) {
        out.push((n, parent, i));
        for (k, c) in n.children.iter().enumerate() {
            go(c, Some(n), k, out);
        }
    }
    let mut out = Vec::new();
    for (i, r) in roots.iter().enumerate() {
        go(r, None, i, &mut out);
    }
    out
}

fn splice(src: &str, mut edits: Vec<(usize, usize, String)>) -> String {
    edits.sort_by_key(|e| std::cmp::Reverse(e.0));
    let mut out = src.to_string();
    for (a, b, t) in edits {
        out.replace_range(a..b, &t);
    }
    out
}

// ---------------------------------------------------------------- sync

/// Code → document: the commands that make `doc` match `src`.
pub fn apply(doc: &Document, src: &str) -> Result<Synced, Diagnostic> {
    let roots = parse(src)?;
    let p = P { s: src, i: 0 };
    // Nodes without an id get one, written back into the source.
    let mut fresh: BTreeMap<usize, String> = BTreeMap::new();
    let mut seen = HashSet::new();
    let mut edits = Vec::new();
    for (n, _, _) in preorder(&roots) {
        let id = match &n.id {
            Some(id) => id.clone(),
            None => {
                let id = NodeId::new().to_string();
                edits.push((n.table.0 + 1, n.table.0 + 1, format!(" id = {},", quote(&id))));
                id
            }
        };
        if !seen.insert(id.clone()) {
            return p.err(n.at, format!("el id «{id}» está repetido"));
        }
        fresh.insert(n.at, id);
    }
    let id_of = |n: &PNode| NodeId::from_raw(fresh[&n.at].clone());

    let mut w = doc.clone();
    let mut cmds = Vec::new();
    let mut run = |w: &mut Document, c: Command, at: usize| -> Result<(), Diagnostic> {
        c.clone().apply(w).or_else(|e| p.err(at, e.to_string()))?;
        cmds.push(c);
        Ok(())
    };
    for (n, parent, index) in preorder(&roots) {
        let id = id_of(n);
        let parent = parent.map(id_of);
        let props: BTreeMap<String, Value> = n.props.iter().map(|(k, (v, _, _))| (k.clone(), v.clone())).collect();
        let Some(cur) = w.get(&id) else {
            let mut node = Node::new(&n.class, &n.name);
            node.id = id;
            node.properties = props;
            run(&mut w, Command::CreateNode { node, parent, index: Some(index) }, n.at)?;
            continue;
        };
        if cur.class != n.class {
            return p.err(n.at, format!("«{id}» era {} y no puede pasar a {}: quita el id para crear un objeto nuevo", cur.class, n.class));
        }
        let (old_name, old_props) = (cur.name.clone(), cur.properties.clone());
        if cur.parent != parent || w.children_of(parent.as_ref()).get(index) != Some(&id) {
            run(&mut w, Command::Reparent { id: id.clone(), parent, index: Some(index) }, n.at)?;
        }
        if old_name != n.name {
            run(&mut w, Command::Rename { id: id.clone(), name: n.name.clone() }, n.at)?;
        }
        for (k, v) in &props {
            if old_props.get(k) != Some(v) {
                run(&mut w, Command::SetProperty { id: id.clone(), property: k.clone(), value: Some(v.clone()) }, n.at)?;
            }
        }
        for (k, v) in &old_props {
            if codeable(v) && !props.contains_key(k) {
                run(&mut w, Command::SetProperty { id: id.clone(), property: k.clone(), value: None }, n.at)?;
            }
        }
    }
    let keep: HashSet<NodeId> = fresh.values().map(|s| NodeId::from_raw(s.clone())).collect();
    for id in w.walk() {
        let top = w.get(&id).and_then(|n| n.parent.as_ref()).is_none_or(|p| keep.contains(p));
        if !keep.contains(&id) && top {
            run(&mut w, Command::DeleteNode { id }, 0)?;
        }
    }
    let command = (!cmds.is_empty()).then(|| Command::Group { label: "Editar código".into(), commands: cmds });
    Ok(Synced { command, source: splice(src, edits) })
}

/// Document → code: rewrite only the values that changed, so comments and
/// formatting stay. `src` must be valid; on an error the caller keeps it.
pub fn patch(src: &str, doc: &Document) -> Result<String, Diagnostic> {
    // Objects moved on the canvas travel in the code one at a time, text and all.
    let mut moved = src.to_string();
    for _ in 0..=doc.nodes.len() {
        let (roots, top) = parse_top(&moved)?;
        match step_move(&moved, doc, &roots, top) {
            Some(Some(next)) => moved = next,
            Some(None) => break,
            None => return Ok(emit(doc)),
        }
    }
    let src = moved.as_str();
    let (roots, top) = parse_top(src)?;
    let Some(mut edits) = structure(src, doc, &roots, top) else {
        return Ok(emit(doc));
    };
    for (n, _, _) in preorder(&roots).into_iter().filter(|(n, _, _)| n.id.as_ref().is_some_and(|i| doc.contains(&NodeId::from_raw(i.clone())))) {
        let d = &doc.nodes[&NodeId::from_raw(n.id.clone().unwrap_or_default())];
        let multiline = src[n.table.0..n.table.1].contains('\n');
        let close = n.table.1 - 1;
        let indent = {
            let ls = src[..close].rfind('\n').map_or(0, |i| i + 1);
            let pre = &src[ls..close];
            if pre.trim().is_empty() {
                format!("{pre}\t")
            } else {
                String::new()
            }
        };
        let mut added = String::new();
        let mut add = |k: &str, v: String| {
            if multiline && !indent.is_empty() {
                let _ = writeln!(added, "{indent}{k} = {v},");
            } else {
                let _ = write!(added, " {k} = {v},");
            }
        };
        if d.name != n.name {
            match n.name_span {
                Some((a, b)) => edits.push((a, b, quote(&d.name))),
                None => add("Name", quote(&d.name)),
            }
        }
        for (k, (v, field, val)) in &n.props {
            match d.properties.get(k) {
                Some(dv) if dv == v => {}
                Some(dv) => edits.push((val.0, val.1, lit(dv))),
                None => edits.push(cut(src, *field)),
            }
        }
        for (k, v) in d.properties.iter().filter(|(k, v)| codeable(v) && !n.props.contains_key(*k)) {
            add(k, lit(v));
        }
        if !added.is_empty() {
            if let Some((end, false)) = n.last {
                edits.push((end, end, ",".into()));
            }
            if multiline && !indent.is_empty() {
                let ls = src[..close].rfind('\n').map_or(0, |i| i + 1);
                edits.push((ls, ls, added));
            } else {
                edits.push((close, close, format!("{added} ")));
            }
        }
    }
    let out = splice(src, edits);
    // Confirm the patch reads back as the document; otherwise rewrite.
    match apply(doc, &out) {
        Ok(s) if s.command.is_none() => Ok(out),
        _ => Ok(emit(doc)),
    }
}

/// Remove a table entry, and its whole line when nothing else is on it.
fn cut(src: &str, (a, b): Span) -> (usize, usize, String) {
    let ls = src[..a].rfind('\n').map_or(0, |i| i + 1);
    let le = src[b..].find('\n').map_or(src.len(), |i| b + i);
    if src[ls..a].trim().is_empty() && src[b..le].trim().is_empty() && le < src.len() {
        (ls, le + 1, String::new())
    } else {
        (a, b, String::new())
    }
}

/// Whitespace that starts the line holding `at`.
fn indent_at(src: &str, at: usize) -> &str {
    let ls = src[..at].rfind('\n').map_or(0, |i| i + 1);
    let line = &src[ls..];
    &line[..line.len() - line.trim_start().len()]
}

/// Carry the first object that sits in the wrong place (parent or order) to
/// where the document has it, with its text and the comment lines just above
/// it. `Some(None)`: nothing to move; `None`: the code cannot follow.
fn step_move(src: &str, doc: &Document, roots: &[PNode], top: Option<Span>) -> Option<Option<String>> {
    let mut at: BTreeMap<&str, (&PNode, Option<&str>)> = BTreeMap::new();
    for (n, p, _) in preorder(roots) {
        at.insert(n.id.as_deref()?, (n, p.and_then(|p| p.id.as_deref())));
    }
    let kept = |id: &str| doc.contains(&NodeId::from_raw(id.to_string()));
    // ponytail: O(hermanos²) por padre; vale para interfaces de cientos de objetos, indexar posiciones si crecen a miles.
    for id in doc.walk() {
        let Some(&(n, sp)) = at.get(id.as_str()) else { continue };
        let d = &doc.nodes[&id];
        if d.class != n.class {
            return None;
        }
        // Its neighbour just before it, in the document and in the code.
        let want = doc.children_of(d.parent.as_ref()).iter().take_while(|s| **s != id).filter(|s| at.contains_key(s.as_str())).last().map(|s| s.as_str());
        let siblings: Vec<&PNode> = match sp {
            Some(p) => at[p].0.children.iter().collect(),
            None => roots.iter().collect(),
        };
        let has = siblings.iter().take_while(|s| s.at != n.at).filter_map(|s| s.id.as_deref()).filter(|s| kept(s)).last();
        let dp = d.parent.as_ref().map(|p| p.as_str());
        if dp == sp && want == has {
            continue;
        }
        if top.is_none() && (sp.is_none() || dp.is_none()) {
            return None;
        }
        // What leaves: whole lines when the object has them to itself, with
        // the comment lines right above it.
        let ls = src[..n.field.0].rfind('\n').map_or(0, |i| i + 1);
        let le = src[n.field.1..].find('\n').map_or(src.len(), |i| n.field.1 + i);
        let alone = src[ls..n.field.0].trim().is_empty() && src[n.field.1..le].trim().is_empty() && le < src.len();
        let (from, to) = if alone {
            let mut from = ls;
            while let Some(prev) = src[..from.saturating_sub(1)].rfind('\n').map(|i| i + 1).or((from > 0).then_some(0)) {
                if !src[prev..from].trim_start().starts_with("--") {
                    break;
                }
                from = prev;
            }
            (from, le + 1)
        } else {
            (n.field.0, n.field.1)
        };
        let old = indent_at(src, n.field.0);
        let text_from = if alone { from } else { n.field.0 };
        let text: Vec<&str> = src[text_from..n.end].lines().map(|l| l.strip_prefix(old).unwrap_or(l)).collect();
        // Where it lands, as for a new object.
        let parent = dp.and_then(|p| at.get(p)).map(|p| p.0);
        if dp.is_some() && parent.is_none() {
            return None;
        }
        let (pos, ind, opening, closing) = match (want.map(|w| at[w].0), parent) {
            (Some(b), _) => (b.field.1, indent_at(src, b.field.0).to_string(), if b.sep { "" } else { "," }, String::new()),
            (None, Some(p)) => match p.kids {
                Some(k) => (k.0 + 1, format!("{}\t", indent_at(src, p.at)), "", String::new()),
                None => (p.table.1, format!("{}\t", indent_at(src, p.at)), ", {", format!("\n{}}}", indent_at(src, p.at))),
            },
            (None, None) => (top?.0 + 1, "\t".to_string(), "", String::new()),
        };
        let body: String = text.iter().map(|l| format!("\n{ind}{l}")).collect();
        return Some(Some(splice(src, vec![(from, to, String::new()), (pos, pos, format!("{opening}{body},{closing}"))])));
    }
    Some(None)
}

/// Edits that add and remove whole objects in place, or `None` when the
/// change is one the code cannot follow without rewriting it (an object
/// still out of place, a new class for an id, an object without id).
fn structure(src: &str, doc: &Document, roots: &[PNode], top: Option<Span>) -> Option<Vec<(usize, usize, String)>> {
    let all = preorder(roots);
    let mut in_src: BTreeMap<String, &PNode> = BTreeMap::new();
    for (n, _, _) in &all {
        in_src.insert(n.id.clone()?, n);
    }
    let kept = |id: &str| doc.contains(&NodeId::from_raw(id.to_string()));
    // What stays must keep its parent, class and order.
    let mut parents: Vec<Option<String>> = vec![None];
    for (n, p, _) in &all {
        let id = n.id.clone()?;
        if !kept(&id) {
            continue;
        }
        let d = &doc.nodes[&NodeId::from_raw(id.clone())];
        let sp = p.and_then(|p| p.id.clone());
        if d.class != n.class || d.parent.as_ref().map(|x| x.to_string()) != sp {
            return None;
        }
        parents.push(Some(id));
    }
    for p in &parents {
        let src_order: Vec<&str> = match p {
            Some(p) => in_src[p].children.iter().filter_map(|c| c.id.as_deref()).filter(|c| kept(c)).collect(),
            None => roots.iter().filter_map(|c| c.id.as_deref()).filter(|c| kept(c)).collect(),
        };
        let pid = p.as_ref().map(|p| NodeId::from_raw(p.clone()));
        let doc_order: Vec<String> = doc.children_of(pid.as_ref()).iter().map(|c| c.to_string()).filter(|c| in_src.contains_key(c)).collect();
        if src_order != doc_order {
            return None;
        }
    }
    let mut edits = Vec::new();
    // Removed objects: the topmost ones only, their children go with them.
    for (n, p, _) in &all {
        let id = n.id.as_deref()?;
        if kept(id) || p.is_some_and(|p| !p.id.as_deref().is_some_and(kept)) {
            continue;
        }
        if p.is_none() && top.is_none() {
            return None;
        }
        edits.push(cut(src, n.field));
    }
    // New objects, grouped by where they go so siblings keep their order.
    let mut adds: BTreeMap<usize, (String, String)> = BTreeMap::new();
    for id in doc.walk() {
        let d = &doc.nodes[&id];
        if in_src.contains_key(id.as_str()) || (d.parent.is_none() && top.is_none()) || d.parent.as_ref().is_some_and(|p| !in_src.contains_key(p.as_str())) {
            continue;
        }
        let depth = std::iter::successors(d.parent.clone(), |p| doc.nodes[p].parent.clone()).count();
        let mut text = String::new();
        emit_node(doc, &id, depth.max(1), &mut text);
        let siblings = doc.children_of(d.parent.as_ref());
        let before = siblings.iter().take_while(|s| **s != id).filter(|s| in_src.contains_key(s.as_str())).last();
        let parent = d.parent.as_ref().map(|p| in_src[p.as_str()]);
        let (pos, ind, opening, closing) = match (before.map(|b| in_src[b.as_str()]), parent) {
            (Some(b), _) => (b.field.1, indent_at(src, b.field.0).to_string(), if b.sep { "" } else { "," }, ""),
            (None, Some(p)) => match p.kids {
                Some(k) => (k.0 + 1, format!("{}\t", indent_at(src, p.at)), "", ""),
                None => (p.table.1, format!("{}\t", indent_at(src, p.at)), ", {", "\n}"),
            },
            (None, None) => (top?.0 + 1, "\t".to_string(), "", ""),
        };
        let e = adds.entry(pos).or_insert_with(|| (opening.to_string(), closing.to_string()));
        let _ = write!(e.0, "\n{ind}{text},");
        if !closing.is_empty() {
            e.1 = format!("\n{}}}", &ind[..ind.len() - 1]);
        }
    }
    // A second screen beside a lone one: the code becomes a list.
    if top.is_none() {
        if let Some(r) = roots.first() {
            for id in doc.roots.iter().filter(|r| !in_src.contains_key(r.as_str())) {
                let mut text = String::new();
                emit_node(doc, id, 1, &mut text);
                let e = adds.entry(r.end).or_insert_with(|| (",".into(), "\n}".into()));
                let _ = write!(e.0, "\n\t{text},");
            }
            if adds.contains_key(&r.end) {
                edits.push((r.at, r.at, "{\n\t".into()));
            }
        }
    }
    for (pos, (text, closing)) in adds {
        edits.push((pos, pos, format!("{text}{closing}")));
    }
    Some(edits)
}

// ---------------------------------------------------------------- file

/// Where a project keeps the code of its interface.
pub fn file(root: &std::path::Path) -> std::path::PathBuf {
    root.join("code").join("ui.luau")
}

/// The code for `doc`: the saved file brought up to date, or a fresh one. A
/// file with an error comes back untouched with its diagnostic.
pub fn load(root: &std::path::Path, doc: &Document) -> (String, Option<Diagnostic>) {
    match std::fs::read_to_string(file(root)) {
        Ok(src) => match patch(&src, doc) {
            Ok(s) => (s, None),
            Err(d) => (src, Some(d)),
        },
        Err(_) => (emit(doc), None),
    }
}

pub fn store(root: &std::path::Path, src: &str) -> Result<(), String> {
    let f = file(root);
    if std::fs::read_to_string(&f).is_ok_and(|old| old == src) {
        return Ok(());
    }
    std::fs::create_dir_all(f.parent().unwrap_or(root)).map_err(|e| e.to_string())?;
    creativity_document::write_atomic(&f, src.as_bytes()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use creativity_commands::History;
    use creativity_core::{Color3, ProjectId, UDim2, Value};
    use creativity_document::Node;

    fn sample() -> Document {
        let mut d = Document::new_ui(ProjectId::new(), "t");
        d.insert(Node::new("ScreenGui", "HUD").with_id("hud"), None, None).unwrap();
        let hud = Some(NodeId::from_raw("hud"));
        d.insert(Node::new("Frame", "Panel").with_id("panel").prop("BackgroundColor3", Value::Color3(Color3 { r: 0.1, g: 0.2, b: 0.3 })), hud.clone(), None).unwrap();
        let panel = Some(NodeId::from_raw("panel"));
        d.insert(Node::new("TextLabel", "Título").with_id("title").prop("Text", Value::String("Hola \"mundo\"\n".into())).prop("Font", Value::enum_item("Font", "GothamBold")), panel.clone(), None).unwrap();
        d.insert(Node::new("ImageLabel", "Logo").with_id("logo").prop("Image", Value::Content("rbxassetid://1".into())), panel.clone(), None).unwrap();
        d.insert(
            Node::new("TextButton", "Play")
                .with_id("play")
                .prop("Text", Value::String("Jugar".into()))
                .prop("Size", Value::UDim2(UDim2::from_offset(220, 56)))
                .prop("Position", Value::UDim2(UDim2::new(0.5, -110, 1.0, -80)))
                .prop("AutoButtonColor", Value::Bool(false)),
            panel,
            None,
        )
        .unwrap();
        d
    }

    fn run(doc: &mut Document, src: &str) -> String {
        let s = apply(doc, src).unwrap_or_else(|e| panic!("{e:?}\n{src}"));
        if let Some(c) = s.command {
            History::new().execute(doc, c).unwrap();
        }
        s.source
    }

    fn same(a: &Document, b: &Document) {
        assert_eq!(a.roots, b.roots);
        for (id, n) in &a.nodes {
            let m = &b.nodes[id];
            assert_eq!((&n.class, &n.name, &n.parent, &n.children, &n.properties), (&m.class, &m.name, &m.parent, &m.children, &m.properties), "{id}");
        }
        assert_eq!(a.nodes.len(), b.nodes.len());
    }

    #[test]
    fn source_round_trips() {
        let d = sample();
        let src = emit(&d);
        assert!(apply(&d, &src).unwrap().command.is_none(), "{src}");
        let mut empty = Document::new_ui(ProjectId::new(), "t");
        run(&mut empty, &src);
        same(&d, &empty);
        assert_eq!(emit(&empty), src);
    }

    #[test]
    fn width_from_code_and_from_canvas() {
        let mut d = sample();
        let src = emit(&d).replace("return", "-- mi nota\nreturn");
        let edited = src.replace("UDim2.fromOffset(220, 56)", "UDim2.fromOffset(300, 56)");
        run(&mut d, &edited);
        assert_eq!(d.get(&NodeId::from_raw("play")).unwrap().get("Size"), Some(&Value::UDim2(UDim2::from_offset(300, 56))));

        d.set_property(&NodeId::from_raw("play"), "Size", Some(Value::UDim2(UDim2::from_offset(320, 56)))).unwrap();
        d.set_property(&NodeId::from_raw("play"), "ZIndex", Some(Value::Number(3.0))).unwrap();
        d.set_property(&NodeId::from_raw("play"), "AutoButtonColor", None).unwrap();
        let back = patch(&edited, &d).unwrap();
        assert!(back.contains("-- mi nota\nreturn"), "{back}");
        assert!(back.contains("UDim2.fromOffset(320, 56)") && back.contains("ZIndex = 3") && !back.contains("AutoButtonColor"), "{back}");
        assert!(apply(&d, &back).unwrap().command.is_none(), "{back}");
    }

    #[test]
    fn errors_point_at_the_line_and_change_nothing() {
        let d = sample();
        let src = emit(&d);
        let broken = src.replacen("Text = \"Jugar\"", "Text = ", 1);
        let line = broken.lines().position(|l| l.contains("Text = ,") || l.trim() == "Text =").map(|i| i + 1);
        let e = apply(&d, &broken).err().unwrap();
        assert!(line.is_none_or(|l| e.line == l || e.line == l + 1), "{e:?}");
        let e = apply(&d, &src.replace("Text = \"Jugar\"", "Txt = \"Jugar\"")).err().unwrap();
        assert!(e.message.contains("Txt"), "{e:?}");
        let e = apply(&d, &src.replace("AutoButtonColor = false", "AutoButtonColor = 3")).err().unwrap();
        assert!(e.message.contains("AutoButtonColor"), "{e:?}");
        assert!(apply(&d, "return UI.Nada({})").is_err());
        assert!(apply(&d, &src.replace("id = \"logo\"", "id = \"play\"")).is_err());
    }

    #[test]
    fn new_nodes_get_ids_and_missing_ones_are_deleted() {
        let mut d = sample();
        let src = emit(&d);
        let start = src.find("\t\tUI.ImageLabel").unwrap();
        let end = start + src[start..].find("}),\n").unwrap() + 4;
        let edited = format!("{}\t\tUI.TextButton({{ Name = \"Salir\", Text = \"Salir\" }}),\n{}", &src[..start], &src[end..]);
        let out = run(&mut d, &edited);
        assert!(!d.contains(&NodeId::from_raw("logo")));
        let salir = d.find_by_name("Salir").unwrap().id.clone();
        assert!(out.contains(&format!("id = \"{salir}\"")), "{out}");
        assert_eq!(d.get(&NodeId::from_raw("panel")).unwrap().children[1], salir);
        assert!(apply(&d, &out).unwrap().command.is_none());
    }

    #[test]
    fn one_object_as_code() {
        let d = sample();
        let one = node_source(&d, &NodeId::from_raw("panel")).unwrap();
        assert!(one.starts_with("UI.Frame({") && one.contains("id = \"play\"") && !one.contains("ScreenGui"), "{one}");
        assert!(emit(&d).contains(&one.replace('\n', "\n\t")));
        assert!(node_source(&d, &NodeId::from_raw("nada")).is_none());
    }

    #[test]
    fn emitted_code_is_real_luau() {
        let lua = mlua::Lua::new();
        lua.load(
            r#"
            local function ctor() return setmetatable({}, { __index = function() return function(...) return { ... } end end }) end
            Color3, UDim2, UDim, Vector2, Rect = ctor(), ctor(), ctor(), ctor(), ctor()
            Enum = setmetatable({}, { __index = function(_, e) return setmetatable({}, { __index = function(_, i) return e .. "." .. i end }) end })
            UI = setmetatable({}, { __index = function(_, class) return function(props, kids) props.class = class; props.kids = kids or {}; return props end end })
            "#,
        )
        .exec()
        .unwrap();
        let src = emit(&sample());
        let t: mlua::Table = lua.load(&src).eval().unwrap_or_else(|e| panic!("{e}\n{src}"));
        assert_eq!(t.get::<String>("class").unwrap(), "ScreenGui");
        let panel: mlua::Table = t.get::<mlua::Table>("kids").unwrap().get(1).unwrap();
        assert_eq!(panel.get::<mlua::Table>("kids").unwrap().len().unwrap(), 3);
    }

    #[test]
    fn hundred_alternating_edits_keep_ids_and_comments() {
        let mut d = sample();
        let ids: Vec<NodeId> = d.walk();
        let mut src = emit(&d).replace("\t\t\tText = \"Jugar\",", "\t\t\t-- botón principal\n\t\t\tText = \"Jugar\",");
        let play = NodeId::from_raw("play");
        for i in 0..100 {
            let w = 220 + i;
            if i % 2 == 0 {
                src = src.replace(&format!("fromOffset({w}, 56)"), &format!("fromOffset({}, 56)", w + 1));
                src = run(&mut d, &src);
            } else {
                d.set_property(&play, "Size", Some(Value::UDim2(UDim2::from_offset(w + 1, 56)))).unwrap();
                src = patch(&src, &d).unwrap();
            }
            assert_eq!(d.get(&play).unwrap().get("Size"), Some(&Value::UDim2(UDim2::from_offset(w + 1, 56))));
        }
        assert_eq!(d.walk(), ids);
        assert!(src.contains("-- botón principal") && src.contains("fromOffset(320, 56)"), "{src}");
    }

    #[test]
    fn file_keeps_comments_and_reports_errors() {
        let root = std::env::temp_dir().join(NodeId::new().to_string());
        let mut d = sample();
        assert_eq!(load(&root, &d), (emit(&d), None));
        store(&root, &emit(&d).replace("return", "-- mío\nreturn")).unwrap();
        d.set_property(&NodeId::from_raw("play"), "Text", Some(Value::String("Ya".into()))).unwrap();
        let (src, err) = load(&root, &d);
        assert!(err.is_none() && src.contains("-- mío") && src.contains("\"Ya\""), "{src}");
        store(&root, "return UI.ScreenGui({").unwrap();
        assert!(load(&root, &d).1.is_some_and(|e| e.line == 1));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn canvas_structure_changes_still_give_matching_code() {
        let mut d = sample();
        let src = emit(&d);
        d.remove(&NodeId::from_raw("logo")).unwrap();
        d.insert(Node::new("TextLabel", "Nuevo").with_id("nuevo"), Some(NodeId::from_raw("hud")), None).unwrap();
        let back = patch(&src, &d).unwrap();
        assert!(apply(&d, &back).unwrap().command.is_none(), "{back}");
    }

    #[test]
    fn adding_and_removing_objects_on_the_canvas_keeps_comments() {
        let mut d = sample();
        let src = emit(&d).replace("\t\tUI.TextLabel(", "\t\t-- el título\n\t\tUI.TextLabel(").replace("return", "-- arriba\nreturn");
        // Delete one, add one between two others, add a first child to a leaf.
        d.remove(&NodeId::from_raw("logo")).unwrap();
        d.insert(Node::new("TextLabel", "Nuevo").with_id("nuevo"), Some(NodeId::from_raw("panel")), Some(1)).unwrap();
        d.insert(Node::new("UICorner", "Esquina").with_id("esq"), Some(NodeId::from_raw("play")), None).unwrap();
        let back = patch(&src, &d).unwrap();
        assert!(back.contains("-- el título") && back.contains("-- arriba"), "{back}");
        assert!(!back.contains("logo") && back.contains("id = \"nuevo\"") && back.contains("id = \"esq\""), "{back}");
        assert!(apply(&d, &back).unwrap().command.is_none(), "{back}");
        // And a new screen beside the first keeps them too.
        d.insert(Node::new("ScreenGui", "Menú").with_id("menu"), None, None).unwrap();
        let back = patch(&back, &d).unwrap();
        assert!(back.contains("-- el título") && back.contains("id = \"menu\""), "{back}");
        assert!(apply(&d, &back).unwrap().command.is_none(), "{back}");
    }

    #[test]
    fn moving_objects_on_the_canvas_keeps_comments() {
        let mut d = sample();
        let mut src = emit(&d).replace("\t\tUI.TextButton(", "\t\t-- el botón\n\t\tUI.TextButton(").replace("\t\t\tText = \"Jugar\",", "\t\t\t-- dentro\n\t\t\tText = \"Jugar\",").replace("return", "-- arriba\nreturn");
        let (play, logo) = (NodeId::from_raw("play"), NodeId::from_raw("logo"));
        // First in its parent, then into another parent, then a leaf gets a child.
        let moves: [(&NodeId, &str, Option<usize>); 3] = [(&play, "panel", Some(0)), (&play, "hud", None), (&logo, "play", None)];
        for (id, parent, index) in moves {
            d.reparent(id, Some(NodeId::from_raw(parent)), index).unwrap();
            src = patch(&src, &d).unwrap();
            assert!(apply(&d, &src).unwrap().command.is_none(), "{src}");
            let above = src.lines().skip_while(|l| !l.contains("-- el botón")).nth(1).unwrap_or_default();
            assert!(above.contains("UI.TextButton(") && src.contains("-- dentro") && src.contains("-- arriba"), "{src}");
        }
    }
}
