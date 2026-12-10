//! Timeline of a sequence: ruler, markers and lanes with their items.

use crate::app::App;
use crate::theme;
use crate::video::{Shown, Vid};
use creativity_commands::Command;
use creativity_core::{NodeId, Value};
use creativity_graphics::editorial::TRANSITIONS;
use creativity_timeline::ops::{self, Edge};
use creativity_timeline::seq::{Cut, Item, Lane, Sequence, What};
use creativity_timeline::{audio, time, Ticks};
use egui::{Align2, Color32, CursorIcon, FontId, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo};

pub const NAMES: f32 = 150.0;
pub const RULER: f32 = 24.0;
pub const MARKS: f32 = 18.0;
pub const ROW: f32 = 46.0;
const GRAB: f32 = 6.0;
const BODY: Color32 = Color32::from_rgb(34, 34, 34);
const PLAYHEAD: Color32 = Color32::from_rgb(255, 90, 90);

/// Where things are: time across, lanes down.
#[derive(Clone, Copy)]
pub struct Geo {
    pub area: Rect,
    span: (f64, f64),
    scroll: f32,
}

impl Geo {
    pub fn new(area: Rect, v: &Vid) -> Self {
        Self { area, span: v.span, scroll: v.scroll }
    }
    pub fn left(&self) -> f32 {
        self.area.left() + NAMES
    }
    fn width(&self) -> f32 {
        (self.area.right() - self.left()).max(1.0)
    }
    pub fn x(&self, t: Ticks) -> f32 {
        self.left() + ((time::seconds(t) - self.span.0) / (self.span.1 - self.span.0)) as f32 * self.width()
    }
    pub fn seconds(&self, x: f32) -> f64 {
        self.span.0 + ((x - self.left()) / self.width()) as f64 * (self.span.1 - self.span.0)
    }
    pub fn t(&self, x: f32) -> Ticks {
        time::ticks(self.seconds(x))
    }
    /// Part that scrolls, without the names.
    pub fn lanes(&self) -> Rect {
        Rect::from_min_max(Pos2::new(self.left(), self.area.top() + RULER + MARKS), self.area.max)
    }
    pub fn row(&self, i: usize) -> Rect {
        let top = self.area.top() + RULER + MARKS + i as f32 * ROW - self.scroll;
        Rect::from_min_max(Pos2::new(self.left(), top), Pos2::new(self.area.right(), top + ROW))
    }
    pub fn marker_y(&self) -> f32 {
        self.area.top() + RULER + MARKS / 2.0
    }
    fn item(&self, row: usize, i: &Item) -> Rect {
        let r = self.row(row);
        Rect::from_min_max(Pos2::new(self.x(i.start), r.top() + 2.0), Pos2::new(self.x(i.end()).max(self.x(i.start) + 2.0), r.bottom() - 2.0))
    }
}

/// Lanes as they are stacked: what is in front on top, sound below.
pub fn rows(s: &Sequence) -> Vec<&Lane> {
    s.lanes.iter().rev().filter(|l| !l.audio).chain(s.lanes.iter().filter(|l| l.audio)).collect()
}

#[derive(Clone)]
pub enum Drag {
    Scrub,
    Move { ids: Vec<NodeId>, from: Ticks, start: Ticks, row: usize, at: Pos2 },
    Trim { id: NodeId, edge: Edge },
    /// Alt+Mayús on an item: show another part of its source.
    Slip { id: NodeId, from: Ticks },
    /// Alt+Ctrl on an item: move it between its neighbours.
    Slide { id: NodeId, from: Ticks },
    /// Alt+Mayús on a cut: move it; `id` is the item before it.
    Roll { id: NodeId, from: Ticks },
    Fade { id: NodeId, edge: Edge },
    Keys { ids: Vec<NodeId>, from: Ticks },
    Marker { id: NodeId },
    Area { from: Pos2, add: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Item(NodeId),
    Edge(NodeId, Edge),
    Fade(NodeId, Edge),
    Key(NodeId),
    Marker(NodeId),
    Ruler,
    Empty,
}

pub fn color(w: What) -> Color32 {
    match w {
        What::Video => Color32::from_rgb(52, 92, 148),
        What::Image => Color32::from_rgb(54, 116, 80),
        What::Text => Color32::from_rgb(104, 82, 150),
        What::Graphic => Color32::from_rgb(140, 74, 110),
        What::Scene => Color32::from_rgb(44, 112, 128),
        What::Anim => Color32::from_rgb(146, 100, 46),
        What::Audio => Color32::from_rgb(36, 96, 84),
    }
}

pub fn icon_of(w: What) -> &'static str {
    match w {
        What::Video => "film",
        What::Image => "image",
        What::Text => "Text",
        What::Graphic => "Artboard",
        What::Scene => "Scene",
        What::Anim => "Key",
        What::Audio => "sound",
    }
}

