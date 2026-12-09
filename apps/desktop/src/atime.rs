//! Timeline of an animation: ruler, markers, dope sheet and curves.

use crate::anim::{self, Anim, Who};
use crate::app::App;
use crate::theme;
use creativity_animation::clip::{Clip, ClipRef, Kind, Track};
use creativity_animation::ease::Ease;
use creativity_animation::ops;
use creativity_core::{NodeId, Value, Vector2};
use creativity_graphics::temporal::EASES;
use creativity_scene::xf::{from_euler, Xf};
use egui::{Align2, Color32, FontId, PointerButton, Pos2, Rect, Sense, Stroke, Ui, Vec2};

pub const NAMES: f32 = 176.0;
pub const RULER: f32 = 24.0;
pub const ROW: f32 = 20.0;
const CHANNELS: [&str; 6] = ["Posición X", "Posición Y", "Posición Z", "Giro X", "Giro Y", "Giro Z"];
const BODY: Color32 = Color32::from_rgb(34, 34, 34);
const PLAYHEAD: Color32 = Color32::from_rgb(255, 90, 90);

/// Where things are: time across, rows down.
#[derive(Clone, Copy)]
pub struct Geo {
    pub area: Rect,
    span: (f64, f64),
    scroll: f32,
}

impl Geo {
    pub fn new(area: Rect, a: &Anim) -> Self {
        Self { area, span: a.span, scroll: a.scroll }
    }
    pub fn left(&self) -> f32 {
        self.area.left() + NAMES
    }
    fn width(&self) -> f32 {
        (self.area.right() - self.left()).max(1.0)
    }
    pub fn x(&self, frame: f64) -> f32 {
        self.left() + ((frame - self.span.0) / (self.span.1 - self.span.0)) as f32 * self.width()
    }
    pub fn frame(&self, x: f32) -> f64 {
        self.span.0 + ((x - self.left()) / self.width()) as f64 * (self.span.1 - self.span.0)
    }
    /// Row 0 has the markers, row 1 every key; tracks follow.
    pub fn y(&self, row: usize) -> f32 {
        let top = self.area.top() + RULER + (row as f32 + 0.5) * ROW;
        if row < 2 {
            top
        } else {
            top - self.scroll
        }
    }
    fn body(&self) -> Rect {
        Rect::from_min_max(Pos2::new(self.left(), self.area.top() + RULER), self.area.max)
    }
    /// Part that scrolls.
    fn tracks(&self) -> Rect {
        Rect::from_min_max(Pos2::new(self.area.left(), self.area.top() + RULER + 2.0 * ROW), self.area.max)
    }
}

pub enum Drag {
    Scrub,
    /// Keys and markers, by how many frames.
    Move {
        from: f64,
        by: f64,
    },
    Area {
        from: Pos2,
        add: bool,
    },
    /// Value of a key in a channel.
    Curve {
        key: NodeId,
        channel: usize,
        range: (f32, f32),
    },
    /// Tangent of a key: leaving it or arriving to the next.
    Tangent {
        key: NodeId,
        arrives: bool,
        ends: [f32; 2],
        frames: (f64, f64),
        range: (f32, f32),
    },
}

/// What a row under the markers shows.
pub enum What<'c> {
    /// What its keys animate, and the layer they are in.
    Track(&'c Track, Who, Option<&'c NodeId>),
    /// A clip in use, and the frame it ends at.
    Use(&'c ClipRef, f64),
    /// What the scene does at its instants.
    Cues,
}

pub struct Row<'c> {
    pub label: String,
    pub what: What<'c>,
}

/// Rows of a clip: what it uses first, then its keys.
pub fn rows<'c>(c: &'c Clip, end: &dyn Fn(&ClipRef) -> f64) -> Vec<Row<'c>> {
    let used = |of: &str, r: &'c ClipRef| Row { label: if of.is_empty() { r.name.clone() } else { format!("{of}: {}", r.name) }, what: What::Use(r, end(r)) };
    let mut out: Vec<Row> = c.refs.iter().map(|r| used("", r)).collect();
    out.extend(c.actors.iter().flat_map(|a| a.refs.iter().map(|r| used(&a.name, r))));
    if !c.cues.is_empty() {
        out.push(Row { label: "Avisos".into(), what: What::Cues });
    }
    for (owner, of, t) in c.all() {
        let layer = owner.filter(|o| c.layers.iter().any(|l| &l.id == *o));
        let who = match (owner, t.kind) {
            (Some(o), Kind::Goal) => (Kind::Goal, o.clone()),
            (Some(o), Kind::Model) => (Kind::Model, c.actors.iter().find(|a| &a.id == o).map_or(t.target.clone(), |a| a.rig.clone())),
            _ => (t.kind, t.target.clone()),
        };
        let label = if layer.is_some() {
            format!("{of}: {}", t.name)
        } else if owner.is_some() {
            of.to_string()
        } else {
            t.name.clone()
        };
        out.push(Row { label, what: What::Track(t, who, layer) });
    }
    out
}

