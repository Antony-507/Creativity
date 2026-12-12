//! Canvas of a graphic document: artboards, tools and direct manipulation.

use crate::app::App;
use crate::edit::{Handle, HANDLES};
use crate::graphic::{movable, pen_path, Graphic};
use crate::theme;
use creativity_commands::Command;
use creativity_core::{NodeId, Value};
use creativity_document::{Design, Document};
use creativity_graphics::kurbo::{Affine, BezPath, PathEl, Point, Rect as KRect, Shape, Vec2 as KVec};
use creativity_graphics::{geom, ops, render, schema};
use egui::{Color32, Key as K, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Select,
    Nodes,
    Rect,
    Ellipse,
    Polygon,
    Pen,
    Text,
    Brush,
    Eraser,
    Marquee,
    Lasso,
    Crop,
}

/// Tool, icon, label, key.
pub const TOOLS: &[(Tool, &str, &str, K)] = &[
    (Tool::Select, "select", "Seleccionar", K::V),
    (Tool::Nodes, "nodes", "Puntos", K::N),
    (Tool::Rect, "Rectangle", "Rectángulo", K::R),
    (Tool::Ellipse, "Ellipse", "Elipse", K::O),
    (Tool::Polygon, "Polygon", "Polígono", K::G),
    (Tool::Pen, "Path", "Pluma", K::P),
    (Tool::Text, "Text", "Texto", K::T),
    (Tool::Brush, "Paint", "Pincel", K::B),
    (Tool::Eraser, "eraser", "Goma", K::E),
    (Tool::Marquee, "marquee", "Marco", K::M),
    (Tool::Lasso, "lasso", "Lazo", K::L),
    (Tool::Crop, "crop", "Recortar", K::C),
];

/// What a press is doing. Documents are kept as they were when it began, so
/// each step is computed from there.
pub enum Drag {
    Move { from: Point, start: Box<Document>, ids: Vec<NodeId>, board: NodeId, click: Option<NodeId>, moved: bool, lines: Vec<(Point, Point)> },
    Resize { id: NodeId, handle: Handle, from: Point, start: Box<Document>, crop: bool },
    Rotate { id: NodeId, center: Point, from: f64, start: f64 },
    Node { id: NodeId, h: ops::Handle, path: BezPath, start: Box<Document>, moved: bool },
    Band { from: Point, to: Point },
    Shape { board: NodeId, from: Point, to: Point },
    Stroke { board: NodeId, points: Vec<Point> },
    Area { board: NodeId, points: Vec<Point> },
    Board { id: NodeId, from: Point, start: KVec },
    Slice { id: NodeId, which: (bool, bool) },
    /// An adjustment's zone: its start (which carries the end along) or its end.
    Zone { id: NodeId, end: bool },
    Pen,
}

/// An adjustment's zone handles on screen (start, end) and its layer-to-canvas
/// transform, when it acts on a zone and is not locked.
fn zone_points(view: View, doc: &Document, id: &NodeId) -> Option<(Pos2, Pos2, Affine)> {
    let n = doc.get(id).filter(|n| n.class == "Adjust" && schema::get(n, "Area") != "All" && !n.meta.locked)?;
    let b = geom::artboard_of(doc, id)?;
    let tf = Affine::translate(geom::artboard_rect(&doc.nodes[&b]).origin().to_vec2()) * geom::to_artboard(doc, id);
    let (a, z) = (geom::v(schema::vec2(n, "AreaFrom")).to_point(), geom::v(schema::vec2(n, "AreaTo")).to_point());
    Some((view.to_screen(tf * a), view.to_screen(tf * z), tf))
}

/// What the cached picture shows.
#[derive(Clone, PartialEq)]
pub struct Key {
    rev: u64,
    tokens: Design,
    state: Option<String>,
    view: [f64; 3],
    size: [u32; 2],
}

/// Canvas points to screen.
#[derive(Clone, Copy)]
struct View {
    area: Rect,
    center: Point,
    zoom: f64,
}

impl View {
    fn to_screen(self, p: Point) -> Pos2 {
        let d = (p - self.center) * self.zoom;
        self.area.center() + Vec2::new(d.x as f32, d.y as f32)
    }
    fn to_canvas(self, p: Pos2) -> Point {
        let d = p - self.area.center();
        self.center + KVec::new(d.x as f64, d.y as f64) / self.zoom
    }
    fn rect(self, r: KRect) -> Rect {
        Rect::from_two_pos(self.to_screen(r.origin()), self.to_screen(Point::new(r.x1, r.y1)))
    }
    fn line(self, p: &egui::Painter, path: &BezPath, st: Stroke) {
        let mut pts: Vec<Pos2> = Vec::new();
        let flush = |pts: &mut Vec<Pos2>| {
            if pts.len() > 1 {
                p.line(std::mem::take(pts), st);
            }
            pts.clear();
        };
        creativity_graphics::kurbo::flatten(path, 0.3 / self.zoom, |el| match el {
            PathEl::MoveTo(a) => {
                flush(&mut pts);
                pts.push(self.to_screen(a));
            }
            PathEl::LineTo(a) => pts.push(self.to_screen(a)),
            PathEl::ClosePath => {
                if let Some(f) = pts.first().copied() {
                    pts.push(f);
                }
            }
            _ => {}
        });
        flush(&mut pts);
    }
}

