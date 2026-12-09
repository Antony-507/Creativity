use crate::app::{App, PRESETS};
use crate::edit::{self, Handle, HANDLES};
use crate::theme;
use creativity_commands::Command;
use creativity_core::{NodeId, UDim2, Value, Vector2};
use creativity_document::Document;
use creativity_ui_editor::arrange::{self, Guide, Targets};
use creativity_ui_editor::autolayout::{self, Side};
use creativity_ui_editor::layout::{self, Placed, R};
use egui::{Color32, CornerRadius, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Move,
    Scale,
}

#[derive(Clone)]
pub struct Drag {
    pub id: NodeId,
    /// `None` moves the node.
    pub handle: Option<Handle>,
    pub start_pointer: Pos2,
    pub start_pos: UDim2,
    pub start_size: UDim2,
    pub start_px: (f32, f32),
    pub anchor: Vector2,
    /// Position is owned by a list or grid.
    pub arranged: bool,
    /// The rest of the selection, moving along, with where each started.
    pub others: Vec<(NodeId, UDim2)>,
    /// What the moving objects snap to.
    pub targets: Targets,
    /// The dragged handle's point when the gesture began, in device units.
    pub handle_px: (f32, f32),
}

/// A gap or a padding of an auto layout, dragged on the canvas.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Spacing {
    Gap { horizontal: bool },
    Pad(Side),
}

#[derive(Clone)]
pub struct SpacingDrag {
    pub frame: NodeId,
    pub kind: Spacing,
    pub start_pointer: Pos2,
    pub start: i32,
}

const SPACING: Color32 = Color32::from_rgb(240, 80, 160);

/// Smart guides in red, with their distances.
/// Marks objects with prototype interactions.
pub const PROTOTYPE: Color32 = Color32::from_rgb(64, 132, 255);

pub const GUIDE: Color32 = Color32::from_rgb(242, 72, 34);

pub fn draw_guides(p: &egui::Painter, origin: Pos2, scale: f32, guides: &[Guide]) {
    for g in guides {
        let (a, b) = (origin + Vec2::new(g.x0, g.y0) * scale, origin + Vec2::new(g.x1, g.y1) * scale);
        p.line_segment([a, b], Stroke::new(1.0, GUIDE));
        if let Some(t) = &g.label {
            let gal = p.layout_no_wrap(t.clone(), egui::FontId::proportional(10.5), Color32::WHITE);
            let r = Rect::from_center_size(a.lerp(b, 0.5), gal.size()).expand2(Vec2::new(4.0, 1.0));
            p.rect_filled(r, 2.0, GUIDE);
            p.galley(r.min + Vec2::new(4.0, 1.0), gal, Color32::WHITE);
        } else {
            for e in [a, b] {
                p.line_segment([e - Vec2::splat(2.5), e + Vec2::splat(2.5)], Stroke::new(1.0, GUIDE));
                p.line_segment([e + Vec2::new(-2.5, 2.5), e + Vec2::new(2.5, -2.5)], Stroke::new(1.0, GUIDE));
            }
        }
    }
}

