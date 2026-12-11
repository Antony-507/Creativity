//! Editing operations. Each returns commands; nothing here changes a document.

use crate::geom::{self, to_d, v, vector2};
use crate::schema::{self, get, is_layer, is_shape, num, vec2};
use creativity_commands::Command;
use creativity_core::{NodeId, Value, Vector2};
use creativity_document::{Design, Document, Node, Override};
use vello_cpu::kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape, Vec2};

pub type R<T> = Result<T, String>;

pub fn set(id: &NodeId, p: &str, v: Value) -> Command {
    Command::SetProperty { id: id.clone(), property: p.into(), value: Some(v) }
}

pub fn vec(p: Vec2) -> Value {
    Value::Vector2(vector2(p))
}

fn group_of(label: &str, commands: Vec<Command>) -> Command {
    Command::Group { label: label.into(), commands }
}

/// Where a new layer goes for a selection: inside a selected group, beside a
/// selected layer, else on the artboard. Never inside an adjustment, where a
/// layer would become its mask: that only happens on purpose.
pub fn parent_for(doc: &Document, sel: Option<&NodeId>, class: &str) -> Option<NodeId> {
    let mut cur = sel.and_then(|s| doc.get(s));
    while let Some(n) = cur {
        if schema::can_hold(Some(&n.class), class) && n.class != "Adjust" {
            return Some(n.id.clone());
        }
        cur = n.parent.as_ref().and_then(|p| doc.get(p));
    }
    doc.roots.iter().find(|r| doc.nodes[*r].class == "Artboard").cloned()
}

/// A layer covering `rect` (artboard coordinates), under the selection's parent.
pub fn create(doc: &Document, sel: Option<&NodeId>, mut n: Node, rect: Rect) -> R<(NodeId, Command)> {
    let parent = parent_for(doc, sel, &n.class).ok_or("crea primero una mesa de trabajo")?;
    let inv = geom::to_artboard(doc, &parent);
    if inv.determinant().abs() < 1e-9 {
        return Err("el grupo está aplastado".into());
    }
    let r = inv.inverse().transform_rect_bbox(rect);
    n.properties.insert("Position".into(), vec(r.origin().to_vec2()));
    if schema::class(&n.class).is_some_and(|c| c.prop("Size").is_some()) {
        n.properties.insert("Size".into(), vec(Vec2::new(r.width(), r.height())));
    }
    let id = n.id.clone();
    Ok((id, Command::CreateNode { node: n, parent: Some(parent), index: None }))
}

/// A Path layer from outline data in artboard coordinates.
pub fn create_path(doc: &Document, sel: Option<&NodeId>, path: &BezPath, template: Node) -> R<(NodeId, Command)> {
    if path.segments().count() == 0 {
        return Err("el trazado necesita al menos dos puntos".into());
    }
    let parent = parent_for(doc, sel, "Path").ok_or("crea primero una mesa de trabajo")?;
    let mut p = path.clone();
    p.apply_affine(geom::to_artboard(doc, &parent).inverse());
    let mut n = template;
    put_path(&mut n, &p);
    let id = n.id.clone();
    Ok((id, Command::CreateNode { node: n, parent: Some(parent), index: None }))
}

/// Give a node a path in its parent's coordinates (no rotation).
fn put_path(n: &mut Node, p: &BezPath) {
    let b = p.bounding_box();
    let size = Vec2::new(b.width().max(0.01), b.height().max(0.01));
    let mut d = p.clone();
    d.apply_affine(Affine::translate(-b.origin().to_vec2()));
    n.properties.insert("Position".into(), vec(b.origin().to_vec2()));
    n.properties.insert("Size".into(), vec(size));
    n.properties.insert("Natural".into(), vec(size));
    n.properties.insert("D".into(), Value::String(to_d(&d)));
}

/// Replace a Path's outline (in its own coordinates), keeping it in place.
pub fn set_path(doc: &Document, id: &NodeId, path: &BezPath) -> R<Command> {
    let n = doc.get(id).filter(|n| n.class == "Path").ok_or("no es un trazado")?;
    let b = path.bounding_box();
    let size = Vec2::new(b.width().max(0.01), b.height().max(0.01));
    // Rotation turns around the box center, so the center decides the place.
    let center = geom::transform(doc, n) * b.center();
    let mut d = path.clone();
    d.apply_affine(Affine::translate(-b.origin().to_vec2()));
    let pos = center.to_vec2() - Vec2::new(b.width(), b.height()) / 2.0;
    Ok(group_of("Editar trazado", vec![set(id, "D", Value::String(to_d(&d))), set(id, "Natural", vec(size)), set(id, "Size", vec(size)), set(id, "Position", vec(pos))]))
}

/// Move layers by a distance in artboard coordinates.
pub fn translate(doc: &Document, ids: &[NodeId], d: Vec2, snap: f64) -> Vec<Command> {
    ids.iter()
        .filter_map(|id| doc.get(id))
        .filter(|n| schema::class(&n.class).is_some_and(|c| c.prop("Position").is_some()) && n.class != "Artboard")
        .map(|n| {
            let inv = geom::parent_tf(doc, &n.id).inverse();
            let local = inv * Point::new(d.x, d.y) - inv * Point::ORIGIN;
            let p = v(vec2(n, "Position")) + local;
            let s = |x: f64| {
                if snap > 1.0 {
                    (x / snap).round() * snap
                } else {
                    x
                }
            };
            set(&n.id, "Position", vec(Vec2::new(s(p.x), s(p.y))))
        })
        .collect()
}

/// Topmost selected nodes only: a child of a selected group moves with it.
pub fn top_level(doc: &Document, ids: &[NodeId]) -> Vec<NodeId> {
    let order = doc.walk();
    let mut out: Vec<NodeId> = ids.iter().filter(|i| doc.contains(i) && !ids.iter().any(|o| o != *i && doc.is_ancestor(o, i))).cloned().collect();
    out.sort_by_key(|i| order.iter().position(|o| o == i));
    out.dedup();
    out
}

/// Resize from a handle by a distance in artboard coordinates, with the
/// opposite side still. `keep` preserves proportions.
pub fn resize(doc: &Document, id: &NodeId, handle: (i8, i8), d: Vec2, keep: bool, snap: f64) -> R<Vec<Command>> {
    let n = doc.get(id).ok_or("la capa no existe")?;
    let full = geom::to_artboard(doc, id);
    let tf = geom::transform(doc, n);
    if full.determinant().abs() < 1e-9 {
        return Err("la capa está aplastada".into());
    }
    let b = geom::local_box(doc, n);
    let inv = full.inverse();
    let ld = inv * Point::new(d.x, d.y) - inv * Point::ORIGIN;
    let round = |x: f64| {
        if snap > 1.0 {
            (x / snap).round() * snap
        } else {
            x
        }
    };
    let side = |h: i8, size: f64, delta: f64| {
        if h == 0 {
            size
        } else {
            round(size + delta * h as f64).max(1.0)
        }
    };
    let (mut w, mut h) = (side(handle.0, b.width(), ld.x), side(handle.1, b.height(), ld.y));
    if keep && b.width() > 0.0 && b.height() > 0.0 {
        let k = match handle {
            (0, _) => h / b.height(),
            (_, 0) => w / b.width(),
            _ => (w / b.width()).max(h / b.height()),
        };
        (w, h) = (b.width() * k, b.height() * k);
    }
    let anchor = |bx: Rect| Point::new(bx.center().x - bx.width() / 2.0 * handle.0 as f64, bx.center().y - bx.height() / 2.0 * handle.1 as f64);
    let before = tf * anchor(b);
    let mut next = n.clone();
    let mut out = Vec::new();
    let mut put = |next: &mut Node, p: &str, val: Value| {
        next.properties.insert(p.into(), val.clone());
        out.push(set(id, p, val));
    };
    let has = |p: &str| schema::class(&n.class).is_some_and(|c| c.prop(p).is_some());
    if has("Size") {
        put(&mut next, "Size", vec(Vec2::new(w, h)));
    } else if has("Scale") {
        let s = vec2(n, "Scale");
        let k = Vec2::new(if b.width() > 0.0 { w / b.width() } else { 1.0 }, if b.height() > 0.0 { h / b.height() } else { 1.0 });
        put(&mut next, "Scale", Value::Vector2(Vector2 { x: s.x * k.x as f32, y: s.y * k.y as f32 }));
    } else if n.class == "Text" {
        let k = if handle.0 == 0 { h / b.height().max(1.0) } else { w / b.width().max(1.0) };
        put(&mut next, "TextSize", Value::Number(((num(n, "TextSize") * k).max(1.0) * 10.0).round() / 10.0));
    } else {
        return Err("esta capa no cambia de tamaño".into());
    }
    let mut after_doc = doc.clone();
    *after_doc.get_mut(id).unwrap() = next.clone();
    let after = geom::transform(&after_doc, &next) * anchor(geom::local_box(&after_doc, &next));
    out.push(set(id, "Position", vec(v(vec2(n, "Position")) + (before - after))));
    Ok(out)
}

pub const ALIGNS: [(&str, &str); 6] = [("left", "Izquierda"), ("hcenter", "Centro horizontal"), ("right", "Derecha"), ("top", "Arriba"), ("vcenter", "Centro vertical"), ("bottom", "Abajo")];

