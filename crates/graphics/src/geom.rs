//! Geometry of layers: outlines, transforms, bounds, boolean operations and
//! hit testing. Pixels are in `render.rs`.

use crate::schema::{flag, get, is_layer, num, vec2};
use crate::text;
use creativity_core::{NodeId, Vector2};
use creativity_document::{Document, Node};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;
use vello_cpu::kurbo::{Affine, BezPath, Ellipse, PathEl, Point, Rect, RoundedRect, Shape, Vec2};

/// Flattening error in document units.
const TOL: f64 = 0.02;
/// Longer path data is refused (malformed or hostile files).
const MAX_PATH: usize = 2_000_000;

pub fn parse(d: &str) -> Result<BezPath, String> {
    if d.len() > MAX_PATH {
        return Err("el trazado es demasiado largo".into());
    }
    if d.trim().is_empty() {
        return Ok(BezPath::new());
    }
    let p = BezPath::from_svg(d).map_err(|e| format!("trazado no válido: {e}"))?;
    if p.is_finite() && p.bounding_box().is_finite() {
        Ok(p)
    } else {
        Err("el trazado contiene números no válidos".into())
    }
}

/// Path data with short numbers, so journals stay small.
pub fn to_d(p: &BezPath) -> String {
    let r = |p: Point| Point::new((p.x * 1000.0).round() / 1000.0, (p.y * 1000.0).round() / 1000.0);
    BezPath::from_vec(
        p.elements()
            .iter()
            .map(|e| match *e {
                PathEl::MoveTo(a) => PathEl::MoveTo(r(a)),
                PathEl::LineTo(a) => PathEl::LineTo(r(a)),
                PathEl::QuadTo(a, b) => PathEl::QuadTo(r(a), r(b)),
                PathEl::CurveTo(a, b, c) => PathEl::CurveTo(r(a), r(b), r(c)),
                PathEl::ClosePath => PathEl::ClosePath,
            })
            .collect(),
    )
    .to_svg()
}

pub fn v(p: Vector2) -> Vec2 {
    Vec2::new(p.x as f64, p.y as f64)
}

pub fn vector2(p: Vec2) -> Vector2 {
    Vector2 { x: ((p.x * 100.0).round() / 100.0) as f32, y: ((p.y * 100.0).round() / 100.0) as f32 }
}

fn polygon(w: f64, h: f64, sides: usize, inner: f64) -> BezPath {
    let star = inner < 0.999;
    let n = if star { sides * 2 } else { sides };
    let mut p = BezPath::new();
    for i in 0..n {
        let a = -std::f64::consts::FRAC_PI_2 + std::f64::consts::TAU * i as f64 / n as f64;
        let k = if star && i % 2 == 1 { inner } else { 1.0 };
        let at = Point::new(w / 2.0 * (1.0 + a.cos() * k), h / 2.0 * (1.0 + a.sin() * k));
        if i == 0 {
            p.move_to(at);
        } else {
            p.line_to(at);
        }
    }
    p.close_path();
    p
}

/// Text outlines and box of a Text layer.
pub fn text_of(n: &Node) -> (BezPath, Rect) {
    let curve = parse(&get(n, "Curve")).ok().filter(|c| !c.is_empty());
    let (font, align) = (get(n, "Font"), get(n, "Align"));
    text::layout(&get(n, "Text"), &text::Style { font: &font, size: num(n, "TextSize"), spacing: num(n, "Spacing"), align: &align }, curve.as_ref())
}

/// Outline in the layer's own coordinates. Empty for layers without one.
pub fn outline(doc: &Document, n: &Node) -> BezPath {
    let s = vec2(n, "Size");
    let (w, h) = ((s.x as f64).max(0.0), (s.y as f64).max(0.0));
    let rect = Rect::new(0.0, 0.0, w, h);
    match n.class.as_str() {
        "Rectangle" => {
            let r = num(n, "CornerRadius").min(w / 2.0).min(h / 2.0);
            if r > 0.0 {
                RoundedRect::from_rect(rect, r).to_path(TOL)
            } else {
                rect.to_path(TOL)
            }
        }
        "Image" => rect.to_path(TOL),
        "Ellipse" => Ellipse::from_rect(rect).to_path(TOL),
        "Polygon" => polygon(w, h, num(n, "Sides").round() as usize, num(n, "Inner")),
        "Path" => {
            let nat = vec2(n, "Natural");
            let k = |a: f64, b: f32| if b.abs() > 1e-6 { a / b as f64 } else { 1.0 };
            let mut p = parse(&get(n, "D")).unwrap_or_default();
            p.apply_affine(Affine::scale_non_uniform(k(w, nat.x), k(h, nat.y)));
            p
        }
        "Text" => text_of(n).0,
        "Boolean" => combine(doc, n),
        _ => BezPath::new(),
    }
}

