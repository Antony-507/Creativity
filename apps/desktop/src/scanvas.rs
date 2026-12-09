//! 3D viewport: camera, picking and handles. The picture comes from the same
//! renderer as the exported images.

use crate::app::App;
use crate::scene::{set_of, Orbit, Space, Tool};
use crate::theme;
use creativity_commands::Command;
use creativity_core::NodeId;
use creativity_document::Document;
use creativity_graphics::schema;
use creativity_roblox::is_base_part;
use creativity_scene::ops;
use creativity_scene::render::{self, Camera, Light, Mode, View};
use creativity_scene::scene::{self, Ctx};
use creativity_scene::xf::{Mat4, Vec3, Xf};
use egui::{Color32, Key as K, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use std::collections::{BTreeMap, BTreeSet};

#[derive(PartialEq)]
pub struct Key {
    rev: u64,
    camera: Camera,
    size: [u32; 2],
    mode: Mode,
    light: Light,
    grid: bool,
    sel: BTreeSet<NodeId>,
    marked: BTreeMap<NodeId, Vec<usize>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Handle {
    Move(usize),
    Rotate(usize),
    /// Face of a part: axis and side.
    Face(usize, f32),
    Uniform,
}

#[derive(Clone)]
pub enum Kind {
    /// Along a horizontal plane.
    Free {
        plane: f32,
        from: Vec3,
    },
    Axis {
        axis: Vec3,
        origin: Vec3,
        from: f32,
    },
    Turn {
        axis: Vec3,
        origin: Vec3,
        from: Vec3,
    },
    Stretch {
        id: NodeId,
        axis: usize,
        side: f32,
        dir: Vec3,
        origin: Vec3,
        from: f32,
    },
    Uniform {
        from: f32,
    },
    Area {
        from: Pos2,
        add: bool,
    },
}

pub struct Drag {
    pub kind: Kind,
    /// The document when the drag started: every step starts from it.
    base: Document,
    ids: Vec<NodeId>,
    start: Pos2,
    moved: bool,
}

/// Projection of the viewport.
#[derive(Clone, Copy)]
pub struct Eye {
    pub camera: Camera,
    pub area: Rect,
    vp: Mat4,
}

impl Eye {
    pub fn new(camera: Camera, area: Rect) -> Self {
        Self { camera, area, vp: camera.view_proj(area.width().max(1.0) as u32, area.height().max(1.0) as u32) }
    }
    pub fn at(&self, p: Vec3) -> Option<Pos2> {
        let c = self.vp * p.extend(1.0);
        (c.w > 0.05).then(|| Pos2::new(self.area.left() + (c.x / c.w + 1.0) / 2.0 * self.area.width(), self.area.top() + (1.0 - c.y / c.w) / 2.0 * self.area.height()))
    }
    pub fn ray(&self, p: Pos2) -> (Vec3, Vec3) {
        self.camera.ray(p.x - self.area.left(), p.y - self.area.top(), self.area.width(), self.area.height())
    }
    /// Studs that look `px` long at a point.
    pub fn studs(&self, at: Vec3, px: f32) -> f32 {
        let depth = -(self.camera.at.inv().point(at)).z;
        depth.max(0.1) * (self.camera.fov.to_radians() / 2.0).tan() * 2.0 / self.area.height().max(1.0) * px
    }
}

/// Where along an axis a ray passes closest.
pub(crate) fn along(o: Vec3, axis: Vec3, (from, dir): (Vec3, Vec3)) -> Option<f32> {
    let w = o - from;
    let b = axis.dot(dir);
    let den = 1.0 - b * b;
    (den > 1e-4).then(|| (b * dir.dot(w) - axis.dot(w)) / den)
}

pub(crate) fn on_plane(o: Vec3, normal: Vec3, (from, dir): (Vec3, Vec3)) -> Option<Vec3> {
    let d = dir.dot(normal);
    let t = (o - from).dot(normal) / d;
    (d.abs() > 1e-4 && t > 0.0).then(|| from + dir * t)
}

pub(crate) const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];
pub(crate) const COLORS: [Color32; 3] = [Color32::from_rgb(240, 80, 80), Color32::from_rgb(110, 210, 90), Color32::from_rgb(80, 150, 255)];

fn line(eye: &Eye, pts: &[Vec3]) -> Vec<Pos2> {
    pts.iter().filter_map(|p| eye.at(*p)).collect()
}

pub(crate) fn arrows(eye: &Eye, at: Xf, k: f32) -> Vec<(Handle, Vec<Pos2>)> {
    (0..3).map(|a| (Handle::Move(a), line(eye, &[at.p, at.p + at.q * AXES[a] * k]))).collect()
}

pub(crate) fn rings(eye: &Eye, at: Xf, k: f32) -> Vec<(Handle, Vec<Pos2>)> {
    let ring = |a: usize| {
        let (u, v) = (AXES[(a + 1) % 3], AXES[(a + 2) % 3]);
        (0..=48).map(|i| i as f32 / 48.0 * std::f32::consts::TAU).map(|t| at.p + at.q * (u * t.cos() + v * t.sin()) * k).collect::<Vec<_>>()
    };
    (0..3).map(|a| (Handle::Rotate(a), line(eye, &ring(a)))).collect()
}

/// Lines of every handle of the selection.
pub fn handles(sp: &Space, eye: &Eye) -> Vec<(Handle, Vec<Pos2>)> {
    let d = &sp.s.doc;
    let Some(pivot) = ops::pivot(d, &sp.sel) else {
        return Vec::new();
    };
    let k = eye.studs(pivot.p, 92.0);
    let q = if sp.local { pivot.q } else { Xf::ID.q };
    match sp.tool {
        Tool::Select => Vec::new(),
        Tool::Move => arrows(eye, Xf::new(pivot.p, q), k),
        Tool::Rotate => rings(eye, Xf::new(pivot.p, q), k),
        Tool::Scale => {
            let mut out = vec![(Handle::Uniform, line(eye, &[pivot.p]))];
            if let [id] = &sp.sel[..] {
                if let Some(n) = d.get(id).filter(|n| is_base_part(&n.class)) {
                    let (w, s) = (scene::world(d, id), schema::vec3(n, "Size").to_array());
                    for a in 0..3 {
                        for side in [1.0, -1.0] {
                            let face = w.p + w.q * AXES[a] * (s[a] / 2.0 * side);
                            let out_by = eye.studs(face, 22.0) * side;
                            out.push((Handle::Face(a, side), line(eye, &[face, face + w.q * AXES[a] * out_by])));
                        }
                    }
                }
            }
            out
        }
    }
}

fn to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() > 0.0 { ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    (a + ab * t).distance(p)
}

pub(crate) fn hit(hs: &[(Handle, Vec<Pos2>)], p: Pos2) -> Option<Handle> {
    let far = |pts: &[Pos2]| match pts {
        [] => f32::MAX,
        [one] => one.distance(p) - 4.0,
        _ => pts.windows(2).map(|w| to_segment(p, w[0], w[1])).fold(f32::MAX, f32::min),
    };
    hs.iter().map(|(h, l)| (*h, far(l))).filter(|x| x.1 < 8.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
}

fn fit(sp: &mut Space, area: Rect) {
    let d = &sp.s.doc;
    let ids = if sp.sel.is_empty() { sp.roots() } else { sp.sel.clone() };
    let Some((lo, hi)) = scene::bounds(d, &ids, Xf::ID) else {
        return;
    };
    let cam = render::frame(lo, hi, sp.orbit.turn(), crate::scene::FOV, area.width() / area.height().max(1.0), 0.08);
    sp.orbit.target = (lo + hi) / 2.0;
    sp.orbit.dist = cam.at.p.distance(sp.orbit.target).max(0.5);
    sp.through = None;
}

/// Camera moves. Returns whether the pointer is busy with one.
pub(crate) fn navigate(o: &mut Orbit, ui: &egui::Ui, resp: &egui::Response, eye: &Eye) -> bool {
    let turning = resp.dragged_by(PointerButton::Secondary);
    let panning = resp.dragged_by(PointerButton::Middle);
    let d = resp.drag_delta();
    if turning {
        // Around the eye, as in Studio, when flying; around the target otherwise.
        o.yaw -= d.x * 0.006;
        o.pitch = (o.pitch - d.y * 0.006).clamp(-1.55, 1.55);
        let (dt, fast) = ui.input(|i| (i.stable_dt.min(0.1), i.modifiers.shift));
        let key = |k: K| ui.input(|i| i.key_down(k)) as i32 as f32;
        let go = Vec3::new(key(K::D) - key(K::A), key(K::E) - key(K::Q), key(K::S) - key(K::W));
        if go != Vec3::ZERO {
            o.target += o.turn() * go * dt * if fast { 60.0 } else { 20.0 };
        }
        ui.ctx().request_repaint();
    }
    if panning {
        let k = eye.studs(o.target, 1.0);
        let q = o.turn();
        o.target += q * Vec3::new(-d.x * k, d.y * k, 0.0);
    }
    if resp.hovered() {
        let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
        if scroll != 0.0 || pinch != 1.0 {
            o.dist = (o.dist * (-scroll * 0.0025).exp() / pinch).clamp(0.2, 8000.0);
        }
    }
    turning || panning
}

pub fn canvas(app: &mut App, ui: &mut egui::Ui) {
    let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
    let area = resp.rect;
    let painter = painter.with_clip_rect(area);
    painter.rect_filled(area, 0.0, Color32::from_rgb(30, 30, 30));
    let ctx = ui.ctx().clone();
    let (images, meshes, grid) = (app.images.clone(), app.meshes.clone(), app.grid3);
    // The rendered view reads the look from the render panel.
    let look = app.fx.look();
    let Some(sp) = app.sp_mut() else { return };
    sp.area = area;
    if std::mem::take(&mut sp.fit) {
        fit(sp, area);
    }
    let eye = Eye::new(sp.camera(), area);
    let before = sp.orbit;
    let busy = navigate(&mut sp.orbit, ui, &resp, &eye);
    if sp.orbit != before {
        sp.through = None;
    }
    let eye = Eye::new(sp.camera(), area);

    // The picture.
    let moving = sp.drag.is_some() || busy || ui.input(|i| i.smooth_scroll_delta().y != 0.0);
    let ppp = ctx.pixels_per_point() * if sp.slow && moving { 0.5 } else { 1.0 };
    let px = [(area.width() * ppp).round().max(1.0) as u32, (area.height() * ppp).round().max(1.0) as u32];
    let key = Key { rev: sp.s.doc.revision, camera: eye.camera, size: px, mode: sp.mode, light: sp.light, grid, sel: set_of(&sp.sel), marked: sp.marked.clone() };
    if sp.rendered {
        // A quarter of the pixels while moving, half once still.
        let k = if moving { 0.25 } else { 0.5 };
        let full = area.size() * ctx.pixels_per_point() * k;
        let size = [full.x.round().max(1.0) as u32, full.y.round().max(1.0) as u32];
        let c = Ctx { project: Some(&sp.s.project), images: &images, meshes: &meshes };
        let roots = sp.roots();
        let live = sp.live.get_or_insert_with(Default::default);
        live.update(&ctx, &sp.s.doc, &c, &roots, eye.camera, size, &look);
        if let Some(t) = &live.texture {
            painter.image(t.id(), area, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
        let status = match &live.error {
            Some(e) => e.clone(),
            None if live.running() => format!("Render · {} de {} muestras", live.samples, crate::rview::SAMPLES),
            None => format!("Render · {} muestras", live.samples),
        };
        let gal = painter.layout_no_wrap(status, egui::FontId::proportional(11.0), theme::TEXT);
        let at = Pos2::new(area.left() + 10.0, area.top() + 8.0);
        painter.rect_filled(Rect::from_min_size(at, gal.size()).expand2(Vec2::new(6.0, 3.0)), 3.0, Color32::from_black_alpha(170));
        painter.galley(at, gal, theme::TEXT);
    } else {
        sp.live = None;
    }
    if !sp.rendered && !sp.cache.as_ref().is_some_and(|(k, _)| *k == key) {
        let t = std::time::Instant::now();
        let c = Ctx { project: Some(&sp.s.project), images: &images, meshes: &meshes };
        let v = View { camera: eye.camera, width: px[0], height: px[1], mode: sp.mode, light: sp.light, background: [0.14, 0.15, 0.17, 1.0], grid, selected: &key.sel, marked: &sp.marked };
        let img = render::render(&sp.s.doc, &c, &sp.roots(), &v);
        if !(sp.slow && moving) {
            sp.slow = t.elapsed().as_millis() > 25;
        }
        match &mut sp.cache {
            Some((k, t)) if k.size == px => {
                t.set(egui::ColorImage::from_rgba_unmultiplied([px[0] as usize, px[1] as usize], img.as_raw()), egui::TextureOptions::LINEAR);
                *k = key;
            }
            _ => sp.cache = Some((key, crate::gcanvas::texture(&ctx, "scene", &img))),
        }
    }
    if let (false, Some((_, t))) = (sp.rendered, &sp.cache) {
        painter.image(t.id(), area, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    }
    if sp.slow && moving {
        // Full quality comes back once it stops.
        ctx.request_repaint_after(std::time::Duration::from_millis(60));
    }

    let hs = handles(sp, &eye);
    let hover = resp.hover_pos().filter(|_| sp.drag.is_none()).and_then(|p| hit(&hs, p));
    overlay(&painter, sp, &eye, &hs, hover);
    let hint = match () {
        _ if sp.roots().is_empty() => "Inserta una pieza, importa un modelo GLB u OBJ, o extruye un vector desde un gráfico",
        _ if sp.through.is_some() => "Vista desde la cámara. Esc o mover la vista para salir",
        _ if sp.tool != Tool::Select && ops::movable(&sp.s.doc, &sp.sel).is_empty() => "Selecciona algo para ver sus manipuladores",
        _ if !sp.marked.is_empty() => "Las caras con problemas están en rojo. Esc las quita",
        _ => "",
    };
    if !hint.is_empty() {
        let gal = painter.layout_no_wrap(hint.into(), egui::FontId::proportional(12.0), theme::TEXT);
        let at = Pos2::new(area.center().x - gal.size().x / 2.0, area.bottom() - 30.0);
        painter.rect_filled(Rect::from_min_size(at, gal.size()).expand2(Vec2::new(10.0, 5.0)), 4.0, Color32::from_black_alpha(200));
        painter.galley(at, gal, theme::TEXT);
    }
    if !busy {
        interact(app, ui, &resp, &eye, &hs);
    }
    resp.context_menu(|ui| {
        crate::spanel::menu(app, ui);
        let n = app.sp().and_then(|s| s.sel.first().and_then(|i| s.s.doc.get(i)).cloned());
        crate::settings::advanced_node(app, ui, n.as_ref(), false);
    });
}

pub(crate) const MARK: Color32 = Color32::from_rgb(255, 200, 60);

fn overlay(p: &egui::Painter, sp: &Space, eye: &Eye, hs: &[(Handle, Vec<Pos2>)], hover: Option<Handle>) {
    let d = &sp.s.doc;
    let line = |a: Vec3, b: Vec3, s: Stroke| {
        if let (Some(a), Some(b)) = (eye.at(a), eye.at(b)) {
            p.line_segment([a, b], s);
        }
    };
    let picked: BTreeSet<&NodeId> = sp.sel.iter().flat_map(|s| std::iter::once(s).chain(d.nodes[s].children.iter())).collect();
    for n in d.nodes.values().filter(|n| ops::visible(d, &n.id)) {
        let on = sp.sel.contains(&n.id);
        match n.class.as_str() {
            "Attachment" | "Bone" if picked.contains(&n.id) || sp.sel.is_empty() => {
                let w = scene::world(d, &n.id);
                let Some(c) = eye.at(w.p) else { continue };
                let r = if on { 6.0 } else { 4.5 };
                p.add(egui::Shape::convex_polygon(vec![c - Vec2::Y * r, c + Vec2::X * r, c + Vec2::Y * r, c - Vec2::X * r], theme::OK, Stroke::new(1.0, Color32::BLACK)));
                if on {
                    let k = eye.studs(w.p, 26.0);
                    AXES.iter().zip(COLORS).for_each(|(a, col)| line(w.p, w.p + w.q * *a * k, Stroke::new(1.5, col)));
                    p.text(c + Vec2::new(10.0, -8.0), egui::Align2::LEFT_CENTER, &n.name, egui::FontId::proportional(11.5), theme::OK);
                }
            }
            "Render" if sp.through.as_ref() != Some(&n.id) => {
                let cam = render::camera_of(d, n);
                let k = eye.studs(cam.at.p, 34.0);
                let (w, h) = (schema::num(n, "Width") as f32, schema::num(n, "Height") as f32);
                let s = Stroke::new(if on { 1.6 } else { 1.0 }, if on { theme::ACCENT } else { Color32::from_gray(150) });
                let corners = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)].map(|(x, y)| cam.at.p + cam.ray(x, y, w, h).1 * k);
                for i in 0..4 {
                    line(cam.at.p, corners[i], s);
                    line(corners[i], corners[(i + 1) % 4], s);
                }
            }
            "WeldConstraint" | "Motor6D" if on || picked.contains(&n.id) => {
                let ends = ["Part0", "Part1"].map(|k| scene::target(d, n, k).map(|t| scene::world(d, &t).p));
                if let [Some(a), Some(b)] = ends {
                    if let (Some(a), Some(b)) = (eye.at(a), eye.at(b)) {
                        p.extend(egui::Shape::dashed_line(&[a, b], Stroke::new(if on { 2.0 } else { 1.2 }, if n.class == "Motor6D" { theme::WARN } else { theme::ACCENT }), 5.0, 4.0));
                    }
                }
            }
            _ => {}
        }
    }
    // Boxes of selected models, and measures of a lone part.
    for id in &sp.sel {
        let n = &d.nodes[id];
        let w = scene::world(d, id);
        if n.class == "Model" {
            if let Some((lo, hi)) = scene::bounds(d, std::slice::from_ref(id), w) {
                let c = |k: usize| w.point(Vec3::new(if k & 1 > 0 { hi.x } else { lo.x }, if k & 2 > 0 { hi.y } else { lo.y }, if k & 4 > 0 { hi.z } else { lo.z }));
                for a in 0..8usize {
                    for b in [1, 2, 4] {
                        if a & b == 0 {
                            line(c(a), c(a | b), Stroke::new(1.0, theme::ACCENT.gamma_multiply(0.7)));
                        }
                    }
                }
            }
            if let Some(c) = eye.at(w.p) {
                p.circle_stroke(c, 4.0, Stroke::new(1.5, MARK));
            }
        }
        if sp.sel.len() == 1 && is_base_part(&n.class) {
            if let Some(c) = eye.at(w.p) {
                let text = render::size_label(n);
                let g = p.layout_no_wrap(text, egui::FontId::proportional(11.5), theme::TEXT);
                let at = c + Vec2::new(-g.size().x / 2.0, 52.0);
                p.rect_filled(Rect::from_min_size(at, g.size()).expand2(Vec2::new(6.0, 3.0)), 3.0, Color32::from_black_alpha(180));
                p.galley(at, g, theme::TEXT);
            }
        }
    }
    draw_handles(p, hs, hover);
    // What the picture will contain.
    if let Some(r) = sp.through.as_ref().and_then(|t| d.get(t)) {
        let w = eye.area.height() * (schema::num(r, "Width") / schema::num(r, "Height")) as f32;
        let f = Rect::from_center_size(eye.area.center(), Vec2::new(w, eye.area.height()));
        p.rect_stroke(f, 0.0, Stroke::new(1.5, MARK), StrokeKind::Inside);
    }
    if let Some(Drag { kind: Kind::Area { from, .. }, start, moved: true, .. }) = &sp.drag {
        let to = p.ctx().input(|i| i.pointer.latest_pos()).unwrap_or(*start);
        let r = Rect::from_two_pos(*from, to);
        p.rect(r, 0.0, theme::ACCENT.gamma_multiply(0.12), Stroke::new(1.0, theme::ACCENT), StrokeKind::Inside);
    }
    corner(p, eye);
}

pub(crate) fn draw_handles(p: &egui::Painter, hs: &[(Handle, Vec<Pos2>)], hover: Option<Handle>) {
    for (h, pts) in hs {
        let lit = hover == Some(*h);
        let col = |a: usize| if lit { MARK } else { COLORS[a] };
        match h {
            Handle::Move(a) => {
                if let [from, to] = pts[..] {
                    p.arrow(from, to - from, Stroke::new(if lit { 4.0 } else { 3.0 }, col(*a)));
                }
            }
            Handle::Rotate(a) => {
                p.add(egui::Shape::line(pts.clone(), Stroke::new(if lit { 3.5 } else { 2.2 }, col(*a))));
            }
            Handle::Face(a, _) => {
                if let [from, to] = pts[..] {
                    p.line_segment([from, to], Stroke::new(2.0, col(*a)));
                    p.circle_filled(to, if lit { 6.5 } else { 5.0 }, col(*a));
                }
            }
            Handle::Uniform => {
                if let [c] = pts[..] {
                    let r = Rect::from_center_size(c, Vec2::splat(if lit { 14.0 } else { 11.0 }));
                    p.rect(r, 1.0, if lit { MARK } else { Color32::WHITE }, Stroke::new(1.0, Color32::BLACK), StrokeKind::Outside);
                }
            }
        }
    }
}

/// Axes in the corner.
pub(crate) fn corner(p: &egui::Painter, eye: &Eye) {
    let c = eye.area.right_top() + Vec2::new(-46.0, 46.0);
    let inv = eye.camera.at.q.conjugate();
    let mut ax: Vec<(usize, Vec3)> = (0..3).map(|a| (a, inv * AXES[a])).collect();
    ax.sort_by(|a, b| a.1.z.total_cmp(&b.1.z));
    for (a, v) in ax {
        let e = c + Vec2::new(v.x, -v.y) * 28.0;
        p.line_segment([c, e], Stroke::new(2.0, COLORS[a]));
        p.circle_filled(e, 8.0, COLORS[a]);
        p.text(e, egui::Align2::CENTER_CENTER, ["X", "Y", "Z"][a], theme::bold(10.0), Color32::BLACK);
    }
}

/// What a click selects: sockets and cameras drawn on top, then parts. Models
/// first; `inside` goes to the part itself.
pub fn pick(sp: &Space, ctx: &Ctx, eye: &Eye, at: Pos2, inside: bool) -> Option<NodeId> {
    let d = &sp.s.doc;
    let near = |p: Vec3| eye.at(p).is_some_and(|s| s.distance(at) < 8.0);
    let mark = d.nodes.values().find(|n| match n.class.as_str() {
        "Attachment" | "Bone" => ops::selectable(d, &n.id) && (sp.sel.is_empty() || sp.sel.iter().any(|s| s == &n.id || Some(s) == n.parent.as_ref())) && near(scene::world(d, &n.id).p),
        "Render" => ops::selectable(d, &n.id) && sp.through.as_ref() != Some(&n.id) && near(render::camera_of(d, n).at.p),
        _ => false,
    });
    if let Some(m) = mark {
        return Some(m.id.clone());
    }
    let (from, dir) = eye.ray(at);
    let h = render::pick(d, ctx, &sp.roots(), from, dir)?;
    let top = scene::top(d, &h.id);
    if !ops::selectable(d, &h.id) {
        return None;
    }
    Some(if inside { h.id } else { top })
}

fn interact(app: &mut App, ui: &mut egui::Ui, resp: &egui::Response, eye: &Eye, hs: &[(Handle, Vec<Pos2>)]) {
    let mods = ui.input(|i| i.modifiers);
    let add = mods.command || mods.shift;
    let found = |app: &App, p: Pos2, inside: bool| {
        let sp = app.sp()?;
        app.with_ctx(|c| pick(sp, c, eye, p, inside))
    };
    if resp.is_pointer_button_down_on() || resp.clicked() {
        resp.request_focus();
    }
    if resp.drag_started_by(PointerButton::Primary) {
        let p = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
        if let Some(p) = p {
            let under = if hit(hs, p).is_some() { None } else { found(app, p, mods.alt) };
            press(app, eye, hs, p, under, add);
        }
    }
    if resp.dragged_by(PointerButton::Primary) {
        if let Some(p) = resp.interact_pointer_pos() {
            step(app, eye, p);
        }
    }
    if resp.drag_stopped_by(PointerButton::Primary) {
        let p = resp.interact_pointer_pos().or(ui.input(|i| i.pointer.latest_pos()));
        release(app, eye, p);
    }
    let click = resp.clicked() || resp.secondary_clicked();
    if let (true, Some(p)) = (click, resp.interact_pointer_pos()) {
        if hit(hs, p).is_none() {
            let id = found(app, p, mods.alt || resp.double_clicked());
            if let Some(sp) = app.sp_mut() {
                let keep = resp.secondary_clicked() && id.as_ref().is_some_and(|i| sp.sel.contains(i));
                match id {
                    Some(i) if add && sp.sel.contains(&i) => sp.sel.retain(|s| s != &i),
                    Some(i) if add => sp.sel.push(i),
                    Some(i) if !keep => sp.sel = vec![i],
                    None if !add => sp.sel.clear(),
                    _ => {}
                }
            }
            app.reveal = true;
        }
    }
}

fn press(app: &mut App, eye: &Eye, hs: &[(Handle, Vec<Pos2>)], p: Pos2, under: Option<NodeId>, add: bool) {
    let Some(sp) = app.sp_mut() else { return };
    let d = &sp.s.doc;
    let ray = eye.ray(p);
    let kind = match hit(hs, p) {
        Some(h) => {
            let Some(pivot) = ops::pivot(d, &sp.sel) else {
                return;
            };
            let q = if sp.local { pivot.q } else { Xf::ID.q };
            match h {
                Handle::Move(a) => {
                    let axis = q * AXES[a];
                    along(pivot.p, axis, ray).map(|from| Kind::Axis { axis, origin: pivot.p, from })
                }
                Handle::Rotate(a) => {
                    let axis = q * AXES[a];
                    on_plane(pivot.p, axis, ray).map(|f| Kind::Turn { axis, origin: pivot.p, from: f - pivot.p })
                }
                Handle::Face(axis, side) => {
                    let id = sp.sel[0].clone();
                    let w = scene::world(d, &id);
                    let dir = w.q * AXES[axis] * side;
                    along(w.p, dir, ray).map(|from| Kind::Stretch { id, axis, side, dir, origin: w.p, from })
                }
                Handle::Uniform => Some(Kind::Uniform { from: p.x }),
            }
        }
        None => match under {
            Some(id) => {
                // A part of a selected model drags the model.
                let held = std::iter::once(id.clone()).chain(scene::ancestors(d, &id)).any(|i| sp.sel.contains(&i));
                if !held {
                    if !add {
                        sp.sel.clear();
                    }
                    sp.sel.push(id);
                }
                let Some(pivot) = ops::pivot(&sp.s.doc, &sp.sel) else {
                    return;
                };
                let up = if ray.1.y.abs() > 0.05 { Some(pivot.p.y) } else { None };
                up.and_then(|plane| on_plane(Vec3::Y * plane, Vec3::Y, ray).map(|from| Kind::Free { plane, from }))
            }
            None => Some(Kind::Area { from: p, add }),
        },
    };
    if let Some(kind) = kind {
        sp.drag = Some(Drag { kind, base: sp.s.doc.clone(), ids: sp.sel.clone(), start: p, moved: false });
    }
}

pub(crate) fn snap3(v: Vec3, s: f32) -> Vec3 {
    Vec3::from_array(v.to_array().map(|c| ops::snap(c, s)))
}

/// Commands for where the pointer is now, from the start of the drag.
pub fn commands(drag: &Drag, eye: &Eye, p: Pos2, (studs, degrees): (f32, f32)) -> Option<Vec<Command>> {
    let ray = eye.ray(p);
    let (d, ids) = (&drag.base, &drag.ids);
    Some(match &drag.kind {
        Kind::Free { plane, from } => ops::translate(d, ids, snap3(on_plane(Vec3::Y * *plane, Vec3::Y, ray)? - *from, studs) * Vec3::new(1.0, 0.0, 1.0)),
        Kind::Axis { axis, origin, from } => ops::translate(d, ids, *axis * ops::snap(along(*origin, *axis, ray)? - from, studs)),
        Kind::Turn { axis, origin, from } => {
            let to = on_plane(*origin, *axis, ray)? - *origin;
            let a = from.cross(to).dot(*axis).atan2(from.dot(to));
            ops::rotate(d, ids, *axis, ops::snap(a.to_degrees(), degrees).to_radians())
        }
        Kind::Stretch { id, axis, side, dir, origin, from } => ops::stretch(d, id, *axis, *side, ops::snap(along(*origin, *dir, ray)? - from, studs)).ok()?,
        Kind::Uniform { from } => {
            let k = ((p.x - from) / 160.0).exp();
            vec![ops::scale(d, ids, (k * 20.0).round().max(1.0) / 20.0).ok()?]
        }
        Kind::Area { .. } => return None,
    })
}

fn step(app: &mut App, eye: &Eye, p: Pos2) {
    let snap = app.snap3;
    let Some(sp) = app.sp_mut() else { return };
    let Some(drag) = &mut sp.drag else { return };
    if !drag.moved && drag.start.distance(p) < 4.0 {
        return;
    }
    drag.moved = true;
    let label = match drag.kind {
        Kind::Turn { .. } => "Girar",
        Kind::Stretch { .. } | Kind::Uniform { .. } => "Escalar",
        _ => "Mover",
    };
    if let Some(c) = commands(drag, eye, p, snap).filter(|c| !c.is_empty()) {
        app.s_exec_coalesced(Command::Group { label: label.into(), commands: c }, Some("drag"));
    }
}

fn release(app: &mut App, eye: &Eye, p: Option<Pos2>) {
    let Some(sp) = app.sp_mut() else { return };
    let Some(drag) = sp.drag.take() else { return };
    if let (Kind::Area { from, add }, Some(p), true) = (&drag.kind, p, drag.moved) {
        let r = Rect::from_two_pos(*from, p);
        let d = &sp.s.doc;
        let inside: Vec<NodeId> = sp
            .roots()
            .into_iter()
            .filter(|id| ops::selectable(d, id))
            .filter(|id| scene::bounds(d, std::slice::from_ref(id), Xf::ID).and_then(|(lo, hi)| eye.at((lo + hi) / 2.0)).is_some_and(|c| r.contains(c)))
            .collect();
        if !add {
            sp.sel.clear();
        }
        for id in inside {
            if !sp.sel.contains(&id) {
                sp.sel.push(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_and_rays_agree() {
        let area = Rect::from_min_size(Pos2::new(50.0, 30.0), Vec2::new(800.0, 500.0));
        let eye = Eye::new(Orbit::default().camera(), area);
        for p in [Vec3::ZERO, Vec3::new(3.0, 4.0, -2.0)] {
            let s = eye.at(p).unwrap();
            let (o, d) = eye.ray(s);
            let t = (p - o).dot(d);
            assert!((o + d * t).distance(p) < 0.02, "{p}");
        }
        // A stud measured on screen is a stud.
        let k = eye.studs(Orbit::default().target, 100.0);
        let right = eye.camera.at.q * Vec3::X * k;
        let t = Orbit::default().target;
        assert!((eye.at(t).unwrap().distance(eye.at(t + right).unwrap()) - 100.0).abs() < 0.5);
        assert!((along(Vec3::ZERO, Vec3::X, (Vec3::new(3.0, 5.0, 1.0), Vec3::NEG_Y)).unwrap() - 3.0).abs() < 1e-4);
        assert!(along(Vec3::ZERO, Vec3::X, (Vec3::Y, Vec3::X)).is_none());
        assert_eq!(on_plane(Vec3::ZERO, Vec3::Y, (Vec3::Y, Vec3::Y)), None);
    }
}
