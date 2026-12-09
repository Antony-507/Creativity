//! Phase 7 in the window: the «Automatizar» menu. Record the commands the
//! interface runs as a macro, play the project's macros, and run the tools of
//! the extensions the user granted.

use crate::app::App;
use creativity_commands::macros::{self, Recorder};
use creativity_mcp::ext::{self, Extension, Permission};
use std::collections::BTreeMap;

/// An extension of the project with the tools it offers (or why it does not start).
pub struct Ext {
    pub ext: Extension,
    pub tools: Result<Vec<String>, String>,
}

fn find_extensions(app: &App) -> Vec<Ext> {
    let Some(o) = &app.open else { return Vec::new() };
    ext::list(&o.s.project).into_iter().map(|e| Ext { tools: ext::tools(&e), ext: e }).collect()
}

/// A name no macro of the project uses yet.
pub fn next_name(app: &App) -> String {
    let taken: Vec<String> = app.open.as_ref().map(|o| macros::list(&o.s.project).into_iter().map(|m| m.name).collect()).unwrap_or_default();
    (1..).map(|i| format!("Macro {i}")).find(|n| !taken.contains(n)).unwrap()
}

pub fn start_recording(app: &mut App) {
    app.recorder = Some(Recorder::default());
    app.toast("Grabando macro: los cambios que hagas se guardarán como pasos", false);
}

/// Stop recording and save what was recorded. Returns the saved name.
pub fn stop_and_save(app: &mut App) -> Option<String> {
    let rec = app.recorder.take()?;
    if rec.is_empty() {
        app.toast("La grabación no tenía pasos; no se guardó ninguna macro", true);
        return None;
    }
    let name = next_name(app);
    let o = app.open.as_ref()?;
    match macros::save(&o.s.project, &rec.finish(&name)) {
        Ok(m) => {
            app.toast(format!("Macro «{}» guardada ({} pasos)", m.name, m.steps.len()), false);
            Some(m.name)
        }
        Err(e) => {
            app.toast(format!("No se pudo guardar la macro: {e}"), true);
            None
        }
    }
}

/// Play a macro with its default parameters, as one undo step.
pub fn play(app: &mut App, name: &str) {
    let Some(o) = &app.open else { return };
    let plan = macros::load(&o.s.project, name).map_err(|e| format!("No se pudo leer la macro «{name}»: {e}")).and_then(|m| macros::plan(&o.s.doc, &m, &BTreeMap::new()).map_err(|e| format!("Macro «{name}»: {e}")));
    match plan {
        Ok(c) => {
            app.exec_document(c);
            app.toast(format!("Macro «{name}» aplicada"), false);
        }
        Err(e) => app.toast(e, true),
    }
}

/// Run a tool of an extension on the document, recorded with the extension as origin.
pub fn run_tool(app: &mut App, e: &Extension, tool: &str) {
    let Some(o) = &mut app.open else { return };
    if o.recovery.is_some() {
        return;
    }
    let step = ext::ask(e, tool, serde_json::json!({}), &o.s.doc).and_then(|(commands, _)| ext::as_step(e, tool, &o.s.doc, commands));
    let msg = match step {
        Ok(Some(step)) => match o.s.execute(step, None, &format!("ext:{}", e.manifest.name)) {
            Ok(()) => {
                o.last_change = std::time::Instant::now();
                Ok(format!("{}: {tool} aplicado (se deshace en un paso)", e.manifest.name))
            }
            Err(err) => Err(err.to_string()),
        },
        Ok(None) => Ok(format!("{}: {tool} no cambió nada", e.manifest.name)),
        Err(err) => Err(err),
    };
    match msg {
        Ok(m) => app.toast(m, false),
        Err(m) => app.toast(m, true),
    }
}