pub fn hit(g: &Geo, s: &Sequence, sel: &[NodeId], p: Pos2) -> Hit {
    if p.y < g.area.top() + RULER {
        return Hit::Ruler;
    }
    if p.y < g.area.top() + RULER + MARKS {
        let near = s.markers.iter().map(|m| ((g.x(m.time) - p.x).abs(), m)).filter(|m| m.0 < 8.0).min_by(|a, b| a.0.total_cmp(&b.0));
        return near.map_or(Hit::Ruler, |m| Hit::Marker(m.1.id.clone()));
    }
    for (row, l) in rows(s).into_iter().enumerate() {
        if !g.row(row).y_range().contains(p.y) {
            continue;
        }
        for i in &l.items {
            let r = g.item(row, i);
            let on = sel.contains(&i.id);
            if on && i.what != What::Audio || on && i.keys.values().any(|k| !k.is_empty()) {
                if let Some(k) = i.keys.values().flatten().find(|k| (key_at(g, r, i.start + k.time) - p).length() < 7.0) {
                    return Hit::Key(k.id.clone());
                }
            }
            if i.what == What::Audio && r.width() > 24.0 {
                for e in [Edge::Start, Edge::End] {
                    if (fade_at(g, r, i, e) - p).length() < 6.0 {
                        return Hit::Fade(i.id.clone(), e);
                    }
                }
            }
        }
        // An edge is grabbed from its own side, or from the gap beside it.
        for i in &l.items {
            let r = g.item(row, i);
            let grab = GRAB.min(r.width() / 3.0);
            if r.x_range().contains(p.x) {
                return if p.x < r.left() + grab {
                    Hit::Edge(i.id.clone(), Edge::Start)
                } else if p.x > r.right() - grab {
                    Hit::Edge(i.id.clone(), Edge::End)
                } else {
                    Hit::Item(i.id.clone())
                };
            }
        }
    }
    Hit::Empty
}

pub fn key_at(g: &Geo, item: Rect, t: Ticks) -> Pos2 {
    Pos2::new(g.x(t), item.bottom() - 8.0)
}

pub fn fade_at(g: &Geo, item: Rect, i: &Item, e: Edge) -> Pos2 {
    let x = if e == Edge::Start { g.x(i.start + i.fade_in).max(item.left() + 5.0) } else { g.x(i.end() - i.fade_out).min(item.right() - 5.0) };
    Pos2::new(x, item.top() + 6.0)
}

/// Rect of an item in the timeline.
#[cfg(test)]
pub fn rect_of(g: &Geo, s: &Sequence, id: &NodeId) -> Option<Rect> {
    rows(s).into_iter().enumerate().find_map(|(row, l)| l.items.iter().find(|i| &i.id == id).map(|i| g.item(row, i)))
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
    let area = resp.rect;
    let painter = painter.with_clip_rect(area);
    let Some(v) = app.vd_mut() else { return };
    let Some(b) = v.shown() else {
        painter.text(area.center(), Align2::CENTER_CENTER, "Este vídeo no se puede leer", FontId::proportional(13.0), theme::ERR);
        return;
    };
    v.time_area = area;
    let total = rows(&b.seq).len() as f32 * ROW;
    v.scroll = v.scroll.clamp(0.0, (total - (area.height() - RULER - MARKS)).max(0.0));
    navigate(v, ui, &resp, &Geo::new(area, v));
    // The playhead stays in sight while it plays.
    if v.playing {
        let t = time::seconds(v.t);
        if t > v.span.1 {
            let w = v.span.1 - v.span.0;
            v.span = (t - w * 0.05, t + w * 0.95);
        }
    }
    let (g, sel, t, rate) = (Geo::new(area, v), v.sel.clone(), v.t, b.seq.rate);
    painter.rect_filled(area, 0.0, BODY);
    ruler(&painter, &g, &b.seq, t);
    for (row, l) in rows(&b.seq).into_iter().enumerate() {
        lane(app, &painter, &g, row, l, &b.seq, &sel);
    }
    markers(&painter, &g, &b.seq, &sel);
    let x = g.x(t);
    let inside = painter.with_clip_rect(Rect::from_min_max(Pos2::new(g.left(), area.top()), area.max));
    inside.vline(x, area.y_range(), Stroke::new(1.5, PLAYHEAD));
    let label = time::label(t, rate);
    let font = FontId::proportional(10.5);
    let gal = inside.layout_no_wrap(label, font, Color32::WHITE);
    let tag = Rect::from_center_size(Pos2::new(x, area.top() + 8.0), gal.size() + Vec2::new(10.0, 3.0));
    inside.rect_filled(tag, 3.0, Color32::from_rgb(170, 50, 50));
    inside.galley(tag.center() - gal.size() / 2.0, gal, Color32::WHITE);
    // The name of the column over the ruler.
    painter.rect_filled(Rect::from_min_max(area.min, Pos2::new(g.left(), area.top() + RULER + MARKS)), 0.0, theme::BAR);
    painter.text(Pos2::new(area.left() + 10.0, area.top() + (RULER + MARKS) / 2.0), Align2::LEFT_CENTER, time::label(b.seq.length(), rate), FontId::proportional(12.0), theme::MUTED);
    heads(app, ui, &g, &b);
    if let Some(Drag::Area { from, .. }) = &app.vd().unwrap().drag {
        let to = ui.input(|i| i.pointer.latest_pos()).unwrap_or(*from);
        painter.rect(Rect::from_two_pos(*from, to), 0.0, theme::ACCENT.gamma_multiply(0.12), Stroke::new(1.0, theme::ACCENT), StrokeKind::Inside);
    }
    interact(app, ui, &resp, &g, &b);
    resp.context_menu(|ui| menu(app, ui));
    app.v_waves(&b, &ui.ctx().clone());
}

