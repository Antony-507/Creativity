//! Reproducible performance measurement (plan §7, informe de faltantes §3).
//!
//! `Creativity --medir <salida.json>` opens a real window (the same renderer
//! as normal use, without vertical sync so the screen's refresh rate is not
//! the ceiling) on a generated project, and measures:
//! - dragging one object of a 500-object HUD at 1280 × 720: frames per second
//!   and time per frame (p50 and p95);
//! - the interface at rest;
//! - the time from a code edit to a valid view, over a file of more than a
//!   thousand lines (the configured pause is reported apart);
//! - the 3D view drawn by the processor, about 20 000 triangles at 640 × 360.
//!
//! `Creativity --medir-reposo` opens a small project and stays idle for a few
//! seconds, so `scripts/medir.ps1` can read the memory of the base editor.
//! The script adds memory, the machine, the screen and the package sizes.

use crate::app::App;
use creativity_core::{NodeId, ProjectId, UDim2, Value, Vector3};
use creativity_document::{Document, Node, Project};
use serde_json::json;
use std::path::PathBuf;
use std::time::Instant;

pub const SIZE: [f32; 2] = [1280.0, 720.0];
const WARM: usize = 60;
const DRAG: usize = 300;
const REST: usize = 120;
const IDLE_SECONDS: f32 = 8.0;

/// What the command line asked for, if it is a measurement.
pub enum Mode {
    Full(PathBuf),
    Idle,
}

pub fn mode() -> Option<Mode> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("--medir") => Some(Mode::Full(args.next().map(PathBuf::from).unwrap_or_else(|| PathBuf::from("medicion.json")))),
        Some("--medir-reposo") => Some(Mode::Idle),
        _ => None,
    }
}

fn percentile(v: &[f64], p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    s[((s.len() - 1) as f64 * p).round() as usize]
}

fn round(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn stats(ms: &[f64]) -> serde_json::Value {
    let mean = ms.iter().sum::<f64>() / ms.len().max(1) as f64;
    json!({ "fotogramas": ms.len(), "fps_medio": round(1000.0 / mean.max(1e-9)), "ms_p50": round(percentile(ms, 0.5)), "ms_p95": round(percentile(ms, 0.95)) })
}

/// The HUD template plus `extra` labels and frames laid out on a grid.
pub fn hud(project: ProjectId, extra: usize) -> Document {
    let mut d = creativity_roblox::hud_template(project);
    let gui = d.roots[0].clone();
    for i in 0..extra as i32 {
        let mut n = Node::new(if i % 3 == 0 { "TextLabel" } else { "Frame" }, &format!("N{i}"));
        n.properties.insert("Position".into(), Value::UDim2(UDim2::from_offset((i % 25) * 48, 60 + (i / 25) * 30)));
        n.properties.insert("Size".into(), Value::UDim2(UDim2::from_offset(44, 26)));
        if i % 3 == 0 {
            n.properties.insert("Text".into(), Value::String(format!("Etiqueta {i}")));
        }
        d.insert(n, Some(gui.clone()), None).expect("valid node");
    }
    d
}

fn project_with(doc_extra: usize) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("creativity-medicion-{}", NodeId::new()));
    let mut p = Project::create(&dir, "Medición").expect("temporary project");
    let d = hud(p.manifest.project_id.clone(), doc_extra);
    p.add_document(&d).expect("document");
    dir
}

/// Time from a changed source to a valid design, alternating two versions.
pub fn code_latency(doc: &Document) -> serde_json::Value {
    use creativity_ui_editor::code;
    let target = doc.find_by_name("N0").map(|n| n.id.clone());
    let mut moved = doc.clone();
    if let Some(n) = target.and_then(|id| moved.get_mut(&id)) {
        n.properties.insert("Position".into(), Value::UDim2(UDim2::from_offset(7, 9)));
    }
    let (a, b) = (code::emit(doc), code::emit(&moved));
    let lines = a.lines().count();
    let mut ms = Vec::new();
    for i in 0..40 {
        let src = if i % 2 == 0 { &b } else { &a };
        let t = Instant::now();
        let ok = code::apply(doc, src).is_ok();
        ms.push(t.elapsed().as_secs_f64() * 1000.0);
        assert!(ok, "the generated code is valid");
    }
    json!({ "lineas": lines, "ediciones": ms.len(), "ms_p50": round(percentile(&ms, 0.5)), "ms_p95": round(percentile(&ms, 0.95)) })
}

