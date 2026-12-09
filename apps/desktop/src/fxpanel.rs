#![allow(clippy::type_complexity)]
//! Panel «Efectos»: texturas por capas con pintura y exportación, partículas y
//! flipbooks, render por CPU de la escena real, interfaz web, uniones entre
//! modelos y propuestas (ráfagas en marcas de clip). Lo largo corre como trabajo
//! de la app (lista de trabajos); la configuración se guarda en `effects/`.

use crate::app::App;
use crate::theme;
use creativity_document::{Document, DocumentKind};
use creativity_jobs::{JobId, JobState, Jobs};
use creativity_native::look as nr_look;
use creativity_native::render as nr;
use creativity_particles as pt;
use creativity_particles::flipbook as fb;
use creativity_relations as rel;
use creativity_texturing as tx;
use egui::{Color32, ColorImage, RichText, TextureHandle, TextureOptions, Ui};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

mod lab;

/// Trabajo de fondo que aparece en la lista de trabajos de la app.
pub struct Task<T> {
    out: Arc<Mutex<Option<T>>>,
    cancel: Arc<AtomicBool>,
    done: Arc<AtomicUsize>,
    total: Arc<AtomicUsize>,
    job: JobId,
}

impl<T: Send + 'static> Task<T> {
    /// Lanza `f` como trabajo `label`. El progreso y la cancelación se reflejan
    /// en ambos sentidos entre el panel y la lista de trabajos.
    fn spawn(jobs: &Jobs, label: &str, f: impl FnOnce(&AtomicBool, &AtomicUsize, &AtomicUsize) -> T + Send + 'static) -> Self {
        let (out, cancel, done, total): (Arc<Mutex<Option<T>>>, Arc<AtomicBool>, Arc<AtomicUsize>, Arc<AtomicUsize>) = Default::default();
        let (o, c, d, n) = (out.clone(), cancel.clone(), done.clone(), total.clone());
        let job = jobs.spawn(label, move |ctx| {
            let finished = AtomicBool::new(false);
            let (cr, dr, nr_, fin) = (&*c, &*d, &*n, &finished);
            let r = std::thread::scope(|s| {
                let h = s.spawn(move || {
                    let r = f(cr, dr, nr_);
                    fin.store(true, Ordering::Release);
                    r
                });
                while !fin.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(40));
                    let t = nr_.load(Ordering::Relaxed);
                    let frac = if t == 0 { 0.0 } else { dr.load(Ordering::Relaxed) as f32 / t as f32 };
                    if cr.load(Ordering::Relaxed) || ctx.progress(frac, "en curso").is_err() {
                        cr.store(true, Ordering::Relaxed);
                    }
                }
                h.join()
            });
            let cancelled = c.load(Ordering::Relaxed);
            match r {
                Ok(v) => *o.lock().unwrap_or_else(|p| p.into_inner()) = Some(v),
                Err(_) => return Err("el trabajo falló de forma inesperada".into()),
            }
            if cancelled { Err("cancelado".into()) } else { Ok("listo".into()) }
        });
        Task { out, cancel, done, total, job }
    }
    /// Resultado cuando termina; `Err` si el trabajo acabó sin dar resultado.
    fn take(&self, jobs: &Jobs) -> Option<Result<T, String>> {
        if let Some(v) = self.out.lock().ok()?.take() {
            return Some(Ok(v));
        }
        match jobs.get(self.job).map(|j| j.state) {
            Some(JobState::Cancelled) => Some(Err("cancelado".into())),
            Some(JobState::Failed { error }) if self.out.lock().ok()?.is_none() => Some(Err(error)),
            None => Some(Err("el trabajo ya no está en la lista".into())),
            _ => None,
        }
    }
    fn fraction(&self) -> f32 {
        let n = self.total.load(Ordering::Relaxed);
        if n == 0 { 0.0 } else { self.done.load(Ordering::Relaxed) as f32 / n as f32 }
    }
    fn stop(&self, jobs: &Jobs) {
        self.cancel.store(true, Ordering::Relaxed);
        jobs.cancel(self.job);
    }
}

const PRESETS: [&str; 3] = ["Studio", "ORM", "Unreal"];
const SIZES: [u32; 4] = [256, 512, 1024, 2048];
const CHANNELS: [&str; 4] = ["Color", "Rugosidad", "Metálico", "Altura"];
const PREVIEW: u32 = 128;

pub struct FxUi {
    /// Carpeta de proyecto cuyos efectos están cargados.
    loaded: Option<PathBuf>,
    /// Hay cambios sin guardar en `effects/`.
    pub dirty: bool,
    // Texturas
    recipe: tx::Recipe,
    tex_preview: Option<TextureHandle>,
    view: usize,
    brush: tx::Brush,
    paint_on: [bool; 4],
    paint_color: [f32; 3],
    paint_values: [f32; 3],
    stroke: Vec<tx::StrokePoint>,
    preset: usize,
    export_size: usize,
    export: Option<Task<Result<Vec<PathBuf>, String>>>,
    // Partículas
    rate: f32,
    speed: f32,
    spread: f32,
    life: f32,
    gravity: f32,
    wind: f32,
    drag: f32,
    steps: u64,
    seed: u64,
    floor: bool,
    max_bounces: u32,
    particles: Vec<[f32; 2]>,
    sweep: Option<Task<Vec<pt::VariantResult>>>,
    sweep_thumbs: Vec<(String, TextureHandle)>,
    // Flipbook
    fb_layout: usize,
    fb_atlas: u32,
    fb_padding: u32,
    fb_frames: usize,
    fb_steps: u64,
    fb_extent: f32,
    fb_smoke: bool,
    fb_pressure: usize,
    flipbook: Option<Task<Result<fb::Flipbook, String>>>,
    fb_out: Option<(fb::Flipbook, TextureHandle)>,
    // Render
    pub rsize: [u32; 2],
    pub samples: u32,
    pub bounces: u32,
    denoise: bool,
    denoise_radius: u32,
    /// What surrounds the scene: 0 its background colour, 1 a sky, 2 an HDRI.
    pub env: usize,
    pub hdri: Option<std::path::PathBuf>,
    pub env_intensity: f32,
    pub env_rotation: f32,
    pub exposure: f32,
    pub filmic: bool,
    pub aperture: f32,
    pub focus: f32,
    /// The develop settings the shown texture was made with.
    developed: Option<(f32, bool)>,
    render: Option<Task<Result<(nr::RenderImage, nr::Passes), String>>>,
    passes: Option<nr::Passes>,
    render_pass: Arc<Mutex<Option<(nr::RenderImage, u32)>>>,
    render_info: String,
    rendered: Option<(nr::RenderImage, TextureHandle, u32)>,
    // Interfaz web
    import: Option<creativity_webui::Import>,
    web_report: Vec<String>,
    // Uniones
    relations: rel::Relations,
    moving: usize,
    suggestions: Vec<rel::Suggestion>,
    roblox: Option<rel::RobloxReport>,
    // Propuestas
    priority: usize,
    tolerance: f32,
    reduction: Option<Task<creativity_proposals::ReductionReport>>,
    reduction_out: Option<creativity_proposals::ReductionReport>,
    trials: Option<Task<Result<creativity_proposals::SeedTrialResponse, String>>>,
    trial_thumbs: Vec<(String, TextureHandle)>,
    trial_best: Option<u64>,
    // Ráfagas en marcas (C04)
    marker_fx: Option<creativity_proposals::MarkerFxManifest>,
    mfx_anim: usize,
    mfx_marker: usize,
    mfx_socket: usize,
    mfx_name: String,
    mfx_count: u32,
    // Laboratorio: entradas de M03–M08, H01–H11 y C01–C06
    lab: lab::Lab,
}

fn default_recipe() -> tx::Recipe {
    let mut recipe = tx::Recipe::new("Material");
    recipe.push(tx::Layer::new("Base", tx::Surface { base_color: [0.55, 0.45, 0.35], ..Default::default() }));
    let mut top = tx::Layer::new("Desgaste", tx::Surface { base_color: [0.8, 0.8, 0.75], roughness: 0.8, ..Default::default() });
    top.mask = Some(tx::Mask::Noise { seed: 1, scale: 4.0, octaves: 3 });
    recipe.push(top);
    recipe
}

impl Default for FxUi {
    fn default() -> Self {
        FxUi {
            loaded: None,
            dirty: false,
            recipe: default_recipe(),
            tex_preview: None,
            view: 0,
            brush: tx::Brush::default(),
            paint_on: [true, false, false, false],
            paint_color: [0.85, 0.2, 0.15],
            paint_values: [0.9, 1.0, 0.5],
            stroke: Vec::new(),
            preset: 0,
            export_size: 2,
            export: None,
            rate: 200.0,
            speed: 3.0,
            spread: 0.4,
            life: 2.0,
            gravity: 9.8,
            wind: 0.0,
            drag: 0.1,
            steps: 120,
            seed: 1,
            floor: false,
            max_bounces: 4,
            particles: Vec::new(),
            sweep: None,
            sweep_thumbs: Vec::new(),
            fb_layout: 1,
            fb_atlas: 512,
            fb_padding: 2,
            fb_frames: 16,
            fb_steps: 3,
            fb_extent: 6.0,
            fb_smoke: false,
            fb_pressure: 20,
            flipbook: None,
            fb_out: None,
            rsize: [320, 240],
            samples: 16,
            bounces: 2,
            denoise: true,
            denoise_radius: 3,
            env: 1,
            hdri: None,
            env_intensity: 1.0,
            env_rotation: 0.0,
            exposure: 0.0,
            filmic: true,
            aperture: 0.0,
            focus: 0.0,
            developed: None,
            render: None,
            passes: None,
            render_pass: Default::default(),
            render_info: String::new(),
            rendered: None,
            import: None,
            web_report: Vec::new(),
            relations: Default::default(),
            moving: 0,
            suggestions: Vec::new(),
            roblox: None,
            priority: 0,
            tolerance: 0.2,
            reduction: None,
            reduction_out: None,
            trials: None,
            trial_thumbs: Vec::new(),
            trial_best: None,
            marker_fx: None,
            mfx_anim: 0,
            mfx_marker: 0,
            mfx_socket: 0,
            mfx_name: "Chispas".into(),
            mfx_count: 20,
            lab: Default::default(),
        }
    }
}

fn muted(t: impl Into<String>) -> RichText {
    RichText::new(t).small().color(theme::MUTED)
}

fn texture(ui: &Ui, name: &str, w: u32, h: u32, rgba: &[u8]) -> TextureHandle {
    ui.ctx().load_texture(name, ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba), TextureOptions::LINEAR)
}