fn c32(c: creativity_core::Color3, alpha: f32) -> Color32 {
    let [r, g, b] = c.to_rgb8();
    Color32::from_rgba_unmultiplied(r, g, b, (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

fn num(n: &creativity_document::Node, p: &str, d: f64) -> f32 {
    n.get(p).and_then(Value::as_f64).unwrap_or(d) as f32
}

/// Sky, horizon and baseplate, as an empty place looks in Studio.
pub(crate) fn backdrop(p: &egui::Painter, r: Rect) {
    let mut m = egui::Mesh::default();
    let mid = r.top() + r.height() * 0.58;
    let mut quad = |y0: f32, y1: f32, c0: Color32, c1: Color32| {
        let i = m.vertices.len() as u32;
        for (x, y, c) in [(r.left(), y0, c0), (r.right(), y0, c0), (r.right(), y1, c1), (r.left(), y1, c1)] {
            m.colored_vertex(Pos2::new(x, y), c);
        }
        m.add_triangle(i, i + 1, i + 2);
        m.add_triangle(i, i + 2, i + 3);
    };
    quad(r.top(), mid, Color32::from_rgb(70, 130, 200), Color32::from_rgb(185, 215, 235));
    quad(mid, r.bottom(), Color32::from_rgb(125, 130, 132), Color32::from_rgb(88, 92, 95));
    p.add(egui::Shape::mesh(m));
    let st = Stroke::new(1.0, Color32::from_white_alpha(26));
    let cx = r.center().x;
    for i in -14..=14 {
        let f = i as f32;
        p.line_segment([Pos2::new(cx + f * r.width() * 0.035, mid), Pos2::new(cx + f * r.width() * 0.22, r.bottom())], st);
    }
    for i in 1..9 {
        let t = (i as f32 / 9.0).powi(2);
        p.hline(r.x_range(), mid + (r.bottom() - mid) * t, st);
    }
}

/// What a node loses on the way to Roblox, for the fidelity map.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fidelity {
    /// Arrives editable but this preview does not draw it exactly.
    Approximate,
    /// Some property is not sent.
    Partial,
    /// The object is not sent.
    Dropped,
}

pub fn fidelity_map(doc: &Document) -> HashMap<NodeId, Fidelity> {
    let mut out = HashMap::new();
    for n in doc.nodes.values() {
        let yes = |p: &str| n.get(p).and_then(Value::as_bool) == Some(true);
        if num(n, "Rotation", 0.0) != 0.0 || yes("RichText") || matches!(n.get("ScaleType"), Some(Value::Enum { item, .. }) if matches!(item.as_str(), "Tile" | "Crop")) {
            out.insert(n.id.clone(), Fidelity::Approximate);
        }
    }
    for i in creativity_roblox::fidelity_report(doc).issues {
        let f = if i.property.is_some() { Fidelity::Partial } else { Fidelity::Dropped };
        let e = out.entry(NodeId::from_raw(i.node_id)).or_insert(f);
        *e = (*e).max(f);
    }
    out
}

fn fidelity_look(f: Fidelity) -> (Color32, &'static str) {
    match f {
        Fidelity::Approximate => (Color32::from_rgb(90, 190, 255), "Vista previa aproximada"),
        Fidelity::Partial => (theme::WARN, "Llega con pérdidas"),
        Fidelity::Dropped => (theme::ERR, "No llega a Roblox"),
    }
}

/// A visible node and the area its ancestors let through.
pub struct Item {
    pub p: Placed,
    clip: Rect,
}

/// Visible nodes, back to front, in the document's own units.
pub fn items(doc: &Document, placed: &HashMap<NodeId, Placed>) -> Vec<Item> {
    let rect = |r: &R| Rect::from_min_size(Pos2::new(r.x, r.y), Vec2::new(r.w, r.h));
    let mut out = Vec::with_capacity(placed.len());
    let mut todo: Vec<(&NodeId, Rect)> = doc.roots.iter().map(|r| (r, Rect::EVERYTHING)).collect();
    while let Some((id, clip)) = todo.pop() {
        let Some(n) = doc.get(id) else { continue };
        let off = |p: &str| n.get(p).and_then(Value::as_bool) == Some(false);
        if n.meta.editor_hidden || off("Visible") || off("Enabled") {
            continue;
        }
        let p = placed.get(id);
        if let Some(p) = p {
            out.push(Item { p: p.clone(), clip });
        }
        let inner = match p {
            Some(p) if n.get("ClipsDescendants").and_then(Value::as_bool) == Some(true) => clip.intersect(rect(&p.rect)),
            _ => clip,
        };
        todo.extend(n.children.iter().map(|c| (c, inner)));
    }
    out.sort_by_key(|i| i.p.order);
    out
}

/// A design laid out on one device: where each object lands, and what is drawn.
type Laid = (HashMap<NodeId, Placed>, Vec<Item>);

/// Revision, simulated state, long text and device.
type ViewKey = (u64, Option<String>, bool, usize);

/// What the window draws of a document.
pub struct View {
    pub key: ViewKey,
    /// The document itself.
    pub doc: Rc<Document>,
    /// In the state being edited.
    pub shown: Rc<Document>,
    /// As the canvas draws it.
    drawn: Rc<Document>,
    placed: HashMap<NodeId, Placed>,
    items: Vec<Item>,
    pub report: creativity_roblox::Report,
    /// Nodes in the report.
    pub warn: std::collections::HashSet<String>,
    fidelity: std::cell::OnceCell<HashMap<NodeId, Fidelity>>,
    /// The other devices, laid out when shown side by side.
    others: std::cell::RefCell<HashMap<usize, Rc<Laid>>>,
}

impl View {
    pub fn new(doc: &Document, key: ViewKey) -> Self {
        let doc = Rc::new(doc.clone());
        let shown = match &key.1 {
            Some(s) => Rc::new(creativity_ui_editor::ops::scenario_view(&doc, s)),
            None => doc.clone(),
        };
        let drawn = if key.2 { Rc::new(creativity_ui_editor::rehearsal::pseudo_view(&shown)) } else { shown.clone() };
        let (_, w, h) = PRESETS[key.3];
        let placed = layout::layout(&drawn, R { x: 0.0, y: 0.0, w, h });
        let items = items(&drawn, &placed);
        let report = creativity_roblox::fidelity_report(&doc);
        let warn = report.issues.iter().map(|i| i.node_id.clone()).collect();
        Self { key, doc, shown, drawn, placed, items, report, warn, fidelity: Default::default(), others: Default::default() }
    }

    /// The design laid out on another device.
    fn on_device(&self, i: usize) -> Rc<Laid> {
        self.others
            .borrow_mut()
            .entry(i)
            .or_insert_with(|| {
                let (_, w, h) = PRESETS[i];
                let placed = layout::layout(&self.drawn, R { x: 0.0, y: 0.0, w, h });
                let items = items(&self.drawn, &placed);
                Rc::new((placed, items))
            })
            .clone()
    }

    /// Visible objects, back to front.
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// The document as the canvas draws it.
    pub fn drawn(&self) -> &Document {
        &self.drawn
    }

    /// Where each object lands on the device, in its own units.
    pub fn placed(&self) -> &HashMap<NodeId, Placed> {
        &self.placed
    }
}

/// Draw the document's visible nodes with `origin` at the screen's top left.
/// `after` runs on top of each node.
pub fn draw(painter: &egui::Painter, doc: &Document, items: &[Item], origin: Pos2, scale: f32, tex: &mut dyn FnMut(&str) -> Option<egui::TextureHandle>, after: &mut dyn FnMut(&NodeId, Rect, CornerRadius)) {
    let to_screen = |r: &R| Rect::from_min_size(origin + Vec2::new(r.x, r.y) * scale, Vec2::new(r.w, r.h) * scale);
    let bounds = painter.clip_rect();
    for Item { p, clip } in items {
        let n = &doc.nodes[&p.id];
        let rect = to_screen(&p.rect);
        let clip = Rect::from_min_max(origin + clip.min.to_vec2() * scale, origin + clip.max.to_vec2() * scale).intersect(bounds);
        // Text may overflow its box.
        let seen = rect.expand(p.stroke.map_or(0.0, |s| s.0 * scale) + 1.0);
        if !clip.is_positive() || !(n.class.starts_with("Text") || clip.intersects(seen)) {
            continue;
        }
        let clip = painter.with_clip_rect(clip);
        let radius = CornerRadius::same((p.corner * scale).round().clamp(0.0, 255.0) as u8);
        let bg_t = num(n, "BackgroundTransparency", 0.0);
        if bg_t < 1.0 {
            let default = edit::default_value(&n.class, "BackgroundColor3", creativity_core::ValueKind::Color3).as_color3().unwrap();
            let bg = n.get("BackgroundColor3").and_then(Value::as_color3).unwrap_or(default);
            clip.rect_filled(rect, radius, c32(bg, 1.0 - bg_t));
        }
        if n.class.starts_with("Image") {
            let alpha = 1.0 - num(n, "ImageTransparency", 0.0);
            let tint = n.get("ImageColor3").and_then(Value::as_color3).map(|c| c32(c, alpha)).unwrap_or(Color32::from_white_alpha((alpha * 255.0) as u8));
            let tex = n.meta.local_image.clone().and_then(|rel| tex(&rel));
            match tex {
                Some(t) => {
                    let mut m = egui::Mesh::with_texture(t.id());
                    for (r, uv) in image_quads(n, rect, t.resolution_vec2(), scale) {
                        m.add_rect_with_uv(r, uv, tint);
                    }
                    clip.add(egui::Shape::mesh(m));
                }
                None => {
                    clip.rect_stroke(rect, radius, Stroke::new(1.0, Color32::from_white_alpha(120)), StrokeKind::Inside);
                    let s = (rect.width().min(rect.height()) * 0.4).clamp(6.0, 40.0);
                    theme::icon(&clip, Rect::from_center_size(rect.center(), Vec2::splat(s)), "image", Color32::from_white_alpha(170));
                }
            }
        }
        if n.class.starts_with("Text") {
            let text = match n.get("Text").and_then(Value::as_str) {
                Some(t) => t.to_string(),
                None => edit::default_value(&n.class, "Text", creativity_core::ValueKind::String).as_str().unwrap().to_string(),
            };
            let flag = |p: &str| n.get(p).and_then(Value::as_bool) == Some(true);
            let scaled = flag("TextScaled");
            let px = if scaled { (rect.height() * 0.7).max(4.0) } else { (num(n, "TextSize", 14.0) * scale).max(2.0) };
            let alpha = 1.0 - num(n, "TextTransparency", 0.0);
            let col = c32(n.get("TextColor3").and_then(Value::as_color3).unwrap_or(creativity_core::Color3::rgb8(27, 42, 53)), alpha);
            let pick = |p: &str, lo: &str, hi: &str| match n.get(p) {
                Some(Value::Enum { item, .. }) if item == lo => 0.0,
                Some(Value::Enum { item, .. }) if item == hi => 1.0,
                _ => 0.5,
            };
            let (xa, ya) = (pick("TextXAlignment", "Left", "Right"), pick("TextYAlignment", "Top", "Bottom"));
            let bold = matches!(n.get("Font"), Some(Value::Enum { item, .. }) if item.contains("Bold") || item.contains("Black"));
            let mut font = if bold { theme::bold(px) } else { egui::FontId::proportional(px) };
            if scaled {
                let w = clip.layout_no_wrap(text.clone(), font.clone(), col).size().x;
                font.size *= (rect.width() / w.max(1.0)).min(1.0);
            }
            let g = if flag("TextWrapped") { clip.layout(text, font, col, rect.width()) } else { clip.layout_no_wrap(text, font, col) };
            let pos = rect.min + Vec2::new((rect.width() - g.size().x) * xa, (rect.height() - g.size().y) * ya);
            clip.galley(pos, g, col);
        }
        if let Some((t, rgba)) = p.stroke {
            let b = |f: f32| (f.clamp(0.0, 1.0) * 255.0) as u8;
            clip.rect_stroke(rect, radius, Stroke::new(t * scale, Color32::from_rgba_unmultiplied(b(rgba[0]), b(rgba[1]), b(rgba[2]), b(rgba[3]))), StrokeKind::Outside);
        }
        after(&p.id, rect, radius);
    }
}

/// Key of the fidelity map, only for what is on screen.
fn legend(p: &egui::Painter, area: Rect, map: &HashMap<NodeId, Fidelity>) {
    let mut y = area.bottom() - 12.0;
    for f in [Fidelity::Dropped, Fidelity::Partial, Fidelity::Approximate] {
        let n = map.values().filter(|v| **v == f).count();
        if n > 0 {
            let (c, text) = fidelity_look(f);
            p.rect_filled(Rect::from_center_size(Pos2::new(area.left() + 16.0, y), Vec2::splat(9.0)), 2.0, c);
            p.text(Pos2::new(area.left() + 26.0, y), egui::Align2::LEFT_CENTER, format!("{text}: {n}"), egui::FontId::proportional(11.5), Color32::from_gray(205));
            y -= 17.0;
        }
    }
}

pub fn canvas(app: &mut App, ui: &mut egui::Ui) {
    toolbar(app, ui);
    let (_, sw, sh) = PRESETS[app.preset];
    let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
    let area = resp.rect;
    painter.rect_filled(area, 0.0, Color32::from_rgb(30, 30, 30));

    // Every device side by side, like frames on a board, or only the one being edited.
    const BETWEEN: f32 = 120.0;
    let devices: Vec<usize> = if app.all_devices { (0..PRESETS.len()).collect() } else { vec![app.preset] };
    let row_w = devices.iter().map(|i| PRESETS[*i].1).sum::<f32>() + BETWEEN * (devices.len() - 1) as f32;
    let row_h = devices.iter().map(|i| PRESETS[*i].2).fold(0.0, f32::max);
    let top = if app.all_devices { 28.0 } else { 0.0 };

    // View: zoom 1.0 fits the whole device (or the whole row).
    let fit = ((area.width() - 48.0) / row_w).min((area.height() - 48.0 - top) / row_h).max(0.02);
    if resp.hovered() {
        let (scroll, pinch, ptr) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta(), i.pointer.hover_pos()));
        let f = pinch * (scroll * 0.0025).exp();
        if f != 1.0 {
            let old = app.zoom;
            app.zoom = (old * f).clamp(0.2, 24.0);
            if let Some(ptr) = ptr {
                // Keep the point under the pointer still.
                let v = ptr - area.center() - app.pan;
                app.pan -= v * (app.zoom / old - 1.0);
            }
        }
    }
    let panning = resp.dragged_by(PointerButton::Middle) || (resp.dragged_by(PointerButton::Primary) && ui.input(|i| i.key_down(egui::Key::Space)));
    if panning {
        app.pan += resp.drag_delta();
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    let scale = fit * app.zoom;
    app.view_scale = scale;
    let row = Rect::from_center_size(area.center() + app.pan + Vec2::new(0.0, top / 2.0), Vec2::new(row_w, row_h) * scale);
    let mut screens = Vec::new();
    let mut x = row.left();
    for i in &devices {
        let (_, w, h) = PRESETS[*i];
        screens.push((*i, Rect::from_min_size(Pos2::new(x, row.top()), Vec2::new(w, h) * scale)));
        x += (w + BETWEEN) * scale;
    }
    let screen = screens.iter().find(|s| s.0 == app.preset).map(|s| s.1).unwrap_or(row);
    app.screen_rect = screen;
    if app.all_devices {
        if let Some(view) = app.view() {
            let ctx = ui.ctx().clone();
            let editing = app.preset;
            for (i, r) in screens.iter().filter(|s| s.0 != editing) {
                let other = view.on_device(*i);
                let c = painter.with_clip_rect(r.intersect(area));
                backdrop(&c, *r);
                draw(&c, &view.drawn, &other.1, r.min, scale, &mut |rel| app.texture(&ctx, rel), &mut |_, _, _| {});
                painter.rect_stroke(*r, 0.0, Stroke::new(1.0, Color32::BLACK), StrokeKind::Outside);
            }
        }
        for (i, r) in &screens {
            let active = *i == app.preset;
            let color = if active { theme::ACCENT } else { Color32::from_gray(170) };
            painter.text(r.left_top() - Vec2::new(0.0, 6.0), egui::Align2::LEFT_BOTTOM, PRESETS[*i].0, if active { theme::bold(12.0) } else { egui::FontId::proportional(12.0) }, color);
        }
        // A click on another device makes it the one being edited, selecting what is under the pointer.
        if resp.clicked() {
            if let (Some(pos), Some(view)) = (resp.interact_pointer_pos(), app.view()) {
                if let Some((i, r)) = screens.iter().find(|s| s.0 != app.preset && s.1.contains(pos)) {
                    let other = view.on_device(*i);
                    let l = (pos - r.min) / scale;
                    app.selected = other.1.iter().rev().find(|it| it.p.rect.contains(l.x, l.y) && !view.drawn.nodes[&it.p.id].meta.locked).map(|it| it.p.id.clone());
                    app.preset = *i;
                    app.reveal = true;
                    return;
                }
            }
        }
    }
    let clip = painter.with_clip_rect(screen.intersect(area));
    backdrop(&clip, screen);
    painter.rect_stroke(screen, 0.0, Stroke::new(1.0, Color32::BLACK), StrokeKind::Outside);
    if app.grid {
        let step = app.snap.max(8) as f32 * scale;
        if step >= 4.0 {
            let st = Stroke::new(1.0, Color32::from_white_alpha(22));
            let mut x = screen.left();
            while x <= screen.right() {
                clip.vline(x, screen.y_range(), st);
                x += step;
            }
            let mut y = screen.top();
            while y <= screen.bottom() {
                clip.hline(screen.x_range(), y, st);
                y += step;
            }
        }
    }

    let Some(view) = app.view() else { return };
    let (doc, placed, items) = (&*view.drawn, &view.placed, &view.items);
    let to_screen = |r: &R| Rect::from_min_size(screen.min + Vec2::new(r.x, r.y) * scale, Vec2::new(r.w, r.h) * scale);

    let none = HashMap::new();
    let map = if app.show_fidelity { view.fidelity.get_or_init(|| fidelity_map(doc)) } else { &none };
    let ctx = ui.ctx().clone();
    draw(&clip, doc, items, screen.min, scale, &mut |rel| app.texture(&ctx, rel), &mut |id, rect, radius| {
        if let Some(f) = map.get(id) {
            clip.rect_stroke(rect, radius, Stroke::new(2.0, fidelity_look(*f).0), StrokeKind::Inside);
        }
    });
    legend(&painter, area, map);

    // Objects that do something in the presentation: a small blue tab with an arrow.
    let mut marked: Vec<&NodeId> = doc.design.interactions.iter().map(|i| &i.node).collect();
    marked.dedup();
    for id in marked {
        if let Some(p) = placed.get(id) {
            let r = to_screen(&p.rect);
            let c = Pos2::new(r.right() - 7.0, r.top() + 7.0);
            clip.circle_filled(c, 6.0, PROTOTYPE);
            let s = Stroke::new(1.5, Color32::WHITE);
            clip.line_segment([c - Vec2::new(3.0, 0.0), c + Vec2::new(3.0, 0.0)], s);
            clip.line_segment([c + Vec2::new(0.5, -2.5), c + Vec2::new(3.0, 0.0)], s);
            clip.line_segment([c + Vec2::new(0.5, 2.5), c + Vec2::new(3.0, 0.0)], s);
        }
    }

    // Selection, size label and handles. Several objects show one box and no handles.
    let sel = app.selection();
    let multi = sel.len() > 1;
    let sel_rects: Vec<Rect> = sel.iter().filter_map(|s| placed.get(s)).map(|p| to_screen(&p.rect)).collect();
    for r in sel_rects.iter().skip(1) {
        painter.rect_stroke(*r, 0.0, Stroke::new(1.0, theme::ACCENT), StrokeKind::Outside);
    }
    let sel_rect = if multi { arrange::bounds(placed, &sel).map(|b| (to_screen(&b), b)) } else { app.selected.as_ref().and_then(|s| placed.get(s)).map(|p| (to_screen(&p.rect), p.rect)) };
    let locked = multi || app.selected.as_ref().and_then(|s| doc.get(s)).is_some_and(|n| n.meta.locked);
    // Small objects keep only their corner handles.
    let usable = |r: Rect, h: Handle| (h.0 != 0 || r.width() > 34.0) && (h.1 != 0 || r.height() > 34.0);
    let handle_at = |r: Rect, h: Handle| Pos2::new(r.center().x + r.width() / 2.0 * h.0 as f32, r.center().y + r.height() / 2.0 * h.1 as f32);
    if let Some((r, px)) = sel_rect {
        painter.rect_stroke(r, 0.0, Stroke::new(1.5, theme::ACCENT), StrokeKind::Outside);
        if app.tool != Tool::Move && !locked {
            for h in HANDLES.into_iter().filter(|h| usable(r, *h)) {
                let hr = Rect::from_center_size(handle_at(r, h), Vec2::splat(8.0));
                painter.rect(hr, 1.0, Color32::WHITE, Stroke::new(1.0, theme::SELECT), StrokeKind::Inside);
            }
        }
        let g = painter.layout_no_wrap(format!("{} × {}", px.w.round(), px.h.round()), egui::FontId::proportional(11.0), Color32::WHITE);
        let below = r.bottom() + 8.0 + g.size().y < area.bottom();
        let tl = Pos2::new(r.center().x - g.size().x / 2.0, if below { r.bottom() + 9.0 } else { r.top() - 9.0 - g.size().y });
        painter.rect_filled(Rect::from_min_size(tl, g.size()).expand2(Vec2::new(5.0, 1.0)), 2.0, theme::SELECT);
        painter.galley(tl, g, Color32::WHITE);
    }

    // Alt: distances from the selection to the object under the pointer (or to its parent).
    let alt = ui.input(|i| i.modifiers.alt);
    if alt && app.drag.is_none() {
        if let (Some(a), Some(hp)) = (arrange::bounds(placed, &sel), resp.hover_pos()) {
            let l = (hp - screen.min) / scale;
            let under = items.iter().rev().find(|i| i.p.rect.contains(l.x, l.y) && !sel.contains(&i.p.id)).map(|i| i.p.rect);
            let parent = app.selected.as_ref().and_then(|s| doc.get(s)?.parent.clone()).and_then(|p| placed.get(&p).map(|p| p.rect));
            let b = under.or(parent).unwrap_or(R { x: 0.0, y: 0.0, w: sw, h: sh });
            painter.rect_stroke(to_screen(&b), 0.0, Stroke::new(1.0, GUIDE), StrokeKind::Outside);
            draw_guides(&painter, screen.min, scale, &arrange::measure(a, b));
        }
    }
    // Auto layout: gaps and paddings of the selected frame, shown and dragged.
    let mut bands: Vec<(Spacing, Rect, i32)> = Vec::new();
    if let (false, Some(f)) = (multi, app.selected.clone()) {
        if let Some(list) = autolayout::list_of(doc, &f) {
            let horizontal = matches!(doc.get(&list).and_then(|l| l.get("FillDirection")), Some(Value::Enum { item, .. }) if item == "Horizontal");
            let gap = autolayout::gap_of(doc, &f).unwrap_or(0);
            for r in autolayout::gaps(doc, placed, &f) {
                let mut sr = to_screen(&r);
                // Thin gaps stay easy to grab.
                sr = if horizontal { sr.expand2(Vec2::new(((6.0 - sr.width()) / 2.0).max(0.0), 0.0)) } else { sr.expand2(Vec2::new(0.0, ((6.0 - sr.height()) / 2.0).max(0.0))) };
                bands.push((Spacing::Gap { horizontal }, sr, gap));
            }
            for (side, v, r) in autolayout::paddings(doc, placed, &f) {
                let sr = to_screen(&r);
                let sr = match side {
                    Side::Left | Side::Right => sr.expand2(Vec2::new(((6.0 - sr.width()) / 2.0).max(0.0), 0.0)),
                    _ => sr.expand2(Vec2::new(0.0, ((6.0 - sr.height()) / 2.0).max(0.0))),
                };
                bands.push((Spacing::Pad(side), sr, v));
            }
        }
    }
    let hover = resp.hover_pos();
    let active = app.spacing_drag.as_ref().map(|d| d.kind);
    for (kind, r, v) in &bands {
        let lit = active == Some(*kind) || (active.is_none() && hover.is_some_and(|p| r.contains(p)));
        if matches!(kind, Spacing::Gap { .. }) || lit {
            painter.rect_filled(*r, 0.0, SPACING.gamma_multiply(if lit { 0.35 } else { 0.15 }));
        }
        if lit {
            let g = painter.layout_no_wrap(format!("{v}"), egui::FontId::proportional(10.5), Color32::WHITE);
            let lr = Rect::from_center_size(r.center(), g.size()).expand2(Vec2::new(4.0, 1.0));
            painter.rect_filled(lr, 2.0, SPACING);
            painter.galley(lr.min + Vec2::new(4.0, 1.0), g, Color32::WHITE);
            let horizontal_cursor = matches!(kind, Spacing::Gap { horizontal: true } | Spacing::Pad(Side::Left | Side::Right));
            ui.ctx().set_cursor_icon(if horizontal_cursor { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::ResizeVertical });
        }
    }
    draw_guides(&painter, screen.min, scale, &app.guides);
    if let (Some(start), Some(now)) = (app.marquee, resp.interact_pointer_pos()) {
        let r = Rect::from_two_pos(start, now);
        painter.rect(r, 0.0, theme::ACCENT.gamma_multiply(0.12), Stroke::new(1.0, theme::ACCENT), StrokeKind::Inside);
    }

    // Interaction.
    let hit = |pos: Pos2| {
        let l = (pos - screen.min) / scale;
        items.iter().rev().find(|i| i.p.rect.contains(l.x, l.y) && !doc.nodes[&i.p.id].meta.locked).map(|i| i.p.id.clone())
    };
    let tool = app.tool;
    let handle_hit = |pos: Pos2| {
        let (r, _) = sel_rect.filter(|_| tool != Tool::Move && !locked)?;
        HANDLES.into_iter().find(|h| usable(r, *h) && Rect::from_center_size(handle_at(r, *h), Vec2::splat(13.0)).contains(pos))
    };
    if let Some(h) = resp.hover_pos().and_then(handle_hit) {
        use egui::CursorIcon::*;
        ui.ctx().set_cursor_icon(match h {
            (0, _) => ResizeVertical,
            (_, 0) => ResizeHorizontal,
            (a, b) if a == b => ResizeNwSe,
            _ => ResizeNeSw,
        });
    }
    if panning {
        return;
    }
    if resp.clicked() || resp.secondary_clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
            let h = hit(pos);
            if resp.clicked() && add {
                // Shift or Ctrl+click adds an object to the selection, or takes it out.
                if let Some(h) = h {
                    app.toggle_selected(h);
                }
            } else if resp.secondary_clicked() && h.as_ref().is_some_and(|h| sel.contains(h)) {
                // The menu acts on the whole selection.
            } else if resp.secondary_clicked() || handle_hit(pos).is_none() {
                app.selected = h;
                app.reveal = true;
            }
        }
    }
    if resp.double_clicked() {
        app.focus_text = app.selected.is_some();
    }
    if resp.drag_started_by(PointerButton::Primary) {
        // Where the press began, not where the drag threshold was crossed.
        if let Some(pos) = ui.input(|i| i.pointer.press_origin()) {
            let handle = handle_hit(pos);
            let band = if handle.is_none() { bands.iter().find(|b| b.1.contains(pos)) } else { None };
            if let (Some((kind, _, v)), Some(f)) = (band, app.selected.clone()) {
                app.spacing_drag = Some(SpacingDrag { frame: f, kind: *kind, start_pointer: pos, start: *v });
            }
            // Dragging inside the selection moves all of it, even under its children.
            let unlocked = |s: &NodeId| doc.get(s).is_some_and(|n| !n.meta.locked);
            let inside = handle.is_none() && sel.iter().all(unlocked) && sel_rects.iter().any(|r| r.contains(pos));
            let target = if band.is_some() {
                None
            } else if handle.is_some() || inside {
                app.selected.clone()
            } else {
                hit(pos)
            };
            if band.is_some() {
            } else if target.is_none() {
                // On nothing: a selection rectangle.
                app.marquee = Some(pos);
            } else {
                app.selected = target.clone();
                app.reveal = true;
            }
            let movable = handle.is_some() || app.tool != Tool::Scale;
            if let Some((id, p)) = target.filter(|_| movable).and_then(|id| placed.get(&id).map(|p| (id, p))) {
                let n = &doc.nodes[&id];
                let pos_of = |n: &creativity_document::Node| n.get("Position").and_then(Value::as_udim2).unwrap_or(UDim2::from_offset(0, 0));
                let others: Vec<(NodeId, UDim2)> = if inside { sel.iter().skip(1).filter_map(|s| doc.get(s)).map(|o| (o.id.clone(), pos_of(o))).collect() } else { Vec::new() };
                let mut moving = vec![id.clone()];
                moving.extend(others.iter().map(|o| o.0.clone()));
                let r = p.rect;
                let handle_px = handle.map_or((0.0, 0.0), |h| (r.x + r.w * (h.0 as f32 + 1.0) / 2.0, r.y + r.h * (h.1 as f32 + 1.0) / 2.0));
                app.drag = Some(Drag {
                    handle,
                    start_pointer: pos,
                    start_pos: pos_of(n),
                    start_size: n.get("Size").and_then(Value::as_udim2).unwrap_or_else(|| layout::default_size(&n.class)),
                    start_px: (p.rect.w, p.rect.h),
                    anchor: n.get("AnchorPoint").and_then(Value::as_vector2).unwrap_or(Vector2 { x: 0.0, y: 0.0 }),
                    arranged: layout::arranged(doc, &id),
                    targets: Targets::gather(doc, placed, R { x: 0.0, y: 0.0, w: sw, h: sh }, &moving),
                    others,
                    handle_px,
                    id,
                });
            }
        }
    }
    if resp.dragged_by(PointerButton::Primary) {
        if let (Some(d), Some(pos)) = (app.spacing_drag.clone(), resp.interact_pointer_pos()) {
            let m = (pos - d.start_pointer) / scale;
            let along = match d.kind {
                Spacing::Gap { horizontal: true } | Spacing::Pad(Side::Left) => m.x,
                Spacing::Gap { horizontal: false } | Spacing::Pad(Side::Top) => m.y,
                Spacing::Pad(Side::Right) => -m.x,
                Spacing::Pad(Side::Bottom) => -m.y,
            };
            let v = (d.start as f32 + along).round() as i32;
            let cmd = app.doc().and_then(|doc| match d.kind {
                Spacing::Gap { .. } => autolayout::set_gap(doc, &d.frame, v),
                Spacing::Pad(side) => autolayout::set_padding(doc, &d.frame, side, v),
            });
            if let Some(c) = cmd {
                app.exec_coalesced(c, Some(&format!("spacing:{}", d.frame)));
            }
        }
        if let (Some(d), Some(pos)) = (app.drag.clone(), resp.interact_pointer_pos()) {
            let mut delta = (pos - d.start_pointer) / scale;
            // Ctrl held: no smart guides.
            let smart = !ui.input(|i| i.modifiers.command);
            let reach = 5.0 / scale;
            let set = |id: &NodeId, p: &str, v: UDim2| Command::SetProperty { id: id.clone(), property: p.into(), value: Some(Value::UDim2(v)) };
            match d.handle {
                None if d.arranged => {}
                None => {
                    let ((cx, cy), guides) = if smart { d.targets.snap_move(delta.x, delta.y, reach) } else { ((0.0, 0.0), Vec::new()) };
                    let (on_x, on_y) = (guides.iter().any(|g| g.x0 == g.x1 && g.label.is_none()) || cx != 0.0, guides.iter().any(|g| g.y0 == g.y1 && g.label.is_none()) || cy != 0.0);
                    app.guides = guides;
                    let axis = |start: i32, d: f32, c: f32, on: bool| if on { (start as f32 + d + c).round() as i32 } else { edit::snap(start as f32 + d, app.snap) };
                    let mut p = d.start_pos;
                    p.x.offset = axis(p.x.offset, delta.x, cx, on_x);
                    p.y.offset = axis(p.y.offset, delta.y, cy, on_y);
                    let (mx, my) = (p.x.offset - d.start_pos.x.offset, p.y.offset - d.start_pos.y.offset);
                    let mut commands = vec![set(&d.id, "Position", p)];
                    for (o, start) in d.others.iter().filter(|(o, _)| app.doc().is_some_and(|doc| !layout::arranged(doc, o))) {
                        let mut q = *start;
                        q.x.offset += mx;
                        q.y.offset += my;
                        commands.push(set(o, "Position", q));
                    }
                    app.exec_coalesced(Command::Group { label: "Mover".into(), commands }, Some(&format!("move:{}", d.id)));
                }
                Some(h) => {
                    let (hx, hy) = (d.handle_px.0 + delta.x, d.handle_px.1 + delta.y);
                    let (cx, cy, guides) = if smart { d.targets.snap_point(hx, hy, reach) } else { (None, None, Vec::new()) };
                    let (cx, cy) = (cx.filter(|_| h.0 != 0), cy.filter(|_| h.1 != 0));
                    app.guides = guides.into_iter().filter(|g| (g.x0 == g.x1 && cx.is_some()) || (g.y0 == g.y1 && cy.is_some())).collect();
                    delta.x += cx.unwrap_or(0.0);
                    delta.y += cy.unwrap_or(0.0);
                    let grid = if cx.is_some() || cy.is_some() { 1 } else { app.snap };
                    let set = |p: &str, v: UDim2| set(&d.id, p, v);
                    let (p, s) = edit::resize(h, (delta.x, delta.y), d.start_px, d.anchor, d.start_pos, d.start_size, grid);
                    let mut commands = vec![set("Size", s)];
                    if !d.arranged {
                        commands.push(set("Position", p));
                    }
                    app.exec_coalesced(Command::Group { label: "Cambiar tamaño".into(), commands }, Some(&format!("resize:{}", d.id)));
                }
            }
        }
    }
    if resp.drag_stopped() {
        if app.drag.as_ref().is_some_and(|d| d.arranged && d.handle.is_none()) {
            app.toast("Una lista o cuadrícula coloca este objeto; cambia LayoutOrder para moverlo", false);
        }
        if let (Some(start), Some(end)) = (app.marquee.take(), resp.interact_pointer_pos()) {
            let (a, b) = ((start - screen.min) / scale, (end - screen.min) / scale);
            let area = R { x: a.x.min(b.x), y: a.y.min(b.y), w: (a.x - b.x).abs(), h: (a.y - b.y).abs() };
            let mut caught = arrange::marquee(doc, placed, area);
            if ui.input(|i| i.modifiers.shift || i.modifiers.command) {
                let mut all = sel.clone();
                all.extend(caught.into_iter().filter(|c| !sel.contains(c)));
                caught = all;
            }
            app.set_selection(caught);
        }
        app.drag = None;
        app.spacing_drag = None;
        app.guides.clear();
    }
    let node = app.selected.as_ref().and_then(|s| doc.get(s)).cloned();
    resp.context_menu(|ui| match &node {
        Some(n) => {
            if ui.add(egui::Button::new("Añadir disposición automática").shortcut_text("Mayús+A")).on_hover_text("Ordena la selección en fila o columna con UIListLayout, con el espaciado y los márgenes que ya tiene").clicked() {
                ui.close();
                app.add_auto_layout_selected();
            }
            align_menu(app, ui);
            if ui.button("Exportar selección (PNG, SVG o PDF)…").clicked() {
                ui.close();
                app.export_selection_dialog();
            }
            crate::explorer::menu(app, ui, n)
        }
        None => {
            ui.label("Haz clic en un objeto para ver sus acciones");
            crate::settings::advanced_node(app, ui, None, true);
        }
    });
}