/// Align layers with each other, or a single one with its artboard.
pub fn align(doc: &Document, ids: &[NodeId], edge: &str) -> R<Command> {
    let ids = top_level(doc, ids);
    let boxes: Vec<Rect> = ids.iter().map(|i| geom::board_box(doc, i)).collect();
    let target = match &boxes[..] {
        [] => return Err("selecciona alguna capa".into()),
        [_] => {
            let a = geom::artboard_of(doc, &ids[0]).ok_or("la capa no está en una mesa")?;
            let s = vec2(&doc.nodes[&a], "Size");
            Rect::new(0.0, 0.0, s.x as f64, s.y as f64)
        }
        many => many.iter().copied().reduce(|a, b| a.union(b)).unwrap(),
    };
    let mut out = Vec::new();
    for (id, b) in ids.iter().zip(&boxes) {
        let d = match edge {
            "left" => Vec2::new(target.x0 - b.x0, 0.0),
            "hcenter" => Vec2::new(target.center().x - b.center().x, 0.0),
            "right" => Vec2::new(target.x1 - b.x1, 0.0),
            "top" => Vec2::new(0.0, target.y0 - b.y0),
            "vcenter" => Vec2::new(0.0, target.center().y - b.center().y),
            _ => Vec2::new(0.0, target.y1 - b.y1),
        };
        out.extend(translate(doc, std::slice::from_ref(id), d, 1.0));
    }
    Ok(group_of("Alinear", out))
}

/// Same gap between layers.
pub fn distribute(doc: &Document, ids: &[NodeId], vertical: bool) -> R<Command> {
    let ids = top_level(doc, ids);
    if ids.len() < 3 {
        return Err("selecciona tres capas o más para repartirlas".into());
    }
    let (lo, hi) = if vertical { ((|b: &Rect| b.y0) as fn(&Rect) -> f64, (|b: &Rect| b.y1) as fn(&Rect) -> f64) } else { ((|b: &Rect| b.x0) as fn(&Rect) -> f64, (|b: &Rect| b.x1) as fn(&Rect) -> f64) };
    let mut items: Vec<(NodeId, Rect)> = ids.into_iter().map(|i| (i.clone(), geom::board_box(doc, &i))).collect();
    items.sort_by(|a, b| lo(&a.1).total_cmp(&lo(&b.1)));
    let start = lo(&items[0].1);
    let end = items.iter().map(|i| hi(&i.1)).fold(f64::MIN, f64::max);
    let used: f64 = items.iter().map(|i| hi(&i.1) - lo(&i.1)).sum();
    let gap = (end - start - used) / (items.len() - 1) as f64;
    let mut at = start;
    let mut out = Vec::new();
    for (id, b) in &items {
        let d = at - lo(b);
        out.extend(translate(doc, std::slice::from_ref(id), if vertical { Vec2::new(0.0, d) } else { Vec2::new(d, 0.0) }, 1.0));
        at += hi(b) - lo(b) + gap;
    }
    Ok(group_of("Repartir", out))
}

fn siblings(doc: &Document, ids: &[NodeId]) -> R<(Vec<NodeId>, Option<NodeId>, usize)> {
    let ids = top_level(doc, ids);
    let Some(first) = ids.first() else {
        return Err("selecciona alguna capa".into());
    };
    let parent = doc.nodes[first].parent.clone();
    if ids.iter().any(|i| doc.nodes[i].parent != parent) {
        return Err("las capas deben estar en el mismo grupo".into());
    }
    let all = doc.children_of(parent.as_ref());
    let top = ids.iter().filter_map(|i| all.iter().position(|c| c == i)).max().unwrap_or(0);
    // After taking the layers out, the group goes where the topmost was.
    let index = top + 1 - ids.len();
    Ok((ids, parent, index))
}

fn wrap(doc: &Document, ids: &[NodeId], n: Node, label: &str) -> R<(NodeId, Command)> {
    let (ids, parent, index) = siblings(doc, ids)?;
    let id = n.id.clone();
    let count = doc.children_of(parent.as_ref()).len();
    let mut out = vec![Command::CreateNode { node: n, parent: parent.clone(), index: Some(count) }];
    out.extend(ids.iter().map(|i| Command::Reparent { id: i.clone(), parent: Some(id.clone()), index: None }));
    out.push(Command::Reparent { id: id.clone(), parent, index: Some(index) });
    Ok((id, group_of(label, out)))
}

pub fn group(doc: &Document, ids: &[NodeId]) -> R<(NodeId, Command)> {
    if top_level(doc, ids).iter().any(|i| !is_layer(&doc.nodes[i].class)) {
        return Err("solo se agrupan capas".into());
    }
    wrap(doc, ids, Node::new("Group", "Grupo"), "Agrupar")
}

pub fn boolean(doc: &Document, ids: &[NodeId], op: &str) -> R<(NodeId, Command)> {
    let top = top_level(doc, ids);
    if top.len() < 2 {
        return Err("selecciona dos formas o más".into());
    }
    if top.iter().any(|i| !is_shape(&doc.nodes[i].class)) {
        return Err("solo se combinan formas, trazados y textos".into());
    }
    let mut n = Node::new("Boolean", "Forma combinada").prop("Op", Value::enum_item("GfxOp", op));
    // Looks like the bottom shape.
    let base = &doc.nodes[&top[0]];
    for p in ["Fill", "Color", "Color2", "FillTransparency", "FillTransparency2", "GradientAngle", "Thickness", "StrokeColor", "StrokeTransparency", "Join"] {
        if let Some(v) = base.get(p) {
            n.properties.insert(p.into(), v.clone());
        }
    }
    wrap(doc, ids, n, "Combinar formas")
}

/// Multiply every length of a layer.
fn scale_lengths(n: &mut Node, k: f64) {
    let Some(c) = schema::class(&n.class) else {
        return;
    };
    for p in c.props() {
        let name = p.name;
        let value = match name {
            "Size" | "Scale" | "ShadowOffset" => {
                let s = vec2(n, name);
                Value::Vector2(Vector2 { x: s.x * k as f32, y: s.y * k as f32 })
            }
            "TextSize" | "Spacing" | "Thickness" | "CornerRadius" | "ShadowBlur" | "Blur" => Value::Number(num(n, name) * k),
            "Curve" if n.class == "Text" => {
                let mut d = geom::parse(&get(n, name)).unwrap_or_default();
                d.apply_affine(Affine::scale(k));
                Value::String(if d.is_empty() { String::new() } else { to_d(&d) })
            }
            _ => continue,
        };
        if n.get(name).is_some() || matches!(name, "Size" | "Scale" | "TextSize") {
            n.properties.insert(name.into(), value);
        }
    }
}

pub fn ungroup(doc: &Document, id: &NodeId) -> R<(Vec<NodeId>, Command)> {
    let g = doc.get(id).filter(|n| n.class == "Group").ok_or("no es un grupo")?;
    let s = vec2(g, "Scale");
    if (s.x - s.y).abs() > 1e-4 {
        return Err("el grupo está estirado: iguala su escala antes de desagrupar".into());
    }
    let parent = g.parent.clone();
    let at = doc.children_of(parent.as_ref()).iter().position(|c| c == id).unwrap_or(0);
    let tf = geom::transform(doc, g);
    let turn = num(g, "Rotation");
    let mut out = Vec::new();
    for (i, c) in g.children.iter().enumerate() {
        let n = &doc.nodes[c];
        let mut next = n.clone();
        if n.class != "Adjust" {
            let center = tf * (geom::transform(doc, n) * geom::local_box(doc, n).center());
            scale_lengths(&mut next, s.x as f64);
            if turn != 0.0 {
                next.properties.insert("Rotation".into(), Value::Number(num(n, "Rotation") + turn));
            }
            let mut tmp = doc.clone();
            *tmp.get_mut(c).unwrap() = next.clone();
            let moved = geom::transform(&tmp, &next) * geom::local_box(&tmp, &next).center();
            next.properties.insert("Position".into(), vec(v(vec2(n, "Position")) + (center - moved)));
        }
        out.push(Command::Reparent { id: c.clone(), parent: parent.clone(), index: Some(at + 1 + i) });
        for (k, val) in &next.properties {
            if n.get(k) != Some(val) {
                out.push(set(c, k, val.clone()));
            }
        }
    }
    out.push(Command::DeleteNode { id: id.clone() });
    Ok((g.children.clone(), group_of("Desagrupar", out)))
}

/// Turn a shape into an editable path that looks the same.
pub fn to_path(doc: &Document, id: &NodeId) -> R<(NodeId, Command)> {
    let n = doc.get(id).filter(|n| is_shape(&n.class) && n.class != "Path").ok_or("selecciona una forma, un texto o una combinación")?;
    let mut p = geom::outline(doc, n);
    if p.is_empty() {
        return Err("la forma está vacía".into());
    }
    let mut out = Node::new("Path", &n.name);
    let spec = schema::class("Path").unwrap();
    out.properties = n.properties.iter().filter(|(k, _)| spec.prop(k).is_some()).map(|(k, v)| (k.clone(), v.clone())).collect();
    out.meta.bindings = n.meta.bindings.iter().filter(|(k, _)| spec.prop(k).is_some()).map(|(k, v)| (k.clone(), v.clone())).collect();
    let center = geom::transform(doc, n) * p.bounding_box().center();
    if spec_has(n, "Scale") {
        let s = vec2(n, "Scale");
        p.apply_affine(Affine::scale_non_uniform(s.x as f64, s.y as f64));
    }
    put_path(&mut out, &p);
    let b = p.bounding_box();
    out.properties.insert("Position".into(), vec(center.to_vec2() - Vec2::new(b.width(), b.height()) / 2.0));
    let at = doc.children_of(n.parent.as_ref()).iter().position(|c| c == id);
    let new = out.id.clone();
    Ok((new, group_of("Convertir en trazado", vec![Command::DeleteNode { id: id.clone() }, Command::CreateNode { node: out, parent: n.parent.clone(), index: at }])))
}