fn toast_result(app: &mut App, r: Result<String, String>) {
    match r {
        Ok(m) => app.toast(m, false),
        Err(e) => app.toast(e, true),
    }
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    ensure_loaded(app);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Efectos").font(theme::bold(14.0)));
        let can = app.open.is_some();
        let label = if app.fx.dirty { "Guardar*" } else { "Guardar" };
        if ui.add_enabled(can, egui::Button::new(label)).on_hover_text("Guarda texturas, partículas, uniones y marcas en la carpeta «effects» del proyecto").clicked() {
            let r = save_project(app).map(|p| format!("Efectos guardados en {}", p.display()));
            toast_result(app, r);
        }
    });
    ui.label(muted("Texturas, partículas, render por CPU, interfaz web, uniones y propuestas."));
    egui::CollapsingHeader::new("Texturas").default_open(true).show(ui, |ui| textures(app, ui));
    egui::CollapsingHeader::new("Partículas").show(ui, |ui| particles(app, ui));
    egui::CollapsingHeader::new("Flipbook").show(ui, |ui| flipbook(app, ui));
    egui::CollapsingHeader::new("Render por CPU").show(ui, |ui| render(app, ui));
    egui::CollapsingHeader::new("Interfaz web").show(ui, |ui| webui(app, ui));
    egui::CollapsingHeader::new("Uniones").show(ui, |ui| relations(app, ui));
    egui::CollapsingHeader::new("Propuestas").show(ui, |ui| proposals(app, ui));
    egui::CollapsingHeader::new("Laboratorio de texturas").show(ui, |ui| lab::textures(app, ui));
    egui::CollapsingHeader::new("Simulación avanzada").show(ui, |ui| lab::simulation(app, ui));
    egui::CollapsingHeader::new("Funciones propias").show(ui, |ui| lab::own(app, ui));
    let f = &app.fx;
    let busy = f.sweep.is_some() || f.render.is_some() || f.reduction.is_some() || f.trials.is_some() || f.export.is_some() || f.flipbook.is_some();
    if busy || f.fb_out.is_some() {
        ui.ctx().request_repaint_after(Duration::from_millis(80));
    }
}

fn progress_row<T: Send + 'static>(ui: &mut Ui, jobs: &Jobs, t: &Task<T>) {
    ui.horizontal(|ui| {
        ui.add(egui::ProgressBar::new(t.fraction()).show_percentage().desired_width(160.0));
        if ui.button("Cancelar").clicked() {
            t.stop(jobs);
        }
    });
}

// ---------- Texturas ----------

/// Imagen UV (u hacia la derecha, v hacia abajo) de un canal de la receta.
fn uv_image(r: &tx::Recipe, size: u32, view: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let uv = [(x as f32 + 0.5) / size as f32, (y as f32 + 0.5) / size as f32];
            let s = r.sample(&tx::layers::GeometrySample { position: [uv[0], uv[1], 0.0], uv, ..Default::default() });
            let c = match view {
                1 => [s.roughness; 3],
                2 => [s.metallic; 3],
                3 => [s.height; 3],
                _ => s.base_color,
            };
            out.extend(c.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8));
            out.push(255);
        }
    }
    out
}

fn paint_channels(fx: &FxUi) -> tx::PaintChannels {
    tx::PaintChannels {
        base_color: fx.paint_on[0].then_some(fx.paint_color),
        roughness: fx.paint_on[1].then_some(fx.paint_values[0]),
        metallic: fx.paint_on[2].then_some(fx.paint_values[1]),
        height: fx.paint_on[3].then_some(fx.paint_values[2]),
    }
}

/// Cuadrado UV unitario sobre el que se hornea para exportar.
fn uv_quad() -> tx::Mesh {
    tx::Mesh {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0]; 4],
        uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        indices: vec![0, 1, 2, 0, 2, 3],
        face_materials: Vec::new(),
    }
}

fn preset(i: usize, size: u32) -> tx::ExportPreset {
    match i {
        1 => tx::ExportPreset::orm(size),
        2 => tx::ExportPreset::unreal(size),
        _ => tx::ExportPreset::studio(size),
    }
}

fn load_mask_png(p: &Path) -> Result<tx::Mask, String> {
    let img = image::open(p).map_err(|e| e.to_string())?.to_luma32f();
    Ok(tx::Mask::Map { width: img.width(), height: img.height(), data: img.into_raw() })
}

fn textures(app: &mut App, ui: &mut Ui) {
    let before = app.fx.recipe.clone();
    let fx = &mut app.fx;
    let mut changed = false;
    let mut remove = None;
    let mut toast: Option<(String, bool)> = None;
    for (i, l) in fx.recipe.layers.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                changed |= ui.checkbox(&mut l.visible, "").changed();
                changed |= ui.text_edit_singleline(&mut l.name).changed();
                if ui.small_button("Quitar").clicked() {
                    remove = Some(i);
                }
            });
            ui.horizontal(|ui| {
                ui.label("Color");
                changed |= ui.color_edit_button_rgb(&mut l.surface.base_color).changed();
            });
            changed |= ui.add(egui::Slider::new(&mut l.surface.roughness, 0.0..=1.0).text("Rugosidad")).changed();
            changed |= ui.add(egui::Slider::new(&mut l.surface.metallic, 0.0..=1.0).text("Metálico")).changed();
            changed |= ui.add(egui::Slider::new(&mut l.surface.height, 0.0..=1.0).text("Altura")).changed();
            changed |= ui.add(egui::Slider::new(&mut l.opacity.base_color, 0.0..=1.0).text("Opacidad")).changed();
            let kind = match &l.mask {
                None => 0,
                Some(tx::Mask::Noise { .. }) => 1,
                Some(tx::Mask::Map { .. }) => 2,
                Some(_) => 3,
            };
            let names = ["Sin máscara", "Ruido", "Mapa (PNG en gris)", "Otra (de la receta)"];
            let mut pick = kind;
            egui::ComboBox::from_id_salt(("mascara", i)).selected_text(names[kind]).show_ui(ui, |ui| {
                for (k, n) in names.iter().enumerate().take(3) {
                    ui.selectable_value(&mut pick, k, *n);
                }
            });
            if pick != kind {
                match pick {
                    0 => l.mask = None,
                    1 => l.mask = Some(tx::Mask::Noise { seed: 1, scale: 4.0, octaves: 3 }),
                    _ => {
                        if let Some(p) = rfd::FileDialog::new().add_filter("Imagen", &["png", "jpg", "jpeg"]).pick_file() {
                            match load_mask_png(&p) {
                                Ok(m) => l.mask = Some(m),
                                Err(e) => toast = Some((format!("No se pudo leer la máscara: {e}"), true)),
                            }
                        }
                    }
                }
                changed = true;
            }
            match &mut l.mask {
                Some(tx::Mask::Noise { seed, scale, .. }) => {
                    changed |= ui.add(egui::Slider::new(scale, 0.5..=32.0).text("Escala")).changed();
                    changed |= ui.add(egui::DragValue::new(seed).prefix("Semilla ")).changed();
                }
                Some(tx::Mask::Map { width, height, .. }) => {
                    ui.label(muted(format!("Mapa de {width}×{height}")));
                }
                _ => {}
            }
            ui.separator();
        });
    }
    if let Some(i) = remove {
        fx.recipe.layers.remove(i);
        changed = true;
    }
    ui.horizontal(|ui| {
        if ui.button("Añadir capa").clicked() {
            let n = fx.recipe.layers.len() + 1;
            fx.recipe.push(tx::Layer::new(format!("Capa {n}"), tx::Surface::default()));
            changed = true;
        }
        ui.label("Ver");
        egui::ComboBox::from_id_salt("fx-canal").selected_text(CHANNELS[fx.view]).show_ui(ui, |ui| {
            for (k, n) in CHANNELS.iter().enumerate() {
                changed |= ui.selectable_value(&mut fx.view, k, *n).changed();
            }
        });
    });

    // Pintura multicanal (M02) sobre la vista UV.
    ui.label(RichText::new("Pintura").font(theme::bold(12.0)));
    ui.horizontal(|ui| {
        ui.checkbox(&mut fx.paint_on[0], "Color");
        ui.color_edit_button_rgb(&mut fx.paint_color);
    });
    for (k, name) in ["Rugosidad", "Metálico", "Altura"].iter().enumerate() {
        ui.horizontal(|ui| {
            ui.checkbox(&mut fx.paint_on[k + 1], *name);
            ui.add_enabled(fx.paint_on[k + 1], egui::Slider::new(&mut fx.paint_values[k], 0.0..=1.0));
        });
    }
    ui.add(egui::Slider::new(&mut fx.brush.radius, 0.005..=0.3).text("Radio (UV)"));
    ui.add(egui::Slider::new(&mut fx.brush.hardness, 0.0..=1.0).text("Dureza"));
    ui.add(egui::Slider::new(&mut fx.brush.flow, 0.05..=1.0).text("Flujo"));
    ui.add(egui::Slider::new(&mut fx.brush.spacing, 0.05..=1.0).text("Espaciado"));
    let paint = paint_channels(fx);
    let can_paint = paint != tx::PaintChannels::default();

    let side = PREVIEW as f32 * 1.5;
    let (id, size) = match &fx.tex_preview {
        Some(t) => (Some(t.id()), egui::vec2(side, side)),
        None => (None, egui::vec2(side, side)),
    };
    let mut live = false;
    if let Some(id) = id {
        let resp = ui.add(egui::Image::new((id, size)).sense(egui::Sense::click_and_drag())).on_hover_text("Clic y arrastre para pintar");
        let uv_at = |p: egui::Pos2| {
            let r = resp.rect;
            [((p.x - r.left()) / r.width()).clamp(0.0, 1.0), ((p.y - r.top()) / r.height()).clamp(0.0, 1.0)]
        };
        if can_paint && (resp.dragged() || resp.clicked() || resp.drag_started()) {
            if let Some(p) = resp.interact_pointer_pos() {
                let uv = uv_at(p);
                if fx.stroke.last().is_none_or(|l| (l.uv[0] - uv[0]).abs() + (l.uv[1] - uv[1]).abs() > 1e-4) {
                    fx.stroke.push(tx::StrokePoint { uv, pressure: 1.0 });
                    live = true;
                }
            }
        }
        if !fx.stroke.is_empty() && (resp.drag_stopped() || resp.clicked() || !resp.dragged()) {
            let pts = std::mem::take(&mut fx.stroke);
            fx.recipe.paint_stroke(tx::PaintStroke::new(fx.brush, paint, pts));
            changed = true;
        }
    }
    if !can_paint {
        ui.label(muted("Activa al menos un canal para pintar."));
    }
    ui.horizontal(|ui| {
        if ui.add_enabled(!fx.recipe.paint.strokes.is_empty(), egui::Button::new("Deshacer trazo")).clicked() {
            changed |= fx.recipe.undo_stroke();
        }
        if ui.add_enabled(!fx.recipe.paint.redo.is_empty(), egui::Button::new("Rehacer trazo")).clicked() {
            changed |= fx.recipe.redo_stroke();
        }
        ui.label(muted(format!("{} trazos", fx.recipe.paint.strokes.len())));
    });
    if changed || live || fx.tex_preview.is_none() {
        let img = if fx.stroke.is_empty() {
            uv_image(&fx.recipe, PREVIEW, fx.view)
        } else {
            let mut r = fx.recipe.clone();
            r.paint_stroke(tx::PaintStroke::new(fx.brush, paint, fx.stroke.clone()));
            uv_image(&r, PREVIEW, fx.view)
        };
        fx.tex_preview = Some(texture(ui, "fx-textura", PREVIEW, PREVIEW, &img));
    }
    ui.horizontal(|ui| {
        ui.label("Nombre");
        ui.text_edit_singleline(&mut fx.recipe.name);
    });

    // Exportación con preset (M09).
    ui.label(RichText::new("Exportar").font(theme::bold(12.0)));
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("fx-preset").selected_text(PRESETS[fx.preset]).show_ui(ui, |ui| {
            for (k, n) in PRESETS.iter().enumerate() {
                ui.selectable_value(&mut fx.preset, k, *n);
            }
        });
        egui::ComboBox::from_id_salt("fx-tam").selected_text(format!("{} px", SIZES[fx.export_size])).show_ui(ui, |ui| {
            for (k, n) in SIZES.iter().enumerate() {
                ui.selectable_value(&mut fx.export_size, k, format!("{n} px"));
            }
        });
    });
    let project = app.open.as_ref().map(|o| o.s.project.root.clone());
    let jobs = &app.jobs;
    if let Some(t) = &fx.export {
        progress_row(ui, jobs, t);
        if let Some(r) = t.take(jobs) {
            fx.export = None;
            toast = Some(match r.and_then(|r| r) {
                Ok(files) => (format!("{} mapas exportados en {}", files.len(), files.first().and_then(|f| f.parent()).map(|p| p.display().to_string()).unwrap_or_default()), false),
                Err(e) => (format!("No se pudo exportar: {e}"), true),
            });
        }
    } else if ui.button("Exportar a carpeta…").clicked() {
        let mut dlg = rfd::FileDialog::new();
        if let Some(p) = &project {
            let d = p.join("effects").join("texturas");
            let _ = std::fs::create_dir_all(&d);
            dlg = dlg.set_directory(d);
        }
        if let Some(dir) = dlg.pick_folder() {
            let mut recipe = fx.recipe.clone();
            recipe.export = Some(preset(fx.preset, SIZES[fx.export_size]));
            fx.recipe.export = recipe.export.clone();
            fx.export = Some(Task::spawn(jobs, "Exportar texturas", move |_, _, _| tx::export_recipe(&recipe, &uv_quad(), None, &dir).map_err(|e| e.to_string())));
        }
    }
    if ui.button("Guardar en biblioteca…").clicked() {
        let mut dlg = rfd::FileDialog::new();
        if let Some(s) = &project {
            dlg = dlg.set_directory(s);
        }
        if let Some(dir) = dlg.pick_folder() {
            let id: String = fx.recipe.name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
            let entry = tx::MaterialEntry {
                id: if id.is_empty() { "material".into() } else { id },
                name: fx.recipe.name.clone(),
                recipe: fx.recipe.clone(),
                parameters: Default::default(),
                provenance: tx::Provenance { author: app.owner.clone(), origin: tx::Origin::Own, created: String::new() },
                required_files: Vec::new(),
            };
            let thumb = tx::render_thumbnail(&fx.recipe, 128);
            let res = tx::MaterialLibrary::open(dir).and_then(|lib| lib.save(&entry, &thumb));
            toast = Some(match res {
                Ok(p) => (format!("Material guardado en {}", p.display()), false),
                Err(e) => (format!("No se pudo guardar el material: {e}"), true),
            });
        }
    }
    if fx.recipe != before {
        fx.dirty = true;
    }
    if let Some((t, e)) = toast {
        app.toast(t, e);
    }
}