/// Screen points of the handles of a layer, and of its rotation grip.
fn handle_points(view: View, doc: &Document, id: &NodeId) -> Option<(Vec<(Handle, Pos2)>, Pos2)> {
    let n = doc.get(id)?;
    let board = geom::artboard_of(doc, id)?;
    let tf = Affine::translate(geom::artboard_rect(&doc.nodes[&board]).origin().to_vec2()) * geom::to_artboard(doc, id);
    let b = geom::local_box(doc, n);
    let at = |h: (f64, f64)| view.to_screen(tf * Point::new(b.center().x + b.width() / 2.0 * h.0, b.center().y + b.height() / 2.0 * h.1));
    let (tl, tr, bl) = (at((-1.0, -1.0)), at((1.0, -1.0)), at((-1.0, 1.0)));
    let (w, h) = ((tr - tl).length(), (bl - tl).length());
    let hs = HANDLES.into_iter().filter(|x| (x.0 != 0 || w > 34.0) && (x.1 != 0 || h > 34.0)).map(|x| (x, at((x.0 as f64, x.1 as f64)))).collect();
    let up = at((0.0, -1.0)) - at((0.0, 0.0));
    let up = if up.length() > 0.5 { up.normalized() } else { Vec2::new(0.0, -1.0) };
    Some((hs, at((0.0, -1.0)) + up * 22.0))
}

fn checker(ctx: &egui::Context) -> egui::TextureHandle {
    let id = egui::Id::unique("checker");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t;
    }
    let (a, b) = (Color32::from_gray(74), Color32::from_gray(60));
    let img = egui::ColorImage::new([2, 2], vec![a, b, b, a]);
    let t = ctx.load_texture("checker", img, egui::TextureOptions { wrap_mode: egui::TextureWrapMode::Repeat, ..egui::TextureOptions::NEAREST });
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

pub fn texture(ctx: &egui::Context, name: &str, img: &image::RgbaImage) -> egui::TextureHandle {
    let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
    ctx.load_texture(name, ci, egui::TextureOptions::LINEAR)
}

fn fit(g: &mut Graphic, area: Rect) {
    let all = g.boards().iter().map(|b| geom::artboard_rect(&g.s.doc.nodes[b])).reduce(|a, b| a.union(b));
    let Some(r) = all.filter(|r| r.width() > 0.0 && r.height() > 0.0) else {
        return;
    };
    g.center = r.center();
    g.zoom = ((area.width() - 80.0) / r.width() as f32).min((area.height() - 110.0) / r.height() as f32).clamp(0.02, 8.0);
}

