//! Creativity installer: a black and white window with the logo that installs
//! (or, as `desinstalar.exe`, uninstalls) Creativity for the current user.
//!
//! Without a window: `Instalar-Creativity --silencioso [--destino <carpeta>]
//! [--sin-escritorio] [--sin-menu] [--sin-registro]` and
//! `desinstalar.exe --silencioso`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use creativity_installer as inst;
use egui::{Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const BLACK: Color32 = Color32::from_rgb(0, 0, 0);
const WHITE: Color32 = Color32::from_rgb(255, 255, 255);
const SOFT: Color32 = Color32::from_rgb(170, 170, 170);
const DIM: Color32 = Color32::from_rgb(105, 105, 105);
const LINE: Color32 = Color32::from_rgb(38, 38, 38);
const TRACK: Color32 = Color32::from_rgb(24, 24, 24);

const LOGO_PNG: &[u8] = include_bytes!("../../../assets/brand/logo-256.png");

struct Args {
    uninstall: bool,
    silent: bool,
    dir: PathBuf,
    desktop: bool,
    start_menu: bool,
    register: bool,
}

fn args() -> Args {
    let all: Vec<String> = std::env::args().collect();
    let me = std::env::current_exe().ok();
    let named_uninstaller = me.as_ref().and_then(|p| p.file_stem()).is_some_and(|s| s.to_string_lossy().to_lowercase().starts_with("desinstalar"));
    let has = |f: &str| all.iter().any(|a| a == f);
    let given = all.iter().position(|a| a == "--destino").and_then(|i| all.get(i + 1)).map(PathBuf::from);
    let uninstall = named_uninstaller || has("--desinstalar");
    // The uninstaller removes the installation it lives in.
    let dir = given.or_else(|| if named_uninstaller { me.as_ref().and_then(|p| p.parent()).map(PathBuf::from) } else { None }).unwrap_or_else(inst::default_dir);
    Args { uninstall, silent: has("--silencioso"), dir, desktop: !has("--sin-escritorio"), start_menu: !has("--sin-menu"), register: !has("--sin-registro") }
}

fn main() -> std::process::ExitCode {
    let a = args();
    if a.silent {
        let me = std::env::current_exe().ok();
        let result = if a.uninstall {
            inst::uninstall(&a.dir, me.as_deref(), &mut |_, _| {}).map(|u| {
                if let Some(p) = u.pending {
                    inst::delete_after_exit(&p);
                }
            })
        } else {
            let o = inst::Options { dir: a.dir.clone(), start_menu: a.start_menu, desktop: a.desktop, register: a.register };
            inst::install(inst::payload(), &o, me.as_deref(), &mut |_, _| {}).map(|_| ())
        };
        return match result {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    let title = if a.uninstall { "Desinstalar Creativity" } else { "Instalar Creativity" };
    let icon = image::load_from_memory(LOGO_PNG).map(|i| i.to_rgba8()).ok().map(|i| egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() });
    let mut viewport = egui::ViewportBuilder::default().with_title(title).with_inner_size([780.0, 480.0]).with_resizable(false).with_maximize_button(false);
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    let r = eframe::run_native(title, options, Box::new(move |cc| Ok(Box::new(Installer::new(&cc.egui_ctx, a)))));
    if r.is_err() {
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

#[derive(Default)]
struct Shared {
    fraction: f32,
    step: String,
    result: Option<Result<(), String>>,
    pending: Option<PathBuf>,
}

#[derive(PartialEq)]
enum Screen {
    Start,
    Working,
    Done,
    Failed(String),
}

struct Installer {
    uninstall: bool,
    dir: String,
    desktop: bool,
    start_menu: bool,
    register: bool,
    launch: bool,
    screen: Screen,
    shared: Arc<Mutex<Shared>>,
    logo: egui::TextureHandle,
    shown: f32,
    existing: Option<inst::Record>,
}

fn fonts(ctx: &egui::Context) {
    let mut f = egui::FontDefinitions::default();
    let dir = PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into())).join("Fonts");
    let mut bold = f.families[&FontFamily::Proportional].clone();
    if let Ok(b) = std::fs::read(dir.join("segoeui.ttf")) {
        f.font_data.insert("ui".into(), egui::FontData::from_owned(b).into());
        f.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "ui".into());
    }
    for name in ["seguibl.ttf", "segoeuib.ttf"] {
        if let Ok(b) = std::fs::read(dir.join(name)) {
            f.font_data.insert("bold".into(), egui::FontData::from_owned(b).into());
            bold.insert(0, "bold".into());
            break;
        }
    }
    f.families.insert(FontFamily::Name("bold".into()), bold);
    ctx.set_fonts(f);
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.visuals = egui::Visuals::dark();
        s.visuals.panel_fill = BLACK;
        s.visuals.window_fill = BLACK;
        s.visuals.extreme_bg_color = TRACK;
        s.visuals.override_text_color = Some(WHITE);
        s.visuals.selection.bg_fill = WHITE;
        s.visuals.selection.stroke = Stroke::new(1.0, BLACK);
        s.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_gray(70));
        s.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, WHITE);
        s.visuals.widgets.active.bg_stroke = Stroke::new(1.0, WHITE);
        s.interaction.selectable_labels = false;
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
    });
}

fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// A four-pointed sparkle like the one in the logo.
fn sparkle(p: &egui::Painter, c: Pos2, r: f32, color: Color32) {
    let k = r * 0.22;
    let pts = vec![c + Vec2::new(0.0, -r), c + Vec2::new(k, -k), c + Vec2::new(r, 0.0), c + Vec2::new(k, k), c + Vec2::new(0.0, r), c + Vec2::new(-k, k), c + Vec2::new(-r, 0.0), c + Vec2::new(-k, -k)];
    p.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// White button with black text; the main action.
fn primary(ui: &mut egui::Ui, text: &str, width: f32) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::new(width, 42.0), Sense::click());
    let t = ui.ctx().animate_bool(r.id, r.hovered());
    let fill = Color32::from_gray((255.0 - 30.0 * t) as u8);
    ui.painter().rect_filled(rect.expand(2.0 * t), CornerRadius::same(21), fill);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, bold(15.0), BLACK);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Outlined button for the other choice.
fn secondary(ui: &mut egui::Ui, text: &str, width: f32) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::new(width, 42.0), Sense::click());
    let t = ui.ctx().animate_bool(r.id, r.hovered());
    ui.painter().rect_stroke(rect, CornerRadius::same(21), Stroke::new(1.0, Color32::from_gray((90.0 + 165.0 * t) as u8)), StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(14.0), WHITE);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

impl Installer {
    fn new(ctx: &egui::Context, a: Args) -> Self {
        fonts(ctx);
        let img = image::load_from_memory(LOGO_PNG).expect("logo PNG").to_rgba8();
        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
        let logo = ctx.load_texture("logo", ci, egui::TextureOptions::LINEAR);
        let existing = inst::read_record(&a.dir);
        Installer {
            uninstall: a.uninstall,
            dir: a.dir.display().to_string(),
            desktop: a.desktop,
            start_menu: a.start_menu,
            register: a.register,
            launch: true,
            screen: Screen::Start,
            shared: Arc::default(),
            logo,
            shown: 0.0,
            existing,
        }
    }

    fn start(&mut self, ctx: &egui::Context) {
        self.screen = Screen::Working;
        *self.shared.lock().unwrap() = Shared::default();
        let shared = self.shared.clone();
        let ctx = ctx.clone();
        let dir = PathBuf::from(self.dir.trim());
        let uninstall = self.uninstall;
        let opts = inst::Options { dir: dir.clone(), start_menu: self.start_menu, desktop: self.desktop, register: self.register };
        std::thread::spawn(move || {
            let me = std::env::current_exe().ok();
            let mut report = |f: f32, s: &str| {
                let mut g = shared.lock().unwrap();
                g.fraction = f;
                g.step = s.to_string();
                ctx.request_repaint();
            };
            let (result, pending) = if uninstall {
                match inst::uninstall(&dir, me.as_deref(), &mut report) {
                    Ok(u) => (Ok(()), u.pending),
                    Err(e) => (Err(e), None),
                }
            } else {
                (inst::install(inst::payload(), &opts, me.as_deref(), &mut report).map(|_| ()), None)
            };
            let mut g = shared.lock().unwrap();
            g.result = Some(result);
            g.pending = pending;
            ctx.request_repaint();
        });
    }