// ---------- Partículas ----------

fn sim_config(fx: &FxUi) -> pt::SimConfig {
    let mut e = pt::Emitter::point(pt::Vec3::ZERO, pt::Vec3::Y, fx.rate);
    e.speed = fx.speed;
    e.spread = fx.spread;
    e.life = fx.life;
    let mut c = pt::SimConfig::new(fx.seed, 1.0 / 30.0).with_field(pt::ForceField::new(vec![
        pt::Force::Gravity(pt::Vec3::new(0.0, -fx.gravity, 0.0)),
        pt::Force::Drag(fx.drag),
        pt::Force::Wind { velocity: pt::Vec3::new(fx.wind, 0.0, 0.0), strength: 1.0 },
    ]));
    c.emitters.push(e);
    c.max_particles = 5000;
    c.max_bounces = fx.max_bounces;
    if fx.floor {
        c.colliders.push(pt::Collider::plane("Suelo", pt::Vec3::ZERO, pt::Vec3::Y, 0.4));
    }
    lab::apply_to_config(fx, &mut c);
    c
}

fn particles(app: &mut App, ui: &mut Ui) {
    let before = particles_json(&app.fx);
    let jobs = &app.jobs;
    let fx = &mut app.fx;
    ui.label(muted("Emisor puntual hacia arriba"));
    ui.add(egui::Slider::new(&mut fx.rate, 1.0..=2000.0).text("Partículas/s"));
    ui.add(egui::Slider::new(&mut fx.speed, 0.0..=20.0).text("Velocidad"));
    ui.add(egui::Slider::new(&mut fx.spread, 0.0..=1.0).text("Apertura"));
    ui.add(egui::Slider::new(&mut fx.life, 0.1..=10.0).text("Vida (s)"));
    ui.label(muted("Fuerzas"));
    ui.add(egui::Slider::new(&mut fx.gravity, 0.0..=30.0).text("Gravedad"));
    ui.add(egui::Slider::new(&mut fx.wind, -10.0..=10.0).text("Viento"));
    ui.add(egui::Slider::new(&mut fx.drag, 0.0..=2.0).text("Arrastre"));
    ui.horizontal(|ui| {
        ui.checkbox(&mut fx.floor, "Suelo que rebota");
        ui.add_enabled(fx.floor, egui::Slider::new(&mut fx.max_bounces, 1..=8).text("Rebotes por paso"));
    });
    ui.add(egui::Slider::new(&mut fx.steps, 1..=600).text("Pasos"));
    ui.add(egui::DragValue::new(&mut fx.seed).prefix("Semilla "));
    ui.horizontal(|ui| {
        if ui.button("Simular").clicked() {
            let mut sim = pt::Simulation::new(sim_config(fx));
            sim.run(fx.steps);
            fx.particles = sim.state.particles.iter().map(|p| [p.position.x, p.position.y]).collect();
        }
        let running = fx.sweep.is_some();
        if ui.add_enabled(!running, egui::Button::new("Barrido de variantes")).clicked() {
            let sweep = pt::VariantSweep {
                base: sim_config(fx),
                seeds: vec![fx.seed, fx.seed + 1, fx.seed + 2],
                winds: vec![pt::Vec3::ZERO, pt::Vec3::new(3.0, 0.0, 0.0)],
                density_scales: vec![1.0, 0.5],
                steps: fx.steps,
                thumb_size: 64,
                view_min: pt::Vec3::new(-6.0, -6.0, -6.0),
                view_max: pt::Vec3::new(6.0, 6.0, 6.0),
            };
            fx.sweep = Some(Task::spawn(jobs, "Barrido de variantes", move |_, _, _| sweep.run()));
        }
        if running {
            ui.spinner();
        }
    });
    if let Some(r) = fx.sweep.as_ref().and_then(|t| t.take(jobs)) {
        fx.sweep = None;
        fx.sweep_thumbs = r
            .unwrap_or_default()
            .iter()
            .map(|v| {
                let label = format!("semilla {} · viento {:.0} · ×{:.1} · {} part.", v.params.seed, v.params.wind.x, v.params.density_scale, v.cost.final_particles);
                (label, texture(ui, &format!("fx-var-{}", v.index), v.thumbnail.width, v.thumbnail.height, &v.thumbnail.pixels))
            })
            .collect();
    }
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width().min(260.0), 180.0), egui::Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 2.0, theme::FIELD);
    if !fx.particles.is_empty() {
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for q in &fx.particles {
            for k in 0..2 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        }
        let span = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-3);
        for q in &fx.particles {
            let x = rect.left() + 8.0 + (q[0] - lo[0]) / span * (rect.width() - 16.0);
            let y = rect.bottom() - 8.0 - (q[1] - lo[1]) / span * (rect.height() - 16.0);
            p.circle_filled(egui::pos2(x, y), 1.5, theme::ACCENT);
        }
    }
    ui.label(muted(format!("{} partículas vivas", fx.particles.len())));
    thumbs(ui, &fx.sweep_thumbs);
    if particles_json(fx) != before {
        fx.dirty = true;
    }
}

fn thumbs(ui: &mut Ui, list: &[(String, TextureHandle)]) {
    ui.horizontal_wrapped(|ui| {
        for (label, t) in list {
            ui.image((t.id(), egui::vec2(64.0, 64.0))).on_hover_text(label);
        }
    });
}

// ---------- Flipbook (H12) ----------

fn fb_settings(fx: &FxUi) -> fb::FlipbookSettings {
    fb::FlipbookSettings { layout: fb::FlipbookLayout::ALL[fx.fb_layout.min(2)], atlas_size: fx.fb_atlas, padding: fx.fb_padding, ..Default::default() }
}