pub fn canvas(app: &mut App, ui: &mut egui::Ui) {
    let tokens = app.tokens();
    let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
    let area = resp.rect;
    let ctx = ui.ctx().clone();
    let painter = painter.with_clip_rect(area);
    painter.rect_filled(area, 0.0, Color32::from_rgb(30, 30, 30));
    let images = app.images.clone();
    let brush = app.brush.clone();
    let Some(g) = app.g_mut() else { return };
    g.canvas = area;

    // View.
    if std::mem::take(&mut g.fit) {
        fit(g, area);
    }
    if resp.hovered() {
        let (scroll, pinch, ptr) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta(), i.pointer.hover_pos()));
        let f = pinch * (scroll * 0.0025).exp();
        if let (true, Some(ptr)) = (f != 1.0, ptr) {
            let v = View { area, center: g.center, zoom: g.zoom as f64 };
            let at = v.to_canvas(ptr);
            g.zoom = (g.zoom * f).clamp(0.02, 64.0);
            let now = View { zoom: g.zoom as f64, ..v }.to_canvas(ptr);
            g.center += at - now;
        }
    }
    let panning = resp.dragged_by(PointerButton::Middle) || (resp.dragged_by(PointerButton::Primary) && ui.input(|i| i.key_down(K::Space)));
    if panning {
        let d = resp.drag_delta() / g.zoom;
        g.center -= KVec::new(d.x as f64, d.y as f64);
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    let view = View { area, center: g.center, zoom: g.zoom as f64 };
    let doc = g.view(&tokens);
    let boards = g.boards();

    // Artboards, drawn by the same renderer as the outputs.
    let ck = checker(&ctx);
    for b in &boards {
        let r = view.rect(geom::artboard_rect(&doc.nodes[b]));
        let mut m = egui::Mesh::with_texture(ck.id());
        m.add_rect_with_uv(r, Rect::from_min_size(Pos2::ZERO, r.size() / 18.0), Color32::WHITE);
        painter.add(egui::Shape::mesh(m));
    }
    let draft = g.slow && ui.input(|i| i.pointer.any_down() || i.smooth_scroll_delta().y != 0.0);
    let ppp = ctx.pixels_per_point() * if draft { 0.5 } else { 1.0 };
    let px = [(area.width() * ppp).round().max(1.0) as u32, (area.height() * ppp).round().max(1.0) as u32];
    let key =
        Key { rev: g.s.doc.revision, tokens: Design { tokens: tokens.tokens.clone(), mode: tokens.mode.clone(), ..Default::default() }, state: g.state.clone(), view: [view.center.x, view.center.y, view.zoom], size: px };
    if !g.cache.as_ref().is_some_and(|(k, _)| *k == key) {
        let k = view.zoom * ppp as f64;
        let tf = Affine::translate((px[0] as f64 / 2.0, px[1] as f64 / 2.0)) * Affine::scale(k) * Affine::translate(-view.center.to_vec2());
        let t = std::time::Instant::now();
        let img = render::view_image(&doc, &boards, tf, px[0], px[1], &render::Source { project: Some(&g.s.project), images: &images });
        if !draft {
            g.slow = t.elapsed().as_millis() > 20;
        }
        match &mut g.cache {
            Some((k, t)) if k.size == px => {
                t.set(egui::ColorImage::from_rgba_unmultiplied([px[0] as usize, px[1] as usize], img.as_raw()), egui::TextureOptions::LINEAR);
                *k = key;
            }
            _ => g.cache = Some((key, texture(&ctx, "graphic", &img))),
        }
    }
    if let Some((_, t)) = &g.cache {
        painter.image(t.id(), area, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    }
    for b in &boards {
        let n = &doc.nodes[b];
        let r = view.rect(geom::artboard_rect(n));
        let on = g.sel.contains(b);
        painter.rect_stroke(r, 0.0, Stroke::new(1.0, if on { theme::ACCENT } else { Color32::from_gray(95) }), StrokeKind::Outside);
        let s = schema::vec2(n, "Size");
        painter.text(label_rect(r).left_center(), egui::Align2::LEFT_CENTER, format!("{}   {} × {}", n.name, s.x, s.y), egui::FontId::proportional(11.5), if on { theme::ACCENT } else { theme::MUTED });
        slice_lines(&doc, b, view).into_iter().for_each(|(a, z, _)| {
            painter.extend(egui::Shape::dashed_line(&[a, z], Stroke::new(1.2, theme::OK), 6.0, 4.0));
        });
    }

    overlay(&painter, g, &doc, view, &brush);
    let hint = match g.tool {
        Tool::Pen if g.pen.is_empty() => "Haz clic para poner puntos; arrastra para curvar",
        Tool::Pen => "Clic en el primer punto para cerrar. Intro termina, Retroceso quita el último",
        Tool::Nodes if g.sel.len() != 1 || doc.get(&g.sel[0]).is_none_or(|n| n.class != "Path") => "Selecciona un trazado. Las demás formas se convierten con «Trazado»",
        Tool::Nodes => "Arrastra los puntos. Doble clic en el contorno añade uno; en un punto, lo curva o lo endereza. Supr lo quita",
        Tool::Crop if g.sel.len() != 1 || doc.get(&g.sel[0]).is_none_or(|n| n.class != "Image") => "Selecciona una imagen para recortarla",
        Tool::Marquee | Tool::Lasso if g.area.is_some() => "El pincel y la goma solo pintan dentro. Esc quita el área",
        Tool::Marquee | Tool::Lasso => "Arrastra para marcar un área",
        _ if boards.is_empty() => "Crea una mesa de trabajo para empezar",
        _ => "",
    };
    if !hint.is_empty() {
        let gal = painter.layout_no_wrap(hint.into(), egui::FontId::proportional(12.0), theme::TEXT);
        let at = Pos2::new(area.center().x - gal.size().x / 2.0, area.bottom() - 30.0);
        painter.rect_filled(Rect::from_min_size(at, gal.size()).expand2(Vec2::new(10.0, 5.0)), 4.0, Color32::from_black_alpha(200));
        painter.galley(at, gal, theme::TEXT);
    }
    if !panning {
        interact(app, ui, &resp, view, &doc);
    }
    app.view_scale = app.g().map_or(1.0, |g| g.zoom);
    resp.context_menu(|ui| crate::gpanel::menu_with_advanced(app, ui));
}

fn label_rect(r: Rect) -> Rect {
    Rect::from_min_size(Pos2::new(r.left(), r.top() - 20.0), Vec2::new(r.width().max(60.0), 18.0))
}

/// Nine-slice guides: ends on screen, and which edge (max, vertical).
fn slice_lines(doc: &Document, b: &NodeId, view: View) -> Vec<(Pos2, Pos2, (bool, bool))> {
    let n = &doc.nodes[b];
    let (a, z) = (schema::vec2(n, "SliceMin"), schema::vec2(n, "SliceMax"));
    if z.x <= a.x || z.y <= a.y {
        return Vec::new();
    }
    let r = geom::artboard_rect(n);
    let s = view.rect(r);
    let at = |x: f32, y: f32| view.to_screen(r.origin() + KVec::new(x as f64, y as f64));
    let v = |x: f32, max| (Pos2::new(at(x, 0.0).x, s.top()), Pos2::new(at(x, 0.0).x, s.bottom()), (max, true));
    let h = |y: f32, max| (Pos2::new(s.left(), at(0.0, y).y), Pos2::new(s.right(), at(0.0, y).y), (max, false));
    vec![v(a.x, false), v(z.x, true), h(a.y, false), h(z.y, true)]
}

fn overlay(p: &egui::Painter, g: &Graphic, doc: &Document, view: View, brush: &crate::graphic::Brush) {
    let st = Stroke::new(1.5, theme::ACCENT);
    let origin = |b: &NodeId| doc.get(b).map_or(KVec::ZERO, |n| geom::artboard_rect(n).origin().to_vec2());
    let placed = |b: &NodeId, path: &BezPath| Affine::translate(origin(b)) * path;
    for id in &g.sel {
        let Some(n) = doc.get(id).filter(|n| schema::is_layer(&n.class) && n.class != "Adjust") else {
            continue;
        };
        let Some(b) = geom::artboard_of(doc, id) else {
            continue;
        };
        let tf = Affine::translate(origin(&b)) * geom::to_artboard(doc, id);
        view.line(p, &(tf * geom::local_box(doc, n).to_path(0.1)), st);
        if g.tool == Tool::Nodes && n.class == "Path" {
            let o = tf * geom::outline(doc, n);
            view.line(p, &o, Stroke::new(1.0, Color32::WHITE));
            let mut prev = Point::ORIGIN;
            for h in ops::handles(&o) {
                let at = view.to_screen(h.at);
                if h.anchor {
                    let on = g.point == Some(h.el);
                    p.rect(Rect::from_center_size(at, Vec2::splat(8.0)), 1.0, if on { theme::ACCENT } else { Color32::WHITE }, Stroke::new(1.0, theme::SELECT), StrokeKind::Inside);
                    prev = h.at;
                } else {
                    // Second control points belong to the next anchor.
                    let owner = if h.k == 0 { prev } else { o.elements()[h.el].end_point().unwrap_or(prev) };
                    p.line_segment([view.to_screen(owner), at], Stroke::new(1.0, Color32::from_white_alpha(140)));
                    p.circle(at, 4.0, theme::ACCENT, Stroke::new(1.0, Color32::WHITE));
                }
            }
        }
    }
    if let (Tool::Select | Tool::Crop, [id]) = (g.tool, &g.sel[..]) {
        if let Some(n) = doc.get(id).filter(|n| schema::is_layer(&n.class) && n.class != "Adjust" && !n.meta.locked) {
            if let Some((hs, rot)) = handle_points(view, doc, id) {
                if g.tool == Tool::Select {
                    if let Some((_, top)) = hs.iter().find(|h| h.0 == (0, -1)) {
                        p.line_segment([*top, rot], Stroke::new(1.0, theme::ACCENT));
                    }
                    p.circle(rot, 5.0, Color32::WHITE, Stroke::new(1.0, theme::SELECT));
                }
                let fill = if g.tool == Tool::Crop && n.class == "Image" { theme::WARN } else { Color32::WHITE };
                for (_, at) in hs {
                    p.rect(Rect::from_center_size(at, Vec2::splat(8.0)), 1.0, fill, Stroke::new(1.0, theme::SELECT), StrokeKind::Inside);
                }
            }
        }
    }
    if let ([id], Tool::Select) = (&g.sel[..], g.tool) {
        if let Some((a, z, _)) = zone_points(view, doc, id) {
            let n = &doc.nodes[id];
            let line = Stroke::new(1.5, Color32::WHITE);
            if schema::get(n, "Area") == "Radial" {
                let r = a.distance(z);
                p.circle_stroke(a, r, line);
                let inner = r * (1.0 - schema::num(n, "AreaFeather") as f32);
                if inner > 1.0 && inner < r - 1.0 {
                    p.circle_stroke(a, inner, Stroke::new(1.0, Color32::from_white_alpha(150)));
                }
            } else {
                // Full at the start line, nothing at the end line.
                let d = (z - a).normalized();
                let side = Vec2::new(-d.y, d.x) * 60.0;
                p.line_segment([a, z], Stroke::new(1.0, Color32::from_white_alpha(150)));
                p.line_segment([a - side, a + side], line);
                p.line_segment([z - side, z + side], Stroke::new(1.0, Color32::from_white_alpha(150)));
            }
            p.circle(a, 6.0, theme::ACCENT, Stroke::new(1.5, Color32::WHITE));
            p.circle(z, 5.0, Color32::WHITE, Stroke::new(1.0, theme::SELECT));
        }
    }
    if let Some((b, a)) = &g.area {
        view.line(p, &placed(b, a), Stroke::new(1.0, Color32::BLACK));
        let pts = flat(&placed(b, a), view);
        p.extend(egui::Shape::dashed_line(&pts, Stroke::new(1.0, Color32::WHITE), 5.0, 5.0));
    }
    if let Some(b) = g.pen_board.as_ref().filter(|_| !g.pen.is_empty()) {
        view.line(p, &placed(b, &pen_path(&g.pen, false)), st);
        for (i, (a, h)) in g.pen.iter().enumerate() {
            let at = view.to_screen(*a + origin(b));
            if *h != KVec::ZERO && i + 1 == g.pen.len() {
                let (x, y) = (view.to_screen(*a + *h + origin(b)), view.to_screen(*a - *h + origin(b)));
                p.line_segment([x, y], Stroke::new(1.0, Color32::from_white_alpha(160)));
            }
            p.rect(Rect::from_center_size(at, Vec2::splat(7.0)), 1.0, if i == 0 { theme::OK } else { Color32::WHITE }, Stroke::new(1.0, theme::SELECT), StrokeKind::Inside);
        }
    }
    let color = |erase: bool| {
        let [r, gr, b] = brush.color.to_rgb8();
        if erase {
            Color32::from_rgba_unmultiplied(255, 255, 255, 90)
        } else {
            Color32::from_rgba_unmultiplied(r, gr, b, ((1.0 - brush.transparency) * 255.0) as u8)
        }
    };
    match &g.drag {
        Some(Drag::Move { lines, board, moved: true, .. }) => {
            for (a, z) in lines {
                p.line_segment([view.to_screen(*a + origin(board)), view.to_screen(*z + origin(board))], Stroke::new(1.0, Color32::from_rgb(255, 80, 170)));
            }
        }
        Some(Drag::Band { from, to }) => {
            let r = view.rect(KRect::from_points(*from, *to));
            p.rect(r, 0.0, Color32::from_rgba_unmultiplied(53, 181, 255, 24), Stroke::new(1.0, theme::ACCENT), StrokeKind::Inside);
        }
        Some(Drag::Shape { board, from, to }) => {
            let r = view.rect(KRect::from_points(*from, *to) + origin(board));
            p.rect(r, 0.0, color(false).gamma_multiply(0.5), st, StrokeKind::Inside);
            p.text(r.right_bottom() + Vec2::new(6.0, 6.0), egui::Align2::LEFT_TOP, format!("{:.0} × {:.0}", (to.x - from.x).abs(), (to.y - from.y).abs()), egui::FontId::proportional(11.0), Color32::WHITE);
        }
        Some(Drag::Stroke { board, points }) => {
            let path = placed(board, &ops::freehand(points));
            let w = (brush.size * view.zoom) as f32;
            let c = color(g.tool == Tool::Eraser);
            view.line(p, &path, Stroke::new(w, c));
            for at in [points.first(), points.last()].into_iter().flatten() {
                p.circle_filled(view.to_screen(*at + origin(board)), w / 2.0, c);
            }
        }
        Some(Drag::Area { board, points }) => view.line(p, &placed(board, &area_path(g.tool, points)), Stroke::new(1.0, Color32::WHITE)),
        _ => {}
    }
}

fn flat(path: &BezPath, view: View) -> Vec<Pos2> {
    let mut out = Vec::new();
    creativity_graphics::kurbo::flatten(path, 0.5 / view.zoom, |e| match e {
        PathEl::MoveTo(a) | PathEl::LineTo(a) => out.push(view.to_screen(a)),
        _ => {
            if let Some(f) = out.first().copied() {
                out.push(f);
            }
        }
    });
    out
}

fn area_path(tool: Tool, points: &[Point]) -> BezPath {
    let (Some(a), Some(z)) = (points.first(), points.last()) else {
        return BezPath::new();
    };
    if tool == Tool::Marquee {
        return KRect::from_points(*a, *z).to_path(0.1);
    }
    let mut p = BezPath::new();
    p.move_to(*a);
    points[1..].iter().for_each(|q| p.line_to(*q));
    p.close_path();
    p
}

/// Corner of a shape being drawn: Shift keeps it square, Alt grows it from
/// the center.
fn shape_rect(from: Point, to: Point, square: bool, center: bool) -> KRect {
    let mut d = to - from;
    if square {
        let m = d.x.abs().max(d.y.abs());
        d = KVec::new(m * d.x.signum(), m * d.y.signum());
    }
    KRect::from_points(if center { from - d } else { from }, from + d)
}

fn interact(app: &mut App, ui: &mut egui::Ui, resp: &egui::Response, view: View, doc: &Document) {
    let ctx = ui.ctx().clone();
    let snap = app.snap as f64;
    let (pressed, down, released, ptr, mods, double) =
        ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.primary_released(), i.pointer.interact_pos(), i.modifiers, i.pointer.button_double_clicked(PointerButton::Primary)));
    let Some(pos) = ptr else { return };
    let at = view.to_canvas(pos);
    let brush = app.brush.clone();
    let Some(g) = app.g_mut() else { return };
    let boards = g.boards();
    let board_at = |p: Point| boards.iter().rev().find(|b| geom::artboard_rect(&doc.nodes[*b]).contains(p)).cloned();
    let local = |b: &NodeId, p: Point| p - geom::artboard_rect(&doc.nodes[b]).origin().to_vec2();
    let slack = 4.0 / view.zoom;
    let hit = |p: Point, deep: bool| board_at(p).and_then(|b| geom::hit(doc, &b, local(&b, p), slack, deep));

    // Cursor.
    let over = resp.contains_pointer();
    if over {
        use egui::CursorIcon as C;
        match g.tool {
            Tool::Select => {
                if let [id] = &g.sel[..] {
                    if let Some((hs, rot)) = handle_points(view, doc, id) {
                        if rot.distance(pos) < 9.0 {
                            ctx.set_cursor_icon(C::Grab);
                        } else if hs.iter().any(|h| h.1.distance(pos) < 8.0) {
                            ctx.set_cursor_icon(C::Crosshair);
                        }
                    }
                }
            }
            Tool::Brush | Tool::Eraser => {
                let r = (brush.size * view.zoom / 2.0) as f32;
                ui.painter().circle_stroke(pos, r.max(1.5), Stroke::new(1.0, Color32::WHITE));
                ui.painter().circle_stroke(pos, r.max(1.5) + 1.0, Stroke::new(1.0, Color32::BLACK));
                ctx.set_cursor_icon(C::None);
            }
            Tool::Text => ctx.set_cursor_icon(C::Text),
            Tool::Nodes => {}
            _ => ctx.set_cursor_icon(C::Crosshair),
        }
    }

    if pressed && over && !ui.input(|i| i.key_down(K::Space)) {
        ctx.memory_mut(|m| {
            if let Some(f) = m.focused() {
                m.surrender_focus(f);
            }
        });
        press(app, pos, at, view, doc, mods, double, &hit, &board_at, &local);
        return;
    }

    if down && app.g().is_some_and(|g| g.drag.is_some()) {
        drag_to(app, at, view, doc, mods, snap, &local);
    }
    if released {
        release(app, at, view, doc, mods, &local);
    }
}

