//! Monitor of a sequence: the picture at the playhead, and handles to move
//! and scale what is selected.

use crate::app::App;
use crate::theme;
use crate::video::Shown;
use crate::vplay::{Ask, Preview};
use creativity_core::NodeId;
use creativity_timeline::seq::{Item, Prop};
use creativity_timeline::{ops, Stage};
use egui::{Align2, Color32, FontId, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

#[derive(Clone)]
pub struct Grip {
    pub id: NodeId,
    /// Scaling from the centre instead of moving.
    scale: bool,
    from: Pos2,
    was: [f64; 2],
    /// Centre in the window.
    center: Pos2,
}

/// Where the picture is drawn.
fn place(area: Rect, w: u32, h: u32) -> Rect {
    let (w, h) = (w as f32, h as f32);
    let k = ((area.width() - 24.0) / w).min((area.height() - 24.0) / h).max(0.01);
    Rect::from_center_size(area.center(), Vec2::new(w, h) * k)
}

/// Corners of an item in the window.
pub fn corners(stage: &Stage, b: &Shown, i: &Item, t: i64, view: Rect) -> Option<[Pos2; 4]> {
    let (c, size, turn) = stage.bounds(&b.seq, &b.doc, i, t)?;
    let k = view.width() / b.seq.width as f32;
    let center = view.min + Vec2::new(c[0] as f32, c[1] as f32) * k;
    let rot = egui::emath::Rot2::from_angle((turn as f32).to_radians());
    let h = Vec2::new(size[0] as f32, size[1] as f32) * k / 2.0;
    Some([(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| center + rot * Vec2::new(h.x * x, h.y * y)))
}

fn inside(q: &[Pos2; 4], p: Pos2) -> bool {
    (0..4).all(|i| {
        let (a, b) = (q[i], q[(i + 1) % 4]);
        (b - a).x * (p - a).y - (b - a).y * (p - a).x >= 0.0
    })
}

pub fn canvas(app: &mut App, ui: &mut Ui) {
    let (resp, p) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
    let area = resp.rect;
    let p = p.with_clip_rect(area);
    let Some((stamp, stage)) = app.v_stage() else {
        return;
    };
    let ctx = ui.ctx().clone();
    let Some(v) = app.vd_mut() else { return };
    let Some(b) = v.shown() else { return };
    let view = place(area, b.seq.width, b.seq.height);
    v.view_area = view;
    let (t, playing, id, sel) = (v.t, v.playing, v.id().clone(), v.sel.clone());
    let empty = b.seq.length() == 0;
    // As many pixels as are seen, in steps, and fewer while it plays and
    // the machine cannot keep up.
    let preview = app.vinputs.preview.get_or_insert_with(|| Preview::new(&ctx));
    preview.poll(&ctx);
    let full = ((view.width() * ctx.pixels_per_point() / 160.0).ceil() * 160.0).min(b.seq.width as f32).max(16.0);
    let slow = playing && preview.took.as_secs_f64() > 1.2 / b.seq.rate.fps();
    let width = if slow || v_moving(app) { (full / 2.0).max(160.0).min(full) } else { full } as u32;
    let preview = app.vinputs.preview.as_mut().unwrap();
    if !empty {
        preview.want(Ask { key: (id.clone(), b.stamp, stamp, t, width), stage: stage.clone(), seq: b.seq.clone(), doc: b.doc.clone() }, playing);
    }
    p.rect_filled(area, 0.0, Color32::from_rgb(28, 28, 28));
    p.rect_filled(view, 0.0, Color32::BLACK);
    let shown = preview.shown.as_ref().filter(|s| s.0 .0 == id && !empty).map(|s| s.1.id());
    if let Some(tex) = shown {
        p.image(tex, view, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    }
    p.rect_stroke(view, 0.0, Stroke::new(1.0, theme::LINE), StrokeKind::Outside);
    if empty {
        p.text(view.center(), Align2::CENTER_CENTER, "Arrastra aquí vídeos, sonidos o imágenes,\no añádelos desde el panel Vídeos", FontId::proportional(14.0), theme::MUTED);
    }
    if let Some(e) = &preview.error {
        let bar = Rect::from_min_max(view.left_bottom() - Vec2::new(0.0, 26.0), view.right_bottom());
        p.rect_filled(bar, 0.0, Color32::from_black_alpha(200));
        p.with_clip_rect(bar).text(bar.left_center() + Vec2::new(8.0, 0.0), Align2::LEFT_CENTER, crate::design::upper(e), FontId::proportional(12.0), theme::ERR);
    }
    // Preparing the sound of something long takes a while the first time.
    if playing && app.vinputs.player.as_ref().is_some_and(|x| x.1.at().is_none()) {
        p.text(view.center_bottom() - Vec2::new(0.0, 14.0), Align2::CENTER_BOTTOM, "Preparando el sonido…", FontId::proportional(13.0), theme::TEXT);
    }
    resp.context_menu(|ui| {
        if ui.button("Guardar esta imagen en exports/").clicked() {
            app.v_still();
            ui.close();
        }
    });
    handles(app, ui, &resp, &p, &b, &stage, view, &sel);
}

fn v_moving(app: &App) -> bool {
    app.vd().is_some_and(|v| v.grip.is_some() || matches!(v.drag, Some(crate::vtime::Drag::Scrub)))
}

#[allow(clippy::too_many_arguments)]
fn handles(app: &mut App, ui: &Ui, resp: &egui::Response, p: &egui::Painter, b: &Shown, stage: &Stage, view: Rect, sel: &[NodeId]) {
    let v = app.vd().unwrap();
    let t = v.t;
    let seen: Vec<(&Item, [Pos2; 4])> =
        b.seq.lanes.iter().filter(|l| !l.audio && l.enabled && !l.locked).flat_map(|l| &l.items).filter(|i| i.enabled && i.covers(t)).filter_map(|i| Some((i, corners(stage, b, i, t, view)?))).collect();
    let active = seen.iter().rev().find(|(i, _)| sel.contains(&i.id));
    if let (Some((_, q)), false) = (active, v.playing) {
        p.add(egui::Shape::closed_line(q.to_vec(), Stroke::new(1.5, theme::ACCENT)));
        for c in q {
            p.rect(Rect::from_center_size(*c, Vec2::splat(8.0)), 1.0, Color32::WHITE, Stroke::new(1.0, theme::ACCENT), StrokeKind::Inside);
        }
    }
    let (pos, pressed, released, shift) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.button_pressed(PointerButton::Primary), i.pointer.button_released(PointerButton::Primary), i.modifiers.shift));
    let Some(at) = pos else { return };
    if pressed && resp.is_pointer_button_down_on() && !v.playing && v.grip.is_none() {
        let corner = active.filter(|(_, q)| q.iter().any(|c| c.distance(at) < 8.0));
        let grab = corner.map(|x| (x, true)).or_else(|| active.filter(|(_, q)| inside(q, at)).map(|x| (x, false))).or_else(|| seen.iter().rev().find(|(_, q)| inside(q, at)).map(|x| (x, false)));
        let grip = grab.map(|((i, q), scale)| Grip { id: i.id.clone(), scale, from: at, was: i.value(if scale { Prop::Scale } else { Prop::Position }, t), center: q[0] + (q[2] - q[0]) / 2.0 });
        let v = app.vd_mut().unwrap();
        match &grip {
            Some(g) if !v.sel.contains(&g.id) => v.sel = vec![g.id.clone()],
            None => v.sel.clear(),
            _ => {}
        }
        v.grip = grip;
        return;
    }
    let Some(g) = v.grip.clone() else { return };
    if g.from.distance(at) > 3.0 || v.ghost.is_some() {
        let value = if g.scale {
            let k = (at.distance(g.center) / g.from.distance(g.center).max(1.0)) as f64;
            (Prop::Scale, g.was.map(|w| (w * k).clamp(-100.0, 100.0)))
        } else {
            let mut d = at - g.from;
            // One axis at a time.
            if shift {
                d = if d.x.abs() > d.y.abs() { Vec2::new(d.x, 0.0) } else { Vec2::new(0.0, d.y) };
            }
            let mut to = [g.was[0] + (d.x / view.width()) as f64, g.was[1] + (d.y / view.height()) as f64];
            for (x, long) in to.iter_mut().zip([view.width(), view.height()]) {
                if (*x - 0.5).abs() * (long as f64) < 6.0 {
                    *x = 0.5;
                }
            }
            (Prop::Position, to)
        };
        let v = app.vd_mut().unwrap();
        let res = ops::set_value(&v.s.doc, &g.id, value.0, t, value.1);
        v.propose(res);
    }
    if released {
        app.v_commit();
    }
}

impl App {
    /// The picture at the playhead as a file.
    pub fn v_still(&mut self) {
        let Some(stage) = self.v_export_stage() else {
            return;
        };
        let Some(v) = self.vd_mut() else { return };
        let Some(b) = v.base() else { return };
        let (doc, t) = (b.doc.clone(), v.t);
        let id = self.jobs.spawn(format!("{}: imagen", doc.name), move |ctx| {
            ctx.progress(0.1, "dibujando")?;
            creativity_timeline::flow::still(&stage, &doc, t, b.seq.width).map(|p| p.display().to_string())
        });
        self.vinputs.jobs.push(id);
        self.job_kinds.push((id, crate::app::JobKind::VideoOut));
    }
}