/// Captura los fotogramas (partículas o humo) y empaqueta el atlas.
#[allow(clippy::too_many_arguments)]
fn build_flipbook(cfg: pt::SimConfig, fbs: fb::FlipbookSettings, frames: usize, steps: u64, extent: f32, smoke: Option<usize>, done: &AtomicUsize, total: &AtomicUsize) -> Result<fb::Flipbook, String> {
    let cell = (fbs.atlas_size / fbs.layout.columns()).max(4);
    total.store(frames + 1, Ordering::Relaxed);
    let images = match smoke {
        None => {
            let cam = fb::ParticleCamera { axis: pt::ViewAxis::Front, center: pt::Vec3::new(0.0, extent * 0.6, 0.0), half_extent: extent, width: cell, height: cell };
            let mut sim = pt::Simulation::new(cfg);
            (0..frames)
                .map(|i| {
                    done.store(i, Ordering::Relaxed);
                    fb::capture_particles(&mut sim, 1, steps, &cam).remove(0)
                })
                .collect::<Vec<_>>()
        }
        Some(iterations) => {
            let mut grid = pt::SmokeGrid::new([24, 36, 24], 0.25, pt::Vec3::new(-3.0, 0.0, -3.0));
            grid.pressure_iterations = iterations;
            let cam = pt::SmokeCamera::Ortho(pt::OrthoCamera { axis: pt::ViewAxis::Front, width: cell, height: cell, opacity: 1.5 });
            (0..frames)
                .map(|i| {
                    done.store(i, Ordering::Relaxed);
                    grid.add_source([10, 1, 10], [14, 4, 14], 0.8, 1.0, pt::Vec3::new(0.0, 1.0, 0.0));
                    fb::capture_smoke(&mut grid, 1.0 / 30.0, 1, steps as usize, &cam).remove(0)
                })
                .collect()
        }
    };
    done.store(frames, Ordering::Relaxed);
    fb::Flipbook::build(&images, fbs).map_err(|e| e.to_string())
}

fn flipbook(app: &mut App, ui: &mut Ui) {
    let before = particles_json(&app.fx);
    let project = app.open.as_ref().map(|o| o.s.project.root.clone());
    let jobs = &app.jobs;
    let fx = &mut app.fx;
    let mut toast: Option<(String, bool)> = None;
    ui.label(muted("Atlas para ParticleEmitter.FlipbookLayout de Studio, con las partículas de arriba o con humo."));
    ui.horizontal(|ui| {
        ui.selectable_value(&mut fx.fb_smoke, false, "Partículas");
        ui.selectable_value(&mut fx.fb_smoke, true, "Humo");
    });
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("fb-layout").selected_text(fb::FlipbookLayout::ALL[fx.fb_layout].studio_name()).show_ui(ui, |ui| {
            for (k, l) in fb::FlipbookLayout::ALL.iter().enumerate() {
                ui.selectable_value(&mut fx.fb_layout, k, l.studio_name());
            }
        });
        egui::ComboBox::from_id_salt("fb-atlas").selected_text(format!("{} px", fx.fb_atlas)).show_ui(ui, |ui| {
            for s in [256u32, 512, 1024] {
                ui.selectable_value(&mut fx.fb_atlas, s, format!("{s} px"));
            }
        });
    });
    let cells = fb::FlipbookLayout::ALL[fx.fb_layout].cells();
    fx.fb_frames = fx.fb_frames.clamp(1, cells);
    ui.add(egui::Slider::new(&mut fx.fb_frames, 1..=cells).text("Fotogramas"));
    ui.add(egui::Slider::new(&mut fx.fb_steps, 1..=20).text("Pasos por fotograma"));
    ui.add(egui::Slider::new(&mut fx.fb_padding, 0..=16).text("Margen (px)"));
    if fx.fb_smoke {
        ui.add(egui::Slider::new(&mut fx.fb_pressure, 0..=80).text("Iteraciones de presión")).on_hover_text("0 = sin proyección; más iteraciones dan remolinos más estables");
    } else {
        ui.add(egui::Slider::new(&mut fx.fb_extent, 1.0..=30.0).text("Encuadre (mitad)"));
    }
    if let Some(t) = &fx.flipbook {
        progress_row(ui, jobs, t);
        if let Some(r) = t.take(jobs) {
            fx.flipbook = None;
            match r.and_then(|r| r) {
                Ok(f) => {
                    let tex = texture(ui, "fx-flipbook", f.atlas.width, f.atlas.height, &f.atlas.pixels);
                    fx.fb_out = Some((f, tex));
                }
                Err(e) => toast = Some((format!("No se pudo generar el flipbook: {e}"), true)),
            }
        }
    } else if ui.button("Generar flipbook").clicked() {
        let (cfg, fbs, frames, steps, extent) = (sim_config(fx), fb_settings(fx), fx.fb_frames, fx.fb_steps, fx.fb_extent);
        let smoke = fx.fb_smoke.then_some(fx.fb_pressure);
        fx.flipbook = Some(Task::spawn(jobs, "Generar flipbook", move |_, d, t| build_flipbook(cfg, fbs, frames, steps, extent, smoke, d, t)));
    }
    if let Some((f, tex)) = &fx.fb_out {
        ui.horizontal(|ui| {
            ui.image((tex.id(), egui::vec2(128.0, 128.0))).on_hover_text("Atlas completo");
            let dur = 1.0;
            let t = ui.input(|i| i.time) as f32 % dur;
            let [u0, v0, u1, v1] = f.cell_uv(f.cell_at(t, dur, true));
            ui.add(egui::Image::new((tex.id(), egui::vec2(96.0, 96.0))).uv(egui::Rect::from_min_max(egui::pos2(u0, v0), egui::pos2(u1, v1)))).on_hover_text("Reproducción en bucle (1 s)");
        });
        ui.label(muted(format!("{} · {} fotogramas · celda {} px", f.settings.layout.studio_name(), f.frame_count, f.cell_inner)));
        if f.warnings.is_empty() {
            ui.label(muted("Bordes limpios: ninguna celda se sale de su margen."));
        }
        for w in &f.warnings {
            ui.label(RichText::new(&w.message).small().color(Color32::from_rgb(230, 180, 80)));
        }
        if ui.button(if project.is_some() { "Guardar en effects/flipbook.png" } else { "Guardar PNG…" }).clicked() {
            let path = match &project {
                Some(p) => Some(p.join("effects").join("flipbook.png")),
                None => rfd::FileDialog::new().add_filter("PNG", &["png"]).set_file_name("flipbook.png").save_file(),
            };
            if let Some(p) = path {
                let r = p.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| f.write_png(&p));
                toast = Some(match r {
                    Ok(()) => (format!("Flipbook guardado en {} (FlipbookLayout = {})", p.display(), f.settings.layout.studio_name()), false),
                    Err(e) => (format!("No se pudo guardar el flipbook: {e}"), true),
                });
            }
        }
    }
    if particles_json(fx) != before {
        fx.dirty = true;
    }
    if let Some((t, e)) = toast {
        app.toast(t, e);
    }
}

// ---------- Render por CPU ----------

fn scene_doc(app: &App) -> Option<&Document> {
    app.scenes.iter().find(|s| s.open).or(app.scenes.first()).map(|s| &s.s.doc)
}

/// Escena de ejemplo: suelo y dos cajas, con cámara de tres cuartos.
fn example_scene() -> (nr::Scene, nr::Camera) {
    const TRIS: [[u32; 3]; 12] = [[0, 2, 1], [1, 2, 3], [4, 5, 6], [5, 7, 6], [0, 1, 4], [1, 5, 4], [2, 6, 3], [3, 6, 7], [0, 4, 2], [2, 4, 6], [1, 3, 5], [3, 7, 5]];
    let mut scene = nr::Scene::default();
    for (min, max, col) in [
        ([-10.0, -0.5, -10.0], [10.0, 0.0, 10.0], [0.6, 0.6, 0.6]),
        ([-2.0, 0.0, -2.0], [0.0, 2.0, 0.0], [0.8, 0.3, 0.2]),
        ([1.0, 0.0, 0.5], [2.5, 3.5, 2.0], [0.2, 0.5, 0.8]),
    ] {
        let mut c = [[0.0f32; 3]; 8];
        for (i, v) in c.iter_mut().enumerate() {
            *v = [if i & 1 == 0 { min[0] } else { max[0] }, if i & 2 == 0 { min[1] } else { max[1] }, if i & 4 == 0 { min[2] } else { max[2] }];
        }
        let m = scene.add_material(nr::Material { base_color: nr::V3::from(col), ..Default::default() });
        scene.add_mesh(&c, &TRIS, m);
    }
    scene.lights.push(nr::Light::Directional { dir: nr::V3(-0.4, -1.0, -0.6).norm(), color: nr::V3(1.0, 1.0, 1.0), intensity: 2.5 });
    scene.ambient = nr::V3(0.15, 0.15, 0.18);
    scene.background = nr::V3(0.25, 0.3, 0.38);
    let cam = nr::Camera { pos: nr::V3(9.0, 7.0, 11.0), target: nr::V3(0.0, 1.0, 0.0), up: nr::V3(0.0, 1.0, 0.0), fov_y_deg: 45.0 };
    (scene, cam)
}

/// Escena real del documento de escena abierto (bloques, esferas, cilindros,
/// cuñas, mallas, materiales y cámara del nodo Render).
fn document_scene(app: &App) -> Result<(nr::Scene, nr::Camera, String), String> {
    let doc = scene_doc(app).ok_or("No hay ninguna escena en el proyecto")?;
    let cs = app.with_ctx(|ctx| nr::scene_from_creativity(doc, ctx, &[]));
    if cs.parts == 0 {
        return Err("La escena no tiene piezas visibles que renderizar".into());
    }
    let cam = if cs.camera_from_document { " · cámara del nodo Render" } else { " · cámara automática" };
    let info = format!("«{}»: {} piezas, {} triángulos{cam}", doc.name, cs.parts, cs.scene.triangle_count());
    Ok((cs.scene, cs.camera, info))
}

/// The render panel's settings that decide how a render looks.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub env: usize,
    pub hdri: Option<PathBuf>,
    pub env_intensity: f32,
    pub env_rotation: f32,
    pub bounces: u32,
    pub exposure: f32,
    pub filmic: bool,
    pub aperture: f32,
    pub focus: f32,
}

impl FxUi {
    pub fn look(&self) -> Look {
        Look {
            env: self.env,
            hdri: self.hdri.clone(),
            env_intensity: self.env_intensity,
            env_rotation: self.env_rotation,
            bounces: self.bounces,
            exposure: self.exposure,
            filmic: self.filmic,
            aperture: self.aperture,
            focus: self.focus,
        }
    }
}

pub(crate) fn develop(fx: &Look) -> nr_look::Develop {
    nr_look::Develop { exposure: fx.exposure, tone: if fx.filmic { nr_look::ToneMap::Filmic } else { nr_look::ToneMap::Standard } }
}

/// The sky or HDRI chosen, at its intensity; `None` for the plain background.
pub(crate) fn environment(fx: &Look) -> Result<Option<nr_look::Environment>, String> {
    Ok(match fx.env {
        1 => Some(match nr_look::Environment::day() {
            nr_look::Environment::Sky { zenith, horizon, ground, sun_dir, sun } => {
                let k = fx.env_intensity;
                nr_look::Environment::Sky { zenith: zenith * k, horizon: horizon * k, ground: ground * k, sun_dir, sun: sun * k }
            }
            other => other,
        }),
        2 => {
            let path = fx.hdri.as_ref().ok_or("Elige primero una imagen HDRI (.hdr) o una foto panorámica")?;
            Some(nr_look::Environment::load(path, fx.env_intensity, fx.env_rotation.to_radians())?)
        }
        _ => None,
    })
}