    fn side(&self, ui: &mut egui::Ui, rect: Rect) {
        let p = ui.painter_at(rect);
        let t = ui.input(|i| i.time) as f32;
        p.rect_filled(rect, 0.0, BLACK);
        let c = Pos2::new(rect.center().x, rect.min.y + 190.0);
        // A slow white halo breathing behind the logo.
        let breath = 0.5 + 0.5 * (t * 1.3).sin();
        for i in (0..14).rev() {
            let r = 82.0 + i as f32 * (6.0 + 2.0 * breath);
            let a = (16.0 - i as f32) * (0.9 + 0.6 * breath);
            p.circle_filled(c, r, Color32::from_white_alpha(a.max(0.0) as u8));
        }
        p.circle_stroke(c, 104.0 + 6.0 * breath, Stroke::new(1.0, Color32::from_white_alpha((60.0 + 80.0 * breath) as u8)));
        let side = 150.0 * (0.92 + 0.08 * self.shown.min(1.0));
        p.image(self.logo.id(), Rect::from_center_size(c, Vec2::splat(side)), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        // Twinkling sparkles around the halo.
        for (k, (dx, dy, s)) in [(-110.0, -95.0, 9.0), (118.0, -60.0, 6.0), (-120.0, 80.0, 5.0), (100.0, 110.0, 8.0), (20.0, -140.0, 4.0)].into_iter().enumerate() {
            let tw = 0.5 + 0.5 * (t * 2.1 + k as f32 * 1.7).sin();
            sparkle(&p, c + Vec2::new(dx, dy), s * (0.6 + 0.6 * tw), Color32::from_white_alpha((90.0 + 165.0 * tw) as u8));
        }
        // Wordmark with wide letters.
        let word = "C R E A T I V I T Y";
        p.text(Pos2::new(c.x, rect.min.y + 335.0), Align2::CENTER_CENTER, word, bold(22.0), WHITE);
        p.text(Pos2::new(c.x, rect.min.y + 366.0), Align2::CENTER_CENTER, format!("versión {}  ·  fases 1 a 8", inst::VERSION), FontId::proportional(12.0), DIM);
        p.line_segment([Pos2::new(rect.max.x - 0.5, rect.min.y + 40.0), Pos2::new(rect.max.x - 0.5, rect.max.y - 40.0)], Stroke::new(1.0, LINE));
        ui.ctx().request_repaint();
    }

    fn content(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if self.screen == Screen::Working {
            let mut g = self.shared.lock().unwrap();
            if let Some(r) = g.result.take() {
                self.screen = match r {
                    Ok(()) => Screen::Done,
                    Err(e) => Screen::Failed(e),
                };
            }
            drop(g);
        }
        ui.add_space(46.0);
        match &self.screen {
            Screen::Start if self.uninstall => {
                ui.label(egui::RichText::new("Desinstalar Creativity").font(bold(30.0)));
                ui.add_space(4.0);
                ui.label(egui::RichText::new("Se quitarán los programas, los accesos directos y la entrada en Aplicaciones. Tus proyectos y tus macros no se tocan.").color(SOFT).size(14.0));
                ui.add_space(14.0);
                ui.label(egui::RichText::new(format!("Carpeta: {}", self.dir)).color(DIM).size(12.0));
                if self.existing.is_none() {
                    ui.label(egui::RichText::new("No se encontró ninguna instalación en esta carpeta.").color(SOFT));
                }
                self.bottom(ui, |me, ui| {
                    if primary(ui, "Desinstalar", 170.0).clicked() && me.existing.is_some() {
                        me.start(ui.ctx());
                    }
                    if secondary(ui, "Cancelar", 120.0).clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            }
            Screen::Start => {
                ui.label(egui::RichText::new("Instala Creativity").font(bold(30.0)));
                ui.add_space(2.0);
                ui.label(egui::RichText::new("Interfaces, gráficos, escenas 3D, animación, macros y extensiones para Roblox. Se instala solo para tu usuario, sin permisos de administrador.").color(SOFT).size(14.0));
                ui.add_space(16.0);
                ui.label(egui::RichText::new("CARPETA DE INSTALACIÓN").font(bold(11.0)).color(DIM));
                ui.horizontal(|ui| {
                    let r = ui.add(egui::TextEdit::singleline(&mut self.dir).desired_width(330.0).font(FontId::proportional(13.0)));
                    if r.changed() {
                        self.existing = inst::read_record(&PathBuf::from(self.dir.trim()));
                    }
                    if ui.add(egui::Button::new("Cambiar…").min_size(Vec2::new(80.0, 24.0))).clicked() {
                        if let Some(d) = rfd::FileDialog::new().set_title("Carpeta de instalación").pick_folder() {
                            let d = if d.file_name().is_some_and(|n| n == inst::APP) { d } else { d.join(inst::APP) };
                            self.dir = d.display().to_string();
                            self.existing = inst::read_record(&d);
                        }
                    }
                });
                if let Some(r) = &self.existing {
                    ui.label(egui::RichText::new(format!("Ya hay una instalación (versión {}): se actualizará.", r.version)).color(SOFT).size(12.0));
                }
                ui.add_space(8.0);
                ui.checkbox(&mut self.desktop, "Acceso directo en el escritorio");
                ui.checkbox(&mut self.launch, "Abrir Creativity al terminar");
                let ok = !self.dir.trim().is_empty();
                self.bottom(ui, |me, ui| {
                    if primary(ui, "Instalar", 170.0).clicked() && ok {
                        me.start(ui.ctx());
                    }
                    if secondary(ui, "Cancelar", 120.0).clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            }
            Screen::Working => {
                let (f, step) = {
                    let g = self.shared.lock().unwrap();
                    (g.fraction, g.step.clone())
                };
                let title = if self.uninstall { "Desinstalando…" } else { "Instalando…" };
                ui.label(egui::RichText::new(title).font(bold(30.0)));
                ui.add_space(30.0);
                ui.label(egui::RichText::new(format!("{:.0} %", f * 100.0)).font(bold(54.0)));
                ui.add_space(6.0);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width() - 40.0, 10.0), Sense::hover());
                ui.painter().rect_filled(rect, CornerRadius::same(5), TRACK);
                let fill = Rect::from_min_size(rect.min, Vec2::new(rect.width() * f.clamp(0.0, 1.0), rect.height()));
                ui.painter().rect_filled(fill, CornerRadius::same(5), WHITE);
                // A shine running along the filled part.
                let t = (ui.input(|i| i.time) as f32 * 0.8).fract();
                let x = fill.min.x + fill.width() * t;
                ui.painter().with_clip_rect(fill).rect_filled(Rect::from_center_size(Pos2::new(x, fill.center().y), Vec2::new(40.0, 10.0)), 0.0, Color32::from_gray(200));
                ui.add_space(10.0);
                ui.label(egui::RichText::new(step).color(DIM).size(12.0));
                ctx.request_repaint();
            }
            Screen::Done => {
                if self.uninstall {
                    ui.label(egui::RichText::new("Creativity se desinstaló").font(bold(30.0)));
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("Se quitaron los programas, los accesos directos y la entrada en Aplicaciones. Tus proyectos siguen donde estaban.").color(SOFT).size(14.0));
                    self.bottom(ui, |me, ui| {
                        if primary(ui, "Cerrar", 170.0).clicked() {
                            if let Some(p) = me.shared.lock().unwrap().pending.take() {
                                inst::delete_after_exit(&p);
                            }
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                } else {
                    ui.label(egui::RichText::new("¡Listo!").font(bold(40.0)));
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("Creativity está instalado. Lo encontrarás en el menú Inicio y en Configuración › Aplicaciones, desde donde también se desinstala.").color(SOFT).size(14.0));
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(&self.dir).color(DIM).size(12.0));
                    let launch = self.launch;
                    self.bottom(ui, |me, ui| {
                        let label = if launch { "Abrir Creativity" } else { "Cerrar" };
                        if primary(ui, label, 190.0).clicked() {
                            if launch {
                                let _ = std::process::Command::new(PathBuf::from(me.dir.trim()).join(inst::MAIN_EXE)).current_dir(me.dir.trim()).spawn();
                            }
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if launch && secondary(ui, "Cerrar", 120.0).clicked() {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                }
            }
            Screen::Failed(e) => {
                let e = e.clone();
                let title = if self.uninstall { "No se pudo desinstalar" } else { "No se pudo instalar" };
                ui.label(egui::RichText::new(title).font(bold(30.0)));
                ui.add_space(6.0);
                ui.label(egui::RichText::new(e).color(SOFT).size(14.0));
                self.bottom(ui, |me, ui| {
                    if primary(ui, "Reintentar", 170.0).clicked() {
                        me.start(ui.ctx());
                    }
                    if secondary(ui, "Cerrar", 120.0).clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            }
        }
    }

    /// The action buttons, always at the same place near the bottom.
    fn bottom(&mut self, ui: &mut egui::Ui, add: impl FnOnce(&mut Self, &mut egui::Ui)) {
        let top = ui.max_rect().max.y - 92.0;
        let rect = Rect::from_min_max(Pos2::new(ui.max_rect().min.x, top), Pos2::new(ui.max_rect().max.x, top + 46.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| add(self, ui));
    }
}

impl eframe::App for Installer {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.shown += ui.input(|i| i.stable_dt).min(0.1) * 2.0;
        let full = ui.max_rect();
        let left = Rect::from_min_size(full.min, Vec2::new(300.0, full.height()));
        self.side(ui, left);
        let right = Rect::from_min_max(Pos2::new(left.max.x + 44.0, full.min.y), Pos2::new(full.max.x - 40.0, full.max.y));
        ui.scope_builder(egui::UiBuilder::new().max_rect(right).layout(egui::Layout::top_down(egui::Align::Min)), |ui| self.content(ui));
    }
}