fn navigate(v: &mut Vid, ui: &Ui, resp: &egui::Response, g: &Geo) {
    let d = resp.drag_delta();
    let wide = v.span.1 - v.span.0;
    if resp.dragged_by(PointerButton::Middle) {
        let by = d.x as f64 / g.width() as f64 * wide;
        v.span = (v.span.0 - by, v.span.1 - by);
        v.scroll = (v.scroll - d.y).max(0.0);
    }
    if !resp.hovered() {
        return;
    }
    let (scroll, zoom, at) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta(), i.pointer.hover_pos()));
    if scroll.y != 0.0 {
        v.scroll = (v.scroll - scroll.y).max(0.0);
    }
    if scroll.x != 0.0 {
        let by = scroll.x as f64 / g.width() as f64 * wide;
        v.span = (v.span.0 - by, v.span.1 - by);
    }
    if zoom != 1.0 {
        let f = at.map_or(time::seconds(v.t), |p| g.seconds(p.x));
        let k = 1.0 / zoom as f64;
        let (lo, hi) = (f + (v.span.0 - f) * k, f + (v.span.1 - f) * k);
        if (0.05..10_000.0).contains(&(hi - lo)) {
            v.span = (lo, hi);
        }
    }
}

fn ruler(p: &egui::Painter, g: &Geo, s: &Sequence, t: Ticks) {
    let top = Rect::from_min_max(g.area.min, Pos2::new(g.area.right(), g.area.top() + RULER));
    p.rect_filled(top, 0.0, theme::HEADER);
    let strip = Rect::from_min_max(Pos2::new(g.area.left(), top.bottom()), Pos2::new(g.area.right(), top.bottom() + MARKS));
    p.rect_filled(strip, 0.0, theme::BAR);
    let inside = p.with_clip_rect(Rect::from_min_max(Pos2::new(g.left(), g.area.top()), g.area.max));
    if g.x(0) > g.left() {
        inside.rect_filled(Rect::from_min_max(Pos2::new(g.left(), g.area.top()), Pos2::new(g.x(0), g.area.bottom())), 0.0, Color32::from_black_alpha(90));
    }
    let per = g.width() as f64 / (g.span.1 - g.span.0);
    let frame = 1.0 / s.rate.fps();
    let steps = [frame, frame * 2.0, frame * 5.0, frame * 10.0, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0];
    let step = steps.into_iter().find(|x| x * per >= 72.0).unwrap_or(1800.0);
    let mut k = (g.span.0.max(0.0) / step).ceil() as i64;
    while k as f64 * step <= g.span.1 {
        let at = s.rate.snap(time::ticks(k as f64 * step));
        let x = g.x(at);
        inside.vline(x, g.area.y_range(), Stroke::new(1.0, Color32::from_gray(48)));
        // The playhead says its own time.
        if (g.x(t) - x).abs() > 74.0 || x + 70.0 < g.x(t) - 34.0 {
            inside.text(Pos2::new(x + 3.0, g.area.top() + 5.0), Align2::LEFT_TOP, time::label(at, s.rate), FontId::proportional(10.0), theme::MUTED);
        }
        k += 1;
    }
    let end = g.x(s.length());
    inside.rect_filled(Rect::from_min_max(Pos2::new(end, g.lanes().top()), g.area.max), 0.0, Color32::from_black_alpha(70));
    inside.vline(end, g.area.y_range(), Stroke::new(1.5, theme::ACCENT.gamma_multiply(0.7)));
}

fn lane(app: &App, p: &egui::Painter, g: &Geo, row: usize, l: &Lane, s: &Sequence, sel: &[NodeId]) {
    let r = g.row(row);
    let p = p.with_clip_rect(g.lanes());
    if l.locked {
        p.rect_filled(r, 0.0, Color32::from_black_alpha(60));
    }
    // A thicker line where the sound starts.
    let first = l.audio && (row == 0 || !rows(s)[row - 1].audio);
    p.hline(r.x_range(), r.top(), Stroke::new(if first { 2.0 } else { 1.0 }, if first { Color32::from_gray(70) } else { Color32::from_gray(45) }));
    for i in &l.items {
        let q = g.item(row, i);
        if q.right() >= g.left() && q.left() <= g.area.right() {
            item(app, &p, g, q, i, l, sel);
        }
    }
}

