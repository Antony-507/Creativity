//! Auto layout as in a design tool, on Roblox's own objects: a UIListLayout
//! (with UIPadding and AutomaticSize for "hug contents") added to a frame or
//! wrapped around a selection, with the direction, gap and padding read from
//! where the objects already are; and the gap and padding edited on the canvas.
//!
//! The inference (direction from the spread, gap as the mean of the gaps,
//! padding from the content's insets, a new wrapper hugging its content) is
//! adapted from FigCraft's `layout.add`, `crates/engine/src/cmd/structure.rs`
//! at commit 04a473eb1513a7af5266848daed6f28181162175, MIT OR Apache-2.0.

use crate::layout::{arranged, Placed, R};
use creativity_commands::Command;
use creativity_core::{NodeId, UDim, UDim2, Value, Vector2};
use creativity_document::{Document, Node};
use std::collections::HashMap;

const CONTAINERS: [&str; 3] = ["Frame", "ScrollingFrame", "CanvasGroup"];

fn kid(doc: &Document, id: &NodeId, class: &str) -> Option<NodeId> {
    doc.get(id)?.children.iter().find(|c| doc.nodes[*c].class == class).cloned()
}

/// The UIListLayout that arranges this object's children, if any.
pub fn list_of(doc: &Document, id: &NodeId) -> Option<NodeId> {
    kid(doc, id, "UIListLayout")
}

fn horizontal(doc: &Document, list: &NodeId) -> bool {
    matches!(doc.get(list).and_then(|l| l.get("FillDirection")), Some(Value::Enum { item, .. }) if item == "Horizontal")
}

fn gui_children(doc: &Document, id: &NodeId) -> Vec<NodeId> {
    doc.get(id).map(|n| n.children.iter().filter(|c| creativity_roblox::is_gui_object(&doc.nodes[*c].class)).cloned().collect()).unwrap_or_default()
}

fn set(id: &NodeId, p: &str, v: Value) -> Command {
    Command::SetProperty { id: id.clone(), property: p.into(), value: Some(v) }
}

/// Direction, gap and cross-axis centring of boxes laid out by hand, and
/// their order along that direction.
fn infer(boxes: &[(NodeId, R)]) -> (bool, i32, bool, Vec<NodeId>) {
    let cx = |r: &R| r.x + r.w / 2.0;
    let cy = |r: &R| r.y + r.h / 2.0;
    let spread = |f: &dyn Fn(&R) -> f32| {
        let v: Vec<f32> = boxes.iter().map(|b| f(&b.1)).collect();
        v.iter().cloned().fold(f32::MIN, f32::max) - v.iter().cloned().fold(f32::MAX, f32::min)
    };
    let horizontal = spread(&cx) >= spread(&cy);
    let mut sorted = boxes.to_vec();
    sorted.sort_by(|a, b| if horizontal { a.1.x.total_cmp(&b.1.x) } else { a.1.y.total_cmp(&b.1.y) });
    let gaps: Vec<f32> = sorted.windows(2).map(|w| if horizontal { w[1].1.x - (w[0].1.x + w[0].1.w) } else { w[1].1.y - (w[0].1.y + w[0].1.h) }).collect();
    let gap = if gaps.is_empty() { 10 } else { (gaps.iter().sum::<f32>() / gaps.len() as f32).max(0.0).round() as i32 };
    let centred = boxes.len() > 1 && spread(&|r: &R| if horizontal { cy(r) } else { cx(r) }) <= 1.0 && spread(&|r: &R| if horizontal { r.h } else { r.w }) > 1.0;
    (horizontal, gap, centred, sorted.into_iter().map(|b| b.0).collect())
}

fn list_node(horizontal: bool, gap: i32, centred: bool) -> Node {
    let mut n = Node::new("UIListLayout", "Disposición")
        .prop("FillDirection", Value::enum_item("FillDirection", if horizontal { "Horizontal" } else { "Vertical" }))
        .prop("Padding", Value::UDim(UDim { scale: 0.0, offset: gap }))
        .prop("SortOrder", Value::enum_item("SortOrder", "LayoutOrder"));
    if centred {
        n = if horizontal { n.prop("VerticalAlignment", Value::enum_item("VerticalAlignment", "Center")) } else { n.prop("HorizontalAlignment", Value::enum_item("HorizontalAlignment", "Center")) };
    }
    n
}

fn padding_node(l: i32, r: i32, t: i32, b: i32) -> Node {
    let u = |o: i32| Value::UDim(UDim { scale: 0.0, offset: o.max(0) });
    Node::new("UIPadding", "Margen").prop("PaddingLeft", u(l)).prop("PaddingRight", u(r)).prop("PaddingTop", u(t)).prop("PaddingBottom", u(b))
}