/// Something that can be clicked.
#[derive(Clone)]
struct Spot {
    ids: Vec<NodeId>,
    frame: f64,
    at: Pos2,
    /// Where the bar of a clip in use ends.
    to: Option<f32>,
}

impl Spot {
    fn distance(&self, p: Pos2) -> f32 {
        match self.to {
            Some(to) if (self.at.y - p.y).abs() < ROW / 2.0 && (self.at.x..=to).contains(&p.x) => 7.0,
            Some(_) => f32::MAX,
            None => self.at.distance(p),
        }
    }
}

fn spots(c: &Clip, rows: &[Row], g: &Geo, shown: &dyn Fn(&NodeId, f64) -> f64) -> Vec<Spot> {
    let spot = |id: &NodeId, frame: f64, row: usize| Spot { ids: vec![id.clone()], frame, at: Pos2::new(g.x(shown(id, frame)), g.y(row)), to: None };
    let mut out: Vec<Spot> = c.markers.iter().map(|m| spot(&m.id, m.frame, 0)).collect();
    let mut all: Vec<(f64, Vec<NodeId>)> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        match &r.what {
            What::Track(t, ..) => {
                for k in &t.keys {
                    out.push(spot(&k.id, k.frame, i + 2));
                    all.push((shown(&k.id, k.frame), vec![k.id.clone()]));
                }
            }
            What::Use(r, end) => {
                let s = spot(&r.id, r.start, i + 2);
                let to = s.at.x + g.x(*end) - g.x(r.start);
                out.push(Spot { to: Some(to), ..s });
            }
            What::Cues => out.extend(c.cues.iter().map(|q| spot(&q.id, q.frame, i + 2))),
        }
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.dedup_by(|b, a| {
        let same = (a.0 - b.0).abs() < 1e-4;
        if same {
            a.1.append(&mut b.1);
        }
        same
    });
    out.extend(all.into_iter().map(|(f, ids)| Spot { ids, frame: f, at: Pos2::new(g.x(f), g.y(1)), to: None }));
    out
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
    let area = resp.rect;
    let painter = painter.with_clip_rect(area);
    let Some(a) = app.an() else { return };
    let Ok(c) = Clip::read(&a.s.doc) else { return };
    let ends: std::collections::HashMap<NodeId, f64> = match anim::bound(&app.scenes, &app.anims, &a.s.doc) {
        Ok(b) => c.refs.iter().chain(c.actors.iter().flat_map(|a| &a.refs)).filter_map(|r| Some((r.id.clone(), b.span(r)?.1))).collect(),
        Err(_) => Default::default(),
    };
    let rows = rows(&c, &|r| ends.get(&r.id).copied().unwrap_or(r.start + r.duration.max(1.0)));
    let a = app.an_mut().unwrap();
    a.time_area = area;
    let room = area.height() - RULER - (rows.len() + 2) as f32 * ROW;
    a.scroll = a.scroll.clamp(0.0, (-room).max(0.0) + if room < 0.0 { ROW } else { 0.0 });
    navigate(a, ui, &resp, &Geo::new(area, a));
    let g = Geo::new(area, a);
    painter.rect_filled(area, 0.0, BODY);
    ruler(&painter, &g, &c, a.frame);
    let by = match &a.sheet {
        Some(Drag::Move { by, .. }) => *by,
        _ => 0.0,
    };
    let sel = a.sel.clone();
    let shown = |id: &NodeId, f: f64| {
        if by != 0.0 && sel.contains(id) {
            (f + by).clamp(0.0, c.length)
        } else {
            f
        }
    };
    let all = spots(&c, &rows, &g, &shown);
    let curves = a.curves;
    let mut drawn = None;
    if curves {
        drawn = draw_curves(&painter, &g, a, &c);
    } else {
        sheet(&painter, &g, a, &c, &rows, &all);
    }
    markers(&painter, &g, a, &c, &shown);
    playhead(&painter, &g, a.frame, c.fps);
    if let Some(Drag::Area { from, .. }) = &a.sheet {
        let to = ui.input(|i| i.pointer.latest_pos()).unwrap_or(*from);
        painter.rect(Rect::from_two_pos(*from, to), 0.0, theme::ACCENT.gamma_multiply(0.12), Stroke::new(1.0, theme::ACCENT), egui::StrokeKind::Inside);
    }
    interact(app, ui, &resp, &g, &c, &rows, &all, drawn.as_ref());
    resp.context_menu(|ui| {
        menu(app, ui);
        let n = app.an().and_then(|a| a.sel.first().and_then(|i| a.s.doc.get(i)).cloned());
        crate::settings::advanced_node(app, ui, n.as_ref(), false);
    });
}

