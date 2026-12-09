//! Approximate Roblox GUI layout for the canvas preview: UDim2 position and
//! size, AnchorPoint, UIListLayout, UIPadding, UICorner and UIStroke.
//! It is a preview, not a pixel-exact Studio renderer (plan §5.3).

use creativity_core::{NodeId, UDim, UDim2, Value, Vector2};
use creativity_document::Document;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl R {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && py >= self.y && px <= self.x + self.w && py <= self.y + self.h
    }
}

#[derive(Clone, Debug)]
pub struct Placed {
    pub id: NodeId,
    pub rect: R,
    /// Global draw order (ZIndex aware, Sibling behaviour).
    pub order: usize,
    pub corner: f32,
    pub stroke: Option<(f32, [f32; 4])>,
}

fn udim(v: Option<&Value>) -> Option<UDim> {
    v.and_then(Value::as_udim)
}

pub fn gui_rect(parent: R, pos: UDim2, size: UDim2, anchor: Vector2) -> R {
    let w = parent.w * size.x.scale + size.x.offset as f32;
    let h = parent.h * size.y.scale + size.y.offset as f32;
    let x = parent.x + parent.w * pos.x.scale + pos.x.offset as f32 - anchor.x * w;
    let y = parent.y + parent.h * pos.y.scale + pos.y.offset as f32 - anchor.y * h;
    R { x, y, w, h }
}

fn grid_rect(area: R, cell: UDim2, pad: UDim2, vertical: bool, i: usize) -> R {
    let (w, h) = (area.w * cell.x.scale + cell.x.offset as f32, area.h * cell.y.scale + cell.y.offset as f32);
    let (px, py) = (area.w * pad.x.scale + pad.x.offset as f32, area.h * pad.y.scale + pad.y.offset as f32);
    let (free, step) = if vertical { (area.h + py, h + py) } else { (area.w + px, w + px) };
    let per = if step > 0.0 { ((free + 0.01) / step).floor().max(1.0) as usize } else { 1 };
    let (line, at) = (i / per, i % per);
    let (c, r) = if vertical { (line, at) } else { (at, line) };
    R { x: area.x + c as f32 * (w + px), y: area.y + r as f32 * (h + py), w, h }
}

/// Which axes AutomaticSize lets grow to fit the content.
fn automatic(doc: &Document, id: &NodeId) -> (bool, bool) {
    match doc.get(id).and_then(|n| n.get("AutomaticSize")) {
        Some(Value::Enum { item, .. }) => (item == "X" || item == "XY", item == "Y" || item == "XY"),
        _ => (false, false),
    }
}