/// Add auto layout: to one frame in place (its children keep their order
/// along the inferred direction, its padding becomes their insets), or
/// around several siblings, wrapped in a new transparent frame that hugs
/// them. One undo step. Returns the frame that now has the layout.
pub fn add_auto_layout(doc: &Document, placed: &HashMap<NodeId, Placed>, screen: R, ids: &[NodeId]) -> Result<(Command, NodeId), String> {
    let first = ids.first().and_then(|i| doc.get(i)).ok_or("Selecciona un marco o varios objetos")?;
    let in_place = ids.len() == 1 && CONTAINERS.contains(&first.class.as_str());
    let mut commands = Vec::new();
    if in_place {
        let f = &first.id;
        if list_of(doc, f).is_some() || kid(doc, f, "UIGridLayout").is_some() {
            return Err(format!("{} ya ordena sus hijos con una lista o cuadrícula", first.name));
        }
        let kids: Vec<(NodeId, R)> = gui_children(doc, f).into_iter().filter_map(|k| placed.get(&k).map(|p| (k, p.rect))).collect();
        if kids.is_empty() {
            return Err(format!("{} no tiene objetos dentro que ordenar", first.name));
        }
        let fr = placed.get(f).map(|p| p.rect).ok_or("El marco no se ve en el lienzo")?;
        let (h, gap, centred, order) = infer(&kids);
        let all = kids.iter().map(|k| k.1).reduce(crate::arrange::union).unwrap_or(fr);
        commands.push(Command::CreateNode { node: list_node(h, gap, centred), parent: Some(f.clone()), index: None });
        if kid(doc, f, "UIPadding").is_none() {
            let (l, t) = ((all.x - fr.x).round() as i32, (all.y - fr.y).round() as i32);
            commands.push(Command::CreateNode { node: padding_node(l, l, t, t), parent: Some(f.clone()), index: None });
        }
        for (i, k) in order.iter().enumerate() {
            commands.push(set(k, "LayoutOrder", Value::Number(i as f64 + 1.0)));
        }
        return Ok((Command::Group { label: "Añadir disposición automática".into(), commands }, f.clone()));
    }
    let parent = first.parent.clone();
    if ids.iter().any(|i| doc.get(i).map(|n| n.parent.clone()) != Some(parent.clone())) {
        return Err("Los objetos tienen que estar dentro del mismo contenedor".into());
    }
    if ids.iter().any(|i| !doc.get(i).is_some_and(|n| creativity_roblox::is_gui_object(&n.class)) || arranged(doc, i)) {
        return Err("Solo se agrupan objetos de interfaz colocados a mano".into());
    }
    let boxes: Vec<(NodeId, R)> = ids.iter().filter_map(|k| placed.get(k).map(|p| (k.clone(), p.rect))).collect();
    if boxes.len() != ids.len() {
        return Err("Algún objeto no se ve en el lienzo".into());
    }
    let (h, gap, centred, order) = infer(&boxes);
    let all = boxes.iter().map(|k| k.1).reduce(crate::arrange::union).unwrap_or(screen);
    // The parent's content area: its box minus its padding.
    let pr = parent.as_ref().and_then(|p| placed.get(p)).map(|p| p.rect).unwrap_or(screen);
    let pad = parent.as_ref().and_then(|p| kid(doc, p, "UIPadding")).and_then(|p| doc.get(&p)).map_or((0.0, 0.0), |p| {
        let g = |k: &str, total: f32| p.get(k).and_then(Value::as_udim).map_or(0.0, |u| total * u.scale + u.offset as f32);
        (g("PaddingLeft", pr.w), g("PaddingTop", pr.h))
    });
    let frame = Node::new("Frame", "Disposición automática")
        .prop("Position", Value::UDim2(UDim2::from_offset((all.x - pr.x - pad.0).round() as i32, (all.y - pr.y - pad.1).round() as i32)))
        .prop("Size", Value::UDim2(UDim2::from_offset(0, 0)))
        .prop("AutomaticSize", Value::enum_item("AutomaticSize", "XY"))
        .prop("BackgroundTransparency", Value::Number(1.0));
    let fid = frame.id.clone();
    let siblings = parent.as_ref().and_then(|p| doc.get(p)).map(|p| p.children.clone()).unwrap_or_else(|| doc.roots.clone());
    let index = ids.iter().filter_map(|i| siblings.iter().position(|s| s == i)).min();
    commands.push(Command::CreateNode { node: frame, parent: parent.clone(), index });
    commands.push(Command::CreateNode { node: list_node(h, gap, centred), parent: Some(fid.clone()), index: None });
    for (i, k) in order.iter().enumerate() {
        commands.push(Command::Reparent { id: k.clone(), parent: Some(fid.clone()), index: None });
        commands.push(set(k, "LayoutOrder", Value::Number(i as f64 + 1.0)));
        // Sizes in Scale were relative to the old parent: keep the size they had.
        let n = &doc.nodes[k];
        let r = boxes.iter().find(|b| &b.0 == k).map(|b| b.1).unwrap_or(all);
        if n.get("Size").and_then(Value::as_udim2).is_some_and(|s| s.x.scale != 0.0 || s.y.scale != 0.0) {
            commands.push(set(k, "Size", Value::UDim2(UDim2::from_offset(r.w.round() as i32, r.h.round() as i32))));
        }
        if n.get("AnchorPoint").and_then(Value::as_vector2).is_some_and(|a| a.x != 0.0 || a.y != 0.0) {
            commands.push(set(k, "AnchorPoint", Value::Vector2(Vector2 { x: 0.0, y: 0.0 })));
        }
    }
    Ok((Command::Group { label: "Añadir disposición automática".into(), commands }, fid))
}

