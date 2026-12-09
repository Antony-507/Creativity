//! Studio-like dark theme, vector icons and the few custom widgets shared by
//! the ribbon, Explorer, Properties and Toolbox.

use egui::{Color32, CornerRadius, FontFamily, FontId, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo};

pub const BG: Color32 = Color32::from_rgb(46, 46, 46);
pub const BAR: Color32 = Color32::from_rgb(37, 37, 37);
pub const HEADER: Color32 = Color32::from_rgb(56, 56, 56);
pub const FIELD: Color32 = Color32::from_rgb(34, 34, 34);
pub const LINE: Color32 = Color32::from_rgb(26, 26, 26);
pub const HOVER: Color32 = Color32::from_rgb(66, 66, 66);
pub const TEXT: Color32 = Color32::from_rgb(214, 214, 214);
pub const MUTED: Color32 = Color32::from_rgb(160, 160, 160);
pub const SELECT: Color32 = Color32::from_rgb(11, 90, 175);

pub const ACCENT: Color32 = Color32::from_rgb(53, 181, 255);
pub const OK: Color32 = Color32::from_rgb(95, 200, 120);
pub const WARN: Color32 = Color32::from_rgb(255, 180, 60);
pub const ERR: Color32 = Color32::from_rgb(255, 115, 115);

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let mut bold_family = fallback.clone();
    // The platform's UI face; egui's own font stays as the fallback.
    let dir = std::path::PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into())).join("Fonts");
    if let Ok(b) = std::fs::read(dir.join("segoeui.ttf")) {
        fonts.font_data.insert("ui".into(), egui::FontData::from_owned(b).into());
        fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "ui".into());
    }
    if let Ok(b) = std::fs::read(dir.join("segoeuib.ttf")) {
        fonts.font_data.insert("ui-bold".into(), egui::FontData::from_owned(b).into());
        bold_family.insert(0, "ui-bold".into());
    }
    fonts.families.insert(FontFamily::Name("bold".into()), bold_family);
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        use egui::TextStyle::*;
        s.text_styles = [(Small, 11.0), (Body, 12.5), (Button, 12.5), (Heading, 17.0)].into_iter().map(|(t, z)| (t, FontId::proportional(z))).chain([(Monospace, FontId::monospace(12.0))]).collect();
        s.spacing.item_spacing = Vec2::new(6.0, 4.0);
        s.spacing.button_padding = Vec2::new(8.0, 3.0);
        s.spacing.interact_size.y = 22.0;
        s.spacing.scroll = egui::style::ScrollStyle::solid();
        s.spacing.scroll.bar_width = 9.0;
        s.interaction.selectable_labels = false;
        let v = &mut s.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = BG;
        v.window_fill = BG;
        v.extreme_bg_color = FIELD;
        v.faint_bg_color = Color32::from_rgb(50, 50, 50);
        v.window_stroke = Stroke::new(1.0, LINE);
        v.selection.bg_fill = SELECT;
        v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        v.hyperlink_color = ACCENT;
        v.window_corner_radius = CornerRadius::same(4);
        v.menu_corner_radius = CornerRadius::same(3);
        let w = &mut v.widgets;
        for (x, fill, fg) in [
            (&mut w.noninteractive, BG, TEXT),
            (&mut w.inactive, Color32::from_rgb(70, 70, 70), TEXT),
            (&mut w.hovered, Color32::from_rgb(84, 84, 84), Color32::WHITE),
            (&mut w.active, SELECT, Color32::WHITE),
            (&mut w.open, Color32::from_rgb(76, 76, 76), Color32::WHITE),
        ] {
            x.bg_fill = fill;
            x.weak_bg_fill = fill;
            x.fg_stroke = Stroke::new(1.0, fg);
            x.bg_stroke = Stroke::NONE;
            x.expansion = 0.0;
            x.corner_radius = CornerRadius::same(3);
        }
        w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        w.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(110, 110, 110));
        // Visible keyboard focus.
        w.active.bg_stroke = Stroke::new(1.0, ACCENT);
    });
}

/// Title strip of a docked panel. Returns true when its close box is clicked.
pub fn panel_header(ui: &mut Ui, title: &str) -> bool {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, HEADER);
    ui.painter().text(r.left_center() + Vec2::new(8.0, 0.0), egui::Align2::LEFT_CENTER, title, bold(12.0), TEXT);
    let x = Rect::from_center_size(r.right_center() - Vec2::new(14.0, 0.0), Vec2::splat(18.0));
    let resp = ui.interact(x, ui.scope_id().with((title, "close")), Sense::click()).on_hover_text("Cerrar panel");
    resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, format!("Cerrar {title}")));
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(x, 2.0, HOVER);
    }
    icon(ui.painter(), x.shrink(3.0), "x", MUTED);
    resp.clicked()
}