fn item(app: &App, p: &egui::Painter, g: &Geo, r: Rect, i: &Item, l: &Lane, sel: &[NodeId]) {
    let on = sel.contains(&i.id);
    let live = i.enabled && l.enabled && !(l.audio && (l.muted || i.muted));
    let base = color(i.what).gamma_multiply(if live { 1.0 } else { 0.45 });
    p.rect_filled(r, 3.0, base);
    let inside = p.with_clip_rect(r.intersect(p.clip_rect()));
    if i.what == What::Audio {
        wave(app, &inside, g, r, i);
        let dark = Color32::from_black_alpha(110);
        for (x0, x1) in [(r.left(), g.x(i.start + i.fade_in)), (r.right(), g.x(i.end() - i.fade_out))] {
            if x0 != x1 {
                inside.add(egui::Shape::convex_polygon(vec![Pos2::new(x0, r.top()), Pos2::new(x1, r.top()), Pos2::new(x0, r.bottom())], dark, Stroke::NONE));
                inside.line_segment([Pos2::new(x0, r.bottom()), Pos2::new(x1, r.top())], Stroke::new(1.0, theme::TEXT));
            }
        }
    }
    for (edge, (cut, long)) in [(Edge::Start, i.tin), (Edge::End, i.tout)] {
        if cut == Cut::None {
            continue;
        }
        let (a, b) = if edge == Edge::Start { (r.left(), g.x(i.start + long)) } else { (g.x(i.end() - long), r.right()) };
        let t = Rect::from_min_max(Pos2::new(a, r.top()), Pos2::new(b, r.bottom()));
        inside.rect_filled(t, 2.0, Color32::from_white_alpha(36));
        let ends = if edge == Edge::Start { [t.left_bottom(), t.right_top()] } else { [t.left_top(), t.right_bottom()] };
        inside.line_segment(ends, Stroke::new(1.0, Color32::from_white_alpha(150)));
    }
    let mut name = i.name.clone();
    if i.speed != 1000 {
        name += &format!("  {:.0} %", i.speed as f64 / 10.0);
    }
    if r.width() > 22.0 {
        let x = r.left().max(g.left());
        theme::icon(&inside, Rect::from_center_size(Pos2::new(x + 11.0, r.top() + 10.0), Vec2::splat(11.0)), icon_of(i.what), Color32::from_white_alpha(190));
        inside.text(Pos2::new(x + 20.0, r.top() + 10.0), Align2::LEFT_CENTER, name, FontId::proportional(11.0), if live { Color32::WHITE } else { theme::MUTED });
    }
    if !i.link.is_empty() && r.width() > 60.0 {
        inside.circle_filled(Pos2::new(r.right() - 9.0, r.top() + 10.0), 2.5, Color32::from_white_alpha(140));
    }
    for k in i.keys.values().flatten() {
        let c = key_at(g, r, i.start + k.time);
        let (m, f) = if sel.contains(&k.id) { (5.5, theme::WARN) } else { (if on { 5.0 } else { 3.0 }, Color32::from_gray(225)) };
        inside.add(egui::Shape::convex_polygon(vec![c - Vec2::Y * m, c + Vec2::X * m, c + Vec2::Y * m, c - Vec2::X * m], f, Stroke::new(1.0, Color32::from_black_alpha(160))));
    }
    let edge = if on { Stroke::new(2.0, theme::WARN) } else { Stroke::new(1.0, Color32::from_black_alpha(120)) };
    p.rect_stroke(r, 3.0, edge, StrokeKind::Inside);
    if i.what == What::Audio && on && r.width() > 24.0 {
        for e in [Edge::Start, Edge::End] {
            p.circle(fade_at(g, r, i, e), 4.0, theme::TEXT, Stroke::new(1.0, Color32::BLACK));
        }
    }
}

fn wave(app: &App, p: &egui::Painter, g: &Geo, r: Rect, i: &Item) {
    let Some(w) = app.vinputs.waves.get(&i.hash) else {
        return;
    };
    let (mid, half) = (r.center().y + 7.0, (r.height() / 2.0 - 9.0).max(4.0));
    let (a, b) = (r.left().max(g.left()), r.right().min(g.area.right()));
    let gain = audio::gain(i.value(creativity_timeline::Prop::Volume, i.start)[0]) as f32;
    let mut x = a.floor();
    while x < b {
        let at = |x: f32| time::seconds(i.source(g.t(x))) * audio::PEAKS as f64;
        let (from, to) = (at(x).max(0.0) as usize, (at(x + 1.0).max(0.0) as usize + 1).min(w.len()));
        let k = w.get(from..to).map_or(0.0, |s| s.iter().fold(0f32, |m, v| m.max(*v))) * gain;
        p.vline(x, (mid - half * k.min(1.0))..=(mid + half * k.min(1.0) + 0.5), Stroke::new(1.0, Color32::from_rgb(120, 205, 180)));
        x += 1.0;
    }
}