fn navigate(a: &mut Anim, ui: &Ui, resp: &egui::Response, g: &Geo) {
    let d = resp.drag_delta();
    if resp.dragged_by(PointerButton::Middle) {
        let by = d.x as f64 / g.width() as f64 * (a.span.1 - a.span.0);
        a.span = (a.span.0 - by, a.span.1 - by);
        a.scroll = (a.scroll - d.y).max(0.0);
    }
    if !resp.hovered() {
        return;
    }
    let (scroll, zoom, at) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta(), i.pointer.hover_pos()));
    if scroll.y != 0.0 {
        a.scroll = (a.scroll - scroll.y).max(0.0);
    }
    if scroll.x != 0.0 {
        let by = scroll.x as f64 / g.width() as f64 * (a.span.1 - a.span.0);
        a.span = (a.span.0 - by, a.span.1 - by);
    }
    if zoom != 1.0 {
        let f = at.map_or(a.frame, |p| g.frame(p.x));
        let k = 1.0 / zoom as f64;
        let (lo, hi) = (f + (a.span.0 - f) * k, f + (a.span.1 - f) * k);
        if (2.0..500_000.0).contains(&(hi - lo)) {
            a.span = (lo, hi);
        }
    }
}

fn ruler(p: &egui::Painter, g: &Geo, c: &Clip, frame: f64) {
    let top = Rect::from_min_max(g.area.min, Pos2::new(g.area.right(), g.area.top() + RULER));
    p.rect_filled(top, 0.0, theme::HEADER);
    let inside = p.with_clip_rect(Rect::from_min_max(Pos2::new(g.left(), g.area.top()), g.area.max));
    let dim = Color32::from_black_alpha(90);
    for r in [(g.left(), g.x(0.0)), (g.x(c.length), g.area.right())] {
        if r.1 > r.0 {
            inside.rect_filled(Rect::from_min_max(Pos2::new(r.0, g.area.top()), Pos2::new(r.1, g.area.bottom())), 0.0, dim);
        }
    }
    let per = (g.x(1.0) - g.x(0.0)).max(1e-4);
    let step = [1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 150.0, 300.0, 600.0, 1500.0, 3000.0, 9000.0].into_iter().find(|s| *s as f32 * per >= 46.0).unwrap_or(18_000.0f64);
    let mut f = (g.span.0 / step).ceil() * step;
    while f <= g.span.1 {
        let x = g.x(f);
        inside.vline(x, g.area.y_range(), Stroke::new(1.0, Color32::from_gray(50)));
        // The playhead says its own frame.
        if !(-22.0..22.0).contains(&(g.x(frame) - x)) {
            inside.text(Pos2::new(x + 3.0, g.area.top() + 4.0), Align2::LEFT_TOP, format!("{:.0}", f + 0.0), FontId::proportional(10.5), theme::MUTED);
        }
        f += step;
    }
    inside.vline(g.x(c.length), g.area.y_range(), Stroke::new(1.5, theme::ACCENT.gamma_multiply(0.7)));
}

fn name(p: &egui::Painter, g: &Geo, row: usize, text: &str, color: Color32, fill: Option<Color32>) {
    let r = Rect::from_center_size(Pos2::new(g.area.left() + NAMES / 2.0, g.y(row)), Vec2::new(NAMES, ROW));
    p.rect_filled(r, 0.0, fill.unwrap_or(theme::BG));
    p.with_clip_rect(r.intersect(p.clip_rect())).text(r.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, text, FontId::proportional(12.0), color);
}

fn diamond(p: &egui::Painter, at: Pos2, r: f32, fill: Color32) {
    p.add(egui::Shape::convex_polygon(vec![at - Vec2::Y * r, at + Vec2::X * r, at + Vec2::Y * r, at - Vec2::X * r], fill, Stroke::new(1.0, Color32::from_black_alpha(160))));
}