fn spec_has(n: &Node, p: &str) -> bool {
    schema::class(&n.class).is_some_and(|c| c.prop(p).is_some())
}

/// Make a text follow a shape's outline. The shape stays.
pub fn text_on_curve(doc: &Document, text: &NodeId, shape: &NodeId) -> R<Command> {
    let t = doc.get(text).filter(|n| n.class == "Text").ok_or("selecciona un texto y un trazado")?;
    let s = doc.get(shape).filter(|n| is_shape(&n.class) && n.class != "Text").ok_or("selecciona un texto y un trazado")?;
    let mut p = geom::outline(doc, s);
    p.apply_affine(geom::parent_tf(doc, text).inverse() * geom::to_artboard(doc, shape));
    let _ = t;
    Ok(group_of(
        "Texto en curva",
        vec![set(text, "Curve", Value::String(to_d(&p))), set(text, "Position", vec(Vec2::ZERO)), set(text, "Rotation", Value::Number(0.0)), set(text, "Align", Value::enum_item("GfxAlign", "Center"))],
    ))
}

/// Point of a path that can be dragged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Handle {
    pub el: usize,
    pub k: usize,
    pub anchor: bool,
    pub at: Point,
}

pub fn handles(p: &BezPath) -> Vec<Handle> {
    let mut out = Vec::new();
    for (el, e) in p.elements().iter().enumerate() {
        let mut add = |k, anchor, at| out.push(Handle { el, k, anchor, at });
        match *e {
            PathEl::MoveTo(a) | PathEl::LineTo(a) => add(0, true, a),
            PathEl::QuadTo(a, b) => {
                add(0, false, a);
                add(1, true, b);
            }
            PathEl::CurveTo(a, b, c) => {
                add(0, false, a);
                add(1, false, b);
                add(2, true, c);
            }
            PathEl::ClosePath => {}
        }
    }
    out
}

fn point_mut(e: &mut PathEl, k: usize) -> Option<&mut Point> {
    match (e, k) {
        (PathEl::MoveTo(a) | PathEl::LineTo(a) | PathEl::QuadTo(a, _) | PathEl::CurveTo(a, _, _), 0) => Some(a),
        (PathEl::QuadTo(_, b) | PathEl::CurveTo(_, b, _), 1) => Some(b),
        (PathEl::CurveTo(_, _, c), 2) => Some(c),
        _ => None,
    }
}

/// Move one point. Anchors carry their curve handles and, where a closed path
/// meets itself, the other end.
pub fn move_handle(p: &BezPath, h: Handle, to: Point) -> BezPath {
    let d = to - h.at;
    let mut els = p.elements().to_vec();
    let mut shift: Vec<(usize, usize)> = vec![(h.el, h.k)];
    if h.anchor {
        for o in handles(p).into_iter().filter(|o| o.anchor && o.el != h.el && (o.at - h.at).hypot() < 1e-6) {
            shift.push((o.el, o.k));
        }
        for (el, _) in shift.clone() {
            if let PathEl::CurveTo(..) = els[el] {
                shift.push((el, 1));
            }
            if let Some(PathEl::CurveTo(..)) = els.get(el + 1) {
                shift.push((el + 1, 0));
            }
        }
        shift.sort();
        shift.dedup();
    }
    for (el, k) in shift {
        if let Some(q) = point_mut(&mut els[el], k) {
            *q += d;
        }
    }
    BezPath::from_vec(els)
}

/// Nudge a move so edges and centers line up with the artboard and the other
/// layers. Returns the adjusted distance and the lines to show.
pub fn guides(doc: &Document, ids: &[NodeId], d: Vec2, tol: f64) -> (Vec2, Vec<(Point, Point)>) {
    let ids = top_level(doc, ids);
    let Some(board) = ids.first().and_then(|i| geom::artboard_of(doc, i)) else {
        return (d, Vec::new());
    };
    let Some(b) = ids.iter().map(|i| geom::board_box(doc, i)).reduce(|a, b| a.union(b)) else {
        return (d, Vec::new());
    };
    let s = vec2(&doc.nodes[&board], "Size");
    let mut targets = vec![Rect::new(0.0, 0.0, s.x as f64, s.y as f64)];
    for c in &doc.nodes[&board].children {
        if is_layer(&doc.nodes[c].class) && doc.nodes[c].class != "Adjust" && !ids.iter().any(|i| i == c || doc.is_ancestor(c, i)) {
            targets.push(geom::board_box(doc, c));
        }
    }
    let moved = b + d;
    // Smallest correction on an axis, and the target it lines up with.
    let best = |m: [f64; 3], at: &dyn Fn(&Rect) -> [f64; 3]| {
        let mut found: Option<(f64, f64, Rect)> = None;
        for t in &targets {
            for x in at(t) {
                for y in m {
                    let k = x - y;
                    if k.abs() <= tol && found.is_none_or(|(f, ..)| k.abs() < f.abs()) {
                        found = Some((k, x, *t));
                    }
                }
            }
        }
        found
    };
    let xs = |r: &Rect| [r.x0, r.center().x, r.x1];
    let ys = |r: &Rect| [r.y0, r.center().y, r.y1];
    let (fx, fy) = (best(xs(&moved), &xs), best(ys(&moved), &ys));
    let adj = Vec2::new(d.x + fx.map_or(0.0, |f| f.0), d.y + fy.map_or(0.0, |f| f.0));
    let end = b + adj;
    let mut lines = Vec::new();
    if let Some((_, x, t)) = fx {
        lines.push((Point::new(x, t.y0.min(end.y0)), Point::new(x, t.y1.max(end.y1))));
    }
    if let Some((_, y, t)) = fy {
        lines.push((Point::new(t.x0.min(end.x0), y), Point::new(t.x1.max(end.x1), y)));
    }
    (adj, lines)
}

/// Drag a crop edge: the picture stays still and more or less of it shows.
pub fn crop(doc: &Document, id: &NodeId, handle: (i8, i8), d: Vec2) -> R<Vec<Command>> {
    let n = doc.get(id).filter(|n| n.class == "Image").ok_or("selecciona una imagen")?;
    let full = geom::to_artboard(doc, id);
    if full.determinant().abs() < 1e-9 {
        return Err("la imagen está aplastada".into());
    }
    let ld = full.inverse() * Point::new(d.x, d.y) - full.inverse() * Point::ORIGIN;
    let (s, c0, c1) = (vec2(n, "Size"), vec2(n, "CropMin"), vec2(n, "CropMax"));
    // New crop range and size along one axis.
    let axis = |h: i8, d: f64, size: f64, lo: f64, hi: f64| {
        let whole = size / (hi - lo).max(1e-6);
        match h {
            1 => (lo, (hi + d / whole).clamp(lo + 1.0 / whole.max(1.0), 1.0)),
            -1 => ((lo + d / whole).clamp(0.0, hi - 1.0 / whole.max(1.0)), hi),
            _ => (lo, hi),
        }
    };
    let (x0, x1) = axis(handle.0, ld.x, s.x as f64, c0.x as f64, c1.x as f64);
    let (y0, y1) = axis(handle.1, ld.y, s.y as f64, c0.y as f64, c1.y as f64);
    let (w, h) = (s.x as f64 / (c1.x - c0.x).max(1e-6) as f64 * (x1 - x0), s.y as f64 / (c1.y - c0.y).max(1e-6) as f64 * (y1 - y0));
    let grow = Vec2::new((w - s.x as f64) * handle.0 as f64, (h - s.y as f64) * handle.1 as f64);
    let to = full * grow.to_point() - full * Point::ORIGIN;
    let mut out = resize(doc, id, handle, to, false, 1.0)?;
    // Fractions: not rounded like positions are.
    let frac = |x: f64, y: f64| Value::Vector2(Vector2 { x: x as f32, y: y as f32 });
    out.push(set(id, "CropMin", frac(x0, y0)));
    out.push(set(id, "CropMax", frac(x1, y1)));
    Ok(out)
}

/// Smooth line through hand-drawn points.
pub fn freehand(points: &[Point]) -> BezPath {
    let mut p = BezPath::new();
    let Some(first) = points.first() else {
        return p;
    };
    p.move_to(*first);
    if points.len() < 3 {
        // A click is a dot.
        p.line_to(points.last().map(|l| if l == first { *l + Vec2::new(0.01, 0.0) } else { *l }).unwrap_or(*first));
        return p;
    }
    for w in points[1..].windows(2) {
        p.quad_to(w[0], w[0].midpoint(w[1]));
    }
    p.line_to(points[points.len() - 1]);
    p
}