/// The 3D view drawn by the processor: a wall of boxes facing the camera.
pub fn scene_cpu(width: u32, height: u32) -> serde_json::Value {
    use creativity_scene::render::{render, Camera, Light, Mode as Shade, View};
    use creativity_scene::scene::{Ctx, Meshes};
    use creativity_scene::xf::{Vec3, Xf};
    let mut d = Document::new_scene(ProjectId::new(), "Medición");
    let (cols, rows) = (50, 34);
    for j in 0..rows {
        for i in 0..cols {
            let n = Node::new("Part", &format!("P{i}-{j}")).prop("CFrame", Value::CFrame(Xf::at(Vec3::new(i as f32 * 1.5, j as f32 * 1.5, 0.0)).into())).prop("Size", Value::Vector3(Vector3::new(1.0, 1.0, 1.0)));
            d.insert(n, None, None).expect("part");
        }
    }
    let (images, meshes) = (Default::default(), Meshes::default());
    let ctx = Ctx { project: None, images: &images, meshes: &meshes };
    let camera = Camera { at: Xf::at(Vec3::new(cols as f32 * 0.75, rows as f32 * 0.75, 62.0)), fov: 45.0 };
    let (sel, marked) = (Default::default(), Default::default());
    let view = View { camera, width, height, mode: Shade::Shaded, light: Light::default(), background: [0.1, 0.1, 0.12, 1.0], grid: true, selected: &sel, marked: &marked };
    let mut ms = Vec::new();
    for _ in 0..20 {
        let t = Instant::now();
        let img = render(&d, &ctx, &d.roots, &view);
        ms.push(t.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(img.width(), width);
    }
    let parts = cols * rows;
    json!({ "piezas": parts, "triangulos": parts * 12, "ancho": width, "alto": height, "fps_medio": round(1000.0 / (ms.iter().sum::<f64>() / ms.len() as f64)), "ms_p95": round(percentile(&ms, 0.95)) })
}

/// Drives the real app frame by frame.
pub struct Measure {
    app: App,
    mode: Mode,
    frame: usize,
    last: Option<Instant>,
    started: Instant,
    drag: Vec<f64>,
    update: Vec<f64>,
    rest: Vec<f64>,
    dir: PathBuf,
}

impl Measure {
    pub fn new(cc: &eframe::CreationContext<'_>, mode: Mode) -> Self {
        let dir = project_with(if matches!(mode, Mode::Full(_)) { 500 } else { 0 });
        let app = App::new(cc, Some(dir.clone()));
        Measure { app, mode, frame: 0, last: None, started: Instant::now(), drag: Vec::new(), update: Vec::new(), rest: Vec::new(), dir }
    }

    fn finish(&mut self, ui: &egui::Ui) {
        if let Mode::Full(out) = &self.mode {
            let doc = self.app.open.as_ref().map(|o| o.s.doc.clone()).expect("project open");
            let ppp = ui.ctx().pixels_per_point();
            let report = json!({
                "version": env!("CARGO_PKG_VERSION"),
                "motor_de_dibujo": "OpenGL (glow), sin sincronía vertical",
                "ventana_puntos": SIZE,
                "escala_de_pantalla": ppp,
                "objetos_del_hud": doc.nodes.len(),
                "arrastre": stats(&self.drag),
                "actualizacion_al_arrastrar": { "ms_p50": round(percentile(&self.update, 0.5)), "ms_p95": round(percentile(&self.update, 0.95)) },
                "reposo": stats(&self.rest),
                "codigo": { "espera_configurada_ms": self.app.settings.code_pause_ms, "vista_valida": code_latency(&doc) },
                "escena_cpu": scene_cpu(640, 360),
            });
            if let Err(e) = std::fs::write(out, serde_json::to_string_pretty(&report).unwrap_or_default()) {
                eprintln!("No se pudo escribir {}: {e}", out.display());
            }
        }
        // The measurement leaves nothing behind: no project, no recent entry.
        self.app.open = None;
        let _ = std::fs::remove_dir_all(&self.dir);
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

impl eframe::App for Measure {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        let dt = self.last.map(|l| (now - l).as_secs_f64() * 1000.0);
        self.last = Some(now);
        self.frame += 1;
        ui.ctx().request_repaint();
        if let Mode::Idle = self.mode {
            self.app.frame(ui);
            if self.started.elapsed().as_secs_f32() > IDLE_SECONDS {
                self.finish(ui);
            }
            return;
        }
        let f = self.frame;
        if (WARM..WARM + DRAG).contains(&f) {
            // One object follows the pointer, as a drag on the canvas does.
            if let Some(id) = self.app.doc().and_then(|d| d.find_by_name("N1")).map(|n| n.id.clone()) {
                self.app.selected = Some(id.clone());
                let k = (f - WARM) as i32;
                let pos = Value::UDim2(UDim2::from_offset(48 + (k % 200) * 3, 60 + (k % 50) * 4));
                self.app.exec_coalesced(creativity_commands::Command::SetProperty { id, property: "Position".into(), value: Some(pos) }, Some("medir:arrastre"));
            }
            let t = Instant::now();
            self.app.frame(ui);
            self.update.push(t.elapsed().as_secs_f64() * 1000.0);
            self.drag.extend(dt);
        } else {
            self.app.frame(ui);
            if (WARM + DRAG + 10..WARM + DRAG + 10 + REST).contains(&f) {
                self.rest.extend(dt);
            }
        }
        if f >= WARM + DRAG + 10 + REST {
            self.finish(ui);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pieces_of_the_measurement_run_and_report_what_the_plan_asks() {
        let d = hud(ProjectId::new(), 500);
        assert!(d.nodes.len() > 500);
        let c = code_latency(&d);
        assert!(c["lineas"].as_u64().unwrap() >= 1000, "{c}");
        assert!(c["ms_p95"].as_f64().unwrap() > 0.0);
        let s = scene_cpu(64, 36);
        assert_eq!(s["triangulos"], 1700 * 12);
        assert!(s["fps_medio"].as_f64().unwrap() > 0.0);
        let st = stats(&[10.0, 20.0, 30.0]);
        assert_eq!((st["ms_p50"].as_f64(), st["fps_medio"].as_f64()), (Some(20.0), Some(50.0)));
    }
}