#[allow(clippy::too_many_arguments)]
fn press(
    app: &mut App,
    pos: Pos2,
    at: Point,
    view: View,
    doc: &Document,
    mods: egui::Modifiers,
    double: bool,
    hit: &dyn Fn(Point, bool) -> Option<NodeId>,
    board_at: &dyn Fn(Point) -> Option<NodeId>,
    local: &dyn Fn(&NodeId, Point) -> Point,
) {
    let Some(g) = app.g_mut() else { return };
    let tool = g.tool;
    let boxed = || Box::new(doc.clone());
    match tool {
        Tool::Select | Tool::Crop => {
            if let ([id], Tool::Select) = (&g.sel[..], tool) {
                if let Some((a, z, _)) = zone_points(view, doc, id) {
                    let (da, dz) = (a.distance(pos), z.distance(pos));
                    if da.min(dz) < 9.0 {
                        g.drag = Some(Drag::Zone { id: id.clone(), end: dz < da });
                        return;
                    }
                }
            }
            if let [id] = &g.sel[..] {
                let id = id.clone();
                let n = doc.get(&id);
                let editable = n.is_some_and(|n| schema::is_layer(&n.class) && n.class != "Adjust" && !n.meta.locked);
                let cropping = tool == Tool::Crop && n.is_some_and(|n| n.class == "Image");
                if let Some((hs, rot)) = handle_points(view, doc, &id).filter(|_| editable) {
                    if let Some((h, _)) = hs.iter().find(|h| h.1.distance(pos) < 8.0) {
                        if tool == Tool::Select || cropping {
                            g.drag = Some(Drag::Resize { id, handle: *h, from: at, start: boxed(), crop: cropping });
                            return;
                        }
                    }
                    if tool == Tool::Select && rot.distance(pos) < 9.0 {
                        let n = &doc.nodes[&id];
                        let b = geom::artboard_of(doc, &id).expect("layers are on artboards");
                        let o = geom::artboard_rect(&doc.nodes[&b]).origin().to_vec2();
                        let center = geom::to_artboard(doc, &id) * geom::local_box(doc, n).center() + o;
                        g.drag = Some(Drag::Rotate { id, center, from: (at - center).atan2(), start: schema::num(n, "Rotation") });
                        return;
                    }
                }
            }
            for b in &g.sel {
                if doc.get(b).is_some_and(|n| n.class == "Artboard") {
                    let near = slice_lines(doc, b, view).into_iter().find(|(a, z, w)| if w.1 { (a.x - pos.x).abs() < 5.0 && pos.y > a.y && pos.y < z.y } else { (a.y - pos.y).abs() < 5.0 && pos.x > a.x && pos.x < z.x });
                    if let Some((_, _, which)) = near {
                        g.drag = Some(Drag::Slice { id: b.clone(), which });
                        return;
                    }
                }
            }
            for b in doc.roots.iter().rev().filter(|r| doc.nodes[*r].class == "Artboard") {
                let r = geom::artboard_rect(&doc.nodes[b]);
                if label_rect(view.rect(r)).contains(pos) {
                    g.sel = vec![b.clone()];
                    g.drag = Some(Drag::Board { id: b.clone(), from: at, start: r.origin().to_vec2() });
                    return;
                }
            }
            // Inside a selected group, presses reach its children once it was
            // entered with a double click.
            let entered = g.sel.first().and_then(|s| doc.get(s)).and_then(|n| n.parent.as_ref()).is_some_and(|p| matches!(doc.nodes[p].class.as_str(), "Group" | "Boolean"));
            if double {
                if let Some(id) = hit(at, true) {
                    let class = doc.nodes[&id].class.clone();
                    let same = g.sel == [id.clone()];
                    g.sel = vec![id];
                    g.drag = None;
                    if same && class == "Text" {
                        app.focus_text = true;
                    } else if same && class == "Path" {
                        g.tool = Tool::Nodes;
                    } else if same && class == "Image" {
                        g.tool = Tool::Crop;
                    }
                    return;
                }
            }
            match hit(at, entered || mods.command) {
                Some(id) => {
                    let mut click = None;
                    if mods.shift {
                        if g.sel.contains(&id) {
                            g.sel.retain(|s| s != &id);
                        } else {
                            g.sel.push(id.clone());
                        }
                    } else if g.sel.contains(&id) {
                        click = Some(id.clone());
                    } else {
                        g.sel = vec![id.clone()];
                    }
                    app.reveal = true;
                    let Some(g) = app.g_mut() else { return };
                    let Some(board) = geom::artboard_of(doc, &id) else {
                        return;
                    };
                    let ids = movable(doc, &g.sel);
                    g.drag = Some(Drag::Move { from: at, start: boxed(), ids, board, click, moved: false, lines: Vec::new() });
                }
                None => {
                    if !mods.shift {
                        g.sel.clear();
                    }
                    g.drag = Some(Drag::Band { from: at, to: at });
                }
            }
        }
        Tool::Nodes => {
            if let [id] = &g.sel[..] {
                let id = id.clone();
                if let (Some(n), Some(b)) = (doc.get(&id).filter(|n| n.class == "Path"), geom::artboard_of(doc, &id)) {
                    let tf = Affine::translate(geom::artboard_rect(&doc.nodes[&b]).origin().to_vec2()) * geom::to_artboard(doc, &id);
                    let path = geom::outline(doc, n);
                    let hs = ops::handles(&path);
                    let near = |anchor: bool| hs.iter().find(|h| h.anchor == anchor && view.to_screen(tf * h.at).distance(pos) < 8.0).copied();
                    if double {
                        let res = match near(true) {
                            Some(h) => ops::toggle_smooth(&path, h.el),
                            None => ops::insert_point(&path, tf.inverse() * at),
                        };
                        if let Ok(p) = res {
                            app.g_op(|d, sel| Ok((sel.to_vec(), ops::set_path(d, &id, &p)?)));
                        }
                        return;
                    }
                    if let Some(h) = near(true).or_else(|| near(false)) {
                        g.point = h.anchor.then_some(h.el);
                        g.drag = Some(Drag::Node { id, h, path, start: boxed(), moved: false });
                        return;
                    }
                }
            }
            g.point = None;
            // Keep the path when the click is on its outline: it may be the
            // first half of a double click.
            match hit(at, true) {
                Some(id) => g.sel = vec![id],
                None => g.sel.clear(),
            }
        }
        Tool::Rect | Tool::Ellipse | Tool::Polygon => {
            if let Some(board) = board_at(at) {
                let p = local(&board, at);
                g.drag = Some(Drag::Shape { board, from: p, to: p });
            }
        }
        Tool::Pen => {
            let board = g.pen_board.clone().filter(|_| !g.pen.is_empty()).or_else(|| board_at(at));
            let Some(board) = board else { return };
            let p = local(&board, at);
            if g.pen.len() > 1 && (p - g.pen[0].0).hypot() * view.zoom < 9.0 {
                app.finish_pen(true);
                return;
            }
            g.pen_board = Some(board);
            g.pen.push((p, KVec::ZERO));
            g.drag = Some(Drag::Pen);
        }
        Tool::Text => {
            let Some(board) = board_at(at) else { return };
            let p = local(&board, at);
            let n = app.new_layer("Text");
            app.g_op(|d, sel| {
                let parent = sel.first().filter(|s| geom::artboard_of(d, s).as_ref() == Some(&board)).cloned().unwrap_or(board);
                ops::create(d, Some(&parent), n, KRect::from_origin_size(p, (1.0, 1.0))).map(|(i, c)| (vec![i], c))
            });
            app.focus_text = true;
            app.set_tool(Tool::Select);
        }
        Tool::Brush | Tool::Eraser => {
            if let Some(board) = board_at(at) {
                let p = local(&board, at);
                g.drag = Some(Drag::Stroke { board, points: vec![p] });
            }
        }
        Tool::Marquee | Tool::Lasso => {
            g.area = None;
            if let Some(board) = board_at(at) {
                let p = local(&board, at);
                g.drag = Some(Drag::Area { board, points: vec![p] });
            }
        }
    }
}