/// Align and distribute, for the selection.
pub fn align_menu(app: &mut App, ui: &mut egui::Ui) {
    let n = app.selection().len();
    ui.menu_button(if n > 1 { format!("Alinear {n} objetos") } else { "Alinear con el contenedor".to_string() }, |ui| {
        for (how, keys) in arrange::Align::ALL.into_iter().zip(["Alt+A", "Alt+H", "Alt+D", "Alt+W", "Alt+V", "Alt+S"]) {
            if ui.add(egui::Button::new(how.label()).shortcut_text(keys)).clicked() {
                ui.close();
                app.align_selected(how);
            }
        }
        ui.separator();
        for (h, text, keys) in [(true, "Distribuir en horizontal", "Alt+Mayús+H"), (false, "Distribuir en vertical", "Alt+Mayús+V")] {
            if ui.add_enabled(n >= 3, egui::Button::new(text).shortcut_text(keys)).on_disabled_hover_text("Selecciona tres objetos o más").clicked() {
                ui.close();
                app.distribute_selected(h);
            }
        }
    });
}

fn toolbar(app: &mut App, ui: &mut egui::Ui) {
    egui::Frame::new().fill(theme::HEADER).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            let name = app.open.as_ref().map(|o| o.s.doc.name.clone()).unwrap_or_default();
            theme::icon(ui.painter(), Rect::from_min_size(ui.cursor().min + Vec2::new(0.0, 3.0), Vec2::splat(15.0)), "ScreenGui", theme::ACCENT);
            ui.add_space(20.0);
            ui.label(egui::RichText::new(name).font(theme::bold(12.5)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Presentar").on_hover_text("Prueba el prototipo: clics, teclas y transiciones (Ctrl+Alt+Intro; Esc para volver)").clicked() {
                    app.start_presentation();
                }
                if theme::icon_button(ui, "fit", "Encajar (F)", true).clicked() {
                    app.fit();
                }
                ui.toggle_value(&mut app.all_devices, "Todas las pantallas").on_hover_text("Muestra el diseño en todos los dispositivos a la vez, uno al lado del otro; haz clic en uno para editar en él");
                crate::ribbon::snap_combo(app, ui);
                crate::ribbon::device_combo(app, ui, "canvas-device");
                state_combo(app, ui);
            });
        });
    });
}