/// The gaps between the children a list arranges, as boxes on the canvas
/// (spanning the frame's content across the list), for drawing and dragging.
pub fn gaps(doc: &Document, placed: &HashMap<NodeId, Placed>, frame: &NodeId) -> Vec<R> {
    let (Some(list), Some(fr)) = (list_of(doc, frame), placed.get(frame).map(|p| p.rect)) else { return Vec::new() };
    let h = horizontal(doc, &list);
    let mut kids: Vec<R> = gui_children(doc, frame).iter().filter_map(|k| placed.get(k)).map(|p| p.rect).collect();
    kids.sort_by(|a, b| if h { a.x.total_cmp(&b.x) } else { a.y.total_cmp(&b.y) });
    kids.windows(2)
        .filter_map(|w| {
            let (a, b) = (w[0], w[1]);
            let r = if h { R { x: a.x + a.w, y: fr.y, w: b.x - (a.x + a.w), h: fr.h } } else { R { x: fr.x, y: a.y + a.h, w: fr.w, h: b.y - (a.y + a.h) } };
            (r.w >= 0.0 && r.h >= 0.0).then_some(r)
        })
        .collect()
}

/// The list's gap set to `px` pixels.
pub fn set_gap(doc: &Document, frame: &NodeId, px: i32) -> Option<Command> {
    let list = list_of(doc, frame)?;
    Some(set(&list, "Padding", Value::UDim(UDim { scale: 0.0, offset: px.max(0) })))
}

pub fn gap_of(doc: &Document, frame: &NodeId) -> Option<i32> {
    let list = list_of(doc, frame)?;
    Some(doc.get(&list)?.get("Padding").and_then(Value::as_udim).map_or(0, |u| u.offset))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];
    pub fn property(self) -> &'static str {
        match self {
            Side::Left => "PaddingLeft",
            Side::Right => "PaddingRight",
            Side::Top => "PaddingTop",
            Side::Bottom => "PaddingBottom",
        }
    }
}

/// Each side's padding in pixels (offset part) and its band on the canvas.
pub fn paddings(doc: &Document, placed: &HashMap<NodeId, Placed>, frame: &NodeId) -> Vec<(Side, i32, R)> {
    let Some(fr) = placed.get(frame).map(|p| p.rect) else { return Vec::new() };
    let pad = kid(doc, frame, "UIPadding");
    let px = |s: Side| pad.as_ref().and_then(|p| doc.get(p)?.get(s.property()).and_then(Value::as_udim)).map_or(0, |u| u.offset);
    Side::ALL
        .into_iter()
        .map(|s| {
            let v = px(s);
            let f = v as f32;
            let r = match s {
                Side::Left => R { w: f, ..fr },
                Side::Right => R { x: fr.x + fr.w - f, w: f, ..fr },
                Side::Top => R { h: f, ..fr },
                Side::Bottom => R { y: fr.y + fr.h - f, h: f, ..fr },
            };
            (s, v, r)
        })
        .collect()
}

