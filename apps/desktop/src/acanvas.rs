//! Viewport of an animation: the rig as it is at the playhead, with handles
//! that write keys, ghosts of the neighbouring keys and paths.

use crate::anim::{self, Anim, Who};
use crate::app::App;
use crate::scanvas::{along, arrows, corner, draw_handles, hit, navigate, on_plane, rings, Eye, Handle, AXES, MARK};
use crate::scene::Tool;
use crate::theme;
use creativity_animation::clip::{Bound, Kind};
use creativity_core::NodeId;
use creativity_document::Document;
use creativity_graphics::schema;
use creativity_scene::ops::snap;
use creativity_scene::render::{self, Camera, Light, Mode, View};
use creativity_scene::scene::{self, Ctx};
use creativity_scene::xf::{Quat, Vec3, Xf};
use egui::{Color32, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use std::collections::{BTreeMap, BTreeSet};

#[derive(PartialEq)]
pub struct Key {
    rev: (u64, u64, u64),
    frame: f64,
    camera: Camera,
    size: [u32; 2],
    grid: bool,
    sel: BTreeSet<NodeId>,
}

enum Motion {
    Axis { axis: Vec3, from: f32 },
    Turn { axis: Vec3, from: Vec3 },
}

pub struct Drag {
    motion: Motion,
    who: Who,
    /// What its value is relative to.
    place: Xf,
    /// Where it was.
    world: Xf,
    start: Pos2,
    moved: bool,
}

impl Drag {
    /// The value for where the pointer is.
    fn value(&self, eye: &Eye, p: Pos2, (studs, degrees): (f32, f32)) -> Option<Xf> {
        let (o, ray) = (self.world.p, eye.ray(p));
        let w = match &self.motion {
            Motion::Axis { axis, from } => Xf::new(o + *axis * snap(along(o, *axis, ray)? - from, studs), self.world.q),
            Motion::Turn { axis, from } => {
                let to = on_plane(o, *axis, ray)? - o;
                let a = from.cross(to).dot(*axis).atan2(from.dot(to));
                Xf::new(o, Quat::from_axis_angle(*axis, snap(a.to_degrees(), degrees).to_radians()) * self.world.q)
            }
        };
        Some(self.place.inv() * w)
    }
}

/// Handles of what is picked.
pub fn handles(a: &Anim, b: &Bound, eye: &Eye) -> Vec<(Handle, Vec<Pos2>)> {
    let Some((place, x, _)) = a.active().filter(|_| !a.playing).and_then(|w| anim::value(b, w, a.frame)) else {
        return Vec::new();
    };
    let w = place * x;
    let at = Xf::new(w.p, if a.local { w.q } else { Quat::IDENTITY });
    let k = eye.studs(w.p, 78.0);
    match a.tool {
        Tool::Move => arrows(eye, at, k),
        Tool::Rotate => rings(eye, at, k),
        _ => Vec::new(),
    }
}

/// Dots of the joints, to pick the ones behind others.
pub fn dots(b: &Bound, frame: f64, eye: &Eye) -> Vec<(NodeId, Pos2)> {
    let pose = b.pose(frame);
    let now = b.transforms(frame);
    let at = |j: &creativity_scene::rig::Joint| Some((*pose.get(&j.part0)? * Xf::from(j.c0) * now.get(&j.id).copied().unwrap_or(Xf::ID)).p);
    b.rig.joints.iter().filter_map(|j| Some((j.id.clone(), eye.at(at(j)?)?))).collect()
}

/// Bones of the rig in a pose: from each joint to the ones after it.
fn skeleton(b: &Bound, pose: &BTreeMap<NodeId, Xf>) -> Vec<(Vec3, Vec3)> {
    let mut out = Vec::new();
    for j in &b.rig.joints {
        let (Some(p0), Some(p1)) = (pose.get(&j.part0), pose.get(&j.part1)) else {
            continue;
        };
        let here = (*p0 * Xf::from(j.c0)).p;
        let next: Vec<Vec3> = b.rig.joints.iter().filter(|k| k.part0 == j.part1).map(|k| (*p1 * Xf::from(k.c0)).p).collect();
        match next.is_empty() {
            true => out.push((here, p1.p)),
            false => out.extend(next.into_iter().map(|n| (here, n))),
        }
    }
    out
}

fn camera(a: &Anim, b: Option<&Bound>) -> Camera {
    let shot = b.filter(|_| a.through).and_then(|b| b.clip.camera(a.frame));
    shot.map_or(a.orbit.camera(), |(at, fov)| Camera { at, fov: fov as f32 })
}

pub fn eye(a: &Anim, b: Option<&Bound>) -> Eye {
    Eye::new(camera(a, b), a.area)
}

pub fn canvas(app: &mut App, ui: &mut egui::Ui) {
    let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
    let area = resp.rect;
    let painter = painter.with_clip_rect(area);
    painter.rect_filled(area, 0.0, Color32::from_rgb(30, 30, 30));
    let ctx = ui.ctx().clone();
    let (images, meshes, grid, snap) = (app.images.clone(), app.meshes.clone(), app.grid3, app.snap3);
    let Some(i) = app.an().and_then(|a| app.anims.iter().position(|x| x.id() == a.id())) else {
        return;
    };
    let project = app.open.as_ref().map(|o| &o.s.project);
    let others: u64 = app.anims.iter().map(|a| a.s.doc.revision).sum();
    let b = match anim::bound(&app.scenes, &app.anims, &app.anims[i].s.doc) {
        Ok(b) => b,
        Err(e) => {
            painter.text(area.center(), egui::Align2::CENTER_CENTER, format!("{}. Elige otro rig en el panel Animaciones.", crate::design::upper(&e)), egui::FontId::proportional(13.0), theme::WARN);
            return;
        }
    };
    let a = &mut app.anims[i];
    a.area = area;
    let posed = b.scene_at(a.frame);
    if std::mem::take(&mut a.fit) {
        let ids: Vec<NodeId> = match a.active() {
            Some((Kind::Joint, j)) => b.rig.joints.iter().filter(|x| &x.id == j).map(|x| x.part1.clone()).collect(),
            Some((Kind::Prop | Kind::Model, p)) => vec![p.clone()],
            _ => vec![b.clip.rig.clone()],
        };
        // A bone has no size of its own.
        if let Some((lo, hi)) = scene::bounds(&posed, &ids, Xf::ID).or_else(|| scene::bounds(&posed, std::slice::from_ref(&b.clip.rig), Xf::ID)) {
            let cam = render::frame(lo, hi, a.orbit.turn(), crate::scene::FOV, area.width() / area.height().max(1.0), 0.14);
            a.orbit.target = (lo + hi) / 2.0;
            a.orbit.dist = cam.at.p.distance(a.orbit.target).max(0.5);
            a.through = false;
        }
    }
    let view = eye(a, Some(&b));
    let before = a.orbit;
    let busy = navigate(&mut a.orbit, ui, &resp, &view);
    if a.orbit != before {
        a.through = false;
    }
    let view = eye(a, Some(&b));
    draw(a, &b, &posed, &Ctx { project, images: &images, meshes: &meshes }, &ctx, &view, grid, busy, others, &painter);

    let frame = a.frame;
    if a.trails {
        for w in &a.who {
            trail(&b, w, &view, frame, &painter);
        }
    }
    if a.ghosts {
        ghosts(&b, &view, frame, &painter);
    }
    bones(&b, &view, frame, &painter);
    let goals = goals(&b, frame, &view);
    for (id, at, part) in &goals {
        let on = a.who.iter().any(|w| &w.1 == id);
        let color = if on { MARK } else { theme::OK };
        if let Some(p) = part {
            painter.line_segment([*p, *at], Stroke::new(1.2, color.gamma_multiply(0.7)));
        }
        painter.rect(Rect::from_center_size(*at, Vec2::splat(if on { 12.0 } else { 10.0 })), 2.0, color.gamma_multiply(0.25), Stroke::new(1.5, color), StrokeKind::Middle);
    }
    let dots = dots(&b, frame, &view);
    for (j, p) in &dots {
        let on = a.who.iter().any(|w| &w.1 == j);
        painter.circle(*p, if on { 5.0 } else { 3.0 }, if on { MARK } else { Color32::from_white_alpha(150) }, Stroke::new(1.0, Color32::from_black_alpha(180)));
    }
    let hs = handles(a, &b, &view);
    let hover = resp.hover_pos().filter(|_| a.drag.is_none()).and_then(|p| hit(&hs, p));
    draw_handles(&painter, &hs, hover);
    if let Some((_, _, name)) = a.active().and_then(|w| anim::value(&b, w, frame)) {
        painter.text(area.left_top() + Vec2::new(12.0, 10.0), egui::Align2::LEFT_TOP, name, theme::bold(13.0), MARK);
    }
    corner(&painter, &view);
    if a.through {
        painter.rect_stroke(area.shrink(1.0), 0.0, Stroke::new(1.5, MARK), StrokeKind::Inside);
    }

    let mut set: Option<(Who, Xf)> = None;
    if !busy {
        let mods = ui.input(|i| i.modifiers);
        let add = mods.command || mods.shift;
        let found = |p: Pos2| -> Option<Who> {
            if let Some(g) = goals.iter().find(|g| g.1.distance(p) < 8.0) {
                return Some((Kind::Goal, g.0.clone()));
            }
            let near = dots.iter().map(|(j, d)| (j, d.distance(p))).filter(|x| x.1 < 6.0).min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((j, _)) = near {
                return Some((Kind::Joint, j.clone()));
            }
            let (from, dir) = view.ray(p);
            let roots: Vec<NodeId> = roots(&posed);
            let c = Ctx { project, images: &images, meshes: &meshes };
            render::pick(&posed, &c, &roots, from, dir).map(|h| anim::who_of(&b, &h.id))
        };
        if resp.drag_started_by(PointerButton::Primary) {
            let p = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
            let start = p.and_then(|p| Some((p, hit(&hs, p)?)));
            if let (Some((p, h)), Some(who)) = (start, a.active().cloned()) {
                if let Some((place, x, _)) = anim::value(&b, &who, frame) {
                    let world = place * x;
                    let q = if a.local { world.q } else { Quat::IDENTITY };
                    let motion = match h {
                        Handle::Move(k) => along(world.p, q * AXES[k], view.ray(p)).map(|from| Motion::Axis { axis: q * AXES[k], from }),
                        Handle::Rotate(k) => on_plane(world.p, q * AXES[k], view.ray(p)).map(|f| Motion::Turn { axis: q * AXES[k], from: f - world.p }),
                        _ => None,
                    };
                    a.drag = motion.map(|motion| Drag { motion, who, place, world, start: p, moved: false });
                }
            }
        }
        if resp.dragged_by(PointerButton::Primary) {
            if let (Some(d), Some(p)) = (&mut a.drag, resp.interact_pointer_pos()) {
                d.moved |= d.start.distance(p) >= 4.0;
                if d.moved {
                    set = d.value(&view, p, snap).map(|x| (d.who.clone(), x));
                }
            }
        }
        if resp.drag_stopped_by(PointerButton::Primary) {
            a.drag = None;
        }
        if let (true, Some(p)) = (resp.clicked(), resp.interact_pointer_pos()) {
            if hit(&hs, p).is_none() {
                match found(p) {
                    Some(w) if add && a.who.contains(&w) => a.who.retain(|x| x != &w),
                    Some(w) if add => a.who.push(w),
                    Some(w) => a.who = vec![w],
                    None if !add => a.who.clear(),
                    None => {}
                }
                // Its settings, with its goal.
                a.sel = a.who.iter().filter(|w| w.0 == Kind::Goal).map(|w| w.1.clone()).collect();
                app.reveal = true;
            }
        }
    }
    references(app, i, frame, area, &painter, &ctx);
    if let Some((w, x)) = set {
        app.a_set(&w, x, Some("drag"));
    }
}

fn roots(d: &Document) -> Vec<NodeId> {
    d.roots.iter().filter(|r| d.nodes[*r].class != "Render").cloned().collect()
}

#[allow(clippy::too_many_arguments)]
fn draw(a: &mut Anim, b: &Bound, posed: &Document, c: &Ctx, ctx: &egui::Context, eye: &Eye, grid: bool, busy: bool, others: u64, p: &egui::Painter) {
    let sel: BTreeSet<NodeId> = a
        .who
        .iter()
        .filter_map(|w| match w.0 {
            Kind::Joint => b.rig.joints.iter().find(|j| j.id == w.1).map(|j| j.part1.clone()),
            Kind::Prop => Some(w.1.clone()),
            _ => None,
        })
        .collect();
    let moving = a.drag.is_some() || a.playing || busy || ctx.input(|i| i.smooth_scroll_delta().y != 0.0);
    let ppp = ctx.pixels_per_point() * if a.slow && moving { 0.5 } else { 1.0 };
    let px = [(eye.area.width() * ppp).round().max(1.0) as u32, (eye.area.height() * ppp).round().max(1.0) as u32];
    let key = Key { rev: (a.s.doc.revision, b.scene.revision, others), frame: a.frame, camera: eye.camera, size: px, grid, sel };
    if !a.cache.as_ref().is_some_and(|(k, _)| *k == key) {
        let t = std::time::Instant::now();
        let v = View { camera: eye.camera, width: px[0], height: px[1], mode: Mode::Shaded, light: Light::default(), background: [0.14, 0.15, 0.17, 1.0], grid, selected: &key.sel, marked: &Default::default() };
        let img = render::render(posed, c, &roots(posed), &v);
        if !(a.slow && moving) {
            a.slow = t.elapsed().as_millis() > 25;
        }
        match &mut a.cache {
            Some((k, t)) if k.size == px => {
                t.set(egui::ColorImage::from_rgba_unmultiplied([px[0] as usize, px[1] as usize], img.as_raw()), egui::TextureOptions::LINEAR);
                *k = key;
            }
            _ => a.cache = Some((key, crate::gcanvas::texture(ctx, "anim", &img))),
        }
    }
    if let Some((_, t)) = &a.cache {
        p.image(t.id(), eye.area, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    }
    if a.slow && moving {
        ctx.request_repaint_after(std::time::Duration::from_millis(60));
    }
}

/// Where something goes along the clip, with its keys.
fn trail(b: &Bound, w: &Who, eye: &Eye, frame: f64, p: &egui::Painter) {
    let n = (b.clip.length * 2.0).ceil().clamp(2.0, 240.0) as usize;
    let at = |f: f64| anim::place(b, w, f).and_then(|v| eye.at(v));
    let path: Vec<Pos2> = (0..=n).filter_map(|i| at(b.clip.length * i as f64 / n as f64)).collect();
    p.add(egui::Shape::line(path, Stroke::new(1.6, theme::ACCENT)));
    for k in b.clip.all().into_iter().filter(|(o, _, t)| t.target == w.1 || *o == Some(&w.1) || t.kind == w.0 && w.0 == Kind::Camera).flat_map(|t| &t.2.keys) {
        if let Some(c) = at(k.frame) {
            p.circle_filled(c, 3.0, theme::ACCENT);
        }
    }
    if let Some(c) = at(frame) {
        p.circle_stroke(c, 5.0, Stroke::new(1.5, MARK));
    }
}

/// Goals of the constraints: which, where, and the part each one pulls.
fn goals(b: &Bound, frame: f64, eye: &Eye) -> Vec<(NodeId, Pos2, Option<Pos2>)> {
    let pose = b.pose(frame);
    let on = b.clip.constraints.iter().filter(|c| c.enabled);
    on.filter_map(|c| Some((c.id.clone(), eye.at(b.goal_at(c, frame)?.p)?, b.joint(&c.target).and_then(|j| eye.at(pose.get(&j.part1)?.p))))).collect()
}

/// Bones are inside the mesh they move: they are drawn over it.
fn bones(b: &Bound, eye: &Eye, frame: f64, p: &egui::Painter) {
    if b.rig.joints.iter().any(|j| j.id == j.part1) {
        for (x, y) in skeleton(b, &b.pose(frame)) {
            if let (Some(x), Some(y)) = (eye.at(x), eye.at(y)) {
                p.line_segment([x, y], Stroke::new(1.5, theme::OK.gamma_multiply(0.6)));
            }
        }
    }
}

/// Two keys before, two after.
fn ghosts(b: &Bound, eye: &Eye, frame: f64, p: &egui::Painter) {
    let keys = b.clip.key_frames();
    let past: Vec<f64> = keys.iter().rev().copied().filter(|f| *f < frame - 0.01).take(2).collect();
    let next: Vec<f64> = keys.iter().copied().filter(|f| *f > frame + 0.01).take(2).collect();
    for (list, color) in [(past, Color32::from_rgb(120, 170, 255)), (next, Color32::from_rgb(255, 160, 90))] {
        for (i, f) in list.into_iter().enumerate() {
            let s = Stroke::new(2.0, color.gamma_multiply(if i == 0 { 0.75 } else { 0.4 }));
            for (x, y) in skeleton(b, &b.pose(f)) {
                if let (Some(x), Some(y)) = (eye.at(x), eye.at(y)) {
                    p.line_segment([x, y], s);
                }
            }
        }
    }
}

fn references(app: &mut App, i: usize, frame: f64, area: Rect, p: &egui::Painter, ctx: &egui::Context) {
    let refs: Vec<_> = app.anims[i].s.doc.nodes.values().filter(|n| n.class == "Reference").cloned().collect();
    for n in refs {
        let (from, to) = (schema::num(&n, "From"), schema::num(&n, "To"));
        if frame < from || to > 0.0 && frame > to {
            continue;
        }
        let Some(t) = n.meta.local_image.as_ref().and_then(|rel| app.texture(ctx, rel)) else {
            continue;
        };
        let at = schema::vec2(&n, "Position");
        let w = area.width() * schema::num(&n, "Width") as f32;
        let size = t.resolution_vec2();
        let r = Rect::from_min_size(area.lerp_inside(Vec2::new(at.x as f32, at.y as f32)), Vec2::new(w, w * size.y / size.x.max(1.0)));
        p.image(t.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE.gamma_multiply(1.0 - schema::num(&n, "Transparency") as f32));
        if app.anims[i].sel.contains(&n.id) {
            p.rect_stroke(r, 0.0, Stroke::new(1.5, theme::ACCENT), StrokeKind::Outside);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_around_a_world_axis_is_written_in_the_joint() {
        let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let eye = Eye::new(crate::scene::Orbit { yaw: 0.0, pitch: 0.0, target: Vec3::ZERO, dist: 10.0 }.camera(), area);
        // The joint is turned a quarter around Y: a world turn around Z is one around its X.
        let place = Xf::new(Vec3::ZERO, Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
        let from = eye.at(Vec3::X).unwrap();
        let d = Drag { motion: Motion::Turn { axis: Vec3::Z, from: on_plane(Vec3::ZERO, Vec3::Z, eye.ray(from)).unwrap() }, who: (Kind::Joint, NodeId::from_raw("j")), place, world: place, start: from, moved: true };
        let x = d.value(&eye, eye.at(Vec3::Y).unwrap(), (0.0, 0.0)).unwrap();
        let (axis, angle) = x.q.to_axis_angle();
        assert!((angle.to_degrees() - 90.0).abs() < 0.5 && (axis - Vec3::NEG_X).length().min((axis - Vec3::X).length()) < 0.02, "{axis} {angle}");
        let world = place * x;
        assert!((world.q * (place.q.inverse() * Vec3::X) - Vec3::Y).length() < 0.02);
    }
}
