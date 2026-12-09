//! Arranging on the canvas, as in a design tool: smart guides with equal
//! spacing while moving or resizing, alignment and distribution of several
//! objects, and distances between two objects (measure with Alt).
//!
//! The snapping (`Targets`, equal spacing and its labelled gaps) is adapted
//! from FigCraft, `crates/engine/src/canvas/snap.rs` at commit
//! 04a473eb1513a7af5266848daed6f28181162175 (github.com/storytold/figcraft),
//! MIT OR Apache-2.0, to Creativity's layout boxes. See THIRD-PARTY-NOTICES.md.

use crate::layout::{arranged, Placed, R};
use creativity_commands::Command;
use creativity_core::{NodeId, UDim2, Value};
use creativity_document::Document;
use std::collections::HashMap;

/// A line to draw on the canvas, in screen units of the device (not zoomed),
/// with an optional distance at its middle.
#[derive(Clone, Debug, PartialEq)]
pub struct Guide {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub label: Option<String>,
}

impl Guide {
    fn line(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        Self { x0, y0, x1, y1, label: None }
    }
    fn measured(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        let d = ((x1 - x0).abs() + (y1 - y0).abs()).round();
        Self { x0, y0, x1, y1, label: Some(format!("{d}")) }
    }
}

/// A line to snap: its position on one axis and the span it covers on the other.
type Span = (f32, f32, f32);
/// A gap along a row: from, to, and where across it is drawn.
type Gap = (f32, f32, f32);

fn center(r: &R) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