/// The size the content of an object needs, for AutomaticSize: its padding
/// plus its list's run, or the extent of its children. Scale parts count as
/// nothing, since they depend on the size being worked out.
pub fn content_size(doc: &Document, id: &NodeId) -> (f32, f32) {
    let Some(n) = doc.get(id) else { return (0.0, 0.0) };
    let (mut pl, mut pr, mut pt, mut pb) = (0.0, 0.0, 0.0, 0.0);
    let mut list: Option<(bool, f32)> = None;
    for c in n.children.iter().filter_map(|c| doc.get(c)) {
        let off = |k: &str| udim(c.get(k)).map_or(0.0, |u| u.offset as f32);
        match c.class.as_str() {
            "UIPadding" => (pl, pr, pt, pb) = (off("PaddingLeft"), off("PaddingRight"), off("PaddingTop"), off("PaddingBottom")),
            "UIListLayout" => list = Some((matches!(c.get("FillDirection"), Some(Value::Enum { item, .. }) if item == "Horizontal"), off("Padding"))),
            _ => {}
        }
    }
    let kids: Vec<(f32, f32, f32, f32)> = n
        .children
        .iter()
        .filter(|c| creativity_roblox::is_gui_object(&doc.nodes[*c].class))
        .map(|c| {
            let k = &doc.nodes[c];
            let s = k.get("Size").and_then(Value::as_udim2).unwrap_or_else(|| default_size(&k.class));
            let (ax, ay) = automatic(doc, c);
            let (cw, ch) = if ax || ay { content_size(doc, c) } else { (0.0, 0.0) };
            let (w, h) = ((s.x.offset as f32).max(if ax { cw } else { 0.0 }), (s.y.offset as f32).max(if ay { ch } else { 0.0 }));
            let p = k.get("Position").and_then(Value::as_udim2).unwrap_or(UDim2::from_offset(0, 0));
            let a = k.get("AnchorPoint").and_then(Value::as_vector2).unwrap_or(Vector2 { x: 0.0, y: 0.0 });
            (p.x.offset as f32 - a.x * w, p.y.offset as f32 - a.y * h, w, h)
        })
        .collect();
    let (w, h) = match list {
        Some((horizontal, gap)) => {
            let run = |f: fn(&(f32, f32, f32, f32)) -> f32| kids.iter().map(f).sum::<f32>() + gap * kids.len().saturating_sub(1) as f32;
            let most = |f: fn(&(f32, f32, f32, f32)) -> f32| kids.iter().map(f).fold(0.0, f32::max);
            if horizontal {
                (run(|k| k.2), most(|k| k.3))
            } else {
                (most(|k| k.2), run(|k| k.3))
            }
        }
        None => (kids.iter().map(|k| k.0 + k.2).fold(0.0, f32::max), kids.iter().map(|k| k.1 + k.3).fold(0.0, f32::max)),
    };
    (w + pl + pr, h + pt + pb)
}

/// Grow a box to fit its content where AutomaticSize asks, never shrinking
/// it, around its anchor.
fn auto_grow(doc: &Document, id: &NodeId, r: R, anchor: Vector2) -> R {
    let (ax, ay) = automatic(doc, id);
    if !ax && !ay {
        return r;
    }
    let (cw, ch) = content_size(doc, id);
    let mut out = r;
    if ax && cw > r.w {
        out.w = cw;
        out.x -= anchor.x * (cw - r.w);
    }
    if ay && ch > r.h {
        out.h = ch;
        out.y -= anchor.y * (ch - r.h);
    }
    out
}

/// Position is ignored by Roblox when a layout object arranges the siblings.
pub fn arranged(doc: &Document, id: &NodeId) -> bool {
    doc.get(id).and_then(|n| n.parent.as_ref()).and_then(|p| doc.get(p)).is_some_and(|p| p.children.iter().any(|c| matches!(doc.nodes[c].class.as_str(), "UIListLayout" | "UIGridLayout")))
}

pub fn default_size(class: &str) -> UDim2 {
    match class {
        "TextLabel" | "TextButton" => UDim2::from_offset(200, 50),
        _ => UDim2::from_offset(100, 100),
    }
}

/// Compute screen-space rects for every GuiObject in the document.
pub fn layout(doc: &Document, screen: R) -> HashMap<NodeId, Placed> {
    let mut out = HashMap::new();
    let mut order = 0usize;
    for root in &doc.roots {
        place_children(doc, root, screen, &mut out, &mut order);
    }
    out
}