pub fn even_odd(n: &Node) -> bool {
    n.class == "Path" && flag(n, "EvenOdd")
}

/// The layer's box in its own coordinates.
pub fn local_box(doc: &Document, n: &Node) -> Rect {
    match n.class.as_str() {
        "Group" | "Boolean" => children_box(doc, n),
        "Paint" => n.children.iter().filter_map(|c| doc.get(c)).filter(|s| !flag(s, "Erase")).map(stroke_box).reduce(|a, b| a.union(b)).unwrap_or(Rect::ZERO),
        "Text" => text_of(n).1,
        "Adjust" => Rect::ZERO,
        _ => {
            let s = vec2(n, "Size");
            Rect::new(0.0, 0.0, (s.x as f64).max(0.0), (s.y as f64).max(0.0))
        }
    }
}

fn stroke_box(s: &Node) -> Rect {
    let p = parse(&get(s, "D")).unwrap_or_default();
    if p.is_empty() {
        return Rect::ZERO;
    }
    let r = if flag(s, "Filled") { 0.0 } else { num(s, "Width") / 2.0 };
    p.bounding_box().inflate(r, r)
}

fn children_box(doc: &Document, n: &Node) -> Rect {
    n.children.iter().filter_map(|c| doc.get(c)).filter(|c| is_layer(&c.class) && c.class != "Adjust").map(|c| transform(doc, c).transform_rect_bbox(local_box(doc, c))).reduce(|a, b| a.union(b)).unwrap_or(Rect::ZERO)
}

/// Layer coordinates to its parent's. Rotation turns around the box center.
pub fn transform(doc: &Document, n: &Node) -> Affine {
    let pos = Affine::translate(v(vec2(n, "Position")));
    if matches!(n.class.as_str(), "Artboard" | "Adjust") {
        return pos;
    }
    let turn = num(n, "Rotation").to_radians();
    let scale = if crate::schema::class(&n.class).is_some_and(|c| c.prop("Scale").is_some()) { vec2(n, "Scale") } else { Vector2 { x: 1.0, y: 1.0 } };
    let scaled = Affine::scale_non_uniform(scale.x as f64, scale.y as f64);
    if turn == 0.0 {
        return pos * scaled;
    }
    let c = scaled * local_box(doc, n).center();
    pos * Affine::rotate_about(turn, c) * scaled
}

/// Layer coordinates to artboard coordinates.
pub fn to_artboard(doc: &Document, id: &NodeId) -> Affine {
    let mut tf = Affine::IDENTITY;
    let mut cur = doc.get(id);
    while let Some(n) = cur {
        if n.class == "Artboard" {
            break;
        }
        tf = transform(doc, n) * tf;
        cur = n.parent.as_ref().and_then(|p| doc.get(p));
    }
    tf
}

/// Parent coordinates (where `Position` lives) to artboard coordinates.
pub fn parent_tf(doc: &Document, id: &NodeId) -> Affine {
    doc.get(id).and_then(|n| n.parent.as_ref()).map(|p| to_artboard(doc, p)).unwrap_or(Affine::IDENTITY)
}

pub fn artboard_of(doc: &Document, id: &NodeId) -> Option<NodeId> {
    let mut cur = doc.get(id);
    while let Some(n) = cur {
        if n.class == "Artboard" {
            return Some(n.id.clone());
        }
        cur = n.parent.as_ref().and_then(|p| doc.get(p));
    }
    None
}

/// Axis-aligned box in artboard coordinates.
pub fn board_box(doc: &Document, id: &NodeId) -> Rect {
    doc.get(id).map(|n| to_artboard(doc, id).transform_rect_bbox(local_box(doc, n))).unwrap_or(Rect::ZERO)
}

/// Artboard rectangle on the canvas.
pub fn artboard_rect(n: &Node) -> Rect {
    let (p, s) = (vec2(n, "Position"), vec2(n, "Size"));
    Rect::new(p.x as f64, p.y as f64, p.x as f64 + (s.x as f64).max(1.0), p.y as f64 + (s.y as f64).max(1.0))
}

pub type Contours = Vec<Vec<[f64; 2]>>;