pub fn union(a: R, b: R) -> R {
    let (x0, y0) = (a.x.min(b.x), a.y.min(b.y));
    let (x1, y1) = ((a.x + a.w).max(b.x + b.w), (a.y + a.h).max(b.y + b.h));
    R { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
}

/// The box around several objects.
pub fn bounds(placed: &HashMap<NodeId, Placed>, ids: &[NodeId]) -> Option<R> {
    ids.iter().filter_map(|i| placed.get(i)).map(|p| p.rect).reduce(union)
}

fn rect_spans(r: R) -> ([Span; 3], [Span; 3]) {
    let (cx, cy) = center(&r);
    ([(r.x, r.y, r.y + r.h), (cx, r.y, r.y + r.h), (r.x + r.w, r.y, r.y + r.h)], [(r.y, r.x, r.x + r.w), (cy, r.x, r.x + r.w), (r.y + r.h, r.x, r.x + r.w)])
}

/// Snap candidates gathered once at the start of a gesture.
#[derive(Clone, Debug, Default)]
pub struct Targets {
    xs: Vec<Span>,
    ys: Vec<Span>,
    boxes: Vec<R>,
    /// The moving objects' box when gathered.
    pub moving: Option<R>,
}

impl Targets {
    /// Edges and centres of the siblings of the moving objects and of their
    /// parent (the device screen at the top level), leaving out the moving
    /// objects and what is inside them.
    pub fn gather(doc: &Document, placed: &HashMap<NodeId, Placed>, screen: R, moving: &[NodeId]) -> Targets {
        let mut t = Targets { moving: bounds(placed, moving), ..Default::default() };
        let parent = moving.first().and_then(|m| doc.get(m)).and_then(|n| n.parent.clone());
        let frame = parent.as_ref().and_then(|p| placed.get(p)).map(|p| p.rect).unwrap_or(screen);
        let (xs, ys) = rect_spans(frame);
        t.xs.extend(xs);
        t.ys.extend(ys);
        let siblings: Vec<NodeId> = match parent.as_ref().and_then(|p| doc.get(p)) {
            // Top-level objects of every interface share the screen.
            Some(p) if p.parent.is_none() && !placed.contains_key(&p.id) => doc.roots.iter().filter_map(|r| doc.get(r)).flat_map(|r| r.children.clone()).collect(),
            Some(p) => p.children.clone(),
            None => Vec::new(),
        };
        let inside = |id: &NodeId| moving.iter().any(|m| m == id || doc.is_ancestor(m, id));
        for s in siblings.iter().filter(|s| !inside(s)) {
            if let Some(p) = placed.get(s) {
                t.add_box(p.rect);
            }
        }
        t
    }

    fn add_box(&mut self, r: R) {
        let (xs, ys) = rect_spans(r);
        self.xs.extend(xs);
        self.ys.extend(ys);
        self.boxes.push(r);
    }

    /// Snap the moving objects moved by `(dx, dy)`: the correction to add
    /// and the guides to draw. Besides lines, the box snaps to equal spacing
    /// with the objects beside it, and equal gaps show labelled.
    pub fn snap_move(&self, dx: f32, dy: f32, threshold: f32) -> ((f32, f32), Vec<Guide>) {
        let Some(b) = self.moving else { return ((0.0, 0.0), Vec::new()) };
        let r = R { x: b.x + dx, y: b.y + dy, ..b };
        let (xs, ys) = rect_spans(r);
        let (mut cx, mut cy, _) = self.snap_spans(&xs, &ys, threshold);
        for (horizontal, slot) in [(true, &mut cx), (false, &mut cy)] {
            if let Some(e) = self.equal_spacing(r, threshold, horizontal) {
                if slot.is_none_or(|v| e.abs() < v.abs()) {
                    *slot = Some(e);
                }
            }
        }
        let c = (cx.unwrap_or(0.0), cy.unwrap_or(0.0));
        let at = R { x: r.x + c.0, y: r.y + c.1, ..r };
        let mut guides = self.guides_for(at);
        guides.extend(self.spacing_guides(at, true));
        guides.extend(self.spacing_guides(at, false));
        (c, guides)
    }

    /// Snap one point (a resize handle): the correction on each axis
    /// (`None` where nothing is in reach) and the guides.
    pub fn snap_point(&self, x: f32, y: f32, threshold: f32) -> (Option<f32>, Option<f32>, Vec<Guide>) {
        self.snap_spans(&[(x, y, y)], &[(y, x, x)], threshold)
    }

    fn snap_spans(&self, xs: &[Span], ys: &[Span], threshold: f32) -> (Option<f32>, Option<f32>, Vec<Guide>) {
        let best = |cands: &[Span], vals: &[Span]| -> Option<f32> {
            let mut best: Option<f32> = None;
            for (line, _, _) in cands {
                for (v, _, _) in vals {
                    let d = line - v;
                    if d.abs() <= threshold && best.is_none_or(|b| d.abs() < b.abs()) {
                        best = Some(d);
                    }
                }
            }
            best
        };
        let (dx, dy) = (best(&self.xs, xs), best(&self.ys, ys));
        let (ox, oy) = (dx.unwrap_or(0.0), dy.unwrap_or(0.0));
        let xs: Vec<Span> = xs.iter().map(|(x, a, b)| (x + ox, a + oy, b + oy)).collect();
        let ys: Vec<Span> = ys.iter().map(|(y, a, b)| (y + oy, a + ox, b + ox)).collect();
        (dx, dy, self.guides_spans(&xs, &ys))
    }

    fn guides_for(&self, r: R) -> Vec<Guide> {
        let (xs, ys) = rect_spans(r);
        self.guides_spans(&xs, &ys)
    }

    fn guides_spans(&self, xs: &[Span], ys: &[Span]) -> Vec<Guide> {
        let span = |cands: &[Span], (v, a, b): Span| -> Option<(f32, f32)> {
            let hits: Vec<&Span> = cands.iter().filter(|(l, _, _)| (l - v).abs() < 0.01).collect();
            (!hits.is_empty()).then(|| (hits.iter().map(|h| h.1).fold(a, f32::min), hits.iter().map(|h| h.2).fold(b, f32::max)))
        };
        let mut out = Vec::new();
        for x in xs {
            if let Some((y0, y1)) = span(&self.xs, *x) {
                out.push(Guide::line(x.0, y0, x.0, y1));
            }
        }
        for y in ys {
            if let Some((x0, x1)) = span(&self.ys, *y) {
                out.push(Guide::line(x0, y.0, x1, y.0));
            }
        }
        out
    }

    /// The ways `r` can be spaced equally in its row (`horizontal`) or column:
    /// centred between its nearest neighbours, as far after the one before it
    /// as that one is from the next, or as far before the one after it.
    fn spacings(&self, r: R, horizontal: bool) -> Vec<(f32, [Gap; 2])> {
        // Work as a row: a column's boxes are transposed.
        let t = |b: R| if horizontal { b } else { R { x: b.y, y: b.x, w: b.h, h: b.w } };
        let r = t(r);
        let row = self.boxes.iter().map(|b| t(*b)).filter(|b| b.y < r.y + r.h && b.y + b.h > r.y);
        let (mut before, mut after): (Vec<R>, Vec<R>) = row.partition(|b| center(b).0 < center(&r).0);
        before.sort_by(|a, b| (b.x + b.w).total_cmp(&(a.x + a.w)));
        after.sort_by(|a, b| a.x.total_cmp(&b.x));
        let mid = |a: &R, b: &R| (a.y.max(b.y) + (a.y + a.h).min(b.y + b.h)) / 2.0;
        let w = r.w;
        let mut out = Vec::new();
        if let (Some(l), Some(n)) = (before.first(), after.first()) {
            if n.x - (l.x + l.w) > w {
                let x0 = (l.x + l.w + n.x - w) / 2.0;
                out.push((x0, [(l.x + l.w, x0, mid(l, &r)), (x0 + w, n.x, mid(&r, n))]));
            }
        }
        if let (Some(l), Some(l2)) = (before.first(), before.get(1)) {
            if l.x > l2.x + l2.w {
                let x0 = l.x + l.w + (l.x - (l2.x + l2.w));
                out.push((x0, [(l2.x + l2.w, l.x, mid(l2, l)), (l.x + l.w, x0, mid(l, &r))]));
            }
        }
        if let (Some(n), Some(n2)) = (after.first(), after.get(1)) {
            if n2.x > n.x + n.w {
                let x0 = n.x - (n2.x - (n.x + n.w)) - w;
                out.push((x0, [(x0 + w, n.x, mid(&r, n)), (n.x + n.w, n2.x, mid(n, n2))]));
            }
        }
        out.into_iter().map(|(x0, gaps)| (x0 - r.x, gaps)).filter(|(d, _)| d.is_finite()).collect()
    }

    fn equal_spacing(&self, r: R, threshold: f32, horizontal: bool) -> Option<f32> {
        self.spacings(r, horizontal).into_iter().map(|(d, _)| d).filter(|d| d.abs() <= threshold).min_by(|a, b| a.abs().total_cmp(&b.abs()))
    }

    fn spacing_guides(&self, r: R, horizontal: bool) -> Vec<Guide> {
        let mut out: Vec<Guide> = Vec::new();
        for (_, gaps) in self.spacings(r, horizontal).into_iter().filter(|(d, _)| d.abs() < 0.01) {
            for (from, to, across) in gaps {
                let g = if horizontal { Guide::measured(from, across, to, across) } else { Guide::measured(across, from, across, to) };
                if !out.contains(&g) {
                    out.push(g);
                }
            }
        }
        out
    }
}

/// Distances from `a` (the selection) to `b` (the object under the pointer),
/// as a design tool shows them while Alt is held: to each side of `b` when
/// one contains the other, otherwise across the gap on each axis.
pub fn measure(a: R, b: R) -> Vec<Guide> {
    let (ax1, ay1, bx1, by1) = (a.x + a.w, a.y + a.h, b.x + b.w, b.y + b.h);
    let (acx, acy) = center(&a);
    let mut out = Vec::new();
    let contains = |o: R, i: R| i.x >= o.x && i.y >= o.y && i.x + i.w <= o.x + o.w && i.y + i.h <= o.y + o.h;
    if contains(b, a) || contains(a, b) {
        let (o, i) = if contains(b, a) { (b, a) } else { (a, b) };
        let (icx, icy) = center(&i);
        for (x0, x1) in [(o.x, i.x), (i.x + i.w, o.x + o.w)] {
            if (x1 - x0).abs() > 0.01 {
                out.push(Guide::measured(x0, icy, x1, icy));
            }
        }
        for (y0, y1) in [(o.y, i.y), (i.y + i.h, o.y + o.h)] {
            if (y1 - y0).abs() > 0.01 {
                out.push(Guide::measured(icx, y0, icx, y1));
            }
        }
        return out;
    }
    if bx1 < a.x {
        out.push(Guide::measured(bx1, acy, a.x, acy));
    } else if b.x > ax1 {
        out.push(Guide::measured(ax1, acy, b.x, acy));
    }
    if by1 < a.y {
        out.push(Guide::measured(acx, by1, acx, a.y));
    } else if b.y > ay1 {
        out.push(Guide::measured(acx, ay1, acx, b.y));
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
}

impl Align {
    pub const ALL: [Align; 6] = [Align::Left, Align::Center, Align::Right, Align::Top, Align::Middle, Align::Bottom];
    pub fn label(self) -> &'static str {
        match self {
            Align::Left => "Alinear a la izquierda",
            Align::Center => "Centrar en horizontal",
            Align::Right => "Alinear a la derecha",
            Align::Top => "Alinear arriba",
            Align::Middle => "Centrar en vertical",
            Align::Bottom => "Alinear abajo",
        }
    }
}

fn position(doc: &Document, id: &NodeId) -> UDim2 {
    doc.get(id).and_then(|n| n.get("Position")).and_then(Value::as_udim2).unwrap_or(UDim2::from_offset(0, 0))
}

/// Move objects by whole pixels, through Position's offset (Scale stays).
/// Objects a list or grid arranges are left where the layout puts them.
pub fn move_by(doc: &Document, moves: &[(NodeId, f32, f32)], label: &str) -> Option<Command> {
    let commands: Vec<Command> = moves
        .iter()
        .filter(|(id, dx, dy)| doc.contains(id) && !arranged(doc, id) && (dx.round() != 0.0 || dy.round() != 0.0))
        .map(|(id, dx, dy)| {
            let mut p = position(doc, id);
            p.x.offset += dx.round() as i32;
            p.y.offset += dy.round() as i32;
            Command::SetProperty { id: id.clone(), property: "Position".into(), value: Some(Value::UDim2(p)) }
        })
        .collect();
    (!commands.is_empty()).then(|| Command::Group { label: label.into(), commands })
}

/// Align several objects to the box around them, or one object to its
/// parent (the screen at the top level).
pub fn align(doc: &Document, placed: &HashMap<NodeId, Placed>, screen: R, ids: &[NodeId], how: Align) -> Option<Command> {
    let to = match ids {
        [one] => doc.get(one).and_then(|n| n.parent.as_ref()).and_then(|p| placed.get(p)).map(|p| p.rect).unwrap_or(screen),
        _ => bounds(placed, ids)?,
    };
    let moves: Vec<(NodeId, f32, f32)> = ids
        .iter()
        .filter_map(|id| placed.get(id).map(|p| (id, p.rect)))
        .map(|(id, r)| {
            let (dx, dy) = match how {
                Align::Left => (to.x - r.x, 0.0),
                Align::Center => (to.x + to.w / 2.0 - (r.x + r.w / 2.0), 0.0),
                Align::Right => (to.x + to.w - (r.x + r.w), 0.0),
                Align::Top => (0.0, to.y - r.y),
                Align::Middle => (0.0, to.y + to.h / 2.0 - (r.y + r.h / 2.0)),
                Align::Bottom => (0.0, to.y + to.h - (r.y + r.h)),
            };
            (id.clone(), dx, dy)
        })
        .collect();
    move_by(doc, &moves, how.label())
}

/// Space three or more objects so the gaps between them are equal, keeping
/// the first and the last where they are.
pub fn distribute(doc: &Document, placed: &HashMap<NodeId, Placed>, ids: &[NodeId], horizontal: bool) -> Option<Command> {
    let mut boxes: Vec<(NodeId, R)> = ids.iter().filter_map(|id| placed.get(id).map(|p| (id.clone(), p.rect))).collect();
    if boxes.len() < 3 {
        return None;
    }
    let start = |r: &R| if horizontal { (r.x, r.w) } else { (r.y, r.h) };
    boxes.sort_by(|a, b| start(&a.1).0.total_cmp(&start(&b.1).0));
    let first = start(&boxes[0].1).0;
    let last = boxes.last().map(|(_, r)| start(r).0 + start(r).1).unwrap_or(first);
    let total: f32 = boxes.iter().map(|(_, r)| start(r).1).sum();
    let gap = (last - first - total) / (boxes.len() - 1) as f32;
    let mut at = first;
    let mut moves = Vec::new();
    for (id, r) in &boxes {
        let d = at - start(r).0;
        moves.push(if horizontal { (id.clone(), d, 0.0) } else { (id.clone(), 0.0, d) });
        at += start(r).1 + gap;
    }
    move_by(doc, &moves, if horizontal { "Distribuir en horizontal" } else { "Distribuir en vertical" })
}

/// The objects a selection rectangle catches: the outermost ones it touches,
/// unlocked and visible on the canvas.
pub fn marquee(doc: &Document, placed: &HashMap<NodeId, Placed>, area: R) -> Vec<NodeId> {
    let touches = |r: &R| r.x < area.x + area.w && r.x + r.w > area.x && r.y < area.y + area.h && r.y + r.h > area.y;
    let hit: Vec<&Placed> = placed.values().filter(|p| touches(&p.rect) && doc.get(&p.id).is_some_and(|n| !n.meta.locked && !n.meta.editor_hidden)).collect();
    let mut out: Vec<(usize, NodeId)> = hit.iter().filter(|p| !hit.iter().any(|h| doc.is_ancestor(&h.id, &p.id))).map(|p| (p.order, p.id.clone())).collect();
    out.sort();
    out.into_iter().map(|(_, id)| id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use creativity_core::ProjectId;
    use creativity_document::Node;

    fn row() -> (Document, Vec<NodeId>) {
        let mut d = Document::new_ui(ProjectId::new(), "Fila");
        let gui = Node::new("ScreenGui", "Gui");
        let g = gui.id.clone();
        d.insert(gui, None, None).unwrap();
        let mut ids = Vec::new();
        for (i, x) in [10, 130, 300].into_iter().enumerate() {
            let n = Node::new("Frame", &format!("C{i}")).prop("Position", Value::UDim2(UDim2::from_offset(x, 50 + i as i32 * 7))).prop("Size", Value::UDim2(UDim2::from_offset(80, 40 + i as i32 * 10)));
            ids.push(n.id.clone());
            d.insert(n, Some(g.clone()), None).unwrap();
        }
        (d, ids)
    }
    const SCREEN: R = R { x: 0.0, y: 0.0, w: 800.0, h: 600.0 };

    #[test]
    fn moving_near_a_sibling_snaps_to_its_edge_and_shows_a_guide() {
        let (d, ids) = row();
        let placed = crate::layout::layout(&d, SCREEN);
        let t = Targets::gather(&d, &placed, SCREEN, &ids[1..2]);
        // C1 starts at y 57; C0's top is 50: moving up 5 lands 2 px away and snaps.
        let ((_, cy), guides) = t.snap_move(0.0, -5.0, 4.0);
        assert!((57.0 - 5.0 + cy - 50.0).abs() < 0.01, "lands on C0's top");
        assert!(guides.iter().any(|g| g.y0 == g.y1 && (g.y0 - 50.0).abs() < 0.01), "{guides:?}");
        let ((cx, cy), _) = t.snap_move(0.0, 200.0, 4.0);
        assert!(cx.abs() < 0.01 && cy.abs() < 0.01, "nothing in reach, nothing changes");
    }

    #[test]
    fn a_box_between_two_snaps_to_equal_gaps_with_labels() {
        let (d, ids) = row();
        let placed = crate::layout::layout(&d, SCREEN);
        let t = Targets::gather(&d, &placed, SCREEN, &ids[1..2]);
        // C0 ends at 90, C2 starts at 300: centred, C1 (80 wide) starts at 155.
        let ((cx, _), guides) = t.snap_move(23.0, 0.0, 4.0);
        assert!((130.0 + 23.0 + cx - 155.0).abs() < 0.01);
        let labels: Vec<_> = guides.iter().filter_map(|g| g.label.clone()).collect();
        assert_eq!(labels, vec!["65".to_string(), "65".to_string()], "{guides:?}");
    }

    #[test]
    fn align_and_distribute_move_by_offset_and_keep_the_ends() {
        let (mut d, ids) = row();
        let placed = crate::layout::layout(&d, SCREEN);
        align(&d, &placed, SCREEN, &ids, Align::Top).unwrap().apply(&mut d).unwrap();
        let placed = crate::layout::layout(&d, SCREEN);
        assert!(ids.iter().all(|i| placed[i].rect.y == 50.0));
        distribute(&d, &placed, &ids, true).unwrap().apply(&mut d).unwrap();
        let p = crate::layout::layout(&d, SCREEN);
        let gap1 = p[&ids[1]].rect.x - (p[&ids[0]].rect.x + p[&ids[0]].rect.w);
        let gap2 = p[&ids[2]].rect.x - (p[&ids[1]].rect.x + p[&ids[1]].rect.w);
        assert!((gap1 - gap2).abs() <= 1.0 && p[&ids[0]].rect.x == 10.0 && p[&ids[2]].rect.x == 300.0);
        // One object aligns to its parent: the screen.
        align(&d, &p, SCREEN, &ids[..1], Align::Right).unwrap().apply(&mut d).unwrap();
        let p = crate::layout::layout(&d, SCREEN);
        assert_eq!(p[&ids[0]].rect.x + p[&ids[0]].rect.w, 800.0);
    }

    #[test]
    fn measuring_shows_the_gap_or_the_distances_inside() {
        let a = R { x: 10.0, y: 10.0, w: 20.0, h: 20.0 };
        let gap = measure(a, R { x: 50.0, y: 10.0, w: 10.0, h: 10.0 });
        assert_eq!(gap.len(), 1);
        assert_eq!(gap[0].label.as_deref(), Some("20"));
        let inside = measure(a, R { x: 0.0, y: 0.0, w: 100.0, h: 100.0 });
        assert_eq!(inside.iter().filter_map(|g| g.label.clone()).collect::<Vec<_>>(), vec!["10", "70", "10", "70"]);
    }

    #[test]
    fn a_selection_rectangle_takes_the_outermost_objects() {
        let (mut d, ids) = row();
        let inner = Node::new("TextLabel", "Dentro");
        d.insert(inner, Some(ids[0].clone()), None).unwrap();
        let placed = crate::layout::layout(&d, SCREEN);
        let got = marquee(&d, &placed, R { x: 0.0, y: 0.0, w: 200.0, h: 200.0 });
        assert_eq!(got, ids[..2].to_vec());
    }
}