fn place_children(doc: &Document, parent: &NodeId, area: R, out: &mut HashMap<NodeId, Placed>, order: &mut usize) {
    let Some(p) = doc.get(parent) else { return };
    // Modifiers on this parent.
    let mut inner = area;
    let mut list: Option<(bool, f32, String, String)> = None;
    let mut grid: Option<(UDim2, UDim2, bool)> = None;
    for c in &p.children {
        let n = &doc.nodes[c];
        match n.class.as_str() {
            "UIPadding" => {
                let g = |k: &str, total: f32| udim(n.get(k)).map(|u| total * u.scale + u.offset as f32).unwrap_or(0.0);
                let (l, r, t, b) = (g("PaddingLeft", area.w), g("PaddingRight", area.w), g("PaddingTop", area.h), g("PaddingBottom", area.h));
                inner = R { x: area.x + l, y: area.y + t, w: (area.w - l - r).max(0.0), h: (area.h - t - b).max(0.0) };
            }
            "UIListLayout" => {
                let horizontal = matches!(n.get("FillDirection"), Some(Value::Enum { item, .. }) if item == "Horizontal");
                let pad = udim(n.get("Padding")).map(|u| u.offset as f32 + u.scale * if horizontal { area.w } else { area.h }).unwrap_or(0.0);
                let ha = match n.get("HorizontalAlignment") {
                    Some(Value::Enum { item, .. }) => item.clone(),
                    _ => "Left".into(),
                };
                let va = match n.get("VerticalAlignment") {
                    Some(Value::Enum { item, .. }) => item.clone(),
                    _ => "Top".into(),
                };
                list = Some((horizontal, pad, ha, va));
            }
            "UIGridLayout" => {
                let g = |k: &str, d: i32| n.get(k).and_then(Value::as_udim2).unwrap_or(UDim2::from_offset(d, d));
                let vertical = matches!(n.get("FillDirection"), Some(Value::Enum { item, .. }) if item == "Vertical");
                grid = Some((g("CellSize", 100), g("CellPadding", 5), vertical));
            }
            _ => {}
        }
    }

    let mut kids: Vec<&NodeId> = p.children.iter().filter(|c| creativity_roblox::is_gui_object(&doc.nodes[*c].class)).collect();
    let z = |id: &NodeId| doc.nodes[id].get("ZIndex").and_then(Value::as_f64).unwrap_or(1.0);
    if list.is_some() || grid.is_some() {
        let lo = |id: &NodeId| doc.nodes[id].get("LayoutOrder").and_then(Value::as_f64).unwrap_or(0.0);
        kids.sort_by(|a, b| lo(a).partial_cmp(&lo(b)).unwrap_or(std::cmp::Ordering::Equal));
    }
    let mut cursor = 0.0f32;
    let mut placed_rects = Vec::new();
    for (i, id) in kids.iter().enumerate() {
        let n = &doc.nodes[*id];
        let size = n.get("Size").and_then(Value::as_udim2).unwrap_or_else(|| default_size(&n.class));
        let pos = n.get("Position").and_then(Value::as_udim2).unwrap_or(UDim2::from_offset(0, 0));
        let anchor = n.get("AnchorPoint").and_then(Value::as_vector2).unwrap_or(Vector2 { x: 0.0, y: 0.0 });
        let rect = if let Some((cell, pad, vertical)) = grid {
            grid_rect(inner, cell, pad, vertical, i)
        } else if let Some((horizontal, pad, _, _)) = &list {
            let r = gui_rect(inner, UDim2::from_offset(0, 0), size, Vector2 { x: 0.0, y: 0.0 });
            let r = if *horizontal { R { x: inner.x + cursor, ..r } } else { R { y: inner.y + cursor, ..r } };
            cursor += if *horizontal { r.w } else { r.h } + pad;
            r
        } else {
            gui_rect(inner, pos, size, anchor)
        };
        let rect = auto_grow(doc, id, rect, if list.is_some() || grid.is_some() { Vector2 { x: 0.0, y: 0.0 } } else { anchor });
        let ratio = n.children.iter().map(|c| &doc.nodes[c]).find(|c| c.class == "UIAspectRatioConstraint").map(|c| c.get("AspectRatio").and_then(Value::as_f64).unwrap_or(1.0) as f32);
        let rect = match ratio {
            Some(k) if k > 0.0 => {
                // ponytail: FitWithinMaxSize only; the schema exposes no AspectType.
                let w = rect.w.min(rect.h * k);
                let h = w / k;
                let a = if list.is_some() || grid.is_some() { Vector2 { x: 0.0, y: 0.0 } } else { anchor };
                R { x: rect.x + (rect.w - w) * a.x, y: rect.y + (rect.h - h) * a.y, w, h }
            }
            _ => rect,
        };
        placed_rects.push(((*id).clone(), rect));
    }
    // Alignment of list content.
    if let Some((horizontal, pad, ha, va)) = &list {
        let used = (cursor - pad).max(0.0);
        let (free, align) = if *horizontal { (inner.w - used, ha.as_str()) } else { (inner.h - used, va.as_str()) };
        let shift = match align {
            "Center" => free / 2.0,
            "Right" | "Bottom" => free,
            _ => 0.0,
        };
        for (_, r) in placed_rects.iter_mut() {
            if *horizontal {
                r.x += shift;
                r.y += match va.as_str() {
                    "Center" => (inner.h - r.h) / 2.0,
                    "Bottom" => inner.h - r.h,
                    _ => 0.0,
                };
            } else {
                r.y += shift;
                r.x += match ha.as_str() {
                    "Center" => (inner.w - r.w) / 2.0,
                    "Right" => inner.w - r.w,
                    _ => 0.0,
                };
            }
        }
    }
    // Sibling ZIndex ordering for drawing.
    placed_rects.sort_by(|a, b| z(&a.0).partial_cmp(&z(&b.0)).unwrap_or(std::cmp::Ordering::Equal));
    for (id, rect) in placed_rects {
        let n = &doc.nodes[&id];
        let mut corner = 0.0;
        let mut stroke = None;
        for c in &n.children {
            let m = &doc.nodes[c];
            match m.class.as_str() {
                "UICorner" => {
                    let u = udim(m.get("CornerRadius")).unwrap_or(UDim { scale: 0.0, offset: 8 });
                    corner = (u.scale * rect.w.min(rect.h) + u.offset as f32).min(rect.w.min(rect.h) / 2.0).max(0.0);
                }
                "UIStroke" => {
                    let t = m.get("Thickness").and_then(Value::as_f64).unwrap_or(1.0) as f32;
                    let c = m.get("Color").and_then(Value::as_color3).unwrap_or(creativity_core::Color3 { r: 0.0, g: 0.0, b: 0.0 });
                    let tr = m.get("Transparency").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                    stroke = Some((t, [c.r, c.g, c.b, 1.0 - tr]));
                }
                _ => {}
            }
        }
        *order += 1;
        out.insert(id.clone(), Placed { id: id.clone(), rect, order: *order, corner, stroke });
        place_children(doc, &id, rect, out, order);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchor_and_scale() {
        let screen = R { x: 0.0, y: 0.0, w: 1000.0, h: 500.0 };
        let r = gui_rect(screen, UDim2::new(1.0, -10, 1.0, -10), UDim2::from_offset(100, 50), Vector2 { x: 1.0, y: 1.0 });
        assert_eq!(r, R { x: 890.0, y: 440.0, w: 100.0, h: 50.0 });
    }

    #[test]
    fn grid_wraps_rows() {
        let a = R { x: 10.0, y: 0.0, w: 215.0, h: 500.0 };
        let (c, p) = (UDim2::from_offset(100, 50), UDim2::from_offset(5, 5));
        assert_eq!(grid_rect(a, c, p, false, 1), R { x: 115.0, y: 0.0, w: 100.0, h: 50.0 });
        assert_eq!(grid_rect(a, c, p, false, 2), R { x: 10.0, y: 55.0, w: 100.0, h: 50.0 });
        assert_eq!(grid_rect(a, c, p, true, 2), R { x: 10.0, y: 110.0, w: 100.0, h: 50.0 });
    }

    #[test]
    fn hud_template_fits_all_presets() {
        let d = creativity_roblox::hud_template(creativity_core::ProjectId::new());
        for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0), (844.0, 390.0)] {
            let screen = R { x: 0.0, y: 0.0, w, h };
            let l = layout(&d, screen);
            for p in l.values() {
                assert!(p.rect.x >= 0.0 && p.rect.y >= 0.0 && p.rect.x + p.rect.w <= w && p.rect.y + p.rect.h <= h, "{:?} out of {w}x{h}", p);
            }
        }
    }
}
