//! «Código» tab: the interface as declarative Luau beside the canvas. Typing
//! updates the canvas after a short pause; canvas and inspector edits patch
//! the code in place. A typing error keeps the last valid view.

use crate::app::App;
use crate::theme;
use creativity_core::{DocumentId, Revision};
use creativity_ui_editor::code::{self, Diagnostic};
use std::time::{Duration, Instant};


#[derive(Default)]
pub struct CodeView {
    pub text: String,
    /// Document and revision the text matches.
    synced: Option<(DocumentId, Revision)>,
    pub error: Option<Diagnostic>,
    /// Last keystroke not yet applied.
    pub edited: Option<Instant>,
    /// The canvas changed while the code had an error.
    stale: bool,
}

impl CodeView {
    #[cfg(test)]
    pub fn typed(&mut self, text: String) {
        self.text = text;
        self.edited = Some(Instant::now());
    }
}

pub fn panel(app: &mut App, ui: &mut egui::Ui) {
    let Some(o) = &app.open else {
        ui.label("Abre un proyecto para ver su código.");
        return;
    };
    let (root, at) = (o.s.project.root.clone(), (o.s.doc.document_id.clone(), o.s.doc.revision));
    let pause = Duration::from_millis(app.settings.code_pause_ms);
    let c = &mut app.code;

    // The document changed elsewhere (canvas, inspector, undo): follow it.
    if c.synced != Some(at.clone()) && c.edited.is_none() {
        if c.synced.as_ref().is_none_or(|(d, _)| *d != at.0) {
            (c.text, c.error) = code::load(&root, &o.s.doc);
        } else if c.error.is_none() {
            match code::patch(&c.text, &o.s.doc) {
                Ok(t) => c.text = t,
                Err(e) => c.error = Some(e),
            }
        } else {
            c.stale = true;
        }
        if c.error.is_none() {
            let _ = code::store(&root, &c.text);
        }
        c.synced = Some(at);
    }

    let mut apply = None;
    if let Some(t) = c.edited {
        if t.elapsed() >= pause {
            c.edited = None;
            match code::apply(&o.s.doc, &c.text) {
                Ok(s) => {
                    c.error = None;
                    c.stale = false;
                    c.text = s.source;
                    let _ = code::store(&root, &c.text);
                    apply = s.command;
                }
                Err(e) => c.error = Some(e),
            }
        } else {
            ui.ctx().request_repaint_after(pause - t.elapsed());
        }
    }

    if let Some(e) = &c.error {
        ui.colored_label(egui::Color32::from_rgb(255, 120, 110), format!("Línea {}: {}", e.line, e.message));
        ui.colored_label(theme::MUTED, "El lienzo muestra la última versión válida.");
        if c.stale {
            ui.colored_label(theme::MUTED, "Cambiaste el lienzo mientras tanto: al arreglar el código, el código manda.");
        }
    } else {
        ui.colored_label(theme::MUTED, format!("{} · se aplica al dejar de escribir", code::file(&root).strip_prefix(&root).unwrap_or(&root).display()));
    }
    egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
        let r = ui.add(egui::TextEdit::multiline(&mut c.text).code_editor().desired_width(f32::INFINITY).desired_rows(30).lock_focus(true));
        if r.changed() {
            c.edited = Some(Instant::now());
        }
    });

    if let Some(cmd) = apply {
        app.exec_document(cmd);
        if let Some(o) = &app.open {
            app.code.synced = Some((o.s.doc.document_id.clone(), o.s.doc.revision));
        }
    }
}