fn sheet(p: &egui::Painter, g: &Geo, a: &Anim, c: &Clip, rows: &[Row], all: &[Spot]) {
    let tracks = p.with_clip_rect(g.tracks());
    for (i, r) in rows.iter().enumerate() {
        let y = g.y(i + 2);
        let on = match &r.what {
            What::Track(_, who, layer) => a.who.contains(who) && (who.0 != Kind::Joint || *layer == a.layer.as_ref()),
            What::Use(r, _) => a.sel.contains(&r.id),
            What::Cues => false,
        };
        let row = Rect::from_min_max(Pos2::new(g.left(), y - ROW / 2.0), Pos2::new(g.area.right(), y + ROW / 2.0));
        if on {
            tracks.rect_filled(row, 0.0, theme::SELECT.gamma_multiply(0.5));
        }
        tracks.hline(row.x_range(), row.bottom(), Stroke::new(1.0, Color32::from_gray(45)));
        let enabled = match &r.what {
            What::Track(t, ..) => t.enabled,
            What::Use(r, _) => r.enabled,
            What::Cues => true,
        };
        name(&tracks, g, i + 2, &r.label, if enabled { theme::TEXT } else { Color32::from_gray(110) }, on.then_some(theme::SELECT));
        let What::Track(t, ..) = &r.what else {
            continue;
        };
        // A bar where something changes; blue where a curve will be baked.
        for w in t.keys.windows(2).filter(|w| w[0].x != w[1].x || w[0].fov != w[1].fov) {
            let color = match w[0].ease {
                Ease::Constant => continue,
                Ease::Linear => Color32::from_gray(90),
                _ => theme::ACCENT.gamma_multiply(0.8),
            };
            tracks.line_segment([Pos2::new(g.x(w[0].frame), y), Pos2::new(g.x(w[1].frame), y)], Stroke::new(2.0, color));
        }
    }
    let body = g.body();
    let inside = p.with_clip_rect(body);
    let fixed = Rect::from_min_max(g.area.min, Pos2::new(g.area.right(), g.tracks().top()));
    let keys = p.with_clip_rect(Rect::from_min_max(body.min, g.area.max).intersect(g.tracks()));
    for s in all.iter().skip(c.markers.len()) {
        let on = s.ids.iter().any(|i| a.sel.contains(i));
        if let Some(to) = s.to {
            let Some(r) = rows.iter().find_map(|r| if let What::Use(u, _) = &r.what { (s.ids[0] == u.id).then_some(u) } else { None }) else {
                continue;
            };
            let bar = Rect::from_min_max(Pos2::new(s.at.x, s.at.y - ROW / 2.0 + 2.0), Pos2::new(to, s.at.y + ROW / 2.0 - 2.0));
            let color = if r.additive { theme::OK } else { theme::ACCENT };
            keys.rect(bar, 3.0, color.gamma_multiply(if r.enabled { 0.35 } else { 0.12 }), Stroke::new(if on { 2.0 } else { 1.0 }, if on { theme::WARN } else { color }), egui::StrokeKind::Inside);
            // The slopes of its fades.
            let w = g.x(1.0) - g.x(0.0);
            for (x, by) in [(bar.left(), r.fade_in as f32 * w), (bar.right(), -r.fade_out as f32 * w)] {
                if by != 0.0 {
                    keys.line_segment([Pos2::new(x, bar.bottom()), Pos2::new(x + by, bar.top())], Stroke::new(1.2, theme::TEXT));
                }
            }
            keys.with_clip_rect(bar.intersect(keys.clip_rect())).text(bar.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, &r.name, FontId::proportional(11.0), theme::TEXT);
            continue;
        }
        if let Some(q) = c.cues.iter().find(|q| q.id == s.ids[0]) {
            keys.circle(s.at, 5.0, if on { theme::WARN } else { theme::OK }, Stroke::new(1.0, Color32::from_black_alpha(160)));
            keys.text(s.at + Vec2::new(8.0, 0.0), Align2::LEFT_CENTER, &q.target, FontId::proportional(10.5), theme::MUTED);
            continue;
        }
        let top = s.at.y < fixed.bottom();
        diamond(
            if top { &inside } else { &keys },
            s.at,
            if top { 4.5 } else { 5.5 },
            if on {
                theme::WARN
            } else if top {
                theme::MUTED
            } else {
                Color32::from_gray(215)
            },
        );
    }
    name(p, g, 1, if c.all().is_empty() { "Sin claves" } else { "Todas las claves" }, theme::MUTED, Some(theme::BAR));
}

fn markers(p: &egui::Painter, g: &Geo, a: &Anim, c: &Clip, shown: &dyn Fn(&NodeId, f64) -> f64) {
    let inside = p.with_clip_rect(g.body());
    for m in &c.markers {
        let (x, y) = (g.x(shown(&m.id, m.frame)), g.y(0));
        let color = if a.sel.contains(&m.id) { theme::WARN } else { theme::OK };
        inside.add(egui::Shape::convex_polygon(vec![Pos2::new(x - 5.0, y - 7.0), Pos2::new(x + 5.0, y - 7.0), Pos2::new(x + 5.0, y + 1.0), Pos2::new(x, y + 7.0), Pos2::new(x - 5.0, y + 1.0)], color, Stroke::NONE));
        inside.text(Pos2::new(x + 8.0, y), Align2::LEFT_CENTER, &m.name, FontId::proportional(11.0), color);
    }
    name(p, g, 0, "Marcadores", theme::MUTED, Some(theme::BAR));
}

fn playhead(p: &egui::Painter, g: &Geo, frame: f64, fps: f64) {
    let inside = p.with_clip_rect(Rect::from_min_max(Pos2::new(g.left(), g.area.top()), g.area.max));
    let x = g.x(frame);
    inside.vline(x, g.area.y_range(), Stroke::new(1.5, PLAYHEAD));
    let text = format!("{frame:.0}");
    let gal = p.layout_no_wrap(text, theme::bold(11.0), Color32::WHITE);
    let r = Rect::from_center_size(Pos2::new(x, g.area.top() + 11.0), gal.size() + Vec2::new(8.0, 3.0));
    inside.rect_filled(r, 3.0, PLAYHEAD);
    inside.galley(r.center() - gal.size() / 2.0, gal, Color32::WHITE);
    p.text(g.area.left_top() + Vec2::new(10.0, RULER / 2.0), Align2::LEFT_CENTER, crate::anim::clock(frame, fps), theme::bold(12.0), theme::TEXT);
}