fn state_combo(app: &mut App, ui: &mut egui::Ui) {
    let names: Vec<String> = app.doc().map(|d| d.design.scenarios.iter().map(|s| s.name.clone()).collect()).unwrap_or_default();
    if names.is_empty() && !app.long_text {
        return;
    }
    let base = if app.long_text { "Texto largo" } else { "Diseño base" };
    egui::ComboBox::from_id_salt("state").width(120.0).selected_text(app.scenario.as_deref().unwrap_or(base)).show_ui(ui, |ui| {
        ui.selectable_value(&mut app.scenario, None, "Diseño base");
        for n in names {
            ui.selectable_value(&mut app.scenario, Some(n.clone()), n);
        }
        ui.checkbox(&mut app.long_text, "Texto largo");
    });
}

/// Screen rectangles of an image and the texture area each one shows, for
/// atlas regions (ImageRect) and nine-slice.
pub fn image_quads(n: &creativity_document::Node, rect: Rect, tex: Vec2, scale: f32) -> Vec<(Rect, Rect)> {
    let v = |p: &str| n.get(p).and_then(Value::as_vector2).map_or(Vec2::ZERO, |v| Vec2::new(v.x, v.y));
    // Both zero shows the whole picture, as in Roblox.
    let (o, s) = (v("ImageRectOffset"), v("ImageRectSize"));
    let (o, s) = if s.x > 0.0 && s.y > 0.0 { (o, s) } else { (Vec2::ZERO, tex) };
    let uv = |a: Vec2, b: Vec2| Rect::from_min_max(((o + a) / tex).to_pos2(), ((o + b) / tex).to_pos2());
    let kind = match n.get("ScaleType") {
        Some(Value::Enum { item, .. }) => item.as_str(),
        _ => "Stretch",
    };
    match (kind, n.get("SliceCenter").and_then(Value::as_rect)) {
        ("Fit", _) => vec![(fit_rect(rect, s), uv(Vec2::ZERO, s))],
        ("Slice", Some(c)) => {
            let k = num(n, "SliceScale", 1.0) * scale;
            // Source cuts, and how big the borders end up: they shrink to fit.
            let axis = |lo: f32, hi: f32, size: f32, min: f32, max: f32| {
                let (lo, hi) = (lo.clamp(0.0, size), hi.clamp(lo.clamp(0.0, size), size));
                let (a, b) = (lo * k, (size - hi) * k);
                let f = ((max - min) / (a + b).max(1e-3)).min(1.0);
                ([0.0, lo, hi, size], [min, min + a * f, max - b * f, max])
            };
            let (sx, dx) = axis(c.min.x, c.max.x, s.x, rect.left(), rect.right());
            let (sy, dy) = axis(c.min.y, c.max.y, s.y, rect.top(), rect.bottom());
            let mut out = Vec::new();
            for j in 0..3 {
                for i in 0..3 {
                    let r = Rect::from_min_max(Pos2::new(dx[i], dy[j]), Pos2::new(dx[i + 1], dy[j + 1]));
                    if r.width() > 0.0 && r.height() > 0.0 {
                        out.push((r, uv(Vec2::new(sx[i], sy[j]), Vec2::new(sx[i + 1], sy[j + 1]))));
                    }
                }
            }
            out
        }
        _ => vec![(rect, uv(Vec2::ZERO, s))],
    }
}