fn drag_to(app: &mut App, at: Point, view: View, doc: &Document, mods: egui::Modifiers, snap: f64, local: &dyn Fn(&NodeId, Point) -> Point) {
    let Some(g) = app.g_mut() else { return };
    let Some(mut drag) = g.drag.take() else {
        return;
    };
    let group = |label: &str, commands| Command::Group { label: label.into(), commands };
    let mut todo: Option<(Command, String)> = None;
    let mut error = None;
    match &mut drag {
        Drag::Move { from, start, ids, moved, lines, .. } => {
            let mut d = at - *from;
            if *moved || d.hypot() * view.zoom > 3.0 {
                *moved = true;
                if mods.shift {
                    d = if d.x.abs() > d.y.abs() { KVec::new(d.x, 0.0) } else { KVec::new(0.0, d.y) };
                }
                *lines = Vec::new();
                if snap <= 1.0 && !mods.command {
                    (d, *lines) = ops::guides(start, ids, d, 6.0 / view.zoom);
                }
                let cmds = ops::translate(start, ids, d, if mods.command { 1.0 } else { snap });
                if !cmds.is_empty() {
                    todo = Some((group("Mover", cmds), format!("move:{ids:?}")));
                }
            }
        }
        Drag::Resize { id, handle, from, start, crop } => {
            let d = at - *from;
            let r = if *crop {
                ops::crop(start, id, *handle, d)
            } else {
                // Pictures and text keep their proportions unless told not to.
                let keep = mods.shift != matches!(start.nodes[id].class.as_str(), "Image" | "Text") && (handle.0 != 0 && handle.1 != 0);
                ops::resize(start, id, *handle, d, keep, snap)
            };
            match r {
                Ok(c) => todo = Some((group(if *crop { "Recortar" } else { "Cambiar tamaño" }, c), format!("resize:{id}"))),
                Err(e) => error = Some(e),
            }
        }
        Drag::Rotate { id, center, from, start } => {
            let mut a = *start + ((at - *center).atan2() - *from).to_degrees();
            a = if mods.shift { (a / 15.0).round() * 15.0 } else { (a * 10.0).round() / 10.0 };
            a = (a + 180.0).rem_euclid(360.0) - 180.0;
            todo = Some((ops::set(id, "Rotation", Value::Number(a)), format!("rotate:{id}")));
        }
        Drag::Node { id, h, path, start, moved } => {
            let b = geom::artboard_of(start, id).expect("layers are on artboards");
            let tf = Affine::translate(geom::artboard_rect(&start.nodes[&b]).origin().to_vec2()) * geom::to_artboard(start, id);
            let to = tf.inverse() * at;
            if *moved || (view.to_screen(tf * h.at) - view.to_screen(at)).length() > 3.0 {
                *moved = true;
                if let Ok(c) = ops::set_path(start, id, &ops::move_handle(path, *h, to)) {
                    todo = Some((c, format!("node:{id}")));
                }
            }
        }
        Drag::Band { to, .. } => *to = at,
        Drag::Shape { board, to, .. } => {
            let p = local(board, at);
            let s = |x: f64| {
                if snap > 1.0 {
                    (x / snap).round() * snap
                } else {
                    x.round()
                }
            };
            *to = Point::new(s(p.x), s(p.y));
        }
        Drag::Stroke { board, points } | Drag::Area { board, points } => {
            let p = local(board, at);
            if points.last().is_none_or(|l| (p - *l).hypot() * view.zoom > 1.5) {
                points.push(p);
            }
        }
        Drag::Board { id, from, start } => {
            let d = *start + (at - *from);
            todo = Some((ops::set(id, "Position", ops::vec(KVec::new(d.x.round(), d.y.round()))), format!("board:{id}")));
        }
        Drag::Slice { id, which: (max, vertical) } => {
            let p = local(id, at);
            let n = &doc.nodes[id];
            let (a, z, s) = (schema::vec2(n, "SliceMin"), schema::vec2(n, "SliceMax"), schema::vec2(n, "Size"));
            let (mut a, mut z) = (geom::v(a), geom::v(z));
            match (*max, *vertical) {
                (false, true) => a.x = p.x.round().clamp(0.0, z.x - 1.0),
                (true, true) => z.x = p.x.round().clamp(a.x + 1.0, s.x as f64),
                (false, false) => a.y = p.y.round().clamp(0.0, z.y - 1.0),
                (true, false) => z.y = p.y.round().clamp(a.y + 1.0, s.y as f64),
            }
            let (name, val) = if *max { ("SliceMax", z) } else { ("SliceMin", a) };
            todo = Some((ops::set(id, name, ops::vec(val)), format!("slice:{id}")));
        }
        Drag::Zone { id, end } => {
            if let Some((_, _, tf)) = zone_points(view, doc, id) {
                let n = &doc.nodes[id];
                let round = |v: KVec| KVec::new((v.x * 10.0).round() / 10.0, (v.y * 10.0).round() / 10.0);
                let p = round((tf.inverse() * at).to_vec2());
                let (a, z) = (geom::v(schema::vec2(n, "AreaFrom")), geom::v(schema::vec2(n, "AreaTo")));
                let c = if *end {
                    ops::set(id, "AreaTo", ops::vec(p))
                } else {
                    group("Mover la zona", vec![ops::set(id, "AreaFrom", ops::vec(p)), ops::set(id, "AreaTo", ops::vec(round(p + (z - a))))])
                };
                todo = Some((c, format!("zone:{id}")));
            }
        }
        Drag::Pen => {
            if let (Some(b), Some(last)) = (g.pen_board.clone(), g.pen.last_mut()) {
                let d = local(&b, at) - last.0;
                last.1 = if d.hypot() * view.zoom > 4.0 { d } else { KVec::ZERO };
            }
        }
    }
    if error.is_none() {
        g.drag = Some(drag);
    }
    if let Some((c, key)) = todo {
        app.g_exec_coalesced(c, Some(&key));
    }
    if let Some(e) = error {
        app.toast(crate::design::upper(&e), true);
    }
}