// ---- curves -----------------------------------------------------------------

/// What the curve view shows, to find what is under the pointer.
pub struct Curves {
    /// Key, frame and its value in each channel.
    keys: Vec<(NodeId, f64, [f32; 6])>,
    range: (f32, f32),
    view: Rect,
}

impl Curves {
    fn y(&self, v: f32) -> f32 {
        self.view.bottom() - (v - self.range.0) / (self.range.1 - self.range.0) * self.view.height()
    }
    #[cfg(test)]
    pub fn spot(&self, g: &Geo, key: &NodeId, channel: usize) -> Pos2 {
        let k = self.keys.iter().find(|k| &k.0 == key).unwrap();
        Pos2::new(g.x(k.1), self.y(k.2[channel]))
    }
    fn v(&self, y: f32) -> f32 {
        self.range.0 + (self.view.bottom() - y) / self.view.height() * (self.range.1 - self.range.0)
    }
}

fn shown_track<'c>(a: &Anim, c: &'c Clip) -> Option<&'c Track> {
    match a.active() {
        Some(w) => anim::track(c, a.layer.as_ref(), w),
        None => c.tracks.first(),
    }
}

/// Curves of a track, sampled also at its keys.
pub fn curves(t: &Track, g: &Geo, channels: [bool; 6], keep: Option<(f32, f32)>) -> (Curves, Vec<(f64, [f32; 6])>) {
    let (lo, hi) = (g.span.0.max(0.0), g.span.1);
    let n = (g.width() / 4.0).ceil().clamp(8.0, 600.0) as usize;
    let mut frames: Vec<f64> = (0..=n).map(|i| lo + (hi - lo) * i as f64 / n as f64).chain(t.keys.iter().map(|k| k.frame)).collect();
    frames.sort_by(f64::total_cmp);
    frames.dedup();
    let values = t.channels(frames.iter().copied());
    let line: Vec<(f64, [f32; 6])> = frames.into_iter().zip(values).collect();
    let keys: Vec<_> = t.keys.iter().filter_map(|k| line.iter().find(|l| l.0 == k.frame).map(|l| (k.id.clone(), k.frame, l.1))).collect();
    let (mut a, mut b) = (f32::MAX, f32::MIN);
    for (_, v) in &line {
        for (v, _) in v.iter().zip(channels).filter(|x| x.1) {
            (a, b) = (a.min(*v), b.max(*v));
        }
    }
    if a > b {
        (a, b) = (-1.0, 1.0);
    }
    let pad = ((b - a) * 0.15).max(0.5);
    let range = keep.unwrap_or((a - pad, b + pad));
    let view = Rect::from_min_max(Pos2::new(g.left(), g.area.top() + RULER + ROW), g.area.max);
    (Curves { keys, range, view }, line)
}

fn draw_curves(p: &egui::Painter, g: &Geo, a: &Anim, c: &Clip) -> Option<Curves> {
    for (i, n) in CHANNELS.iter().enumerate() {
        let on = a.channels[i];
        name(p, g, i + 1, "", theme::TEXT, Some(if on { theme::BAR } else { theme::BG }));
        let y = g.y(i + 1);
        p.circle_filled(Pos2::new(g.area.left() + 14.0, y), 4.0, if on { color(i) } else { Color32::from_gray(80) });
        p.text(Pos2::new(g.area.left() + 26.0, y), Align2::LEFT_CENTER, n, FontId::proportional(12.0), if on { theme::TEXT } else { theme::MUTED });
    }
    let Some(t) = shown_track(a, c).filter(|t| !t.keys.is_empty()) else {
        p.text(g.body().center(), Align2::CENTER_CENTER, "Selecciona algo con claves para ver sus curvas", FontId::proportional(12.5), theme::MUTED);
        return None;
    };
    let keep = match &a.sheet {
        Some(Drag::Curve { range, .. } | Drag::Tangent { range, .. }) => Some(*range),
        _ => None,
    };
    let (cv, line) = curves(t, g, a.channels, keep);
    let inside = p.with_clip_rect(cv.view);
    // Values at round steps.
    let step = [0.1, 0.5, 1.0, 5.0, 15.0, 45.0, 90.0, 360.0].into_iter().find(|s| (cv.range.1 - cv.range.0) / s <= 6.0).unwrap_or(1440.0);
    let mut v = (cv.range.0 / step).ceil() * step;
    while v <= cv.range.1 {
        inside.hline(cv.view.x_range(), cv.y(v), Stroke::new(1.0, Color32::from_gray(48)));
        inside.text(Pos2::new(cv.view.left() + 4.0, cv.y(v) - 1.0), Align2::LEFT_BOTTOM, format!("{}", (v * 10.0).round() / 10.0 + 0.0), FontId::proportional(10.0), theme::MUTED);
        v += step;
    }
    for i in (0..6).filter(|i| a.channels[*i]) {
        inside.add(egui::Shape::line(line.iter().map(|(f, v)| Pos2::new(g.x(*f), cv.y(v[i]))).collect(), Stroke::new(1.6, color(i))));
        for (id, f, v) in &cv.keys {
            diamond(&inside, Pos2::new(g.x(*f), cv.y(v[i])), 4.5, if a.sel.contains(id) { theme::WARN } else { color(i) });
        }
    }
    for (at, knob, _) in tangents(a, t, &cv, g) {
        inside.line_segment([at, knob], Stroke::new(1.0, theme::WARN));
        inside.circle_filled(knob, 4.0, theme::WARN);
    }
    p.text(g.area.right_top() + Vec2::new(-10.0, RULER + ROW / 2.0), Align2::RIGHT_CENTER, &t.name, theme::bold(12.0), theme::TEXT);
    Some(cv)
}