/// Large ribbon button: icon above its label.
pub fn ribbon_button(ui: &mut Ui, icon_name: &str, label: &str, enabled: bool, selected: bool, tip: &str) -> Response {
    let galley = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(11.5), if enabled { TEXT } else { Color32::from_gray(110) });
    let w = (galley.size().x + 14.0).max(52.0);
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 60.0), if enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| WidgetInfo::selected(egui::Role::Button, enabled, selected, label));
    let fill = if selected {
        Some(Color32::from_rgb(24, 66, 104))
    } else if enabled && resp.is_pointer_button_down_on() {
        Some(LINE)
    } else if enabled && resp.hovered() {
        Some(HOVER)
    } else {
        None
    };
    if let Some(f) = fill {
        ui.painter().rect_filled(r, 3.0, f);
    }
    if resp.has_focus() || selected {
        ui.painter().rect_stroke(r, 3.0, Stroke::new(1.0, ACCENT), StrokeKind::Inside);
    }
    let ic = Rect::from_center_size(Pos2::new(r.center().x, r.top() + 22.0), Vec2::splat(26.0));
    icon(ui.painter(), ic, icon_name, if enabled { icon_color(icon_name) } else { Color32::from_gray(95) });
    ui.painter().galley(Pos2::new(r.center().x - galley.size().x / 2.0, r.bottom() - 19.0), galley, TEXT);
    resp.on_hover_text(tip)
}

/// Small icon-only button.
pub fn icon_button(ui: &mut Ui, icon_name: &str, tip: &str, enabled: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(22.0), if enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, tip));
    if enabled && (resp.hovered() || resp.has_focus()) {
        ui.painter().rect_filled(r, 3.0, HOVER);
    }
    icon(ui.painter(), r.shrink(3.0), icon_name, if enabled { icon_color(icon_name) } else { Color32::from_gray(95) });
    resp.on_hover_text(tip)
}

pub fn filter_field(ui: &mut Ui, text: &mut String, hint: &str) -> Response {
    egui::Frame::new().inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| ui.add(egui::TextEdit::singleline(text).hint_text(hint).desired_width(f32::INFINITY))).inner
}

pub fn icon_color(name: &str) -> Color32 {
    match name {
        "ScreenGui" | "StarterGui" | "send" | "link" => ACCENT,
        "Scene" | "Model" | "Block" | "Part" | "MeshPart" | "Ball" | "Cylinder" | "Wedge" | "extrude" => Color32::from_rgb(140, 200, 255),
        "SurfaceAppearance" => Color32::from_rgb(255, 150, 170),
        "Clip" | "film" => Color32::from_rgb(255, 196, 110),
        "sound" | "fade" => Color32::from_rgb(120, 205, 180),
        "play" | "Marker" => OK,
        "Key" => WARN,
        "Attachment" | "Bone" => OK,
        "WeldConstraint" | "Motor6D" => Color32::from_rgb(255, 196, 110),
        "Render" => Color32::from_rgb(190, 160, 255),
        "Frame" | "select" | "move" | "scale" | "rotate" => Color32::from_rgb(140, 200, 255),
        "TextLabel" | "TextButton" => Color32::from_rgb(190, 160, 255),
        "ImageLabel" | "ImageButton" | "image" => Color32::from_rgb(120, 210, 150),
        "live" | "studio" => OK,
        "Artboard" | "Group" | "nodes" | "Boolean" => Color32::from_rgb(140, 200, 255),
        "Rectangle" | "Ellipse" | "Polygon" | "Path" | "union" | "subtract" | "intersect" | "exclude" => Color32::from_rgb(255, 196, 110),
        "Text" | "curve" => Color32::from_rgb(190, 160, 255),
        "Image" | "crop" => Color32::from_rgb(120, 210, 150),
        "Paint" | "eraser" | "Stroke" => Color32::from_rgb(255, 150, 170),
        "Output" | "Atlas" | "AtlasItem" => ACCENT,
        "component" | "instance" | "token" => Color32::from_rgb(190, 130, 255),
        "force" | "warn" => WARN,
        "delete" => ERR,
        n if n.starts_with("UI") => Color32::from_rgb(255, 196, 110),
        _ => TEXT,
    }
}