fn markers(p: &egui::Painter, g: &Geo, s: &Sequence, sel: &[NodeId]) {
    let p = p.with_clip_rect(Rect::from_min_max(Pos2::new(g.left(), g.area.top()), g.area.max));
    for m in &s.markers {
        let c = Pos2::new(g.x(m.time), g.marker_y());
        let col = if sel.contains(&m.id) {
            theme::WARN
        } else if m.game {
            theme::OK
        } else {
            theme::ACCENT
        };
        p.vline(c.x, c.y..=g.area.bottom(), Stroke::new(1.0, col.gamma_multiply(0.35)));
        p.add(egui::Shape::convex_polygon(vec![c + Vec2::new(-5.0, -6.0), c + Vec2::new(5.0, -6.0), c + Vec2::new(5.0, 1.0), c + Vec2::new(0.0, 7.0), c + Vec2::new(-5.0, 1.0)], col, Stroke::NONE));
        p.text(c + Vec2::new(8.0, 0.0), Align2::LEFT_CENTER, &m.name, FontId::proportional(10.5), theme::TEXT);
    }
}

/// Names and switches of the lanes.
fn heads(app: &mut App, ui: &mut Ui, g: &Geo, b: &Shown) {
    let clip = Rect::from_min_max(Pos2::new(g.area.left(), g.lanes().top()), Pos2::new(g.left(), g.area.bottom()));
    let p = ui.painter().with_clip_rect(clip);
    let sel = app.vd().map(|v| v.sel.clone()).unwrap_or_default();
    let mut change: Option<(NodeId, &str, bool)> = None;
    let mut picked = None;
    for (row, l) in rows(&b.seq).into_iter().enumerate() {
        let r = g.row(row);
        let r = Rect::from_min_max(Pos2::new(g.area.left(), r.top()), Pos2::new(g.left(), r.bottom()));
        if !r.intersects(clip) {
            continue;
        }
        let on = sel.contains(&l.id);
        p.rect_filled(r.shrink2(Vec2::new(0.0, 0.5)), 0.0, if on { theme::SELECT } else { theme::BG });
        let whole = ui.interact(r.intersect(clip), ui.scope_id().with(("lane", &l.id)), Sense::click());
        whole.widget_info(|| WidgetInfo::selected(egui::Role::ListItem, true, on, format!("Pista {}", l.name)));
        if whole.clicked() {
            picked = Some(l.id.clone());
        }
        p.with_clip_rect(r.intersect(clip)).text(Pos2::new(r.left() + 10.0, r.top() + 13.0), Align2::LEFT_CENTER, &l.name, FontId::proportional(12.0), if l.enabled { theme::TEXT } else { theme::MUTED });
        let mut buttons: Vec<(&str, &str, &str, bool)> = vec![("lock", "Locked", "Bloquear", l.locked)];
        if l.audio {
            buttons.push(("mute", "Muted", "Silenciar", l.muted));
            buttons.push(("solo", "Solo", "Solo", l.solo));
        } else {
            buttons.push(("eye", "Enabled", "Mostrar", l.enabled));
        }
        for (k, (icon, prop, label, state)) in buttons.into_iter().enumerate() {
            let q = Rect::from_center_size(Pos2::new(r.left() + 20.0 + k as f32 * 26.0, r.bottom() - 13.0), Vec2::new(24.0, 18.0));
            if !clip.intersects(q) {
                continue;
            }
            let x = ui.interact(q.intersect(clip), ui.scope_id().with((&l.id, prop)), Sense::click());
            x.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, state, format!("{label} {}", l.name)));
            // Out of the ordinary is lit.
            let lit = if prop == "Enabled" { !state } else { state };
            p.rect_filled(
                q,
                3.0,
                if lit {
                    theme::WARN.gamma_multiply(0.35)
                } else if x.hovered() || x.has_focus() {
                    theme::HOVER
                } else {
                    theme::FIELD
                },
            );
            match icon {
                "mute" | "solo" => {
                    p.text(q.center(), Align2::CENTER_CENTER, if icon == "mute" { "M" } else { "S" }, theme::bold(11.0), if lit { theme::WARN } else { theme::MUTED });
                }
                i => theme::icon(&p, Rect::from_center_size(q.center(), Vec2::splat(12.0)), i, if lit { theme::WARN } else { theme::MUTED }),
            }
            if x.clicked() {
                change = Some((l.id.clone(), prop, !state));
            }
            x.on_hover_text(label);
        }
    }
    if let Some(id) = picked {
        app.vd_mut().unwrap().sel = vec![id];
    }
    if let Some((id, prop, on)) = change {
        app.v_exec(ops::set(&id, prop, Value::Bool(on)));
    }
}

/// Snap to what is near, unless it is off.
fn snapped(g: &Geo, s: &Sequence, v: &Vid, skip: &[NodeId], t: Ticks, off: bool) -> (Ticks, bool) {
    if off || !v.snap {
        return (t, false);
    }
    let near = s.edges(skip).into_iter().chain([v.t]).map(|e| ((g.x(e) - g.x(t)).abs(), e)).filter(|e| e.0 < 8.0).min_by(|a, b| a.0.total_cmp(&b.0));
    near.map_or((t, false), |e| (e.1, true))
}

