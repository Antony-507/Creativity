//! Optional local assistance (ONNX) in the Properties of an image: off until
//! the user turns it on, runs as a cancellable job and only proposes; the
//! document changes when the suggestion is applied (one undo step).

use crate::app::{App, JobKind};
use crate::theme;
use creativity_core::NodeId;
use creativity_document::Node;
use creativity_inference::{accept_command, ModelPackage, Registry, Status, Suggestion, Suggestions, Task};
use creativity_jobs::{JobId, JobState};
use egui::{RichText, Ui};

#[derive(Default)]
pub struct Assist {
    /// Read once from disk, again after a change.
    loaded: bool,
    pub enabled: bool,
    pub model: Option<ModelPackage>,
    pub job: Option<(JobId, NodeId)>,
    /// Result waiting for a decision, for this node.
    pub pending: Option<(NodeId, Suggestion)>,
}

impl Assist {
    fn refresh(&mut self) {
        let reg = Registry::open_default();
        self.enabled = reg.settings().enabled;
        self.model = reg.for_task(Task::Segmentation);
        self.loaded = true;
    }
}

pub fn image_section(app: &mut App, ui: &mut Ui, node: &Node) {
    if !app.assist.loaded {
        app.assist.refresh();
    }
    let Some(model) = app.assist.model.clone() else { return };
    ui.add_space(4.0);
    let mut on = app.assist.enabled;
    if ui
        .checkbox(&mut on, "Asistencia local (ONNX)")
        .on_hover_text(format!("Se ejecuta en tu equipo con «{}» ({}, licencia {}). No descarga nada.", model.manifest.name, creativity_inference::RUNTIME, model.manifest.license))
        .changed()
    {
        match Registry::open_default().set_enabled(on) {
            Ok(()) => app.assist.refresh(),
            Err(e) => app.toast(format!("No se pudo guardar el ajuste: {e}"), true),
        }
    }
    if !app.assist.enabled {
        return;
    }
    if let Some((id, n)) = app.assist.job.clone() {
        if n == node.id {
            let progress = match app.jobs.get(id).map(|j| j.state) {
                Some(JobState::Running { progress, .. }) => progress,
                _ => 0.0,
            };
            ui.horizontal(|ui| {
                ui.add(egui::ProgressBar::new(progress).desired_width(120.0).text("Quitando fondo"));
                if ui.small_button("Cancelar").clicked() {
                    app.jobs.cancel(id);
                }
            });
            return;
        }
    }
    let busy = app.assist.job.is_some();
    if let Some(src) = node.meta.local_image.clone() {
        let b = ui.add_enabled(!busy, egui::Button::new("Quitar fondo (IA local)")).on_hover_text("Propone una copia sin fondo; tu imagen no cambia hasta que la apliques");
        if b.clicked() {
            start(app, node.id.clone(), src, model);
        }
    }
    let Some((n, s)) = app.assist.pending.clone() else { return };
    if n != node.id {
        return;
    }
    ui.label(RichText::new("Sugerencia").font(theme::bold(12.0)));
    if let Some(t) = app.texture(ui.ctx(), &s.output) {
        let side = 96.0;
        let size = t.resolution_vec2();
        let k = side / size.x.max(size.y).max(1.0);
        ui.add(egui::Image::new(&t).fit_to_exact_size(size * k).bg_fill(theme::MUTED.gamma_multiply(0.25)));
    }
    ui.label(RichText::new(format!("{} {} · {} · {}", s.model_id, s.model_version, s.runtime, &s.model_sha256[..8])).small().color(theme::MUTED));
    ui.horizontal(|ui| {
        if ui.button("Aplicar").on_hover_text("Un solo paso: se deshace con Ctrl+Z").clicked() {
            decide(app, &s, true);
        }
        if ui.button("Descartar").clicked() {
            decide(app, &s, false);
        }
    });
}

fn start(app: &mut App, node: NodeId, src: String, model: ModelPackage) {
    let Some(o) = &app.open else { return };
    let root = o.s.project.root.clone();
    let id = app.jobs.spawn(format!("Quitar fondo con {}", model.manifest.name), move |ctx| {
        Registry::open_default().require_enabled()?;
        let s = Suggestions::segment(&root, &src, &model, &mut |f| ctx.progress(f, "inferencia local"))?;
        Ok(s.id)
    });
    app.assist.job = Some((id, node.clone()));
    app.assist.pending = None;
    app.job_kinds.push((id, JobKind::Assist { node }));
}

/// The job finished (called from `poll_jobs`).
pub fn finished(app: &mut App, node: NodeId, state: JobState) {
    app.assist.job = None;
    match state {
        JobState::Done { message } => {
            let root = app.open.as_ref().map(|o| o.s.project.root.clone());
            match root.and_then(|r| Suggestions::load(&r).get(&message).cloned()) {
                Some(s) => app.assist.pending = Some((node, s)),
                None => app.toast("La sugerencia no se encontró", true),
            }
        }
        JobState::Failed { error } => app.toast(format!("Asistencia local: {error}"), true),
        _ => app.toast("Asistencia cancelada: no cambió nada", false),
    }
}

fn decide(app: &mut App, s: &Suggestion, accept: bool) {
    let Some(root) = app.open.as_ref().map(|o| o.s.project.root.clone()) else { return };
    if accept {
        match app.doc().and_then(|d| accept_command(d, s)) {
            Some(c) => app.exec_document(c),
            None => {
                app.toast("Ninguna imagen usa ya ese archivo", true);
                return;
            }
        }
    }
    if let Err(e) = Suggestions::set_status(&root, &s.id, if accept { Status::Accepted } else { Status::Rejected }) {
        app.toast(format!("No se pudo guardar la decisión: {e}"), true);
    }
    app.assist.pending = None;
    app.toast(if accept { "Imagen sin fondo aplicada; súbela antes de enviar a Studio" } else { "Sugerencia descartada" }, false);
}