/// One side's padding set to `px`, creating the UIPadding if there is none.
pub fn set_padding(doc: &Document, frame: &NodeId, side: Side, px: i32) -> Option<Command> {
    let v = Value::UDim(UDim { scale: 0.0, offset: px.max(0) });
    match kid(doc, frame, "UIPadding") {
        Some(p) => Some(set(&p, side.property(), v)),
        None => doc.contains(frame).then(|| Command::CreateNode { node: padding_node(0, 0, 0, 0).prop(side.property(), v), parent: Some(frame.clone()), index: None }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use creativity_core::ProjectId;

    const SCREEN: R = R { x: 0.0, y: 0.0, w: 800.0, h: 600.0 };

    fn three() -> (Document, NodeId, Vec<NodeId>) {
        let mut d = Document::new_ui(ProjectId::new(), "Botones");
        let gui = Node::new("ScreenGui", "Gui");
        let g = gui.id.clone();
        d.insert(gui, None, None).unwrap();
        let mut ids = Vec::new();
        // Out of order in the tree, with gaps 12 and 8, one sized in Scale (5 % of 800).
        for (x, w) in [(240, Some(60)), (100, Some(80)), (192, None)] {
            let size = match w {
                Some(w) => UDim2::from_offset(w, 40),
                None => UDim2 { x: UDim { scale: 0.05, offset: 0 }, y: UDim { scale: 0.0, offset: 40 } },
            };
            let n = Node::new("TextButton", "B").prop("Position", Value::UDim2(UDim2::from_offset(x, 300))).prop("Size", Value::UDim2(size));
            ids.push(n.id.clone());
            d.insert(n, Some(g.clone()), None).unwrap();
        }
        (d, g, ids)
    }

    #[test]
    fn several_objects_are_wrapped_in_a_row_that_hugs_them_and_looks_the_same() {
        let (mut d, _, ids) = three();
        let before = crate::layout::layout(&d, SCREEN);
        let (cmd, f) = add_auto_layout(&d, &before, SCREEN, &ids).unwrap();
        cmd.apply(&mut d).unwrap();
        let after = crate::layout::layout(&d, SCREEN);
        assert!(horizontal(&d, &list_of(&d, &f).unwrap()));
        assert_eq!(gap_of(&d, &f), Some(10), "the mean of 12 and 8");
        // The row starts where the first one was and hugs all three.
        let fr = after[&f].rect;
        assert_eq!((fr.x, fr.y, fr.h), (100.0, 300.0, 40.0));
        assert_eq!(fr.w, 80.0 + 40.0 + 60.0 + 2.0 * 10.0);
        let order: Vec<f32> = ids.iter().map(|i| after[i].rect.x).collect();
        assert!(order[1] < order[2] && order[2] < order[0], "left to right as they were: {order:?}");
        assert_eq!(after[&ids[2]].rect.w, 40.0, "a Scale size keeps its pixels");
    }

    #[test]
    fn a_frame_gets_its_children_in_a_column_and_the_gap_and_padding_are_editable() {
        let mut d = Document::new_ui(ProjectId::new(), "Menú");
        let gui = Node::new("ScreenGui", "Gui");
        let g = gui.id.clone();
        d.insert(gui, None, None).unwrap();
        let f = Node::new("Frame", "Menú").prop("Position", Value::UDim2(UDim2::from_offset(50, 50))).prop("Size", Value::UDim2(UDim2::from_offset(200, 300)));
        let fid = f.id.clone();
        d.insert(f, Some(g), None).unwrap();
        for y in [20, 80, 140] {
            d.insert(Node::new("TextButton", "Opción").prop("Position", Value::UDim2(UDim2::from_offset(16, y))).prop("Size", Value::UDim2(UDim2::from_offset(168, 50))), Some(fid.clone()), None).unwrap();
        }
        let placed = crate::layout::layout(&d, SCREEN);
        add_auto_layout(&d, &placed, SCREEN, std::slice::from_ref(&fid)).unwrap().0.apply(&mut d).unwrap();
        assert!(!horizontal(&d, &list_of(&d, &fid).unwrap()));
        assert_eq!(gap_of(&d, &fid), Some(10));
        let pads = paddings(&d, &crate::layout::layout(&d, SCREEN), &fid);
        assert_eq!(pads.iter().map(|p| p.1).collect::<Vec<_>>(), vec![16, 16, 20, 20]);
        let placed = crate::layout::layout(&d, SCREEN);
        assert_eq!(gaps(&d, &placed, &fid).len(), 2);
        set_gap(&d, &fid, 24).unwrap().apply(&mut d).unwrap();
        set_padding(&d, &fid, Side::Top, 0).unwrap().apply(&mut d).unwrap();
        let placed = crate::layout::layout(&d, SCREEN);
        let g = gaps(&d, &placed, &fid);
        assert!(g.iter().all(|r| r.h == 24.0), "{g:?}");
        assert!(add_auto_layout(&d, &placed, SCREEN, std::slice::from_ref(&fid)).is_err(), "only once");
    }
}