fn release(app: &mut App, at: Point, view: View, doc: &Document, mods: egui::Modifiers, local: &dyn Fn(&NodeId, Point) -> Point) {
    let Some(g) = app.g_mut() else { return };
    let Some(drag) = g.drag.take() else { return };
    match drag {
        // A click on one of several selected layers keeps only that one.
        Drag::Move { click: Some(id), moved: false, .. } => g.sel = vec![id],
        Drag::Band { from, to } => {
            let r = KRect::from_points(from, to);
            if r.width().max(r.height()) * view.zoom < 4.0 {
                return;
            }
            for b in g.boards() {
                let o = geom::artboard_rect(&doc.nodes[&b]).origin().to_vec2();
                for c in &doc.nodes[&b].children {
                    let n = &doc.nodes[c];
                    if schema::is_layer(&n.class) && n.class != "Adjust" && !n.meta.locked && !n.meta.editor_hidden && schema::flag(n, "Visible") && !g.sel.contains(c) {
                        let bx = geom::board_box(doc, c) + o;
                        if r.contains_rect(bx) {
                            g.sel.push(c.clone());
                        }
                    }
                }
            }
        }
        Drag::Shape { board, from, to } => {
            let r = shape_rect(from, to, mods.shift, mods.alt);
            if r.width() < 1.0 || r.height() < 1.0 {
                return;
            }
            let class = match g.tool {
                Tool::Ellipse => "Ellipse",
                Tool::Polygon => "Polygon",
                _ => "Rectangle",
            };
            let n = app.new_layer(class);
            app.g_op(|d, sel| {
                let parent = sel.first().filter(|s| geom::artboard_of(d, s).as_ref() == Some(&board)).cloned().unwrap_or(board);
                ops::create(d, Some(&parent), n, r).map(|(i, c)| (vec![i], c))
            });
            app.set_tool(Tool::Select);
        }
        Drag::Stroke { board, mut points } => {
            let p = local(&board, at);
            if points.last() != Some(&p) {
                points.push(p);
            }
            let erase = g.tool == Tool::Eraser;
            let area = g.area.clone().filter(|(b, _)| *b == board).map(|a| a.1);
            let n = app.brush_stroke(erase);
            app.g_op(|d, sel| {
                let (layer, c) = ops::stroke(d, sel.first(), &board, &ops::freehand(&points), area.as_ref(), n);
                Ok((vec![layer], c))
            });
        }
        Drag::Area { board, points } => {
            let p = area_path(g.tool, &points);
            if p.area().abs() * view.zoom * view.zoom > 16.0 {
                g.area = Some((board, p));
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_and_canvas_agree() {
        let v = View { area: Rect::from_min_size(Pos2::new(100.0, 50.0), Vec2::new(800.0, 600.0)), center: Point::new(256.0, 128.0), zoom: 1.5 };
        let p = Point::new(10.0, 400.0);
        assert!((v.to_canvas(v.to_screen(p)) - p).hypot() < 1e-3);
        assert_eq!(v.to_screen(v.center), v.area.center());
    }

    #[test]
    fn shapes_can_be_square_or_centered() {
        let (a, z) = (Point::new(10.0, 10.0), Point::new(30.0, 20.0));
        assert_eq!(shape_rect(a, z, false, false), KRect::new(10.0, 10.0, 30.0, 20.0));
        assert_eq!(shape_rect(a, z, true, false), KRect::new(10.0, 10.0, 30.0, 30.0));
        assert_eq!(shape_rect(a, z, false, true), KRect::new(-10.0, 0.0, 30.0, 20.0));
        assert_eq!(shape_rect(a, Point::new(0.0, 8.0), true, false), KRect::new(0.0, 0.0, 10.0, 10.0));
    }
}