fn color(i: usize) -> Color32 {
    let c = crate::scanvas::COLORS[i % 3];
    if i < 3 {
        c
    } else {
        Color32::from_rgb(c.r() / 2 + 120, c.g() / 2 + 110, c.b() / 2 + 110)
    }
}

/// Knobs of the Bézier segments that leave the selected keys: anchor, knob
/// and what dragging it changes.
fn tangents(a: &Anim, t: &Track, cv: &Curves, g: &Geo) -> Vec<(Pos2, Pos2, Drag)> {
    let mut out = Vec::new();
    for (i, w) in t.keys.windows(2).enumerate().filter(|(_, w)| w[0].ease == Ease::Bezier && a.sel.contains(&w[0].id)) {
        let (Some(k0), Some(k1)) = (cv.keys.get(i), cv.keys.get(i + 1)) else {
            continue;
        };
        // The curve is shared by every channel: show it on the one that moves most.
        let moves = |c: usize| (k1.2[c] - k0.2[c]).abs();
        let Some(c) = (0..6).filter(|c| a.channels[*c] && moves(*c) > 1e-3).max_by(|x, y| moves(*x).total_cmp(&moves(*y))) else {
            continue;
        };
        let (v0, v1) = (k0.2[c], k1.2[c]);
        let at = |x: f32, y: f32| Pos2::new(g.x(k0.1 + (k1.1 - k0.1) * x as f64), cv.y(v0 + (v1 - v0) * y));
        let h = w[0].handles;
        let drag = |arrives| Drag::Tangent { key: w[0].id.clone(), arrives, ends: [v0, v1], frames: (k0.1, k1.1), range: cv.range };
        out.push((at(0.0, 0.0), at(h[0], h[1]), drag(false)));
        out.push((at(1.0, 1.0), at(h[2], h[3]), drag(true)));
    }
    out
}