/// The change a drag makes with the pointer somewhere.
fn change(g: &Geo, s: &Sequence, v: &Vid, d: &Drag, p: Pos2, free: bool, other: bool) -> Option<Result<Command, String>> {
    let doc = &v.s.doc;
    let grid = |(t, near): (Ticks, bool)| if near { t } else { s.rate.snap(t) };
    Some(match d {
        Drag::Scrub | Drag::Area { .. } => return None,
        Drag::Move { ids, from, start, row, .. } => {
            let skip = s.linked(ids);
            let moved = g.t(p.x) - from;
            // Either end may be the one that snaps.
            let last = skip.iter().filter_map(|i| s.item(i)).map(|(_, i)| i.end()).max().unwrap_or(*start);
            let (a, b) = (snapped(g, s, v, &skip, start + moved, free), snapped(g, s, v, &skip, last + moved, free));
            let by = match (a.1, b.1) {
                (true, true) if (b.0 - last - moved).abs() < (a.0 - start - moved).abs() => b.0 - last,
                (false, true) => b.0 - last,
                _ => grid(a) - start,
            };
            let all = rows(s);
            let to = ((p.y - g.row(0).top()) / ROW).floor().clamp(0.0, all.len().saturating_sub(1) as f32) as usize;
            let (a, b) = (all[(*row).min(all.len() - 1)], all[to]);
            let place = |l: &Lane| s.lanes.iter().filter(|x| x.audio == l.audio).position(|x| x.id == l.id).unwrap_or(0) as i64;
            let lanes = if a.audio == b.audio { place(b) - place(a) } else { 0 };
            if by == 0 && lanes == 0 {
                return None;
            }
            ops::shift(doc, ids, by, lanes).or_else(|e| if lanes != 0 && by != 0 { ops::shift(doc, ids, by, 0) } else { Err(e) })
        }
        Drag::Trim { id, edge } => {
            let skip = s.linked(std::slice::from_ref(id));
            ops::trim(doc, id, *edge, grid(snapped(g, s, v, &skip, g.t(p.x).max(0), free)), v.ripple != other)
        }
        // Dragging right shows earlier material, as if the source slid along.
        Drag::Slip { id, from } => ops::slip(doc, id, -s.rate.snap(g.t(p.x) - from)),
        Drag::Slide { id, from } => ops::slide(doc, id, s.rate.snap(g.t(p.x) - from)),
        Drag::Roll { id, from } => ops::roll(doc, id, s.rate.snap(g.t(p.x) - from)),
        Drag::Fade { id, edge } => {
            let i = s.item(id)?.1;
            let (prop, long, left) = if *edge == Edge::Start { ("FadeIn", g.t(p.x) - i.start, i.fade_out) } else { ("FadeOut", i.end() - g.t(p.x), i.fade_in) };
            Ok(ops::set(id, prop, Value::Number(long.clamp(0, i.duration - left) as f64)))
        }
        Drag::Keys { ids, from } => {
            let by = s.rate.snap(g.t(p.x) - from);
            let at = |id: &NodeId| s.items().flat_map(|(_, i)| i.keys.values().flatten().map(move |k| (i, k))).find(|(_, k)| &k.id == id);
            let commands = ids.iter().filter_map(at).map(|(i, k)| ops::set(&k.id, "Time", Value::Number((k.time + by).clamp(0, i.duration) as f64))).collect();
            Ok(Command::Group { label: "Mover claves".into(), commands })
        }
        Drag::Marker { id } => {
            let t = grid(snapped(g, s, v, std::slice::from_ref(id), g.t(p.x).max(0), free));
            Ok(ops::set(id, "Time", Value::Number(t.max(0) as f64)))
        }
    })
}

fn interact(app: &mut App, ui: &Ui, resp: &egui::Response, g: &Geo, b: &Shown) {
    let (pos, ctrl, shift, alt) = ui.input(|i| (i.pointer.interact_pos(), i.modifiers.command, i.modifiers.shift, i.modifiers.alt));
    let Some(p) = pos else { return };
    let v = app.vd().unwrap();
    let dragging = v.drag.is_some();
    if resp.hovered() && !dragging && p.x >= g.left() {
        match hit(g, &b.seq, &v.sel, p) {
            Hit::Edge(..) => ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal),
            Hit::Fade(..) => ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal),
            Hit::Item(id) if resp.double_clicked() => return open(app, b, &id),
            _ => {}
        }
    }
    if resp.secondary_clicked() && p.x >= g.left() {
        // The menu acts on what is under the pointer.
        if let Hit::Item(id) | Hit::Edge(id, _) | Hit::Fade(id, _) | Hit::Key(id) | Hit::Marker(id) = hit(g, &b.seq, &app.vd().unwrap().sel, p) {
            let v = app.vd_mut().unwrap();
            if !v.sel.contains(&id) {
                v.sel = vec![id];
            }
        }
    }
    let pressed = ui.input(|i| i.pointer.button_pressed(PointerButton::Primary));
    if pressed && resp.contains_pointer() && resp.is_pointer_button_down_on() && p.x >= g.left() && !dragging {
        let way = if !alt { Way::Plain } else if shift { Way::Slip } else if ctrl { Way::Slide } else { Way::Plain };
        press(app, g, &b.seq, p, way == Way::Plain && (ctrl || shift), way);
        return;
    }
    let Some(d) = app.vd().unwrap().drag.clone() else {
        return;
    };
    let released = ui.input(|i| i.pointer.button_released(PointerButton::Primary));
    match &d {
        Drag::Scrub => app.v_seek(g.t(p.x).max(0)),
        Drag::Area { from, add } => {
            if released {
                let r = Rect::from_two_pos(*from, p);
                let v = app.vd_mut().unwrap();
                if !add {
                    v.sel.clear();
                }
                for (row, l) in rows(&b.seq).into_iter().enumerate() {
                    for i in l.items.iter().filter(|i| g.item(row, i).intersects(r)) {
                        if !v.sel.contains(&i.id) && r.width() + r.height() > 4.0 {
                            v.sel.push(i.id.clone());
                        }
                    }
                }
            }
        }
        _ => {
            let moved = match &d {
                Drag::Move { at, .. } => at.distance(p) > 3.0 || app.vd().unwrap().ghost.is_some(),
                _ => true,
            };
            if moved {
                let v = app.vd_mut().unwrap();
                if let Some(base) = v.base() {
                    let res = change(g, &base.seq, v, &d, p, alt, ctrl);
                    match res {
                        Some(r) => v.propose(r),
                        None => v.ghost = None,
                    }
                }
            }
        }
    }
    if released {
        app.v_commit();
    }
}