/// Element range of the subpath holding `el`, and whether it is closed.
fn subpath(els: &[PathEl], el: usize) -> (usize, usize, bool) {
    let start = (0..=el).rev().find(|i| matches!(els[*i], PathEl::MoveTo(_))).unwrap_or(0);
    let end = (start + 1..els.len()).find(|i| matches!(els[*i], PathEl::MoveTo(_))).unwrap_or(els.len());
    let closed = matches!(els[end - 1], PathEl::ClosePath);
    (start, if closed { end - 1 } else { end }, closed)
}

fn end_of(e: &PathEl) -> Point {
    e.end_point().unwrap_or(Point::ORIGIN)
}

/// Remove an anchor point.
pub fn delete_point(p: &BezPath, el: usize) -> R<BezPath> {
    let mut els = p.elements().to_vec();
    if el >= els.len() {
        return Err("el punto no existe".into());
    }
    let (start, end, closed) = subpath(&els, el);
    // Drawn closed, the last point may sit on the first one.
    let doubled = closed && end - start > 2 && (end_of(&els[end - 1]) - end_of(&els[start])).hypot() < 1e-6;
    if end - start - usize::from(doubled) <= if closed { 3 } else { 2 } {
        return Err("el trazado quedaría sin forma; elimina la capa entera".into());
    }
    if el == start {
        let next = end_of(&els[start + 1]);
        els[start] = PathEl::MoveTo(next);
        if doubled {
            if let Some(q) = last_point(&mut els[end - 1]) {
                *q = next;
            }
        }
        els.remove(start + 1);
    } else if doubled && el == end - 1 {
        let mut b = BezPath::from_vec(els);
        b = delete_point(&b, start)?;
        return Ok(b);
    } else {
        els.remove(el);
    }
    Ok(BezPath::from_vec(els))
}

fn last_point(e: &mut PathEl) -> Option<&mut Point> {
    let k = match e {
        PathEl::QuadTo(..) => 1,
        PathEl::CurveTo(..) => 2,
        _ => 0,
    };
    point_mut(e, k)
}

/// Add an anchor on the outline, at the closest place. The look stays.
pub fn insert_point(p: &BezPath, at: Point) -> R<BezPath> {
    use vello_cpu::kurbo::{ParamCurve, ParamCurveNearest, PathSeg};
    let mut els = p.elements().to_vec();
    let mut best: Option<(f64, usize, PathSeg, f64)> = None;
    let (mut start, mut cur) = (Point::ORIGIN, Point::ORIGIN);
    for (i, e) in els.iter().enumerate() {
        let seg = match *e {
            PathEl::MoveTo(a) => {
                (start, cur) = (a, a);
                continue;
            }
            PathEl::LineTo(a) => PathSeg::Line((cur, a).into()),
            PathEl::QuadTo(a, b) => PathSeg::Quad(vello_cpu::kurbo::QuadBez::new(cur, a, b)),
            PathEl::CurveTo(a, b, c) => PathSeg::Cubic(vello_cpu::kurbo::CubicBez::new(cur, a, b, c)),
            PathEl::ClosePath => PathSeg::Line((cur, start).into()),
        };
        cur = seg.eval(1.0);
        let n = seg.nearest(at, 1e-3);
        if best.as_ref().is_none_or(|b| n.distance_sq < b.0) {
            best = Some((n.distance_sq, i, seg, n.t));
        }
    }
    let Some((_, i, seg, t)) = best else {
        return Err("el trazado está vacío".into());
    };
    if !(0.02..=0.98).contains(&t) {
        return Err("ya hay un punto ahí".into());
    }
    let (a, b) = (seg.subsegment(0.0..t).as_path_el(), seg.subsegment(t..1.0).as_path_el());
    if matches!(els[i], PathEl::ClosePath) {
        els.insert(i, a);
    } else {
        els.splice(i..=i, [a, b]);
    }
    Ok(BezPath::from_vec(els))
}

/// Turn a corner into a curve, or a curve point into a corner.
pub fn toggle_smooth(p: &BezPath, el: usize) -> R<BezPath> {
    let mut els = p.elements().to_vec();
    if el >= els.len() || matches!(els[el], PathEl::ClosePath) {
        return Err("el punto no existe".into());
    }
    let (start, mut end, closed) = subpath(&els, el);
    // Make the closing side explicit so it can bend.
    if closed && (end_of(&els[end - 1]) - end_of(&els[start])).hypot() > 1e-6 {
        els.insert(end, PathEl::LineTo(end_of(&els[start])));
        end += 1;
    }
    let el = if closed && el == end - 1 { start } else { el };
    let at = end_of(&els[el]);
    let into = if el > start { Some(el) } else { closed.then_some(end - 1) };
    let out = (el + 1 < end).then_some(el + 1);
    let cubic = |from: Point, e: &PathEl| match *e {
        PathEl::QuadTo(a, b) => (from + (a - from) * (2.0 / 3.0), b + (a - b) * (2.0 / 3.0), b),
        PathEl::CurveTo(a, b, c) => (a, b, c),
        _ => (from, end_of(e), end_of(e)),
    };
    let flat = |a: Point, b: Point| (a - b).hypot() < 1e-6;
    let before = into.map(|i| cubic(end_of(&els[i - 1]), &els[i]));
    let after = out.map(|i| cubic(at, &els[i]));
    let curved = before.is_some_and(|b| !flat(b.1, at)) || after.is_some_and(|a| !flat(a.0, at));
    let prev = into.map(|i| end_of(&els[i - 1]));
    let next = out.map(|i| end_of(&els[i]));
    let dir = match (prev, next) {
        (Some(a), Some(b)) if !flat(a, b) => (b - a).normalize(),
        _ => Vec2::ZERO,
    };
    if let (Some(i), Some((a, _, c))) = (into, before) {
        let k = if curved { Vec2::ZERO } else { dir * ((at - prev.unwrap()).hypot() / 3.0) };
        els[i] = PathEl::CurveTo(a, at - k, c);
    }
    if let (Some(i), Some((_, b, c))) = (out, after) {
        let k = if curved { Vec2::ZERO } else { dir * ((next.unwrap() - at).hypot() / 3.0) };
        els[i] = PathEl::CurveTo(at + k, b, c);
    }
    Ok(BezPath::from_vec(els))
}

/// Edit one property on several layers, dropping the token it followed.
pub fn set_all(doc: &Document, ids: &[NodeId], prop: &str, v: Option<Value>) -> Command {
    let mut out = Vec::new();
    for n in ids.iter().filter_map(|i| doc.get(i)).filter(|n| schema::class(&n.class).is_some_and(|c| c.prop(prop).is_some())) {
        if n.meta.bindings.contains_key(prop) {
            let mut meta = n.meta.clone();
            meta.bindings.remove(prop);
            out.push(Command::SetMeta { id: n.id.clone(), meta });
        }
        out.push(Command::SetProperty { id: n.id.clone(), property: prop.into(), value: v.clone() });
    }
    group_of(&format!("Cambiar {prop}"), out)
}

/// Several properties of one layer in one undo step (None clears one).
pub fn set_many(id: &NodeId, label: &str, values: &[(&str, Option<Value>)]) -> Command {
    group_of(label, values.iter().map(|(k, v)| Command::SetProperty { id: id.clone(), property: (*k).into(), value: v.clone() }).collect())
}

/// Forward or back among its siblings.
pub fn reorder(doc: &Document, ids: &[NodeId], up: bool) -> Option<Command> {
    let mut ids = top_level(doc, ids);
    if up {
        ids.reverse();
    }
    let mut tmp = doc.clone();
    let mut out = Vec::new();
    for id in &ids {
        let parent = tmp.get(id)?.parent.clone();
        let sib = tmp.children_of(parent.as_ref());
        let i = sib.iter().position(|c| c == id)?;
        let to = if up { i + 1 } else { i.wrapping_sub(1) };
        if to < sib.len() && !ids.contains(&sib[to]) {
            let c = Command::Reparent { id: id.clone(), parent, index: Some(to) };
            c.clone().apply(&mut tmp).ok()?;
            out.push(c);
        }
    }
    (!out.is_empty()).then(|| group_of("Cambiar el orden", out))
}

/// Paint layer to draw on: the selected one; with an adjustment selected, the
/// paint inside it that masks it (new if it has none); else a new one on the
/// artboard.
pub fn paint_layer(doc: &Document, sel: Option<&NodeId>, board: &NodeId) -> (NodeId, Option<Command>) {
    let mut cur = sel.and_then(|s| doc.get(s));
    while let Some(n) = cur {
        if n.class == "Paint" && geom::artboard_of(doc, &n.id).as_ref() == Some(board) && !n.meta.locked {
            return (n.id.clone(), None);
        }
        if n.class == "Adjust" && geom::artboard_of(doc, &n.id).as_ref() == Some(board) && !n.meta.locked {
            if let Some(p) = n.children.iter().rev().filter_map(|c| doc.get(c)).find(|c| c.class == "Paint" && !c.meta.locked) {
                return (p.id.clone(), None);
            }
            let p = Node::new("Paint", "Máscara pintada");
            return (p.id.clone(), Some(Command::CreateNode { node: p, parent: Some(n.id.clone()), index: None }));
        }
        cur = n.parent.as_ref().and_then(|p| doc.get(p));
    }
    let n = Node::new("Paint", "Pintura");
    (n.id.clone(), Some(Command::CreateNode { node: n, parent: Some(board.clone()), index: None }))
}