// ---- pointer -----------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn interact(app: &mut App, ui: &mut Ui, resp: &egui::Response, g: &Geo, c: &Clip, rows: &[Row], all: &[Spot], cv: Option<&Curves>) {
    let mods = ui.input(|i| i.modifiers);
    let add = mods.command || mods.shift;
    let Some(a) = app.an_mut() else { return };
    let curves = a.curves;
    let under = |p: Pos2| -> Option<Spot> {
        let visible = |s: &&Spot| s.at.y < g.tracks().top() && (!curves || s.at.y < g.area.top() + RULER + ROW) || !curves && g.tracks().y_range().contains(s.at.y);
        let key = all.iter().filter(visible).filter(|s| s.distance(p) < 8.0).min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)));
        key.cloned().filter(|_| g.body().contains(p))
    };
    // Key and channel of a curve.
    let on_curve = |a: &Anim, p: Pos2| -> Option<(NodeId, usize, f64)> {
        let cv = cv.filter(|cv| cv.view.contains(p))?;
        let pts = cv.keys.iter().flat_map(|(id, f, v)| (0..6).filter(|i| a.channels[*i]).map(move |i| (id.clone(), i, *f, Pos2::new(g.x(*f), cv.y(v[i])))));
        pts.filter(|x| x.3.distance(p) < 8.0).min_by(|x, y| x.3.distance(p).total_cmp(&y.3.distance(p))).map(|x| (x.0, x.1, x.2))
    };
    let pick = |a: &mut Anim, ids: &[NodeId]| {
        if add && ids.iter().all(|i| a.sel.contains(i)) {
            a.sel.retain(|s| !ids.contains(s));
        } else {
            if !add {
                a.sel.clear();
            }
            a.sel.extend(ids.iter().filter(|i| !a.sel.contains(i)).cloned().collect::<Vec<_>>());
        }
        // The track of the first key is shown in the curves and the viewport.
        let of = rows.iter().find_map(|r| match &r.what {
            What::Track(t, w, l) if t.keys.iter().any(|k| ids.first() == Some(&k.id)) => Some((w, *l)),
            _ => None,
        });
        if let Some((w, l)) = of.filter(|_| ids.len() == 1) {
            show_track(a, w, l, add);
        }
    };
    let whole = |f: f64| if mods.alt { f } else { f.round() };
    if resp.drag_started_by(PointerButton::Primary) {
        if let Some(p) = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos()) {
            let tangent = cv.and_then(|cv| tangents(a, shown_track(a, c)?, cv, g).into_iter().find(|x| x.1.distance(p) < 8.0));
            a.sheet = if p.x < g.left() {
                None
            } else if p.y < g.area.top() + RULER {
                a.playing = false;
                Some(Drag::Scrub)
            } else if let Some((_, _, d)) = tangent {
                Some(d)
            } else if let Some((key, channel, _)) = on_curve(a, p) {
                pick_one(a, &key, add);
                Some(Drag::Curve { key, channel, range: cv.unwrap().range })
            } else if let Some(s) = under(p) {
                if !s.ids.iter().all(|i| a.sel.contains(i)) {
                    pick(a, &s.ids);
                }
                Some(Drag::Move { from: g.frame(p.x), by: 0.0 })
            } else {
                Some(Drag::Area { from: p, add })
            };
        }
    }
    let mut command = None;
    if resp.dragged_by(PointerButton::Primary) {
        if let Some(p) = resp.interact_pointer_pos() {
            match &mut a.sheet {
                Some(Drag::Scrub) => a.frame = whole(g.frame(p.x)).clamp(0.0, c.length),
                Some(Drag::Move { from, by }) => *by = whole(g.frame(p.x) - *from),
                Some(Drag::Curve { key, channel, .. }) => {
                    let found = cv.and_then(|cv| cv.keys.iter().find(|k| &k.0 == key).map(|k| (cv.v(p.y), k.2)));
                    if let Some((v, mut now)) = found {
                        now[*channel] = if *channel < 3 { (v * 100.0).round() / 100.0 } else { (v * 2.0).round() / 2.0 };
                        let x: Xf = from_euler([now[0], now[1], now[2]], [now[3], now[4], now[5]]).into();
                        command = Some((ops::set(key, "CFrame", Value::CFrame(x.into())), format!("curve:{key}")));
                    }
                }
                Some(Drag::Tangent { key, arrives, ends, frames, .. }) => {
                    if let Some(cv) = cv {
                        let x = ((g.frame(p.x) - frames.0) / (frames.1 - frames.0)).clamp(0.0, 1.0);
                        let y = ((cv.v(p.y) - ends[0]) / (ends[1] - ends[0])).clamp(-4.0, 5.0) as f64;
                        command = Some((ops::set(key, if *arrives { "HandleIn" } else { "HandleOut" }, Value::Vector2(Vector2 { x: x as f32, y: y as f32 })), format!("tangent:{key}")));
                    }
                }
                _ => {}
            }
        }
    }
    let mut moved = None;
    if resp.drag_stopped_by(PointerButton::Primary) {
        match a.sheet.take() {
            Some(Drag::Move { by, .. }) if by != 0.0 => moved = Some(by),
            Some(Drag::Area { from, add }) => {
                let to = resp.interact_pointer_pos().or(ui.input(|i| i.pointer.latest_pos())).unwrap_or(from);
                let r = Rect::from_two_pos(from, to);
                if !add {
                    a.sel.clear();
                }
                let dots: Vec<NodeId> = match cv {
                    Some(cv) => cv.keys.iter().filter(|(_, f, v)| (0..6).any(|i| a.channels[i] && r.contains(Pos2::new(g.x(*f), cv.y(v[i]))))).map(|k| k.0.clone()).collect(),
                    None => all.iter().filter(|s| r.contains(s.at) && s.ids.len() == 1 && s.at.y != g.y(1)).flat_map(|s| s.ids.clone()).collect(),
                };
                a.sel.extend(dots.into_iter().filter(|i| !a.sel.contains(i)).collect::<Vec<_>>());
            }
            _ => {}
        }
    }
    if resp.clicked() || resp.secondary_clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            let row = ((p.y - g.y(0) + ROW / 2.0) / ROW).floor() as i64;
            let right = resp.secondary_clicked();
            if p.x < g.left() {
                if p.y < g.area.top() + RULER {
                } else if curves && (1..=6).contains(&row) {
                    let i = row as usize - 1;
                    a.channels[i] = !a.channels[i];
                } else if !curves && g.tracks().contains(p) {
                    let i = ((p.y + a.scroll - g.area.top() - RULER) / ROW) as usize;
                    match i.checked_sub(2).and_then(|i| rows.get(i)).map(|r| &r.what) {
                        Some(What::Track(t, w, l)) => {
                            show_track(a, w, *l, add);
                            if right {
                                a.sel = vec![t.id.clone()];
                            }
                        }
                        Some(What::Use(r, _)) => (a.sel, a.who) = (vec![r.id.clone()], Vec::new()),
                        _ => {}
                    }
                }
            } else if p.y < g.area.top() + RULER {
                a.playing = false;
                a.frame = whole(g.frame(p.x)).clamp(0.0, c.length);
            } else if let Some((key, _, f)) = on_curve(a, p) {
                pick_one(a, &key, add);
                if resp.double_clicked() {
                    a.frame = f;
                }
            } else if let Some(s) = under(p) {
                if resp.double_clicked() {
                    (a.playing, a.frame) = (false, s.frame);
                } else if !(right && s.ids.iter().all(|i| a.sel.contains(i))) {
                    pick(a, &s.ids);
                }
            } else if !add && !right {
                a.sel.clear();
            }
        }
    }
    if let Some((c, key)) = command {
        app.a_exec_coalesced(c, Some(&key));
    }
    if let Some(by) = moved {
        app.a_edit(|d, a| ops::shift(d, &a.sel, by));
    }
}