const SURROUNDINGS: [&str; 3] = ["Color de fondo", "Cielo de día", "Imagen HDRI"];

/// What surrounds the scene, exposure and curve, and the lens.
fn look_controls(ui: &mut Ui, fx: &mut FxUi) {
    ui.separator();
    ui.horizontal(|ui| {
        let l = ui.label("Alrededor").id;
        egui::ComboBox::from_id_salt("entorno")
            .selected_text(SURROUNDINGS[fx.env.min(2)])
            .show_ui(ui, |ui| {
                for (i, n) in SURROUNDINGS.iter().enumerate() {
                    ui.selectable_value(&mut fx.env, i, *n);
                }
            })
            .response
            .labelled_by(l);
    });
    if fx.env == 2 {
        ui.horizontal(|ui| {
            if ui.button("Elegir HDRI…").clicked() {
                if let Some(p) = rfd::FileDialog::new().set_title("Imagen de entorno").add_filter("HDRI o foto panorámica", &["hdr", "png", "jpg", "jpeg"]).pick_file() {
                    fx.hdri = Some(p);
                }
            }
            ui.label(muted(fx.hdri.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "ninguna elegida".into())));
        });
        ui.add(egui::Slider::new(&mut fx.env_rotation, -180.0..=180.0).text("Giro del entorno").suffix("°"));
    }
    if fx.env > 0 {
        ui.add(egui::Slider::new(&mut fx.env_intensity, 0.0..=8.0).text("Intensidad del entorno")).on_hover_text("El entorno ilumina la escena con los rebotes de luz");
    }
    ui.add(egui::Slider::new(&mut fx.exposure, -4.0..=4.0).text("Exposición").suffix(" pasos"));
    ui.checkbox(&mut fx.filmic, "Curva fílmica").on_hover_text("Las luces fuertes se suavizan y conservan su color en vez de quemarse en blanco");
    ui.add(egui::Slider::new(&mut fx.aperture, 0.0..=2.0).text("Apertura")).on_hover_text("0 = todo nítido; con más apertura se desenfoca lo que está lejos de la distancia de enfoque");
    ui.add_enabled(fx.aperture > 0.0, egui::Slider::new(&mut fx.focus, 0.0..=200.0).text("Distancia de enfoque")).on_hover_text("0 = enfoca el punto al que mira la cámara");
}

fn render(app: &mut App, ui: &mut Ui) {
    let has_scene = scene_doc(app).is_some();
    let mut start: Option<bool> = None;
    {
        let fx = &mut app.fx;
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut fx.rsize[0]).range(16..=4096).prefix("Ancho "));
            ui.add(egui::DragValue::new(&mut fx.rsize[1]).range(16..=4096).prefix("Alto "));
        });
        ui.add(egui::Slider::new(&mut fx.samples, 1..=512).logarithmic(true).text("Muestras"));
        ui.add(egui::Slider::new(&mut fx.bounces, 0..=8).text("Rebotes de luz")).on_hover_text("0 = solo luz directa; más rebotes dan iluminación global");
        ui.horizontal(|ui| {
            ui.checkbox(&mut fx.denoise, "Quitar ruido");
            ui.add_enabled(fx.denoise, egui::Slider::new(&mut fx.denoise_radius, 1..=8).text("Radio"));
        });
        look_controls(ui, fx);
        ui.horizontal(|ui| {
            let idle = fx.render.is_none();
            if ui.add_enabled(idle && has_scene, egui::Button::new("Renderizar escena")).on_disabled_hover_text("Abre o crea una escena 3D").clicked() {
                start = Some(true);
            }
            if ui.add_enabled(idle, egui::Button::new("Escena de ejemplo")).clicked() {
                start = Some(false);
            }
        });
    }
    let mut msg: Option<(String, bool)> = None;
    if let Some(real) = start {
        let built = if real { document_scene(app) } else { Ok({ let (s, c) = example_scene(); (s, c, "Escena de ejemplo".to_string()) }) };
        let built = built.and_then(|(mut scene, cam, info)| {
            if let Some(env) = environment(&app.fx.look())? {
                if app.fx.bounces == 0 {
                    // Direct light only: the surroundings still tint the shadows.
                    scene.ambient = env.average() * 0.5;
                }
                scene.environment = Some(env);
            }
            Ok((scene, cam, info))
        });
        match built {
            Err(e) => msg = Some((e, true)),
            Ok((scene, cam, info)) => {
                let fx = &mut app.fx;
                let s = nr::RenderSettings { width: fx.rsize[0], height: fx.rsize[1], samples: fx.samples, ..Default::default() };
                let o = nr::TraceOptions { bounces: fx.bounces, denoise: fx.denoise, denoise_radius: fx.denoise_radius, pass_samples: (fx.samples / 16).max(1), aperture: fx.aperture, focus: fx.focus, ..Default::default() };
                let pass = fx.render_pass.clone();
                *pass.lock().unwrap_or_else(|p| p.into_inner()) = None;
                fx.render_info = info;
                fx.render = Some(Task::spawn(&app.jobs, "Render por CPU", move |c, d, t| {
                    let mut on_pass = |img: &nr::RenderImage, n: u32| {
                        *pass.lock().unwrap_or_else(|p| p.into_inner()) = Some((img.clone(), n));
                        true
                    };
                    let progress = |a: usize, b: usize| {
                        d.store(a, Ordering::Relaxed);
                        t.store(b, Ordering::Relaxed);
                    };
                    nr::render_passes(&scene, &cam, &s, &o, c, &progress, &mut on_pass).map_err(|e| match e {
                        nr::RenderError::Cancelled => "Render cancelado".to_string(),
                        e => format!("No se pudo renderizar: {e}"),
                    })
                }));
            }
        }
    }
    let jobs = &app.jobs;
    let fx = &mut app.fx;
    if !fx.render_info.is_empty() {
        ui.label(muted(&fx.render_info));
    }
    if let Some(t) = &fx.render {
        progress_row(ui, jobs, t);
        let pass = fx.render_pass.lock().ok().and_then(|mut g| g.take());
        if let Some((img, n)) = pass {
            let tex = texture(ui, "fx-render", img.width, img.height, &img.developed(develop(&fx.look())));
            fx.rendered = Some((img, tex, n));
            fx.developed = Some((fx.exposure, fx.filmic));
        }
        if let Some(r) = t.take(jobs) {
            fx.render = None;
            match r.and_then(|r| r) {
                Ok((img, passes)) => {
                    let tex = texture(ui, "fx-render", img.width, img.height, &img.developed(develop(&fx.look())));
                    fx.rendered = Some((img, tex, fx.samples));
                    fx.developed = Some((fx.exposure, fx.filmic));
                    fx.passes = Some(passes);
                }
                Err(e) => msg = Some((e.clone(), !e.contains("cancel"))),
            }
        }
    }
    // Exposure and the curve develop the same render again, without tracing.
    if fx.developed.is_some_and(|d| d != (fx.exposure, fx.filmic)) {
        let d = develop(&fx.look());
        if let Some((img, tex, _)) = &mut fx.rendered {
            *tex = texture(ui, "fx-render", img.width, img.height, &img.developed(d));
        }
        fx.developed = Some((fx.exposure, fx.filmic));
    }
    if let Some((img, tex, n)) = &fx.rendered {
        let w = ui.available_width().min(img.width as f32);
        ui.image((tex.id(), egui::vec2(w, w * img.height as f32 / img.width as f32)));
        let state = if fx.render.is_some() { "refinando" } else if fx.denoise { "final, sin ruido" } else { "final" };
        ui.label(muted(format!("{n}/{} muestras por píxel · {state}", fx.samples)));
        if fx.render.is_none() && ui.button("Guardar PNG…").clicked() {
            if let Some(p) = rfd::FileDialog::new().add_filter("PNG", &["png"]).set_file_name("render.png").save_file() {
                msg = Some(match img.save_developed(&p, develop(&fx.look())) {
                    Ok(()) => (format!("Render guardado en {}", p.display()), false),
                    Err(e) => (format!("No se pudo guardar: {e}"), true),
                });
            }
        }
        if let (true, Some(passes)) = (fx.render.is_none(), &fx.passes) {
            if ui.button("Guardar pasadas…").on_hover_text("Color base, normales y profundidad, cada una en su PNG, para componer después").clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("PNG", &["png"]).set_file_name("render.png").save_file() {
                    msg = Some(match passes.save(&p) {
                        Ok(files) => (format!("{} pasadas guardadas junto a {}", files.len(), p.display()), false),
                        Err(e) => (format!("No se pudieron guardar las pasadas: {e}"), true),
                    });
                }
            }
        }
    }
    if let Some((m, e)) = msg {
        app.toast(m, e);
    }
}

// ---------- Interfaz web ----------

fn ui_doc(app: &App) -> Option<&Document> {
    app.open.as_ref().map(|o| &o.s.doc).filter(|d| matches!(d.kind, DocumentKind::Ui))
}

fn webui(app: &mut App, ui: &mut Ui) {
    let Some(doc) = ui_doc(app) else {
        ui.label(muted("Abre un documento de interfaz para exportarlo o importarlo."));
        return;
    };
    ui.label(muted(creativity_webui::fidelity(doc).summary()));
    let mut toast: Option<(String, bool)> = None;
    let mut pending = None;
    let mut report = None;
    ui.horizontal(|ui| {
        if ui.button("Exportar HTML/CSS…").clicked() {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                let e = creativity_webui::export_html(doc, "estilos.css");
                let r = std::fs::write(dir.join("index.html"), &e.html).and_then(|_| std::fs::write(dir.join("estilos.css"), &e.css));
                toast = Some(match r {
                    Ok(()) => (format!("Exportado a {} ({})", dir.display(), e.report.summary()), false),
                    Err(e) => (format!("No se pudo exportar: {e}"), true),
                });
                report = Some(e.report.details());
            }
        }
        if ui.button("Exportar TSX…").clicked() {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                let e = creativity_webui::export_tsx(doc);
                let r = e.screens.iter().try_for_each(|s| std::fs::write(dir.join(&s.file_name), &s.source));
                toast = Some(match r {
                    Ok(()) => (format!("{} pantallas exportadas a {}", e.screens.len(), dir.display()), false),
                    Err(e) => (format!("No se pudo exportar: {e}"), true),
                });
                report = Some(e.report.details());
            }
        }
        if ui.button("Importar carpeta…").clicked() {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                pending = Some(import_dir(doc, &dir));
            }
        }
    });
    if let Some(r) = report {
        app.fx.web_report = r;
    }
    match pending {
        Some(Ok(i)) => app.fx.import = Some(i),
        Some(Err(e)) => toast = Some((format!("No se pudo importar: {e}"), true)),
        None => {}
    }
    let mut apply = None;
    if let Some(i) = &mut app.fx.import {
        ui.label(format!("{} cambios detectados{}", i.changes.len(), if i.verified { "" } else { " (sin verificar)" }));
        for c in i.changes.iter().take(30) {
            ui.label(muted(format!("«{}» {}", c.name, c.property)));
        }
        if !i.unreflected.is_empty() {
            ui.label(RichText::new("No reflejado:").color(theme::MUTED));
            for u in &i.unreflected {
                ui.label(muted(u));
            }
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(i.command.is_some(), egui::Button::new("Aplicar (se puede deshacer)")).clicked() {
                apply = Some(i.command.take());
            }
            if ui.button("Descartar").clicked() {
                apply = Some(None);
            }
        });
    }
    if let Some(cmd) = apply {
        app.fx.import = None;
        if let Some(cmd) = cmd {
            app.exec_document(cmd);
            toast = Some(("Importación aplicada como un paso deshacible".into(), false));
        }
    }
    for d in &app.fx.web_report {
        ui.label(muted(d));
    }
    if let Some((t, e)) = toast {
        app.toast(t, e);
    }
}