/// A brush stroke, eraser stroke or fill, given in artboard coordinates.
pub fn stroke(doc: &Document, sel: Option<&NodeId>, board: &NodeId, path: &BezPath, clip: Option<&BezPath>, mut n: Node) -> (NodeId, Command) {
    let (layer, create) = paint_layer(doc, sel, board);
    // A new paint layer sits at its parent's origin.
    let parent = match &create {
        Some(Command::CreateNode { parent: Some(p), .. }) => Some(p.clone()),
        _ => None,
    };
    let inv = match (&create, parent) {
        (None, _) => geom::to_artboard(doc, &layer).inverse(),
        (Some(_), Some(p)) => geom::to_artboard(doc, &p).inverse(),
        _ => Affine::IDENTITY,
    };
    let k = inv.determinant().abs().sqrt();
    n.properties.insert("D".into(), Value::String(to_d(&(inv * path))));
    if let Some(c) = clip {
        n.properties.insert("Clip".into(), Value::String(to_d(&(inv * c))));
    }
    if (k - 1.0).abs() > 1e-6 {
        let w = num(&n, "Width") * k;
        n.properties.insert("Width".into(), Value::Number(w));
    }
    let label = if schema::flag(&n, "Erase") { "Borrar" } else { "Pintar" };
    let mut out: Vec<Command> = create.into_iter().collect();
    out.push(Command::CreateNode { node: n, parent: Some(layer.clone()), index: None });
    (layer, group_of(label, out))
}

/// Bind a property to a project token (kept in the UI document).
pub fn bind(doc: &Document, tokens: &Design, id: &NodeId, prop: &str, token: Option<&str>) -> R<Command> {
    let n = doc.get(id).ok_or("la capa no existe")?;
    let mut meta = n.meta.clone();
    let mut out = Vec::new();
    match token {
        Some(t) => {
            let v = tokens.resolve(t).ok_or("el token no existe")?;
            schema::check_property(&n.class, prop, v)?;
            meta.bindings.insert(prop.into(), t.into());
            out.push(set(id, prop, v.clone()));
        }
        None => {
            meta.bindings.remove(prop);
        }
    }
    out.insert(0, Command::SetMeta { id: id.clone(), meta });
    Ok(group_of("Vincular token", out))
}

/// Store a property in a simulated state (hover, selected, locked…).
pub fn set_in_state(doc: &Document, state: &str, id: &NodeId, prop: &str, value: Option<Value>) -> Command {
    let mut design = doc.design.clone();
    if let Some(s) = design.scenarios.iter_mut().find(|s| s.name == state) {
        s.overrides.retain(|o| !(&o.node == id && o.property == prop));
        if let Some(value) = value {
            s.overrides.push(Override { node: id.clone(), property: prop.into(), value });
        }
    }
    Command::SetDesign { design }
}

/// Property edits while a state is shown go to the state; other commands pass.
pub fn into_state(doc: &Document, state: &str, cmd: Command) -> Command {
    let mut tmp = doc.clone();
    fn walk(c: &Command, state: &str, tmp: &mut Document) -> bool {
        match c {
            Command::Group { commands, .. } => commands.iter().all(|c| walk(c, state, tmp)),
            Command::SetProperty { id, property, value } => set_in_state(tmp, state, id, property, value.clone()).apply(tmp).is_ok(),
            _ => false,
        }
    }
    if walk(&cmd, state, &mut tmp) {
        Command::Group { label: format!("{} en {state}", cmd.label()), commands: vec![Command::SetDesign { design: tmp.design }] }
    } else {
        cmd
    }
}

pub fn add_state(doc: &Document, name: &str) -> R<Command> {
    let name = name.trim();
    if name.is_empty() {
        return Err("escribe un nombre para el estado".into());
    }
    if doc.design.scenarios.iter().any(|s| s.name == name) {
        return Err(format!("ya existe el estado «{name}»"));
    }
    let mut design = doc.design.clone();
    design.scenarios.push(creativity_document::Scenario { name: name.into(), overrides: Vec::new() });
    Ok(Command::SetDesign { design })
}

/// Next free place for an artboard, to the right of the others.
pub fn free_place(doc: &Document) -> Vec2 {
    let right = doc.roots.iter().filter_map(|r| doc.get(r)).filter(|n| n.class == "Artboard").map(|n| geom::artboard_rect(n).x1).fold(f64::MIN, f64::max);
    Vec2::new(if right > f64::MIN { right + 80.0 } else { 0.0 }, 0.0)
}

/// A new artboard with a PNG output of its own size.
pub fn artboard(doc: &Document, name: &str, w: f32, h: f32) -> (NodeId, Command) {
    let a = Node::new("Artboard", name).prop("Position", vec(free_place(doc))).prop("Size", Value::Vector2(Vector2 { x: w, y: h }));
    let id = a.id.clone();
    let out = Node::new("Output", &format!("{w}")).prop("Width", Value::Number(w as f64));
    (id.clone(), group_of("Nueva mesa de trabajo", vec![Command::CreateNode { node: a, parent: None, index: None }, Command::CreateNode { node: out, parent: Some(id), index: None }]))
}

/// An atlas with every artboard, at its own size.
pub fn atlas(doc: &Document) -> R<(NodeId, Command)> {
    let boards: Vec<&Node> = doc.roots.iter().filter_map(|r| doc.get(r)).filter(|n| n.class == "Artboard").collect();
    if boards.is_empty() {
        return Err("crea primero alguna mesa de trabajo".into());
    }
    let widest = boards.iter().map(|b| vec2(b, "Size").x).fold(0.0, f32::max) as f64;
    let a = Node::new("Atlas", "Atlas").prop("MaxSize", Value::Number((widest + 4.0).clamp(1024.0, 4096.0)));
    let id = a.id.clone();
    let mut out = vec![Command::CreateNode { node: a, parent: None, index: None }];
    for b in boards {
        out.push(Command::CreateNode { node: atlas_item(b), parent: Some(id.clone()), index: None });
    }
    Ok((id, group_of("Nuevo atlas", out)))
}

pub fn atlas_item(board: &Node) -> Node {
    Node::new("AtlasItem", &board.name).prop("Artboard", Value::String(board.id.to_string())).prop("Width", Value::Number(vec2(board, "Size").x.clamp(1.0, 4092.0) as f64))
}

/// Imported SVG as a new artboard.
pub fn insert_svg(doc: &Document, name: &str, svg: &crate::svg::Import) -> (NodeId, Command) {
    let (id, c) = artboard(doc, name, svg.size.0 as f32, svg.size.1 as f32);
    let Command::Group { mut commands, .. } = c else { unreachable!() };
    commands.extend(svg.layers.iter().map(|n| Command::CreateNode { node: n.clone(), parent: Some(id.clone()), index: None }));
    (id, group_of("Importar SVG", commands))
}

/// A shape's outline in its own coordinates, its scale applied.
fn shape_path(doc: &Document, n: &Node) -> R<BezPath> {
    if !is_shape(&n.class) {
        return Err("selecciona una forma, un trazado o un texto".into());
    }
    let mut p = geom::outline(doc, n);
    if p.is_empty() {
        return Err("la forma está vacía".into());
    }
    if spec_has(n, "Scale") {
        let s = vec2(n, "Scale");
        p.apply_affine(Affine::scale_non_uniform(s.x as f64, s.y as f64));
    }
    Ok(p)
}

/// A new Path from `p` (in `n`'s own coordinates, scale applied), styled like
/// `n` and turned like it.
fn path_like(doc: &Document, n: &Node, p: &BezPath, name: &str) -> Node {
    let mut out = Node::new("Path", name);
    let spec = schema::class("Path").unwrap();
    out.properties = n.properties.iter().filter(|(k, _)| spec.prop(k).is_some() && k.as_str() != "Scale").map(|(k, v)| (k.clone(), v.clone())).collect();
    let mut unscaled = Affine::IDENTITY;
    if spec_has(n, "Scale") {
        let s = vec2(n, "Scale");
        unscaled = Affine::scale_non_uniform(1.0 / (s.x as f64).max(1e-6), 1.0 / (s.y as f64).max(1e-6));
    }
    // Rotation turns around the box centre: place the new box's centre where it is now.
    let center = geom::transform(doc, n) * (unscaled * p.bounding_box().center());
    put_path(&mut out, p);
    let b = p.bounding_box();
    out.properties.insert("Position".into(), vec(center.to_vec2() - Vec2::new(b.width(), b.height()) / 2.0));
    out
}

fn kstroke(p: &BezPath, width: f64, join: &str) -> BezPath {
    use vello_cpu::kurbo::{Cap, Join, Stroke, StrokeOpts};
    let join = match join {
        "Miter" => Join::Miter,
        "Bevel" => Join::Bevel,
        _ => Join::Round,
    };
    let st = Stroke::new(width).with_join(join).with_caps(Cap::Round);
    vello_cpu::kurbo::stroke(p.iter(), &st, &StrokeOpts::default(), 0.05)
}