pub fn menu(app: &mut App, ui: &mut egui::Ui) {
    match &app.recorder {
        None => {
            if ui.button("Grabar macro").clicked() {
                start_recording(app);
                ui.close();
            }
        }
        Some(r) => {
            ui.label(format!("Grabando: {} pasos", r.len()));
            if ui.button("Detener y guardar").clicked() {
                stop_and_save(app);
                ui.close();
            }
            if ui.button("Descartar grabación").clicked() {
                app.recorder = None;
                ui.close();
            }
        }
    }
    ui.separator();
    let list = app.open.as_ref().map(|o| macros::list(&o.s.project)).unwrap_or_default();
    if list.is_empty() {
        ui.weak("No hay macros en el proyecto");
    }
    for m in list {
        let label = format!("Reproducir {}", m.name);
        let r = ui.button(&label).on_hover_text(format!("Versión {}, {} pasos. Se comprueba antes de aplicar y se deshace en un paso.", m.version, m.steps.len()));
        if r.clicked() {
            play(app, &m.name);
            ui.close();
        }
    }
    ui.separator();
    ui.menu_button("Extensiones", |ui| {
        if app.extensions.is_none() {
            app.extensions = Some(find_extensions(app));
        }
        let mut action: Option<(usize, Option<String>)> = None;
        let exts = app.extensions.as_ref().unwrap();
        if exts.is_empty() {
            ui.weak("No hay extensiones en la carpeta extensions del proyecto");
        }
        for (i, x) in exts.iter().enumerate() {
            let m = &x.ext.manifest;
            ui.strong(format!("{} {}", m.name, m.version));
            match ext::granted(&x.ext) {
                None => {
                    ui.weak(format!("Pide permiso de {}", m.permission.label()));
                    if ui.button(format!("Conceder permiso a {}", m.name)).clicked() {
                        action = Some((i, None));
                    }
                }
                Some(p) => {
                    ui.weak(format!("Permiso: {}", p.label()));
                    match &x.tools {
                        Ok(tools) => {
                            for t in tools {
                                if ui.button(format!("{}: {t}", m.name)).clicked() {
                                    action = Some((i, Some(t.clone())));
                                }
                            }
                        }
                        Err(e) => {
                            ui.colored_label(egui::Color32::LIGHT_RED, e);
                        }
                    }
                }
            }
            ui.separator();
        }
        if ui.button("Volver a buscar extensiones").clicked() {
            app.extensions = None;
        }
        if let Some((i, tool)) = action {
            let e = app.extensions.as_ref().unwrap()[i].ext.clone();
            match tool {
                None => match ext::grant(&e, if e.manifest.permission == Permission::Edit { Permission::Edit } else { Permission::Read }) {
                    Ok(g) => app.toast(format!("{} {}: permiso de {} concedido", g.name, g.version, g.permission.label()), false),
                    Err(err) => app.toast(err, true),
                },
                Some(t) => run_tool(app, &e, &t),
            }
            ui.close();
        }
    });
}

#[cfg(test)]
mod tests {
    use crate::ui_tests::{node, window};
    use egui_kittest::kittest::Queryable;

    #[test]
    fn recorded_macro_saves_and_plays_again_as_one_step() {
        let (mut h, _d) = window();
        let bar = node(&h, "HealthBar").id;
        h.get_by_label("Automatizar").click();
        h.run_steps(2);
        h.get_by_label("Grabar macro").click();
        h.run_steps(2);
        assert!(h.state().recorder.is_some());

        h.state_mut().selected = Some(bar.clone());
        h.run_steps(2);
        h.get_by_label("Insertar UIPadding").click();
        h.run_steps(3);
        let paddings = |h: &egui_kittest::Harness<'_, crate::app::App>| h.state().open.as_ref().unwrap().s.doc.nodes.values().filter(|n| n.class == "UIPadding").count();
        assert_eq!(paddings(&h), 1);
        assert_eq!(h.state().recorder.as_ref().unwrap().len(), 1);

        h.get_by_label("Automatizar ●").click();
        h.run_steps(2);
        h.get_by_label("Detener y guardar").click();
        h.run_steps(2);
        assert!(h.state().recorder.is_none());
        let root = h.state().open.as_ref().unwrap().s.project.root.clone();
        assert!(root.join("macros/Macro_1.json").exists());

        h.get_by_label("Automatizar").click();
        h.run_steps(2);
        h.get_by_label("Reproducir Macro 1").click();
        h.run_steps(3);
        assert_eq!(paddings(&h), 2, "the macro creates a new node with a fresh id");
        // A one-step macro is undone as that step (single-command groups are unwrapped).
        assert_eq!(h.state().open.as_ref().unwrap().s.history.undo_label(), Some("Crear UIPadding"));
        h.state_mut().undo();
        h.run_steps(2);
        assert_eq!(paddings(&h), 1);
    }
}