/// Icons drawn on a 16×16 grid.
pub fn icon(p: &Painter, r: Rect, name: &str, color: Color32) {
    let k = r.width() / 16.0;
    let pt = |x: f32, y: f32| r.min + Vec2::new(x, y) * k;
    let st = Stroke::new((1.4 * k).max(1.1), color);
    let line = |pts: &[(f32, f32)]| {
        p.line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), st);
    };
    let rect = |a: f32, b: f32, c: f32, d: f32, rad: f32| {
        p.rect_stroke(Rect::from_min_max(pt(a, b), pt(c, d)), rad * k, st, StrokeKind::Middle);
    };
    let fill = |a: f32, b: f32, c: f32, d: f32| {
        p.rect_filled(Rect::from_min_max(pt(a, b), pt(c, d)), k, color);
    };
    let text = |x: f32, y: f32, s: f32, t: &str| {
        p.text(pt(x, y), egui::Align2::CENTER_CENTER, t, bold(s * k), color);
    };
    let arrow = |x0: f32, y0: f32, x1: f32, y1: f32| {
        let d = Vec2::new(x1 - x0, y1 - y0).normalized() * 3.0;
        let n = Vec2::new(-d.y, d.x);
        line(&[(x0, y0), (x1, y1)]);
        line(&[(x1 - d.x + n.x, y1 - d.y + n.y), (x1, y1), (x1 - d.x - n.x, y1 - d.y - n.y)]);
    };
    match name {
        "StarterGui" => {
            rect(1.5, 2.0, 11.0, 9.0, 1.0);
            fill(6.5, 7.5, 14.5, 14.0);
        }
        "ScreenGui" => {
            rect(1.5, 2.5, 14.5, 11.0, 1.0);
            line(&[(5.0, 13.8), (11.0, 13.8)]);
            fill(3.5, 4.5, 8.0, 6.5);
        }
        "Frame" => {
            rect(2.0, 2.0, 14.0, 14.0, 1.0);
            fill(4.5, 4.5, 11.5, 11.5);
        }
        "TextLabel" => text(8.0, 8.0, 14.0, "T"),
        "TextButton" => {
            rect(1.5, 2.5, 14.5, 13.5, 3.0);
            text(8.0, 8.0, 9.0, "T");
        }
        "ImageLabel" | "image" | "ImageButton" => {
            rect(1.5, 2.5, 14.5, 13.5, if name == "ImageButton" { 3.0 } else { 0.5 });
            line(&[(3.0, 12.0), (6.5, 7.5), (9.0, 10.5), (11.0, 8.5), (13.2, 12.0)]);
            p.circle_filled(pt(11.0, 5.6), 1.3 * k, color);
        }
        "UICorner" => {
            line(&[(2.5, 14.0), (2.5, 8.0), (3.2, 5.2), (5.2, 3.2), (8.0, 2.5), (14.0, 2.5)]);
        }
        "UIStroke" => {
            p.rect_stroke(Rect::from_min_max(pt(3.0, 3.0), pt(13.0, 13.0)), 2.0 * k, Stroke::new(3.0 * k, color), StrokeKind::Middle);
        }
        "UIPadding" => {
            rect(1.5, 1.5, 14.5, 14.5, 0.0);
            fill(5.0, 5.0, 11.0, 11.0);
        }
        "UIListLayout" => {
            for y in [2.5, 6.8, 11.0] {
                fill(2.0, y, 14.0, y + 2.6);
            }
        }
        "UIGridLayout" => {
            for (x, y) in [(2.0, 2.0), (9.0, 2.0), (2.0, 9.0), (9.0, 9.0)] {
                fill(x, y, x + 5.0, y + 5.0);
            }
        }
        "UIAspectRatioConstraint" => {
            rect(1.5, 3.5, 14.5, 12.5, 0.0);
            line(&[(4.0, 10.0), (12.0, 6.0)]);
        }
        "select" => {
            let pts = [pt(4.0, 1.5), pt(4.0, 13.5), pt(7.2, 10.6), pt(12.4, 10.2)];
            p.add(egui::Shape::convex_polygon(vec![pts[0], pts[1], pts[2]], color, Stroke::NONE));
            p.add(egui::Shape::convex_polygon(vec![pts[0], pts[2], pts[3]], color, Stroke::NONE));
            line(&[(7.0, 10.0), (9.3, 14.8)]);
        }
        "move" => {
            arrow(8.0, 8.0, 8.0, 1.0);
            arrow(8.0, 8.0, 8.0, 15.0);
            arrow(8.0, 8.0, 1.0, 8.0);
            arrow(8.0, 8.0, 15.0, 8.0);
        }
        "scale" => {
            rect(2.0, 8.0, 8.0, 14.0, 0.0);
            rect(2.0, 2.0, 14.0, 14.0, 0.0);
            arrow(8.5, 7.5, 12.0, 4.0);
        }
        "rotate" => {
            line(&[(13.2, 6.2), (11.5, 3.6), (8.2, 2.5), (5.0, 3.5), (3.0, 6.0), (2.6, 9.0), (4.0, 12.0), (7.0, 13.5), (10.5, 13.0)]);
            line(&[(13.8, 2.2), (13.2, 6.2), (9.4, 5.6)]);
        }
        "Block" | "Part" | "Scene" | "MeshPart" => {
            line(&[(8.0, 1.8), (13.8, 4.8), (13.8, 11.2), (8.0, 14.2), (2.2, 11.2), (2.2, 4.8), (8.0, 1.8)]);
            line(&[(2.2, 4.8), (8.0, 7.8), (13.8, 4.8)]);
            line(&[(8.0, 7.8), (8.0, 14.2)]);
            if name == "MeshPart" {
                line(&[(2.2, 11.2), (8.0, 7.8), (13.8, 11.2)]);
            }
            if name == "Scene" {
                p.circle_filled(pt(8.0, 7.8), 2.2 * k, color);
            }
        }
        "Ball" => {
            p.circle_stroke(pt(8.0, 8.0), 6.2 * k, st);
            line(&[(2.0, 8.0), (5.0, 9.8), (8.0, 10.3), (11.0, 9.8), (14.0, 8.0)]);
        }
        "Cylinder" => {
            let top: Vec<(f32, f32)> = (0..=16).map(|i| i as f32 / 16.0 * std::f32::consts::TAU).map(|t| (8.0 + t.cos() * 5.0, 4.2 + t.sin() * 2.0)).collect();
            line(&top);
            line(&[(3.0, 4.2), (3.0, 11.8), (4.5, 13.2), (8.0, 13.8), (11.5, 13.2), (13.0, 11.8), (13.0, 4.2)]);
        }
        "Wedge" => {
            line(&[(2.0, 13.0), (13.5, 13.0), (13.5, 3.5), (2.0, 13.0)]);
            line(&[(13.5, 3.5), (10.5, 2.0), (2.0, 13.0)]);
        }
        "Model" => {
            rect(1.8, 6.5, 8.8, 13.8, 0.5);
            rect(6.8, 2.2, 14.0, 9.5, 0.5);
        }
        "SurfaceAppearance" => {
            rect(2.0, 2.0, 14.0, 14.0, 1.0);
            fill(2.5, 2.5, 8.0, 8.0);
            fill(8.0, 8.0, 13.5, 13.5);
        }
        "Bone" => {
            line(&[(3.0, 13.0), (4.2, 8.0), (13.0, 3.0), (8.0, 11.8), (3.0, 13.0)]);
        }
        "Attachment" => {
            p.circle_stroke(pt(8.0, 8.0), 3.4 * k, st);
            line(&[(8.0, 1.5), (8.0, 14.5)]);
            line(&[(1.5, 8.0), (14.5, 8.0)]);
        }
        "WeldConstraint" => {
            rect(1.8, 5.0, 7.0, 11.0, 0.5);
            rect(9.0, 5.0, 14.2, 11.0, 0.5);
            line(&[(5.0, 8.0), (11.0, 8.0)]);
        }
        "Motor6D" => {
            p.circle_stroke(pt(4.5, 11.5), 2.6 * k, st);
            line(&[(6.4, 9.6), (13.0, 3.0)]);
            p.circle_filled(pt(13.0, 3.0), 1.8 * k, color);
        }
        "Render" => {
            rect(1.5, 4.5, 10.5, 12.0, 1.0);
            line(&[(10.5, 8.2), (14.5, 5.2), (14.5, 11.2), (10.5, 8.2)]);
        }
        "extrude" => {
            rect(2.0, 6.0, 10.0, 14.0, 0.0);
            line(&[(2.0, 6.0), (6.0, 2.0), (14.0, 2.0), (14.0, 10.0), (10.0, 14.0)]);
            line(&[(10.0, 6.0), (14.0, 2.0)]);
        }
        "Clip" => {
            rect(1.5, 3.0, 14.5, 13.0, 1.0);
            for x in [3.0, 6.2, 9.4, 12.4] {
                fill(x - 0.7, 4.4, x + 0.8, 5.8);
                fill(x - 0.7, 10.2, x + 0.8, 11.6);
            }
        }
        "film" => {
            rect(1.5, 3.0, 14.5, 13.0, 1.0);
            p.add(egui::Shape::convex_polygon(vec![pt(6.2, 5.4), pt(10.8, 8.0), pt(6.2, 10.6)], color, Stroke::NONE));
        }
        "sound" => {
            for (x, h) in [(2.5, 2.0), (5.2, 5.0), (8.0, 3.0), (10.8, 5.6), (13.5, 1.8)] {
                line(&[(x, 8.0 - h), (x, 8.0 + h)]);
            }
        }
        "cut" => {
            line(&[(4.2, 4.2), (13.0, 13.0)]);
            line(&[(4.2, 11.8), (13.0, 3.0)]);
            p.circle_stroke(pt(3.4, 3.6), 1.9 * k, st);
            p.circle_stroke(pt(3.4, 12.4), 1.9 * k, st);
        }
        "fade" => {
            rect(1.5, 3.5, 14.5, 12.5, 1.0);
            line(&[(1.5, 12.5), (14.5, 3.5)]);
            line(&[(1.5, 3.5), (14.5, 12.5)]);
        }
        "play" => {
            p.add(egui::Shape::convex_polygon(vec![pt(4.5, 2.5), pt(13.5, 8.0), pt(4.5, 13.5)], color, Stroke::NONE));
        }
        "pause" => {
            fill(4.0, 3.0, 7.0, 13.0);
            fill(9.0, 3.0, 12.0, 13.0);
        }
        "first" | "last" | "prev" | "next" => {
            let m = |x: f32| {
                if matches!(name, "first" | "prev") {
                    x
                } else {
                    16.0 - x
                }
            };
            line(&[(m(11.5), 3.5), (m(6.5), 8.0), (m(11.5), 12.5)]);
            if matches!(name, "first" | "last") {
                line(&[(m(4.0), 3.5), (m(4.0), 12.5)]);
            } else {
                p.circle_filled(pt(m(3.8), 8.0), 1.6 * k, color);
            }
        }
        "Key" => {
            p.add(egui::Shape::convex_polygon(vec![pt(8.0, 2.5), pt(13.5, 8.0), pt(8.0, 13.5), pt(2.5, 8.0)], color, Stroke::NONE));
        }
        "Marker" => {
            p.add(egui::Shape::convex_polygon(vec![pt(4.0, 2.0), pt(12.0, 2.0), pt(12.0, 9.0), pt(8.0, 14.0), pt(4.0, 9.0)], color, Stroke::NONE));
        }
        "save" => {
            rect(2.0, 2.0, 14.0, 14.0, 1.0);
            fill(5.0, 2.5, 11.0, 6.0);
            rect(4.5, 9.0, 11.5, 14.0, 0.0);
        }
        "undo" | "redo" => {
            let m = |x: f32| if name == "undo" { x } else { 16.0 - x };
            line(&[(m(3.0), 6.5), (m(10.0), 6.5), (m(12.6), 7.8), (m(13.2), 10.0), (m(12.2), 12.4), (m(9.5), 13.2), (m(6.0), 13.2)]);
            line(&[(m(6.2), 3.2), (m(2.8), 6.5), (m(6.2), 9.8)]);
        }
        "duplicate" => {
            rect(2.0, 2.0, 10.5, 10.5, 1.0);
            fill(6.0, 6.0, 14.0, 14.0);
        }
        "delete" => {
            line(&[(2.5, 4.0), (13.5, 4.0)]);
            line(&[(6.0, 4.0), (6.0, 2.0), (10.0, 2.0), (10.0, 4.0)]);
            line(&[(3.8, 4.0), (4.8, 14.0), (11.2, 14.0), (12.2, 4.0)]);
            line(&[(8.0, 6.5), (8.0, 11.5)]);
        }
        "send" => {
            rect(2.0, 9.0, 14.0, 14.0, 1.0);
            arrow(8.0, 10.0, 8.0, 1.5);
        }
        "live" => {
            line(&[(13.2, 6.2), (11.5, 3.6), (8.2, 2.5), (5.0, 3.5), (3.0, 6.0)]);
            line(&[(2.6, 2.6), (2.8, 6.2), (6.2, 6.0)]);
            line(&[(2.8, 9.8), (4.5, 12.4), (7.8, 13.5), (11.0, 12.5), (13.0, 10.0)]);
            line(&[(13.4, 13.4), (13.2, 9.8), (9.8, 10.0)]);
        }
        "force" => {
            line(&[(9.0, 1.5), (4.0, 9.0), (8.0, 9.0), (6.5, 14.5), (12.0, 6.5), (8.2, 6.5), (9.0, 1.5)]);
        }
        "studio" => {
            // A window with a docked panel: Studio's layout, not its logo.
            rect(1.5, 2.0, 14.5, 14.0, 1.0);
            line(&[(1.5, 5.2), (14.5, 5.2)]);
            fill(10.0, 6.5, 13.5, 13.0);
        }
        "plugin" => {
            line(&[(5.5, 1.5), (5.5, 5.0)]);
            line(&[(10.5, 1.5), (10.5, 5.0)]);
            rect(3.5, 5.0, 12.5, 9.5, 1.5);
            line(&[(8.0, 9.5), (8.0, 14.5)]);
        }
        "link" => {
            rect(1.5, 5.5, 8.0, 10.5, 2.5);
            rect(8.0, 5.5, 14.5, 10.5, 2.5);
            line(&[(5.5, 8.0), (10.5, 8.0)]);
        }
        "export" => {
            line(&[(9.0, 2.5), (2.5, 2.5), (2.5, 13.5), (13.5, 13.5), (13.5, 8.5)]);
            arrow(7.5, 8.5, 14.0, 2.0);
        }
        "open" => {
            line(&[(1.5, 13.0), (1.5, 3.5), (6.0, 3.5), (7.5, 5.2), (13.0, 5.2), (13.0, 7.5)]);
            line(&[(1.5, 13.0), (4.0, 7.5), (15.0, 7.5), (12.5, 13.0), (1.5, 13.0)]);
        }
        "new" => {
            line(&[(3.0, 1.5), (9.5, 1.5), (13.0, 5.0), (13.0, 14.5), (3.0, 14.5), (3.0, 1.5)]);
            line(&[(8.0, 6.0), (8.0, 12.0)]);
            line(&[(5.0, 9.0), (11.0, 9.0)]);
        }
        "explorer" => {
            fill(2.0, 2.0, 5.0, 5.0);
            line(&[(3.5, 5.0), (3.5, 12.5), (7.0, 12.5)]);
            line(&[(3.5, 8.0), (7.0, 8.0)]);
            fill(8.0, 6.7, 14.0, 9.2);
            fill(8.0, 11.2, 14.0, 13.7);
        }
        "properties" => {
            for (y, x) in [(3.5, 10.0), (8.0, 5.0), (12.5, 9.0)] {
                line(&[(2.0, y), (14.0, y)]);
                p.circle_filled(pt(x, y), 2.0 * k, color);
            }
        }
        "toolbox" => {
            rect(1.5, 5.0, 14.5, 13.5, 1.0);
            line(&[(5.5, 5.0), (5.5, 2.5), (10.5, 2.5), (10.5, 5.0)]);
            line(&[(1.5, 8.5), (14.5, 8.5)]);
        }
        "output" => {
            rect(1.5, 2.5, 14.5, 13.5, 1.0);
            line(&[(4.0, 5.5), (6.5, 8.0), (4.0, 10.5)]);
            line(&[(8.0, 10.5), (12.0, 10.5)]);
        }
        "grid" => {
            for a in [3.0, 8.0, 13.0] {
                line(&[(a, 2.0), (a, 14.0)]);
                line(&[(2.0, a), (14.0, a)]);
            }
        }
        "fit" => {
            for (x, y, dx, dy) in [(2.0, 2.0, 4.0, 4.0), (14.0, 2.0, -4.0, 4.0), (14.0, 14.0, -4.0, -4.0), (2.0, 14.0, 4.0, -4.0)] {
                line(&[(x + dx, y), (x, y), (x, y + dy)]);
            }
        }
        "search" => {
            p.circle_stroke(pt(6.8, 6.8), 4.3 * k, st);
            line(&[(10.0, 10.0), (14.0, 14.0)]);
        }
        "warn" => {
            line(&[(8.0, 1.8), (14.8, 14.0), (1.2, 14.0), (8.0, 1.8)]);
            line(&[(8.0, 6.0), (8.0, 10.0)]);
            p.circle_filled(pt(8.0, 12.0), 0.9 * k, color);
        }
        "lock" => {
            fill(3.0, 7.0, 13.0, 14.0);
            line(&[(5.0, 7.0), (5.0, 3.5), (6.5, 2.0), (9.5, 2.0), (11.0, 3.5), (11.0, 7.0)]);
        }
        "hidden" => {
            line(&[(1.5, 8.0), (4.5, 4.8), (8.0, 3.8), (11.5, 4.8), (14.5, 8.0), (11.5, 11.2), (8.0, 12.2), (4.5, 11.2), (1.5, 8.0)]);
            line(&[(2.5, 14.0), (13.5, 2.0)]);
        }
        "component" | "instance" => {
            let pts = vec![pt(8.0, 1.5), pt(14.5, 8.0), pt(8.0, 14.5), pt(1.5, 8.0)];
            if name == "component" {
                p.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
            } else {
                p.add(egui::Shape::closed_line(pts, st));
            }
        }
        "token" => {
            for (x, y) in [(5.0, 5.0), (11.0, 5.0), (5.0, 11.0)] {
                p.circle_filled(pt(x, y), 2.4 * k, color);
            }
            p.circle_stroke(pt(11.0, 11.0), 2.2 * k, st);
        }
        "devices" => {
            rect(1.0, 2.5, 11.0, 10.5, 1.0);
            fill(10.0, 6.0, 15.0, 14.5);
            line(&[(3.0, 13.5), (8.0, 13.5)]);
        }
        "import" => {
            line(&[(2.0, 9.0), (2.0, 14.0), (14.0, 14.0), (14.0, 9.0)]);
            arrow(8.0, 1.5, 8.0, 11.0);
        }
        "code" => {
            line(&[(5.0, 4.0), (1.5, 8.0), (5.0, 12.0)]);
            line(&[(11.0, 4.0), (14.5, 8.0), (11.0, 12.0)]);
            line(&[(9.3, 3.0), (6.7, 13.0)]);
        }
        "reset" => line(&[(4.0, 4.0), (12.0, 12.0), (8.0, 8.0), (12.0, 4.0), (4.0, 12.0)]),
        "x" => {
            line(&[(4.0, 4.0), (12.0, 12.0)]);
            line(&[(12.0, 4.0), (4.0, 12.0)]);
        }
        "Artboard" => {
            rect(3.5, 3.5, 12.5, 12.5, 0.0);
            for (a, b, c, d) in
                [(3.5, 1.0, 3.5, 3.5), (12.5, 1.0, 12.5, 3.5), (3.5, 12.5, 3.5, 15.0), (12.5, 12.5, 12.5, 15.0), (1.0, 3.5, 3.5, 3.5), (1.0, 12.5, 3.5, 12.5), (12.5, 3.5, 15.0, 3.5), (12.5, 12.5, 15.0, 12.5)]
            {
                line(&[(a, b), (c, d)]);
            }
        }
        "Rectangle" => rect(2.0, 3.5, 14.0, 12.5, 1.5),
        "Ellipse" => {
            p.circle_stroke(pt(8.0, 8.0), 6.0 * k, st);
        }
        "Polygon" => {
            let pts: Vec<(f32, f32)> = (0..=10)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                    let r = if i % 2 == 0 { 7.0 } else { 3.2 };
                    (8.0 + a.cos() * r, 8.4 + a.sin() * r)
                })
                .collect();
            line(&pts);
        }
        "Path" => {
            line(&[(2.5, 13.5), (3.2, 9.0), (6.0, 5.0), (9.5, 3.5), (13.5, 2.5)]);
            fill(1.0, 12.0, 4.0, 15.0);
            fill(12.0, 1.0, 15.0, 4.0);
        }
        "nodes" => {
            line(&[(3.0, 12.0), (8.0, 4.0), (13.0, 12.0)]);
            for (x, y) in [(3.0, 12.0), (8.0, 4.0), (13.0, 12.0)] {
                fill(x - 1.8, y - 1.8, x + 1.8, y + 1.8);
            }
        }
        "Text" => text(8.0, 8.0, 14.0, "T"),
        "curve" => {
            line(&[(1.5, 13.0), (4.0, 10.5), (8.0, 9.5), (12.0, 10.5), (14.5, 13.0)]);
            text(8.0, 5.0, 8.0, "T");
        }
        "Image" => {
            rect(1.5, 2.5, 14.5, 13.5, 0.5);
            line(&[(3.0, 12.0), (6.5, 7.5), (9.0, 10.5), (11.0, 8.5), (13.2, 12.0)]);
            p.circle_filled(pt(11.0, 5.6), 1.3 * k, color);
        }
        "Group" | "ungroup" => {
            rect(2.0, 2.0, 9.5, 9.5, 0.0);
            rect(6.5, 6.5, 14.0, 14.0, 0.0);
            if name == "ungroup" {
                line(&[(1.0, 15.0), (15.0, 1.0)]);
            }
        }
        "Boolean" | "union" | "subtract" | "intersect" | "exclude" => {
            let (a, b) = ((2.0, 2.0, 10.0, 10.0), (6.0, 6.0, 14.0, 14.0));
            match name {
                "union" | "Boolean" => {
                    fill(a.0, a.1, a.2, a.3);
                    fill(b.0, b.1, b.2, b.3);
                }
                "subtract" => {
                    fill(2.0, 2.0, 10.0, 6.0);
                    fill(2.0, 6.0, 6.0, 10.0);
                    rect(b.0, b.1, b.2, b.3, 0.0);
                }
                "intersect" => {
                    rect(a.0, a.1, a.2, a.3, 0.0);
                    rect(b.0, b.1, b.2, b.3, 0.0);
                    fill(6.0, 6.0, 10.0, 10.0);
                }
                _ => {
                    fill(2.0, 2.0, 10.0, 6.0);
                    fill(2.0, 6.0, 6.0, 10.0);
                    fill(10.0, 6.0, 14.0, 14.0);
                    fill(6.0, 10.0, 10.0, 14.0);
                }
            }
        }
        "Paint" | "Stroke" => {
            line(&[(13.5, 2.0), (7.5, 8.5)]);
            line(&[(14.5, 3.0), (8.5, 9.5)]);
            line(&[(7.0, 8.0), (4.2, 9.8), (3.6, 12.0), (1.8, 13.8), (5.4, 13.8), (7.8, 12.4), (8.8, 9.8)]);
        }
        "eraser" => {
            line(&[(6.0, 13.5), (2.0, 9.5), (9.0, 2.5), (13.5, 7.0), (7.0, 13.5), (14.0, 13.5)]);
            line(&[(5.5, 6.0), (10.0, 10.5)]);
        }
        "marquee" => {
            for (a, b) in [(2.0, 5.0), (6.7, 9.3), (11.0, 14.0)] {
                line(&[(a, 3.0), (b, 3.0)]);
                line(&[(a, 13.0), (b, 13.0)]);
            }
            for x in [2.0, 14.0] {
                line(&[(x, 3.0), (x, 5.5)]);
                line(&[(x, 10.5), (x, 13.0)]);
            }
        }
        "lasso" => {
            line(&[(5.0, 10.8), (2.6, 9.0), (2.0, 6.6), (3.6, 4.0), (7.0, 2.6), (10.6, 2.8), (13.4, 4.6), (14.0, 7.2), (12.4, 9.6), (9.0, 10.8), (5.0, 10.8), (4.0, 12.4), (5.2, 14.4)]);
        }
        "crop" => {
            line(&[(4.5, 1.0), (4.5, 11.5), (15.0, 11.5)]);
            line(&[(1.0, 4.5), (11.5, 4.5), (11.5, 15.0)]);
        }
        "Adjust" => {
            p.circle_stroke(pt(8.0, 8.0), 6.0 * k, st);
            let half: Vec<Pos2> = (0..=12)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 12.0;
                    pt(8.0 + a.cos() * 6.0, 8.0 + a.sin() * 6.0)
                })
                .collect();
            p.add(egui::Shape::convex_polygon(half, color, Stroke::NONE));
        }
        "Output" => {
            rect(2.0, 2.0, 10.5, 10.5, 0.0);
            arrow(7.0, 7.0, 14.0, 14.0);
        }
        "Atlas" | "AtlasItem" => {
            rect(1.5, 1.5, 14.5, 14.5, 0.0);
            line(&[(8.0, 1.5), (8.0, 14.5)]);
            line(&[(1.5, 8.0), (14.5, 8.0)]);
            fill(3.5, 3.5, 6.2, 6.2);
            if name == "Atlas" {
                fill(9.8, 9.8, 12.5, 12.5);
            }
        }
        "slice" => {
            rect(1.5, 1.5, 14.5, 14.5, 0.0);
            for a in [5.5, 10.5] {
                line(&[(a, 1.5), (a, 14.5)]);
                line(&[(1.5, a), (14.5, a)]);
            }
        }
        "mask" => {
            rect(1.5, 3.0, 14.5, 13.0, 0.0);
            p.circle_filled(pt(8.0, 8.0), 3.4 * k, color);
        }
        "up" => arrow(8.0, 13.5, 8.0, 2.5),
        "eye" => {
            line(&[(1.5, 8.0), (4.5, 4.8), (8.0, 3.8), (11.5, 4.8), (14.5, 8.0), (11.5, 11.2), (8.0, 12.2), (4.5, 11.2), (1.5, 8.0)]);
            p.circle_filled(pt(8.0, 8.0), 2.0 * k, color);
        }
        "align-left" | "align-right" | "align-hcenter" | "align-top" | "align-bottom" | "align-vcenter" => {
            // Drawn for left; mirrored and turned for the rest.
            let turn = matches!(name, "align-top" | "align-bottom" | "align-vcenter");
            let bars: [(f32, f32, f32); 2] = match name {
                "align-left" | "align-top" => [(3.5, 13.5, 3.5), (3.5, 9.0, 9.0)],
                "align-right" | "align-bottom" => [(2.5, 12.5, 3.5), (7.0, 12.5, 9.0)],
                _ => [(3.0, 13.0, 3.5), (5.5, 10.5, 9.0)],
            };
            let at = match name {
                "align-left" | "align-top" => 1.8,
                "align-right" | "align-bottom" => 14.2,
                _ => 8.0,
            };
            if turn {
                line(&[(1.5, at), (14.5, at)]);
            } else {
                line(&[(at, 1.5), (at, 14.5)]);
            }
            for (a, b, c) in bars {
                if turn {
                    fill(c, a, c + 3.5, b);
                } else {
                    fill(a, c, b, c + 3.5);
                }
            }
        }
        "spread-h" | "spread-v" => {
            for a in [1.5, 6.5, 11.5] {
                if name == "spread-h" {
                    fill(a, 4.0, a + 3.0, 12.0);
                } else {
                    fill(4.0, a, 12.0, a + 3.0);
                }
            }
        }
        "right" => line(&[(6.0, 4.0), (10.0, 8.0), (6.0, 12.0)]),
        "down" => line(&[(4.0, 6.0), (8.0, 10.0), (12.0, 6.0)]),
        _ => rect(3.0, 3.0, 13.0, 13.0, 0.0),
    }
}