/// The stroke of a shape becomes a filled Path of the stroke's colour, in
/// place of the shape's stroke. The shape keeps its fill.
pub fn outline_stroke(doc: &Document, id: &NodeId) -> R<(NodeId, Command)> {
    let n = doc.get(id).ok_or("selecciona una forma")?;
    let p = shape_path(doc, n)?;
    let width = num(n, "Thickness");
    if width <= 0.0 {
        return Err("la forma no tiene trazo; dale grosor en el inspector".into());
    }
    let ring = geom::boolean("Union", &[(kstroke(&p, width, &get(n, "Join")), false)]);
    if ring.is_empty() {
        return Err("el trazo no tiene superficie".into());
    }
    let mut out = path_like(doc, n, &ring, &format!("{} trazo", n.name));
    for (k, v) in [("Fill", Value::enum_item("GfxFill", "Solid")), ("Thickness", Value::Number(0.0)), ("EvenOdd", Value::Bool(false))] {
        out.properties.insert(k.into(), v);
    }
    for (to, from) in [("Color", "StrokeColor"), ("FillTransparency", "StrokeTransparency")] {
        match n.get(from) {
            Some(v) => out.properties.insert(to.into(), v.clone()),
            None => out.properties.remove(to),
        };
    }
    // Default stroke colour when the shape never set one.
    if n.get("StrokeColor").is_none() {
        out.properties.insert("Color".into(), Value::Color3(creativity_core::Color3::rgb8(20, 24, 34)));
    }
    let at = doc.children_of(n.parent.as_ref()).iter().position(|c| c == id).map(|i| i + 1);
    let new = out.id.clone();
    Ok((new, group_of("Contornear trazo", vec![set(id, "Thickness", Value::Number(0.0)), Command::CreateNode { node: out, parent: n.parent.clone(), index: at }])))
}

/// A copy of the shape grown (positive) or shrunk (negative) by `distance`,
/// with round corners, under the shape for a halo or over it for an inset.
pub fn offset_path(doc: &Document, id: &NodeId, distance: f64) -> R<(NodeId, Command)> {
    let n = doc.get(id).ok_or("selecciona una forma")?;
    if distance == 0.0 {
        return Err("la distancia no puede ser 0".into());
    }
    let p = shape_path(doc, n)?;
    let band = kstroke(&p, distance.abs() * 2.0, "Round");
    let op = if distance > 0.0 { "Union" } else { "Subtract" };
    let moved = geom::boolean(op, &[(p, geom::even_odd(n)), (band, false)]);
    if moved.is_empty() {
        return Err("la forma desaparece al encogerla tanto".into());
    }
    let mut out = path_like(doc, n, &moved, &format!("{} desplazado", n.name));
    out.properties.insert("EvenOdd".into(), Value::Bool(false));
    let pos = doc.children_of(n.parent.as_ref()).iter().position(|c| c == id).unwrap_or(0);
    let at = if distance > 0.0 { pos } else { pos + 1 };
    let new = out.id.clone();
    Ok((new, Command::CreateNode { node: out, parent: n.parent.clone(), index: Some(at) }))
}

/// Puts traced shapes (in pixels of the image file) over an Image layer, in a
/// group just above it, at the same place and size.
pub fn place_trace(doc: &Document, id: &NodeId, size: (u32, u32), traced: &[crate::trace::Traced]) -> R<(NodeId, Command)> {
    let n = doc.get(id).filter(|n| n.class == "Image").ok_or("selecciona una imagen")?;
    if traced.is_empty() {
        return Err("no salió ninguna forma: la imagen está vacía o es transparente".into());
    }
    let (iw, ih) = (size.0 as f64, size.1 as f64);
    let (a, b) = (vec2(n, "CropMin"), vec2(n, "CropMax"));
    let (x0, y0) = (a.x.clamp(0.0, 1.0) as f64 * iw, a.y.clamp(0.0, 1.0) as f64 * ih);
    let (cw, ch) = ((b.x.clamp(0.0, 1.0) as f64 * iw - x0).max(1.0), (b.y.clamp(0.0, 1.0) as f64 * ih - y0).max(1.0));
    let s = vec2(n, "Size");
    let to_parent = geom::transform(doc, n) * Affine::scale_non_uniform(s.x as f64 / cw, s.y as f64 / ch) * Affine::translate((-x0, -y0));
    let group = Node::new("Group", &format!("{} calcada", n.name));
    let gid = group.id.clone();
    let at = doc.children_of(n.parent.as_ref()).iter().position(|c| c == id).map(|i| i + 1);
    let mut cmds = vec![Command::CreateNode { node: group, parent: n.parent.clone(), index: at }];
    for (i, t) in traced.iter().enumerate() {
        let mut p = t.path.clone();
        p.apply_affine(to_parent);
        let [r, g, b] = t.color;
        let mut shape = Node::new("Path", &format!("Color {}", i + 1)).prop("Fill", Value::enum_item("GfxFill", "Solid")).prop("Color", Value::Color3(creativity_core::Color3::rgb8(r, g, b)));
        put_path(&mut shape, &p);
        cmds.push(Command::CreateNode { node: shape, parent: Some(gid.clone()), index: None });
    }
    Ok((gid, group_of("Calcar imagen", cmds)))
}