/// The frame-by-frame edits of the context menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fine {
    Slip,
    Slide,
    Roll,
}

/// What a press with Alt held does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Plain,
    /// Alt+Mayús: slip an item, roll a cut.
    Slip,
    /// Alt+Ctrl: slide an item.
    Slide,
}

fn press(app: &mut App, g: &Geo, s: &Sequence, p: Pos2, add: bool, way: Way) {
    let sel = app.vd().unwrap().sel.clone();
    let what = hit(g, s, &sel, p);
    let pick = |v: &mut Vid, id: &NodeId| match v.sel.iter().position(|x| x == id) {
        Some(k) if add => {
            v.sel.remove(k);
        }
        Some(_) => {}
        None => {
            if !add {
                v.sel.clear();
            }
            v.sel.push(id.clone());
        }
    };
    let locked = |id: &NodeId| s.item(id).is_some_and(|(l, _)| l.locked);
    let v = app.vd_mut().unwrap();
    v.drag = match what {
        Hit::Ruler => Some(Drag::Scrub),
        Hit::Empty => Some(Drag::Area { from: p, add }),
        Hit::Marker(id) => {
            pick(v, &id);
            Some(Drag::Marker { id })
        }
        Hit::Key(id) => {
            // Its item stays selected, so the keys stay in sight.
            v.sel.retain(|x| add || !s.items().any(|(_, i)| i.keys.values().flatten().any(|k| &k.id == x)));
            if !v.sel.contains(&id) {
                v.sel.push(id);
            }
            Some(Drag::Keys { ids: v.keys(), from: g.t(p.x) })
        }
        Hit::Item(id) if way != Way::Plain => {
            pick(v, &id);
            let from = g.t(p.x);
            (!locked(&id)).then(|| if way == Way::Slip { Drag::Slip { id, from } } else { Drag::Slide { id, from } })
        }
        Hit::Edge(id, edge) if way == Way::Slip => {
            pick(v, &id);
            // The cut belongs to the item before it.
            let left = match edge {
                Edge::End => Some(id),
                Edge::Start => s.item(&id).and_then(|(l, i)| l.items.iter().find(|o| o.end() == i.start).map(|o| o.id.clone())),
            };
            left.filter(|l| !locked(l)).map(|id| Drag::Roll { id, from: g.t(p.x) })
        }
        Hit::Item(id) => {
            pick(v, &id);
            let row = rows(s).iter().position(|l| l.items.iter().any(|i| i.id == id)).unwrap_or(0);
            let ids: Vec<NodeId> = v.items().into_iter().filter(|i| !locked(i)).collect();
            let first = s.linked(&ids).iter().filter_map(|i| s.item(i)).map(|(_, i)| i.start).min();
            first.filter(|_| ids.contains(&id)).map(|start| Drag::Move { ids, from: g.t(p.x), start, row, at: p })
        }
        Hit::Edge(id, edge) => {
            pick(v, &id);
            (!locked(&id)).then_some(Drag::Trim { id, edge })
        }
        Hit::Fade(id, edge) => {
            pick(v, &id);
            (!locked(&id)).then_some(Drag::Fade { id, edge })
        }
    };
    if matches!(v.drag, Some(Drag::Scrub)) {
        app.v_seek(g.t(p.x).max(0));
    }
}

/// The document an item shows.
fn open(app: &mut App, b: &Shown, id: &NodeId) {
    app.vd_mut().unwrap().drag = None;
    let Some((_, i)) = b.seq.item(id) else { return };
    if !i.document.is_empty() {
        app.show_graphic(Some(creativity_core::DocumentId::from_raw(i.document.clone())));
    }
}