fn import_dir(doc: &Document, dir: &std::path::Path) -> Result<creativity_webui::Import, String> {
    let files: Vec<PathBuf> = std::fs::read_dir(dir).map_err(|e| e.to_string())?.filter_map(|e| e.ok().map(|e| e.path())).collect();
    let ext = |p: &PathBuf, x: &str| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(x));
    let read = |p: &PathBuf| std::fs::read_to_string(p).map_err(|e| e.to_string());
    if let Some(html) = files.iter().find(|p| ext(p, "html")) {
        let css = match files.iter().find(|p| ext(p, "css")) {
            Some(c) => read(c)?,
            None => String::new(),
        };
        return creativity_webui::import_html(doc, &read(html)?, &css);
    }
    let sources: Vec<String> = files.iter().filter(|p| ext(p, "tsx")).map(read).collect::<Result<_, _>>()?;
    if sources.is_empty() {
        return Err("la carpeta no tiene .html ni .tsx".into());
    }
    let refs: Vec<&str> = sources.iter().map(String::as_str).collect();
    creativity_webui::import_tsx(doc, &refs)
}

// ---------- Uniones ----------

fn bodies(doc: &Document) -> Vec<rel::Body> {
    let mut out = Vec::new();
    for id in doc.walk() {
        let Some(n) = doc.get(&id) else { continue };
        if !creativity_roblox::is_base_part(&n.class) {
            continue;
        }
        let w = creativity_scene::scene::world(doc, &id).p;
        let sockets = doc
            .children_of(Some(&id))
            .iter()
            .filter_map(|c| doc.get(c))
            .filter(|c| c.class == "Attachment")
            .map(|c| {
                let d = creativity_scene::scene::world(doc, &c.id).p - w;
                rel::Socket { name: c.name.clone(), position: d.to_array(), normal: d.normalize_or_zero().to_array(), accepts: vec![] }
            })
            .collect();
        out.push(rel::Body { id: n.name.clone(), position: w.to_array(), anchored: false, sockets, group: None });
    }
    out
}


fn relations(app: &mut App, ui: &mut Ui) {
    let bs = scene_doc(app).map(bodies).unwrap_or_default();
    let before = app.fx.relations.to_json();
    let mut toast: Option<(String, bool)> = None;
    let fx = &mut app.fx;
    ui.label(muted("Se guardan en «relations.json» del proyecto con el botón Guardar del panel."));
    let mut remove = None;
    for j in &fx.relations.joints {
        ui.horizontal(|ui| {
            ui.label(format!("{}: {} ({}.{} ↔ {}.{})", j.id, j.kind.label(), j.a.0, j.a.1, j.b.0, j.b.1));
            if ui.small_button("Quitar").clicked() {
                remove = Some(j.id.clone());
            }
        });
    }
    if let Some(id) = remove {
        fx.relations.remove(&id);
    }
    if fx.relations.joints.is_empty() {
        ui.label(muted("Sin uniones."));
    }
    for i in fx.relations.validate(&bs) {
        ui.label(RichText::new(i.message).small().color(if i.error { Color32::LIGHT_RED } else { theme::MUTED }));
    }
    ui.separator();
    if bs.is_empty() {
        ui.label(muted("Abre una escena con piezas (y Attachment como enchufes) para pedir sugerencias."));
    } else {
        fx.moving = fx.moving.min(bs.len() - 1);
        egui::ComboBox::from_label("Pieza a unir").selected_text(bs[fx.moving].id.clone()).show_ui(ui, |ui| {
            for (i, b) in bs.iter().enumerate() {
                ui.selectable_value(&mut fx.moving, i, &b.id);
            }
        });
        if ui.button("Sugerir uniones").clicked() {
            fx.suggestions = rel::Assistant::default().suggest(&bs[fx.moving], &bs, &fx.relations);
            if fx.suggestions.is_empty() {
                toast = Some(("El asistente no encontró enchufes cercanos y alineados".into(), false));
            }
        }
    }
    let mut accept = None;
    for (i, s) in fx.suggestions.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label(muted(format!("{} · {:.2}: {}", s.joint.kind.label(), s.score, s.reason)));
            if ui.small_button("Aceptar").clicked() {
                accept = Some(i);
            }
        });
    }
    if let Some(i) = accept {
        let s = fx.suggestions.remove(i);
        if let Err(issues) = rel::Assistant::default().accept(&s, &bs, &mut fx.relations) {
            let m: Vec<String> = issues.into_iter().map(|i| i.message).collect();
            toast = Some((format!("No se aceptó: {}", m.join("; ")), true));
        }
    }
    ui.separator();
    if ui.button("Informe de exportación a Roblox").clicked() {
        fx.roblox = Some(rel::export_roblox(&fx.relations));
    }
    if let Some(r) = &fx.roblox {
        for j in &r.joints {
            ui.label(muted(format!("{} → {}", j.joint, j.class)));
            for l in &j.lost {
                ui.label(muted(format!("   se pierde: {l}")));
            }
        }
        for l in &r.lost {
            ui.label(muted(format!("Se pierde: {l}")));
        }
        if !r.collision_groups.is_empty() {
            ui.label(muted(format!("Grupos de colisión: {}", r.collision_groups.join(", "))));
        }
    }
    if fx.relations.to_json() != before {
        fx.dirty = true;
    }
    if let Some((t, e)) = toast {
        app.toast(t, e);
    }
}

// ---------- Propuestas ----------

fn registry() -> creativity_proposals::OperatorRegistry {
    use creativity_proposals::*;
    let mut reg = OperatorRegistry::default();
    let spec = OperatorSpec {
        id: "viento".into(),
        plugin: "escritorio".into(),
        description: "Añade viento lateral".into(),
        params: vec![ParamSpec { name: "fuerza".into(), ty: ParamType::Float, default: Some(ParamValue::Float(3.0)) }],
    };
    let _ = reg.register(spec, |p, cfg| {
        let f = p.get("fuerza").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        for k in cfg.force_keys.iter_mut() {
            k.field.forces.push(pt::Force::Wind { velocity: pt::Vec3::new(f, 0.0, 0.0), strength: 1.0 });
        }
    });
    reg
}

fn proposals(app: &mut App, ui: &mut Ui) {
    use creativity_proposals as pr;
    let jobs = &app.jobs;
    let fx = &mut app.fx;
    ui.label(muted("Usa el emisor y las fuerzas de «Partículas»."));
    ui.label(RichText::new("Reducción de coste").font(theme::bold(12.0)));
    let names = ["Duración del destello", "Silueta"];
    egui::ComboBox::from_label("Rasgo prioritario").selected_text(names[fx.priority]).show_ui(ui, |ui| {
        for (i, n) in names.iter().enumerate() {
            ui.selectable_value(&mut fx.priority, i, *n);
        }
    });
    ui.add(egui::Slider::new(&mut fx.tolerance, 0.0..=1.0).text("Tolerancia"));
    ui.horizontal(|ui| {
        if ui.add_enabled(fx.reduction.is_none(), egui::Button::new("Reducir coste")).clicked() {
            let spec = pr::EffectSpec { config: sim_config(fx), atlas_size: 256, steps: fx.steps };
            let (prio, tol) = (if fx.priority == 0 { pr::PriorityTrait::FlashDuration } else { pr::PriorityTrait::Silhouette }, fx.tolerance);
            fx.reduction = Some(Task::spawn(jobs, "Reducir coste", move |_, _, _| {
                let reds = pr::default_reductions(&spec);
                pr::reduce_cost(&spec, &reds, prio, tol)
            }));
        }
        if fx.reduction.is_some() {
            ui.spinner();
        }
    });
    if let Some(r) = fx.reduction.as_ref().and_then(|t| t.take(jobs)) {
        fx.reduction = None;
        fx.reduction_out = r.ok();
    }
    if let Some(r) = &fx.reduction_out {
        ui.label(format!("Elegida: {}", r.chosen));
        for v in std::iter::once(&r.baseline).chain(&r.variants) {
            ui.label(muted(format!("{} · coste {:.0} · rasgo {:.2}{}", v.name, v.cost, v.trait_value, if v.kept { "" } else { " (descartada)" })));
        }
    }
    ui.separator();
    ui.label(RichText::new("Prueba de semillas (viento)").font(theme::bold(12.0)));
    ui.horizontal(|ui| {
        if ui.add_enabled(fx.trials.is_none(), egui::Button::new("Probar 6 semillas")).clicked() {
            let req = pr::SeedTrialRequest {
                operator: "viento".into(),
                params: Default::default(),
                base: sim_config(fx),
                seeds: (fx.seed..fx.seed + 6).collect(),
                steps: fx.steps,
                thumbnail_size: 64,
            };
            fx.trials = Some(Task::spawn(jobs, "Probar semillas", move |_, _, _| pr::run_seed_trials(&registry(), &req).map_err(|e| e.to_string())));
        }
        if fx.trials.is_some() {
            ui.spinner();
        }
    });
    let mut err = None;
    if let Some(r) = fx.trials.as_ref().and_then(|t| t.take(jobs)) {
        fx.trials = None;
        match r.and_then(|r| r) {
            Ok(resp) => {
                fx.trial_best = Some(resp.change.seed);
                fx.trial_thumbs = resp
                    .trials
                    .iter()
                    .map(|t| {
                        let rgba: Vec<u8> = t.preview.pixels.iter().flat_map(|&v| [v, v, v, 255]).collect();
                        (format!("semilla {} · {} part. · coste {}", t.seed, t.particles, t.cost), texture(ui, &format!("fx-seed-{}", t.seed), t.preview.width, t.preview.height, &rgba))
                    })
                    .collect();
            }
            Err(e) => err = Some(e),
        }
    }
    thumbs(ui, &fx.trial_thumbs);
    if let Some(s) = fx.trial_best {
        ui.horizontal(|ui| {
            ui.label(muted(format!("Sugerida: semilla {s}")));
            if ui.small_button("Usar").clicked() {
                fx.seed = s;
            }
        });
    }
    if let Some(e) = err {
        app.toast(format!("No se pudo probar: {e}"), true);
    }
    ui.separator();
    marker_fx(app, ui);
}