fn fit_rect(r: Rect, img: Vec2) -> Rect {
    if img.x <= 0.0 || img.y <= 0.0 {
        return r;
    }
    let s = (r.width() / img.x).min(r.height() / img.y);
    Rect::from_center_size(r.center(), img * s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use creativity_document::Node;

    #[test]
    fn images_show_their_region_and_slices() {
        let v = |x: f32, y: f32| Value::Vector2(Vector2 { x, y });
        let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(200.0, 100.0));
        let n = Node::new("ImageLabel", "i").prop("ImageRectOffset", v(64.0, 0.0)).prop("ImageRectSize", v(32.0, 32.0));
        let q = image_quads(&n, r, Vec2::new(128.0, 64.0), 1.0);
        assert_eq!(q, [(r, Rect::from_min_max(Pos2::new(0.5, 0.0), Pos2::new(0.75, 0.5)))]);
        let n = n.prop("ScaleType", Value::enum_item("ScaleType", "Slice")).prop("SliceCenter", Value::Rect(creativity_core::Rect { min: Vector2 { x: 8.0, y: 8.0 }, max: Vector2 { x: 24.0, y: 24.0 } }));
        let q = image_quads(&n, r, Vec2::new(128.0, 64.0), 1.0);
        assert_eq!(q.len(), 9);
        // Corners keep their size; the middle stretches.
        assert_eq!(q[0].0.size(), Vec2::splat(8.0));
        assert_eq!(q[4].0, Rect::from_min_max(Pos2::new(8.0, 8.0), Pos2::new(192.0, 92.0)));
        // Too small for its borders: they shrink instead of crossing.
        let q = image_quads(&n, Rect::from_min_size(Pos2::ZERO, Vec2::new(8.0, 8.0)), Vec2::new(128.0, 64.0), 1.0);
        assert!(q.iter().all(|(r, _)| r.width() <= 4.001 && r.height() <= 4.001));
    }
}