/// The shape's stroke drawn with an artistic brush: a group of filled Paths
/// over the shape, which keeps its fill and loses its stroke. One undo step.
pub fn apply_brush(doc: &Document, id: &NodeId, brush: &crate::brush::Brush) -> R<(NodeId, Command)> {
    let n = doc.get(id).ok_or("selecciona una forma o un trazado")?;
    if !is_shape(&n.class) {
        return Err("selecciona una forma, un trazado o un texto".into());
    }
    let mut p = geom::outline(doc, n);
    if p.is_empty() {
        return Err("la forma está vacía".into());
    }
    let tf = geom::transform(doc, n);
    p.apply_affine(tf);
    // The stroke's thickness, scaled with the layer as on the canvas; 1 when it has none.
    let thick = num(n, "Thickness");
    let weight = if thick > 0.0 { thick } else { 1.0 } * tf.determinant().abs().sqrt();
    let colour = if n.get("StrokeColor").is_some() { schema::color(n, "StrokeColor") } else { creativity_core::Color3::rgb8(20, 24, 34) };
    let art = crate::brush::pieces(brush, &p, weight, colour);
    if art.is_empty() {
        return Err("el pincel no dibujó nada en este trazo".into());
    }
    let group = Node::new("Group", &format!("{} · {}", n.name, brush.name));
    let gid = group.id.clone();
    let at = doc.children_of(n.parent.as_ref()).iter().position(|c| c == id).map(|i| i + 1);
    let mut cmds = vec![Command::CreateNode { node: group, parent: n.parent.clone(), index: at }];
    if thick > 0.0 {
        cmds.push(set(id, "Thickness", Value::Number(0.0)));
    }
    let alpha = num(n, "StrokeTransparency");
    for (i, (piece, c)) in art.iter().enumerate() {
        let mut shape = Node::new("Path", &format!("Pincel {}", i + 1)).prop("Fill", Value::enum_item("GfxFill", "Solid")).prop("Color", Value::Color3(*c));
        if alpha > 0.0 {
            shape = shape.prop("FillTransparency", Value::Number(alpha));
        }
        put_path(&mut shape, piece);
        cmds.push(Command::CreateNode { node: shape, parent: Some(gid.clone()), index: None });
    }
    Ok((gid, group_of(&format!("Pincel {}", brush.name), cmds)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::tests::{add, board, vec as pair};
    use crate::render::tests::draw;
    use creativity_commands::History;

    fn same(a: &image::RgbaImage, b: &image::RgbaImage, tol: u8) {
        // Premultiplied: the color of an almost clear pixel does not matter.
        let m = |p: &image::Rgba<u8>, i: usize| {
            if i == 3 {
                p.0[3]
            } else {
                (p.0[i] as u32 * p.0[3] as u32 / 255) as u8
            }
        };
        let worst = a.pixels().zip(b.pixels()).flat_map(|(a, b)| (0..4).map(move |i| m(a, i).abs_diff(m(b, i)))).max().unwrap();
        assert!(worst <= tol, "differs by {worst}");
    }

    fn run(d: &mut Document, c: Command) {
        let before = d.clone();
        let mut h = History::new();
        h.execute(d, c).unwrap();
        d.check_integrity().unwrap();
        let bad: Vec<_> = schema::check(d).into_iter().filter(|b| b.1 != "no tiene imagen").collect();
        assert!(bad.is_empty(), "{bad:?}");
        // Everything here undoes exactly.
        let after = d.clone();
        h.undo(d).unwrap();
        assert_eq!((&d.nodes, &d.roots, &d.design), (&before.nodes, &before.roots, &before.design));
        h.redo(d).unwrap();
        assert_eq!(d.nodes, after.nodes);
    }

    /// The stroke turned into its own shape draws the same picture; growing
    /// and shrinking keep the shape's centre and its turn.
    #[test]
    fn a_stroke_becomes_a_shape_and_shapes_grow_and_shrink() {
        let (mut d, a, [r, _, _]) = scene();
        run(&mut d, set(&r, "Thickness", Value::Number(6.0)));
        run(&mut d, set(&r, "StrokeColor", Value::Color3(creativity_core::Color3::rgb8(200, 0, 0))));
        let before = draw(&d, &a, 100);
        let (p, c) = outline_stroke(&d, &r).unwrap();
        run(&mut d, c);
        assert_eq!(num(&d.nodes[&r], "Thickness"), 0.0, "the shape keeps only its fill");
        assert_eq!(schema::color(&d.nodes[&p], "Color"), creativity_core::Color3::rgb8(200, 0, 0));
        assert_eq!(num(&d.nodes[&p], "Rotation"), 30.0);
        let after = draw(&d, &a, 100);
        let off: Vec<_> = before.enumerate_pixels().zip(after.pixels()).filter(|((_, _, p), q)| (0..4).any(|i| p.0[i].abs_diff(q.0[i]) > 20)).map(|((x, y, p), q)| (x, y, p.0, q.0)).collect();
        // Only a few corner pixels smooth differently.
        assert!(off.len() <= 6, "{} pixels differ: {:?}", off.len(), &off[..off.len().min(12)]);
        assert!(outline_stroke(&d, &r).is_err(), "no stroke left");
        // Offsets around the ellipse's centre.
        let e = d.nodes.values().find(|n| n.name == "e").unwrap().id.clone();
        let size = |d: &Document, id: &NodeId| vec2(&d.nodes[id], "Size");
        let centre = |d: &Document, id: &NodeId| { let n = &d.nodes[id]; geom::transform(d, n) * geom::local_box(d, n).center() };
        let (big, c) = offset_path(&d, &e, 5.0).unwrap();
        run(&mut d, c);
        assert!((size(&d, &big).x - 50.0).abs() < 0.5, "{:?}", size(&d, &big));
        assert!(centre(&d, &big).distance(centre(&d, &e)) < 0.2);
        let (small, c) = offset_path(&d, &e, -5.0).unwrap();
        run(&mut d, c);
        assert!((size(&d, &small).x - 30.0).abs() < 0.5);
        let kids = d.children_of(Some(&a)).to_vec();
        let pos = |id: &NodeId| kids.iter().position(|k| k == id).unwrap();
        assert!(pos(&big) < pos(&e) && pos(&e) < pos(&small), "the halo goes under, the inset over");
        assert!(offset_path(&d, &e, -30.0).is_err(), "shrunk to nothing");
    }

    /// A brushed stroke lands over the shape where its stroke was, in its
    /// colour, and undoes in one step.
    #[test]
    fn a_brush_draws_the_stroke_as_filled_art_over_the_shape() {
        let (mut d, a, [r, _, _]) = scene();
        run(&mut d, set(&r, "Thickness", Value::Number(2.0)));
        run(&mut d, set(&r, "StrokeColor", Value::Color3(creativity_core::Color3::rgb8(0, 0, 200))));
        let before = d.clone();
        let mut h = History::default();
        let (g, c) = apply_brush(&d, &r, &crate::brush::by_id("round3").unwrap()).unwrap();
        h.execute(&mut d, c).unwrap();
        assert_eq!(num(&d.nodes[&r], "Thickness"), 0.0, "the brush takes over the stroke");
        let kids = d.children_of(Some(&a)).to_vec();
        assert_eq!(kids.iter().position(|k| *k == g), kids.iter().position(|k| *k == r).map(|i| i + 1), "right over the shape");
        let parts = &d.nodes[&g].children;
        assert_eq!(parts.len(), 1);
        let part = &d.nodes[&parts[0]];
        assert_eq!(schema::color(part, "Color"), creativity_core::Color3::rgb8(0, 0, 200));
        // The ring follows the turned rectangle: its box holds the shape's box, 3 × 2 wider each way.
        let shape_box = geom::transform(&d, &d.nodes[&r]).transform_rect_bbox(geom::local_box(&d, &d.nodes[&r]));
        let ring_box = geom::board_box(&d, &parts[0]);
        assert!(ring_box.contains_rect(shape_box) && ring_box.width() < shape_box.width() + 7.0, "{ring_box:?} {shape_box:?}");
        h.undo(&mut d).unwrap();
        assert_eq!(d.nodes, before.nodes);
        let empty = add(&mut d, Some(&a), Node::new("Group", "vacío"));
        assert!(apply_brush(&d, &empty, &crate::brush::by_id("dots").unwrap()).is_err());
    }

    #[test]
    fn a_traced_image_lands_over_it_at_the_same_size() {
        let (mut d, a) = board(200.0, 200.0);
        let mut n = Node::new("Image", "foto").prop("Position", pair(20.0, 30.0)).prop("Size", pair(128.0, 64.0));
        n.meta.local_image = Some("foto.png".into());
        let img = add(&mut d, Some(&a), n);
        let pic = image::RgbaImage::from_fn(64, 32, |x, _| if x < 32 { image::Rgba([0, 0, 0, 255]) } else { image::Rgba([255, 255, 255, 255]) });
        let t = crate::trace::trace(&pic, &crate::trace::TraceOptions { colors: 2, ..Default::default() });
        let (g, c) = place_trace(&d, &img, (64, 32), &t).unwrap();
        run(&mut d, c);
        let kids = d.nodes[&g].children.clone();
        assert_eq!(kids.len(), 2);
        let bottom = geom::transform(&d, &d.nodes[&kids[0]]).transform_rect_bbox(geom::local_box(&d, &d.nodes[&kids[0]]));
        assert!((bottom.x0 - 20.0).abs() < 0.6 && (bottom.x1 - 148.0).abs() < 0.6 && (bottom.y1 - 94.0).abs() < 0.6, "covers the whole picture: {bottom:?}");
        let top = geom::transform(&d, &d.nodes[&kids[1]]).transform_rect_bbox(geom::local_box(&d, &d.nodes[&kids[1]]));
        assert!((top.width() - 64.0).abs() < 1.5, "the second colour is half of it: {top:?}");
        assert!(place_trace(&d, &img, (64, 32), &[]).is_err());
    }

    fn scene() -> (Document, NodeId, [NodeId; 3]) {
        let (mut d, a) = board(100.0, 100.0);
        let r = add(&mut d, Some(&a), Node::new("Rectangle", "r").prop("Position", pair(10.0, 10.0)).prop("Size", pair(40.0, 20.0)).prop("Rotation", Value::Number(30.0)));
        let e = add(&mut d, Some(&a), Node::new("Ellipse", "e").prop("Position", pair(30.0, 20.0)).prop("Size", pair(40.0, 40.0)));
        let t = add(
            &mut d,
            Some(&a),
            Node::new("Text", "t").prop("Font", Value::enum_item("GfxFont", "Ubuntu")).prop("TextSize", Value::Number(20.0)).prop("Position", pair(20.0, 60.0)).prop("Text", Value::String("Ab".into())),
        );
        (d, a, [r, e, t])
    }

    #[test]
    fn grouping_and_ungrouping_look_the_same() {
        let (mut d, a, [r, e, t]) = scene();
        let before = draw(&d, &a, 100);
        let (g, c) = group(&d, &[e.clone(), r.clone()]).unwrap();
        run(&mut d, c);
        assert_eq!(d.nodes[&a].children, [g.clone(), t.clone()]);
        same(&before, &draw(&d, &a, 100), 0);
        // With the group turned, scaled and moved, ungrouping keeps the look.
        for (p, val) in [("Rotation", Value::Number(25.0)), ("Scale", pair(1.3, 1.3)), ("Position", pair(-5.0, 4.0))] {
            d.set_property(&g, p, Some(val)).unwrap();
        }
        let before = draw(&d, &a, 100);
        let (kids, c) = ungroup(&d, &g).unwrap();
        run(&mut d, c);
        assert_eq!(kids, [r, e]);
        same(&before, &draw(&d, &a, 100), 12);
        assert!(group(&d, &[]).is_err());
    }

    #[test]
    fn stretched_groups_are_not_ungrouped_wrong() {
        let (mut d, _, [r, ..]) = scene();
        let (g, c) = group(&d, std::slice::from_ref(&r)).unwrap();
        run(&mut d, c);
        d.set_property(&g, "Scale", Some(pair(2.0, 1.0))).unwrap();
        assert!(ungroup(&d, &g).is_err());
    }

    #[test]
    fn booleans_convert_to_the_same_path() {
        let (mut d, a, [r, e, t]) = scene();
        assert!(boolean(&d, std::slice::from_ref(&r), "Union").is_err());
        let (b, c) = boolean(&d, &[r, e, t.clone()], "Subtract").unwrap();
        run(&mut d, c);
        for (p, val) in [("Rotation", Value::Number(40.0)), ("Scale", pair(1.2, 0.8)), ("Position", pair(8.0, 9.0))] {
            d.set_property(&b, p, Some(val)).unwrap();
        }
        let before = draw(&d, &a, 200);
        let (p, c) = to_path(&d, &b).unwrap();
        run(&mut d, c);
        assert_eq!(d.nodes[&p].class, "Path");
        same(&before, &draw(&d, &a, 200), 12);
    }

    #[test]
    fn path_points_move_without_shifting_the_rest() {
        let (mut d, a) = board(100.0, 100.0);
        let p = BezPath::from_svg("M10 10 C20 0 40 0 50 10 L50 40 L10 40 Z").unwrap();
        let (id, c) = create_path(&d, None, &p, Node::new("Path", "p")).unwrap();
        run(&mut d, c);
        d.set_property(&id, "Rotation", Some(Value::Number(20.0))).unwrap();
        let world = |d: &Document| {
            let mut o = geom::outline(d, &d.nodes[&id]);
            o.apply_affine(geom::to_artboard(d, &id));
            handles(&o)
        };
        let before = world(&d);
        let o = geom::outline(&d, &d.nodes[&id]);
        let h = handles(&o)[4];
        assert!(h.anchor);
        let c = set_path(&d, &id, &move_handle(&o, h, h.at + Vec2::new(30.0, 25.0))).unwrap();
        run(&mut d, c);
        for (i, (x, y)) in before.iter().zip(world(&d)).enumerate() {
            let moved = (x.at - y.at).hypot();
            assert!(if i == 4 { moved > 30.0 } else { moved < 0.05 }, "{i} moved {moved}");
        }
        // An anchor takes its curve handle with it.
        let o = geom::outline(&d, &d.nodes[&id]);
        let hs = handles(&o);
        let m = handles(&move_handle(&o, hs[0], hs[0].at + Vec2::new(-5.0, 0.0)));
        assert!((m[1].at - hs[1].at - Vec2::new(-5.0, 0.0)).hypot() < 1e-9 && m[2].at == hs[2].at);
        let _ = a;
    }

    #[test]
    fn resizing_keeps_the_opposite_corner_even_rotated() {
        let (mut d, _, [r, _, t]) = scene();
        let corner = |d: &Document, id: &NodeId| geom::to_artboard(d, id) * geom::local_box(d, &d.nodes[id]).origin();
        for id in [r, t] {
            let before = corner(&d, &id);
            let c = resize(&d, &id, (1, 1), Vec2::new(17.0, 9.0), true, 1.0).unwrap();
            run(&mut d, Command::Group { label: "x".into(), commands: c });
            assert!((corner(&d, &id) - before).hypot() < 0.05, "{id}");
        }
    }

    #[test]
    fn aligns_and_distributes() {
        let (mut d, a, [r, e, t]) = scene();
        let c = align(&d, &[r.clone(), e.clone(), t.clone()], "left").unwrap();
        run(&mut d, c);
        let x = |d: &Document, i: &NodeId| geom::board_box(d, i).x0;
        assert!((x(&d, &r) - x(&d, &e)).abs() < 0.02 && (x(&d, &r) - x(&d, &t)).abs() < 0.02);
        let c = align(&d, std::slice::from_ref(&e), "hcenter").unwrap();
        run(&mut d, c);
        assert!((geom::board_box(&d, &e).center().x - 50.0).abs() < 0.02);
        let c = distribute(&d, &[r.clone(), e.clone(), t.clone()], true).unwrap();
        run(&mut d, c);
        let b = [&r, &e, &t].map(|i| geom::board_box(&d, i));
        assert!(((b[1].y0 - b[0].y1) - (b[2].y0 - b[1].y1)).abs() < 0.05);
        assert!(distribute(&d, &[r, e], true).is_err());
        let _ = a;
    }

    #[test]
    fn text_takes_a_curve_where_the_shape_is() {
        let (mut d, _, [_, e, t]) = scene();
        let c = text_on_curve(&d, &t, &e).unwrap();
        run(&mut d, c);
        let (tb, eb) = (geom::board_box(&d, &t), geom::board_box(&d, &e));
        assert!(eb.inflate(25.0, 25.0).contains_rect(tb), "{tb:?} {eb:?}");
        assert!(text_on_curve(&d, &e, &t).is_err());
    }

    #[test]
    fn states_hold_property_edits_only() {
        let (mut d, a, [r, ..]) = scene();
        let c = add_state(&d, "Bloqueado").unwrap();
        run(&mut d, c);
        assert!(add_state(&d, "Bloqueado").is_err());
        let c = into_state(&d, "Bloqueado", set(&r, "Visible", Value::Bool(false)));
        run(&mut d, c);
        assert!(d.nodes[&r].get("Visible").is_none() && d.design.scenarios[0].overrides.len() == 1);
        assert!(matches!(into_state(&d, "Bloqueado", Command::DeleteNode { id: r.clone() }), Command::DeleteNode { .. }));
        let shown = crate::derive::resolved(&d, &Design::default(), "Bloqueado");
        assert!(draw(&d, &a, 50) != draw(&shown, &a, 50));
    }

    #[test]
    fn path_points_can_be_added_removed_and_bent() {
        let p = BezPath::from_svg("M0 0 L100 0 L100 100 L0 100 Z").unwrap();
        // Adding a point, also on the implied closing side, keeps the area.
        for at in [(50.0, -3.0), (2.0, 40.0)] {
            let q = insert_point(&p, Point::new(at.0, at.1)).unwrap();
            assert_eq!(handles(&q).len(), 5);
            assert!((q.area().abs() - 10000.0).abs() < 1e-6);
        }
        assert!(insert_point(&p, Point::new(100.0, 0.0)).is_err());
        let q = delete_point(&p, 0).unwrap();
        assert!((q.area().abs() - 5000.0).abs() < 1e-6);
        assert!(delete_point(&q, 1).is_err());
        // Explicitly closed on its first point.
        let d = BezPath::from_svg("M0 0 L100 0 L100 100 L0 100 L0 0 Z").unwrap();
        for el in [0, 4] {
            assert!((delete_point(&d, el).unwrap().area().abs() - 5000.0).abs() < 1e-6);
        }
        for el in 0..4 {
            let s = toggle_smooth(&p, el).unwrap();
            assert!(s.area().abs() > 10500.0, "{el}");
            let back = toggle_smooth(&s, el).unwrap();
            assert!((back.area().abs() - 10000.0).abs() < 1e-6);
        }
    }

    #[test]
    fn crop_keeps_the_picture_still() {
        let (mut d, a) = board(100.0, 100.0);
        let id = add(&mut d, Some(&a), Node::new("Image", "i").prop("Position", pair(20.0, 20.0)).prop("Size", pair(60.0, 40.0)).prop("Rotation", Value::Number(90.0)));
        // Where the whole picture's corner is.
        let whole = |d: &Document| {
            let n = &d.nodes[&id];
            let (s, c0, c1) = (vec2(n, "Size"), vec2(n, "CropMin"), vec2(n, "CropMax"));
            let k = Vec2::new((s.x / (c1.x - c0.x)) as f64, (s.y / (c1.y - c0.y)) as f64);
            (geom::to_artboard(d, &id) * Point::new(-c0.x as f64 * k.x, -c0.y as f64 * k.y), k)
        };
        let before = whole(&d);
        // Local -x points up on the artboard at 90°.
        let c = crop(&d, &id, (-1, 0), Vec2::new(0.0, 15.0)).unwrap();
        run(&mut d, group_of("x", c));
        assert!((vec2(&d.nodes[&id], "Size").x - 45.0).abs() < 0.01);
        let c = crop(&d, &id, (1, 1), Vec2::new(-10.0, -10.0)).unwrap();
        run(&mut d, group_of("x", c));
        let after = whole(&d);
        assert!((before.0 - after.0).hypot() < 0.05 && (before.1 - after.1).hypot() < 0.05, "{before:?} {after:?}");
        // It cannot show more than there is.
        let c = crop(&d, &id, (-1, 0), Vec2::new(0.0, -500.0)).unwrap();
        run(&mut d, group_of("x", c));
        assert_eq!(vec2(&d.nodes[&id], "CropMin").x, 0.0);
    }

    #[test]
    fn moves_line_up_with_the_artboard() {
        let (mut d, _, [r, e, t]) = scene();
        for id in [r, t] {
            d.remove(&id).unwrap();
        }
        // The ellipse is centered at (50, 40): 2 px from being centered.
        let (v, lines) = guides(&d, std::slice::from_ref(&e), Vec2::new(2.0, 8.0), 4.0);
        assert_eq!((v, lines.len()), (Vec2::new(0.0, 10.0), 2));
        assert!(guides(&d, &[e], Vec2::new(17.3, 13.4), 0.1).1.is_empty());
    }

    #[test]
    fn strokes_land_where_drawn_on_a_moved_layer() {
        let (mut d, a) = board(100.0, 100.0);
        let line = freehand(&[Point::new(20.0, 50.0), Point::new(40.0, 50.0), Point::new(80.0, 50.0)]);
        let brush = || Node::new("Stroke", "s").prop("Width", Value::Number(10.0));
        let (layer, c) = stroke(&d, None, &a, &line, None, brush());
        run(&mut d, c);
        for (p, val) in [("Position", pair(5.0, 30.0)), ("Scale", pair(2.0, 2.0)), ("Rotation", Value::Number(45.0))] {
            d.set_property(&layer, p, Some(val)).unwrap();
        }
        let (same, c) = stroke(&d, Some(&layer), &a, &line, Some(&Rect::new(0.0, 0.0, 50.0, 100.0).to_path(0.1)), brush());
        assert_eq!(same, layer);
        run(&mut d, c);
        let first = d.nodes[&layer].children[0].clone();
        d.set_property(&first, "Transparency", Some(Value::Number(1.0))).unwrap();
        // Rotation turns around the box, which the new stroke changed, so
        // compare with the layer's own transform.
        let n = &d.nodes[&d.nodes[&layer].children[1]];
        assert!((num(n, "Width") - 5.0).abs() < 0.01);
        assert!(!get(n, "Clip").is_empty());
        assert_eq!(freehand(&[Point::ORIGIN]).segments().count(), 1);
    }
}