// ---------- Ráfagas en marcas de clip (C04) ----------

struct ClipRig {
    clip: creativity_animation::Clip,
    rig: creativity_proposals::RigSockets,
}

/// Clips del proyecto con su rig; los que no se pueden abrir vienen con el motivo.
fn clip_rigs(app: &App) -> (Vec<ClipRig>, Vec<String>) {
    let (mut ok, mut bad) = (Vec::new(), Vec::new());
    let mut order: Vec<&crate::anim::Anim> = app.anims.iter().collect();
    if let Some(a) = app.an() {
        order.retain(|x| x.id() != a.id());
        order.insert(0, a);
    }
    for a in order {
        match crate::anim::bound(&app.scenes, &app.anims, &a.s.doc) {
            Ok(b) => {
                let mut rig = creativity_proposals::RigSockets::from_rig(&b.rig, |id| b.scene.get(id).map(|n| n.name.clone()));
                // Los Attachment del modelo animado también sirven de enchufe.
                for id in b.scene.subtree(&b.clip.rig) {
                    if let Some(n) = b.scene.get(&id).filter(|n| n.class == "Attachment") {
                        if let Some(p) = n.parent.as_ref().and_then(|p| b.scene.get(p)) {
                            rig = rig.with_attachment(&n.name, &p.name);
                        }
                    }
                }
                ok.push(ClipRig { clip: b.clip, rig });
            }
            Err(e) => bad.push(format!("«{}»: {e}", a.s.doc.name)),
        }
    }
    (ok, bad)
}

fn marker_fx(app: &mut App, ui: &mut Ui) {
    use creativity_proposals as pr;
    ui.label(RichText::new("Ráfagas en marcas de clip").font(theme::bold(12.0)));
    let (clips, problems) = clip_rigs(app);
    let project = app.open.as_ref().map(|o| o.s.project.root.clone());
    let mut toast: Option<(String, bool)> = None;
    let fx = &mut app.fx;
    if clips.is_empty() {
        ui.add_enabled(false, egui::Button::new("Colocar ráfaga"));
        ui.label(muted(if app.anims.is_empty() {
            "Hace falta un clip de animación con rig: crea una animación en la pestaña «Animaciones» sobre un modelo con articulaciones y añade marcas."
        } else {
            "Ningún clip del proyecto se puede abrir con su rig:"
        }));
        for p in &problems {
            ui.label(muted(p));
        }
        return;
    }
    fx.mfx_anim = fx.mfx_anim.min(clips.len() - 1);
    egui::ComboBox::from_label("Clip").selected_text(clips[fx.mfx_anim].clip.name.clone()).show_ui(ui, |ui| {
        for (i, c) in clips.iter().enumerate() {
            ui.selectable_value(&mut fx.mfx_anim, i, &c.clip.name);
        }
    });
    let c = &clips[fx.mfx_anim];
    let sockets: Vec<String> = c.rig.attachments.iter().map(|(a, _)| a.clone()).chain(c.rig.bones.iter().cloned()).collect();
    let markers = &c.clip.markers;
    if markers.is_empty() || sockets.is_empty() {
        ui.add_enabled(false, egui::Button::new("Colocar ráfaga"));
        ui.label(muted(if markers.is_empty() { "El clip no tiene marcas: añádelas en la línea de tiempo de la animación." } else { "El rig no tiene huesos ni Attachment a los que atar la ráfaga." }));
    } else {
        fx.mfx_marker = fx.mfx_marker.min(markers.len() - 1);
        fx.mfx_socket = fx.mfx_socket.min(sockets.len() - 1);
        egui::ComboBox::from_label("Marca").selected_text(format!("{} (fotograma {:.0})", markers[fx.mfx_marker].name, markers[fx.mfx_marker].frame)).show_ui(ui, |ui| {
            for (i, m) in markers.iter().enumerate() {
                ui.selectable_value(&mut fx.mfx_marker, i, format!("{} (fotograma {:.0})", m.name, m.frame));
            }
        });
        egui::ComboBox::from_label("Enchufe").selected_text(sockets[fx.mfx_socket].clone()).show_ui(ui, |ui| {
            for (i, s) in sockets.iter().enumerate() {
                ui.selectable_value(&mut fx.mfx_socket, i, s);
            }
        });
        ui.horizontal(|ui| {
            ui.label("Emisor");
            ui.text_edit_singleline(&mut fx.mfx_name);
        });
        ui.add(egui::Slider::new(&mut fx.mfx_count, 1..=500).text("Partículas"));
        if ui.button("Colocar ráfaga").on_hover_text("Usa velocidad, apertura y vida de «Partículas»").clicked() {
            let emitter = sim_config(fx).emitters.remove(0);
            let req = pr::BurstRequest { marker: markers[fx.mfx_marker].name.clone(), socket: sockets[fx.mfx_socket].clone(), emitter_name: fx.mfx_name.clone(), count: fx.mfx_count, emitter };
            let mut m = fx.marker_fx.take().filter(|m| m.clip == c.clip.name).unwrap_or_else(|| pr::MarkerFxManifest::new(&c.clip, &c.rig));
            match m.place(&c.clip, &c.rig, &req) {
                Ok(b) => toast = Some((format!("Ráfaga «{}» en «{}» ({:.2} s, {})", b.emitter, b.marker, b.time, b.attachment), false)),
                Err(e) => toast = Some((format!("No se pudo colocar: {e}"), true)),
            }
            fx.marker_fx = Some(m);
            fx.dirty = true;
        }
    }
    let Some(m) = &fx.marker_fx else { return };
    if m.clip != c.clip.name {
        ui.label(muted(format!("El manifiesto guardado es del clip «{}».", m.clip)));
    }
    for b in &m.bindings {
        ui.label(muted(format!("{} @ {} (fotograma {:.0}) → {} / {} · {} part.", b.emitter, b.marker, b.frame, b.bone, b.attachment, b.count)));
    }
    for l in m.report() {
        ui.label(muted(l));
    }
    let mut clear = false;
    ui.horizontal(|ui| {
        if ui.add_enabled(!m.bindings.is_empty(), egui::Button::new("Exportar manifiesto y Luau…")).clicked() {
            let mut dlg = rfd::FileDialog::new();
            if let Some(p) = &project {
                let d = p.join("effects");
                let _ = std::fs::create_dir_all(&d);
                dlg = dlg.set_directory(d);
            }
            if let Some(dir) = dlg.pick_folder() {
                let stem: String = m.clip.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
                let (j, l) = (dir.join(format!("{stem}.marcas.json")), dir.join(format!("{stem}.marcas.luau")));
                toast = Some(match std::fs::write(&j, m.to_json()).and_then(|_| std::fs::write(&l, m.luau())) {
                    Ok(()) => (format!("Manifiesto y controlador Luau guardados en {}", dir.display()), false),
                    Err(e) => (format!("No se pudo exportar: {e}"), true),
                });
            }
        }
        if ui.button("Vaciar").clicked() {
            clear = true;
        }
    });
    if clear {
        fx.marker_fx = None;
        fx.dirty = true;
    }
    if let Some((t, e)) = toast {
        app.toast(t, e);
    }
}

// ---------- Persistencia en la carpeta del proyecto ----------

const TEXTURES_FILE: &str = "texturas.json";
const PARTICLES_FILE: &str = "particulas.json";
const MARKERS_FILE: &str = "marcas.json";
const RELATIONS_FILE: &str = "relations.json";

fn particles_json(fx: &FxUi) -> Value {
    json!({
        "version": 1,
        "rate": fx.rate, "speed": fx.speed, "spread": fx.spread, "life": fx.life,
        "gravity": fx.gravity, "wind": fx.wind, "drag": fx.drag,
        "steps": fx.steps, "seed": fx.seed, "floor": fx.floor, "max_bounces": fx.max_bounces,
        "flipbook": {
            "layout": fb::FlipbookLayout::ALL[fx.fb_layout.min(2)].studio_name(),
            "atlas_size": fx.fb_atlas, "padding": fx.fb_padding, "frames": fx.fb_frames,
            "steps_per_frame": fx.fb_steps, "half_extent": fx.fb_extent,
            "smoke": fx.fb_smoke, "pressure_iterations": fx.fb_pressure,
        },
    })
}

fn apply_particles(fx: &mut FxUi, v: &Value) {
    let f = |v: &Value, k: &str, d: f32| v.get(k).and_then(Value::as_f64).map_or(d, |x| x as f32);
    let u = |v: &Value, k: &str, d: u64| v.get(k).and_then(Value::as_u64).unwrap_or(d);
    let b = |v: &Value, k: &str, d: bool| v.get(k).and_then(Value::as_bool).unwrap_or(d);
    fx.rate = f(v, "rate", fx.rate);
    fx.speed = f(v, "speed", fx.speed);
    fx.spread = f(v, "spread", fx.spread);
    fx.life = f(v, "life", fx.life);
    fx.gravity = f(v, "gravity", fx.gravity);
    fx.wind = f(v, "wind", fx.wind);
    fx.drag = f(v, "drag", fx.drag);
    fx.steps = u(v, "steps", fx.steps).max(1);
    fx.seed = u(v, "seed", fx.seed);
    fx.floor = b(v, "floor", fx.floor);
    fx.max_bounces = u(v, "max_bounces", fx.max_bounces as u64) as u32;
    if let Some(g) = v.get("flipbook") {
        if let Some(i) = g.get("layout").and_then(Value::as_str).and_then(|n| fb::FlipbookLayout::ALL.iter().position(|l| l.studio_name() == n)) {
            fx.fb_layout = i;
        }
        fx.fb_atlas = u(g, "atlas_size", fx.fb_atlas as u64) as u32;
        fx.fb_padding = u(g, "padding", fx.fb_padding as u64) as u32;
        fx.fb_frames = u(g, "frames", fx.fb_frames as u64) as usize;
        fx.fb_steps = u(g, "steps_per_frame", fx.fb_steps).max(1);
        fx.fb_extent = f(g, "half_extent", fx.fb_extent);
        fx.fb_smoke = b(g, "smoke", fx.fb_smoke);
        fx.fb_pressure = u(g, "pressure_iterations", fx.fb_pressure as u64) as usize;
    }
}