pub fn flatten(p: &BezPath) -> Contours {
    let mut out: Contours = Vec::new();
    let mut cur: Vec<[f64; 2]> = Vec::new();
    vello_cpu::kurbo::flatten(p, TOL, |el| match el {
        PathEl::MoveTo(a) => {
            if cur.len() > 2 {
                out.push(std::mem::take(&mut cur));
            }
            cur = vec![[a.x, a.y]];
        }
        PathEl::LineTo(a) => cur.push([a.x, a.y]),
        _ => {}
    });
    if cur.len() > 2 {
        out.push(cur);
    }
    out
}

fn from_contours<'a>(cs: impl Iterator<Item = &'a Vec<[f64; 2]>>) -> BezPath {
    let mut p = BezPath::new();
    for c in cs {
        for (i, a) in c.iter().enumerate() {
            if i == 0 {
                p.move_to((a[0], a[1]));
            } else {
                p.line_to((a[0], a[1]));
            }
        }
        p.close_path();
    }
    p
}

/// Separate areas of a path: each one is its outer contour and its holes.
pub fn shapes(p: &BezPath, even_odd: bool) -> Vec<Contours> {
    let rule = if even_odd { FillRule::EvenOdd } else { FillRule::NonZero };
    let none: Contours = Vec::new();
    flatten(p).overlay(&none, OverlayRule::Subject, rule)
}

/// Union of one path with itself, so later operations can use one fill rule.
fn normal(p: &BezPath, even_odd: bool) -> Contours {
    shapes(p, even_odd).into_iter().flatten().collect()
}

/// Combine outlines: the first is the base of Subtract.
pub fn boolean(op: &str, parts: &[(BezPath, bool)]) -> BezPath {
    let Some((first, rest)) = parts.split_first() else {
        return BezPath::new();
    };
    let rule = match op {
        "Subtract" => OverlayRule::Difference,
        "Intersect" => OverlayRule::Intersect,
        "Exclude" => OverlayRule::Xor,
        _ => OverlayRule::Union,
    };
    let mut acc = normal(&first.0, first.1);
    for (p, eo) in rest {
        acc = acc.overlay(&normal(p, *eo), rule, FillRule::NonZero).into_iter().flatten().collect();
    }
    from_contours(acc.iter())
}

fn combine(doc: &Document, n: &Node) -> BezPath {
    let parts: Vec<(BezPath, bool)> = n
        .children
        .iter()
        .filter_map(|c| doc.get(c))
        .filter(|c| flag(c, "Visible") && !c.meta.editor_hidden)
        .map(|c| {
            let mut p = outline(doc, c);
            p.apply_affine(transform(doc, c));
            (p, even_odd(c))
        })
        .collect();
    boolean(&get(n, "Op"), &parts)
}

/// Topmost layer at a point of the artboard. Groups are returned whole unless
/// `deep`.
pub fn hit(doc: &Document, artboard: &NodeId, at: Point, slack: f64, deep: bool) -> Option<NodeId> {
    let a = doc.get(artboard)?;
    a.children.iter().rev().find_map(|c| hit_node(doc, c, at, slack, deep))
}