pub fn transition_label(t: &str) -> &str {
    match t {
        "None" => "Ninguna",
        "Dissolve" => "Fundido cruzado",
        "FadeBlack" => "Por negro",
        "FadeWhite" => "Por blanco",
        "WipeLeft" => "Barrido a la izquierda",
        "WipeRight" => "Barrido a la derecha",
        "SlideLeft" => "Deslizar a la izquierda",
        "SlideRight" => "Deslizar a la derecha",
        "WipeUp" => "Barrido hacia arriba",
        "WipeDown" => "Barrido hacia abajo",
        "SlideUp" => "Deslizar hacia arriba",
        "SlideDown" => "Deslizar hacia abajo",
        "Split" => "Apertura desde el centro",
        "Zoom" => "Acercamiento desde el centro",
        t => t,
    }
}

pub fn transition_menu(app: &mut App, ui: &mut Ui, edge: Edge) {
    let ids: Vec<NodeId> = app.vd().map(|v| v.items().into_iter().filter(|i| v.s.doc.nodes[i].class != "AudioItem").collect()).unwrap_or_default();
    for t in TRANSITIONS {
        if ui.button(transition_label(t)).clicked() {
            for id in &ids {
                let half = time::PER_SECOND / 2;
                app.v_edit(|d, _| ops::transition(d, id, edge, t, half));
            }
            ui.close();
        }
    }
}

pub fn speed_menu(app: &mut App, ui: &mut Ui) {
    let Some(id) = app.vd().and_then(|v| v.items().into_iter().find(|i| What::named(&v.s.doc.nodes[i].class).is_some_and(What::sourced))) else {
        return;
    };
    for k in [0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 4.0] {
        if ui.button(format!("{:.0} %", k * 100.0)).clicked() {
            app.v_edit(|d, v| ops::set_speed(d, &id, k, v.ripple));
            ui.close();
        }
    }
}

fn menu(app: &mut App, ui: &mut Ui) {
    let Some(v) = app.vd() else { return };
    let (any, items) = (!v.sel.is_empty(), v.items());
    let seen = items.iter().any(|i| v.s.doc.nodes[i].class != "AudioItem");
    let sourced = items.iter().any(|i| What::named(&v.s.doc.nodes[i].class).is_some_and(What::sourced));
    let entry = |ui: &mut Ui, on: bool, t: &str| {
        let c = ui.add_enabled(on, egui::Button::new(t)).clicked();
        if c {
            ui.close();
        }
        c
    };
    if entry(ui, true, "Cortar aquí  (S)") {
        app.v_split();
    }
    if entry(ui, any, "Eliminar  (Supr)") {
        app.v_delete(false);
    }
    if entry(ui, any, "Eliminar y cerrar el hueco  (Mayús+Supr)") {
        app.v_delete(true);
    }
    ui.separator();
    if entry(ui, !items.is_empty(), "Copiar  (Ctrl+C)") {
        app.v_copy();
    }
    if entry(ui, app.vinputs.copied.is_some(), "Pegar en el cursor  (Ctrl+V)") {
        app.v_paste();
    }
    if entry(ui, !items.is_empty(), "Enlazar o desenlazar  (Ctrl+L)") {
        app.v_edit(|d, v| ops::link(d, &v.items()));
    }
    ui.separator();
    ui.add_enabled_ui(seen, |ui| {
        ui.menu_button("Transición al entrar", |ui| transition_menu(app, ui, Edge::Start));
        ui.menu_button("Transición al salir", |ui| transition_menu(app, ui, Edge::End));
    });
    ui.add_enabled_ui(sourced, |ui| ui.menu_button("Velocidad", |ui| speed_menu(app, ui)));
    ui.add_enabled_ui(!items.is_empty(), |ui| {
        ui.menu_button("Ajuste fino", |ui| {
            let rows: [(&str, Fine, i64); 6] = [
                ("Contenido un fotograma antes  (Alt+Mayús+arrastrar)", Fine::Slip, -1),
                ("Contenido un fotograma después", Fine::Slip, 1),
                ("Deslizar entre vecinos a la izquierda  (Alt+Ctrl+arrastrar)", Fine::Slide, -1),
                ("Deslizar entre vecinos a la derecha", Fine::Slide, 1),
                ("Corte final un fotograma antes  (Alt+Mayús en el borde)", Fine::Roll, -1),
                ("Corte final un fotograma después", Fine::Roll, 1),
            ];
            for (label, fine, frames) in rows {
                if ui.button(label).clicked() {
                    app.v_fine(fine, frames);
                    ui.close();
                }
            }
        });
    });
    if entry(ui, items.len() == 1, "Marcador que lo sigue") {
        app.v_edit(|d, v| {
            let id = v.items().into_iter().next().ok_or("elige un elemento")?;
            let name = d.nodes[&id].name.clone();
            let s = Sequence::read(d)?;
            let i = s.item(&id).ok_or("elige un elemento")?.1;
            let at = if i.covers(v.t) { v.t } else { i.start };
            ops::add_marker(d, at, &name, true, "", Some(&id)).map(|r| r.1)
        });
    }
}