/// Carga los efectos guardados en `root`; devuelve los avisos de lo que no se pudo leer.
fn load_effects(fx: &mut FxUi, root: &Path) -> Vec<String> {
    let mut errors = Vec::new();
    let dir = root.join("effects");
    let read = |p: PathBuf| std::fs::read_to_string(p).ok();
    if let Some(s) = read(dir.join(TEXTURES_FILE)) {
        match serde_json::from_str::<tx::Recipe>(&s) {
            Ok(r) => fx.recipe = r,
            Err(e) => errors.push(format!("effects/{TEXTURES_FILE}: {e}")),
        }
    }
    if let Some(s) = read(dir.join(PARTICLES_FILE)) {
        match serde_json::from_str::<Value>(&s) {
            Ok(v) => apply_particles(fx, &v),
            Err(e) => errors.push(format!("effects/{PARTICLES_FILE}: {e}")),
        }
    }
    if let Some(s) = read(dir.join(MARKERS_FILE)) {
        match creativity_proposals::MarkerFxManifest::from_json(&s) {
            Ok(m) => fx.marker_fx = Some(m),
            Err(e) => errors.push(format!("effects/{MARKERS_FILE}: {e}")),
        }
    }
    if let Some(s) = read(dir.join(lab::LAB_FILE)) {
        match serde_json::from_str::<lab::LabSettings>(&s) {
            Ok(l) => fx.lab.settings = l,
            Err(e) => errors.push(format!("effects/{}: {e}", lab::LAB_FILE)),
        }
    }
    // Las uniones siguen en la raíz del proyecto, donde ya estaban.
    if let Some(s) = read(root.join(RELATIONS_FILE)) {
        match rel::Relations::from_json(&s) {
            Ok(r) => fx.relations = r,
            Err(e) => errors.push(format!("{RELATIONS_FILE}: {e}")),
        }
    }
    errors
}

fn write_effects(fx: &FxUi, root: &Path) -> std::io::Result<PathBuf> {
    let dir = root.join("effects");
    std::fs::create_dir_all(&dir)?;
    let atomic = |p: PathBuf, s: String| -> std::io::Result<()> {
        let tmp = p.with_extension("json.tmp");
        std::fs::write(&tmp, s)?;
        std::fs::rename(&tmp, &p)
    };
    atomic(dir.join(TEXTURES_FILE), serde_json::to_string_pretty(&fx.recipe).map_err(std::io::Error::other)?)?;
    atomic(dir.join(PARTICLES_FILE), serde_json::to_string_pretty(&particles_json(fx)).unwrap_or_default())?;
    atomic(dir.join(lab::LAB_FILE), serde_json::to_string_pretty(&fx.lab.settings).unwrap_or_default())?;
    match &fx.marker_fx {
        Some(m) => atomic(dir.join(MARKERS_FILE), m.to_json())?,
        None => {
            let _ = std::fs::remove_file(dir.join(MARKERS_FILE));
        }
    }
    if !fx.relations.joints.is_empty() || root.join(RELATIONS_FILE).exists() {
        atomic(root.join(RELATIONS_FILE), fx.relations.to_json())?;
    }
    Ok(dir)
}

/// Al cambiar de proyecto, vacía el panel y carga los efectos del nuevo.
pub fn ensure_loaded(app: &mut App) {
    let root = app.open.as_ref().map(|o| o.s.project.root.clone());
    if root == app.fx.loaded {
        return;
    }
    let Some(root) = root else {
        app.fx.loaded = None;
        return;
    };
    let mut fx = FxUi::default();
    let errors = load_effects(&mut fx, &root);
    fx.loaded = Some(root);
    app.fx = fx;
    for e in errors {
        app.toast(format!("No se pudo leer {e}"), true);
    }
}

/// Guarda los efectos en la carpeta del proyecto abierto.
pub fn save_project(app: &mut App) -> Result<PathBuf, String> {
    let root = app.open.as_ref().map(|o| o.s.project.root.clone()).ok_or("No hay ningún proyecto abierto")?;
    if app.fx.loaded.as_ref() != Some(&root) {
        return Err("Los efectos del panel no son de este proyecto".into());
    }
    let dir = write_effects(&app.fx, &root).map_err(|e| format!("No se pudieron guardar los efectos: {e}"))?;
    app.fx.dirty = false;
    Ok(dir)
}

/// Para `App::save`: guarda solo si hay cambios del panel en el proyecto abierto.
pub fn save_if_dirty(app: &mut App) {
    if app.fx.dirty && app.fx.loaded.is_some() {
        if let Err(e) = save_project(app) {
            app.toast(e, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sky lights the example scene, exposure develops it again without
    /// tracing, and the passes go to three pictures.
    #[test]
    fn a_sky_render_is_developed_again_and_its_passes_saved() {
        use egui_kittest::kittest::Queryable;
        let (mut h, _d) = crate::ui_tests::window();
        h.state_mut().left_tab = crate::app::LeftTab::Effects;
        h.state_mut().show.left = true;
        // After the panel has loaded the project's saved settings.
        h.run_steps(2);
        {
            let fx = &mut h.state_mut().fx;
            fx.rsize = [32, 24];
            fx.samples = 4;
            fx.bounces = 1;
            fx.env = 1;
        }
        // The section sits below the window's edge: open it and press by accessibility.
        h.get_by_label("Render por CPU").click_accesskit();
        h.run_steps(2);
        h.get_by_label("Escena de ejemplo").click_accesskit();
        let start = std::time::Instant::now();
        while h.state().fx.render.is_some() || h.state().fx.passes.is_none() {
            assert!(start.elapsed() < Duration::from_secs(60), "the render finishes");
            h.run_steps(1);
            std::thread::sleep(Duration::from_millis(10));
        }
        let (img, _, _) = h.state().fx.rendered.as_ref().unwrap();
        let sky = img.rgba.as_chunks::<4>().0.iter().take(32).map(|p| p[2]).sum::<f32>() / 32.0;
        assert!(sky > 0.2, "the top row shows the blue sky: {sky}");
        assert_eq!((img.width, img.height), (32, 24));
        assert_eq!(h.state().fx.developed, Some((0.0, true)));
        h.state_mut().fx.exposure = 2.0;
        h.run_steps(2);
        assert_eq!(h.state().fx.developed, Some((2.0, true)), "developed again at the new exposure");
        assert!(h.state().fx.render.is_none(), "without tracing again");
        let dir = temp("pasadas");
        let files = h.state().fx.passes.as_ref().unwrap().save(&dir.join("prueba.png")).unwrap();
        assert_eq!(files.len(), 3);
        assert!(files.iter().all(|f| f.exists()));
        let depth = image::open(&files[2]).unwrap().to_rgba8();
        let (bottom, top) = (depth.get_pixel(16, 23).0, depth.get_pixel(16, 0).0);
        assert!(bottom[3] == 255 && (top[3] == 0 || top[0] < bottom[0]), "the floor at the bottom is nearer (lighter) than what is at the top: {bottom:?} {top:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("creativity-fx-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn effects_round_trip_in_project_folder() {
        let root = temp("persist");
        let mut fx = FxUi { rate: 42.0, floor: true, fb_layout: 2, fb_pressure: 7, ..Default::default() };
        fx.recipe.name = "Óxido".into();
        fx.recipe.paint_stroke(tx::PaintStroke::new(tx::Brush::default(), tx::PaintChannels { roughness: Some(0.2), ..Default::default() }, vec![tx::StrokePoint { uv: [0.5, 0.5], pressure: 1.0 }]));
        write_effects(&fx, &root).unwrap();
        assert!(root.join("effects").join(TEXTURES_FILE).exists() && root.join("effects").join(PARTICLES_FILE).exists());
        let mut back = FxUi::default();
        assert!(load_effects(&mut back, &root).is_empty());
        assert_eq!(back.recipe, fx.recipe);
        assert_eq!(particles_json(&back), particles_json(&fx));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn painting_changes_the_uv_preview() {
        let mut r = default_recipe();
        let a = uv_image(&r, 16, 0);
        assert_eq!(a.len(), 16 * 16 * 4);
        r.paint_stroke(tx::PaintStroke::new(tx::Brush { radius: 0.3, hardness: 1.0, ..Default::default() }, tx::PaintChannels { base_color: Some([1.0, 0.0, 0.0]), ..Default::default() }, vec![tx::StrokePoint { uv: [0.5, 0.5], pressure: 1.0 }]));
        assert_ne!(a, uv_image(&r, 16, 0));
        assert!(r.undo_stroke());
        assert_eq!(a, uv_image(&r, 16, 0));
    }

    #[test]
    fn export_with_preset_writes_maps() {
        let dir = temp("export");
        let mut r = default_recipe();
        r.export = Some(preset(1, 32));
        let files = tx::export_recipe(&r, &uv_quad(), None, &dir).unwrap();
        assert!(!files.is_empty() && files.iter().all(|f| f.exists()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn flipbook_from_particles_and_smoke() {
        let fx = FxUi::default();
        let s = fb::FlipbookSettings { layout: fb::FlipbookLayout::Grid2x2, atlas_size: 64, padding: 1, ..Default::default() };
        let (d, t) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let f = build_flipbook(sim_config(&fx), s, 4, 2, 6.0, None, &d, &t).unwrap();
        assert_eq!((f.frame_count, f.atlas.width), (4, 64));
        let f = build_flipbook(sim_config(&fx), s, 3, 1, 6.0, Some(4), &d, &t).unwrap();
        assert_eq!(f.frame_count, 3);
    }

    #[test]
    fn progressive_render_runs_as_a_job() {
        let jobs = Jobs::new(2);
        let (scene, cam) = example_scene();
        let s = nr::RenderSettings { width: 24, height: 16, samples: 4, ..Default::default() };
        let o = nr::TraceOptions { bounces: 1, denoise: true, pass_samples: 1, ..Default::default() };
        let passes = Arc::new(AtomicUsize::new(0));
        let p = passes.clone();
        let t = Task::spawn(&jobs, "prueba", move |c, _, _| {
            nr::render_progressive(&scene, &cam, &s, &o, c, &|_, _| {}, &mut |_, _| {
                p.fetch_add(1, Ordering::Relaxed);
                true
            })
        });
        let start = std::time::Instant::now();
        let r = loop {
            if let Some(r) = t.take(&jobs) {
                break r;
            }
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(10));
        };
        let img = r.unwrap().unwrap();
        assert_eq!((img.width, img.height), (24, 16));
        assert!(passes.load(Ordering::Relaxed) >= 3);
        assert_eq!(jobs.list().len(), 1);
    }
}