fn hit_node(doc: &Document, id: &NodeId, at: Point, slack: f64, deep: bool) -> Option<NodeId> {
    let n = doc.get(id)?;
    if !is_layer(&n.class) || n.meta.locked || n.meta.editor_hidden || !flag(n, "Visible") {
        return None;
    }
    let tf = transform(doc, n);
    if tf.determinant().abs() < 1e-9 {
        return None;
    }
    let p = tf.inverse() * at;
    let k = tf.determinant().abs().sqrt();
    let s = slack / k;
    match n.class.as_str() {
        "Adjust" => None,
        "Group" => {
            let c = n.children.iter().rev().find_map(|c| hit_node(doc, c, p, s, deep))?;
            Some(if deep { c } else { id.clone() })
        }
        "Boolean" if deep && n.children.iter().any(|c| hit_node(doc, c, p, s, deep).is_some()) => n.children.iter().rev().find_map(|c| hit_node(doc, c, p, s, deep)),
        // Text and paint are picked by their box: easier than by each stroke.
        "Text" | "Paint" => local_box(doc, n).inflate(s, s).contains(p).then(|| id.clone()),
        _ => {
            let path = outline(doc, n);
            let filled = n.class == "Image" || get(n, "Fill") != "None";
            let near = || {
                use vello_cpu::kurbo::ParamCurveNearest;
                let r = num(n, "Thickness") / 2.0 + s;
                path.segments().any(|seg| seg.nearest(p, 0.1).distance_sq <= r * r)
            };
            let w = path.winding(p);
            let inside = if even_odd(n) { w % 2 != 0 } else { w != 0 };
            ((filled && inside) || near()).then(|| id.clone())
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use creativity_core::{ProjectId, Value};

    pub fn vec(x: f32, y: f32) -> Value {
        Value::Vector2(Vector2 { x, y })
    }

    pub fn add(d: &mut Document, parent: Option<&NodeId>, n: Node) -> NodeId {
        let id = n.id.clone();
        d.insert(n, parent.cloned(), None).unwrap();
        id
    }

    pub fn board(w: f32, h: f32) -> (Document, NodeId) {
        let mut d = Document::new_graphic(ProjectId::new(), "g");
        let a = add(&mut d, None, Node::new("Artboard", "A").prop("Size", vec(w, h)));
        (d, a)
    }

    fn square(x: f32, y: f32, s: f32) -> Node {
        Node::new("Rectangle", "r").prop("Position", vec(x, y)).prop("Size", vec(s, s))
    }

    #[test]
    fn booleans_have_the_right_area() {
        let (mut d, a) = board(100.0, 100.0);
        let b = add(&mut d, Some(&a), Node::new("Boolean", "b"));
        add(&mut d, Some(&b), square(0.0, 0.0, 20.0));
        add(&mut d, Some(&b), square(10.0, 10.0, 20.0));
        for (op, area) in [("Union", 700.0), ("Subtract", 300.0), ("Intersect", 100.0), ("Exclude", 600.0)] {
            d.set_property(&b, "Op", Some(Value::enum_item("GfxOp", op))).unwrap();
            let p = outline(&d, d.get(&b).unwrap());
            assert!((p.area().abs() - area).abs() < 0.5, "{op}: {}", p.area());
        }
        // Nothing left is an empty path, not a panic.
        let far: Vec<(BezPath, bool)> = [0.0, 50.0].iter().map(|x| (Rect::new(*x, 0.0, x + 5.0, 5.0).to_path(0.1), false)).collect();
        assert!(boolean("Intersect", &far).is_empty());
        assert!(boolean("Union", &[]).is_empty());
    }

    #[test]
    fn a_hole_survives_the_union() {
        let ring = BezPath::from_svg("M0 0 H30 V30 H0 Z M10 10 H20 V20 H10 Z").unwrap();
        let u = boolean("Union", &[(ring, true), (Rect::new(40.0, 0.0, 50.0, 10.0).to_path(0.1), false)]);
        assert!((u.area().abs() - 900.0).abs() < 0.5, "{}", u.area());
    }

    #[test]
    fn rotation_turns_around_the_center_and_hits_follow() {
        let (mut d, a) = board(200.0, 200.0);
        let r = add(&mut d, Some(&a), Node::new("Rectangle", "r").prop("Position", vec(50.0, 90.0)).prop("Size", vec(100.0, 20.0)).prop("Rotation", Value::Number(90.0)));
        let b = board_box(&d, &r);
        assert!((b.x0 - 90.0).abs() < 0.01 && (b.y0 - 50.0).abs() < 0.01 && (b.height() - 100.0).abs() < 0.01, "{b:?}");
        assert_eq!(hit(&d, &a, Point::new(100.0, 55.0), 0.0, false), Some(r.clone()));
        assert_eq!(hit(&d, &a, Point::new(55.0, 100.0), 0.0, false), None);
        // A group is picked whole; deep picks the child.
        let g = add(&mut d, Some(&a), Node::new("Group", "g").prop("Position", vec(10.0, 0.0)).prop("Scale", vec(2.0, 2.0)));
        let c = add(&mut d, Some(&g), square(0.0, 0.0, 10.0));
        assert_eq!(board_box(&d, &g), Rect::new(10.0, 0.0, 30.0, 20.0));
        assert_eq!(hit(&d, &a, Point::new(28.0, 18.0), 0.0, false), Some(g));
        assert_eq!(hit(&d, &a, Point::new(28.0, 18.0), 0.0, true), Some(c));
    }

    #[test]
    fn path_data_is_bounded_and_rounded() {
        assert!(parse("M0 0 L1e400 0").is_err());
        assert!(parse("hola").is_err());
        assert!(parse("").unwrap().is_empty());
        assert_eq!(to_d(&BezPath::from_svg("M0.12345 0 L1 2").unwrap()), "M0.123,0 L1,2");
        assert!((polygon(10.0, 10.0, 4, 1.0).area().abs() - 50.0).abs() < 0.01);
    }
}