/// Pick what a track animates, in its layer.
fn show_track(a: &mut Anim, w: &Who, layer: Option<&NodeId>, add: bool) {
    if !add {
        a.who.clear();
    }
    a.who.retain(|x| x != w);
    a.who.push(w.clone());
    if w.0 == Kind::Joint {
        a.layer = layer.cloned();
    }
}

fn pick_one(a: &mut Anim, key: &NodeId, add: bool) {
    if !add && !a.sel.contains(key) {
        a.sel.clear();
    }
    if !a.sel.contains(key) {
        a.sel.push(key.clone());
    }
}

pub fn ease_menu(app: &mut App, ui: &mut Ui) {
    let Some(keys) = app.an().map(|a| a.keys()) else {
        return;
    };
    for e in EASES {
        if matches!(*e, "Linear" | "Constant" | "Bezier") {
            if ui.button(ease_label(e)).clicked() {
                app.a_edit(|d, _| Ok(ops::set_ease(d, &keys, e, "InOut")));
                ui.close();
            }
            continue;
        }
        ui.menu_button(ease_label(e), |ui| {
            for d in ["In", "Out", "InOut"] {
                if ui.button(crate::gpanel::item_label(d)).clicked() {
                    app.a_edit(|doc, _| Ok(ops::set_ease(doc, &keys, e, d)));
                    ui.close();
                }
            }
        });
    }
}

pub fn ease_label(e: &str) -> &str {
    if e == "Linear" {
        "Lineal"
    } else {
        crate::gpanel::item_label(e)
    }
}

fn menu(app: &mut App, ui: &mut Ui) {
    let Some(a) = app.an() else { return };
    let (any, keys) = (!a.sel.is_empty(), !a.keys().is_empty());
    let track = a.sel.first().and_then(|i| a.s.doc.get(i)).filter(|n| n.class == "Track").cloned();
    if let Some(t) = track {
        let on = creativity_graphics::schema::flag(&t, "Enabled");
        if ui.button(if on { "Silenciar pista" } else { "Activar pista" }).clicked() {
            app.a_exec(ops::set(&t.id, "Enabled", Value::Bool(!on)));
            ui.close();
        }
        if ui.button("Eliminar pista").clicked() {
            app.a_delete();
            ui.close();
        }
        return;
    }
    if ui.button("Insertar clave  (K)").clicked() {
        app.a_key();
        ui.close();
    }
    if ui.button("Insertar marcador  (M)").clicked() {
        app.a_marker();
        ui.close();
    }
    ui.separator();
    ui.add_enabled_ui(keys, |ui| ui.menu_button("Aceleración", |ui| ease_menu(app, ui)));
    if ui.add_enabled(any, egui::Button::new("Copiar  (Ctrl+C)")).clicked() {
        if let Some(t) = app.a_copy() {
            ui.ctx().copy_text(t);
        }
        ui.close();
    }
    if ui.button("Pegar  (Ctrl+V)").clicked() {
        app.a_paste(None, false);
        ui.close();
    }
    if ui.button("Pegar reflejado  (Ctrl+Mayús+V)").clicked() {
        app.a_paste(None, true);
        ui.close();
    }
    if ui.add_enabled(any, egui::Button::new("Eliminar  (Supr)")).clicked() {
        app.a_delete();
        ui.close();
    }
}

/// Track kinds in words.
pub fn kind_label(k: Kind) -> &'static str {
    match k {
        Kind::Joint => "Unión",
        Kind::Model => "Modelo",
        Kind::Camera => "Cámara",
        Kind::Prop => "Prop",
        Kind::Goal => "Objetivo",
    }
}
