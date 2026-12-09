//! Archivo → Configuración (kept in eframe's storage) and Archivo → Opciones
//! avanzadas.

use crate::app::App;
use crate::theme;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub ui_scale: f32,
    pub reopen_last: bool,
    pub autosave: bool,
    pub grid: bool,
    pub snap: i32,
    pub code_pause_ms: u64,
    pub port: u16,
}

impl Default for Settings {
    fn default() -> Self {
        Self { ui_scale: 1.0, reopen_last: true, autosave: true, grid: false, snap: 1, code_pause_ms: 400, port: creativity_bridge::DEFAULT_PORT }
    }
}

impl Settings {
    pub fn load(json: Option<String>) -> Self {
        json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
    }
}

pub fn open_folder(dir: &std::path::Path) -> std::io::Result<()> {
    std::process::Command::new(if cfg!(windows) { "explorer" } else { "xdg-open" }).arg(dir).spawn().map(|_| ())
}

/// The Configuración window.
pub fn window(app: &mut App, ctx: &egui::Context) {
    if !app.show_settings {
        return;
    }
    let mut open = true;
    let before = app.settings.clone();
    egui::Window::new("Configuración").open(&mut open).collapsible(false).resizable(false).default_width(380.0).show(ctx, |ui| {
        let s = &mut app.settings;
        section(ui, "Apariencia");
        ui.horizontal(|ui| {
            ui.label("Escala de la interfaz");
            ui.add(egui::Slider::new(&mut s.ui_scale, 0.75..=2.0).step_by(0.05).custom_formatter(|v, _| format!("{:.0} %", v * 100.0)));
        });
        section(ui, "Proyecto");
        ui.checkbox(&mut s.reopen_last, "Abrir el último proyecto al iniciar");
        ui.checkbox(&mut s.autosave, "Guardar automáticamente").on_hover_text("Si lo quitas, guarda con Ctrl+S. El registro de recuperación sigue protegiendo los cambios.");
        section(ui, "Lienzo");
        ui.checkbox(&mut s.grid, "Mostrar la cuadrícula al abrir");
        ui.horizontal(|ui| {
            ui.label("Ajuste al mover");
            egui::ComboBox::from_id_salt("settings-snap").selected_text(format!("{} px", s.snap)).show_ui(ui, |ui| {
                for g in [1, 4, 8, 16, 32] {
                    ui.selectable_value(&mut s.snap, g, format!("{g} px"));
                }
            });
        });
        section(ui, "Código");
        ui.horizontal(|ui| {
            ui.label("Aplicar el código tras una pausa de");
            ui.add(egui::DragValue::new(&mut s.code_pause_ms).range(100..=3000).speed(10).suffix(" ms"));
        });
        section(ui, "Roblox Studio");
        ui.horizontal(|ui| {
            ui.label("Puerto del puente");
            ui.add(egui::DragValue::new(&mut s.port).range(1024..=65535));
        });
        ui.label(egui::RichText::new("El puerto se usa al abrir el siguiente proyecto; el plugin debe usar el mismo.").small().color(theme::MUTED));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Valores por defecto").clicked() {
                *s = Settings::default();
            }
            if ui.button("Cerrar").clicked() {
                app.show_settings = false;
            }
        });
    });
    if !open {
        app.show_settings = false;
    }
    apply_changes(app, &before);
}

/// Settings that act on the running app take effect as soon as they change.
pub fn apply_changes(app: &mut App, before: &Settings) {
    let s = app.settings.clone();
    // Canvas defaults take effect now too.
    if s.grid != before.grid {
        app.grid = s.grid;
    }
    if s.snap != before.snap {
        app.snap = s.snap;
    }
    // As the window says: the bridge of the next project opened uses it.
    if s.port != before.port {
        app.port = s.port;
    }
}

fn section(ui: &mut egui::Ui, name: &str) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(name).font(theme::bold(12.5)));
}

/// Archivo → Opciones avanzadas.
pub fn advanced_menu(app: &mut App, ui: &mut egui::Ui) {
    let root = app.open.as_ref().map(|o| o.s.project.root.clone());
    for (label, sub) in [("Abrir la carpeta del proyecto", ""), ("Abrir la carpeta de exportaciones", "exports"), ("Abrir el registro de recuperación", "journal")] {
        if ui.add_enabled(root.is_some(), egui::Button::new(label)).clicked() {
            ui.close();
            if let Some(r) = &root {
                let dir = r.join(sub);
                let _ = std::fs::create_dir_all(&dir);
                if let Err(e) = open_folder(&dir) {
                    app.toast(format!("No se pudo abrir la carpeta: {e}"), true);
                }
            }
        }
    }
    ui.separator();
    if ui.add_enabled(app.open.is_some(), egui::Button::new("Comprobar el documento")).on_hover_text("Revisa que el árbol de objetos sea coherente").clicked() {
        ui.close();
        let r = app.doc().map(|d| d.check_integrity());
        match r {
            Some(Ok(())) => app.toast("El documento está bien", false),
            Some(Err(e)) => app.toast(format!("El documento tiene un problema: {e}"), true),
            None => {}
        }
    }
    if ui.button("Vaciar la caché de imágenes").on_hover_text("Vuelve a leer las imágenes del disco").clicked() {
        ui.close();
        app.textures.clear();
        app.toast("Caché de imágenes vaciada", false);
    }
    if ui.button("Restablecer los paneles").clicked() {
        ui.close();
        app.show.left = true;
        app.show.explorer = true;
        app.show.properties = true;
        app.show.output = true;
    }
    if ui.button("Copiar información para soporte").on_hover_text("Versión, proyecto y estado, sin datos personales").clicked() {
        ui.close();
        let mut info = format!("Creativity {} · {} {}\n", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
        if let Some(o) = &app.open {
            info += &format!("Documento «{}» · revisión {} · {} objetos · puerto {}\n", o.s.doc.name, o.s.doc.revision, o.s.doc.nodes.len(), app.port);
        }
        ui.ctx().copy_text(info);
        app.toast("Información copiada", false);
    }
}

/// «Opciones avanzadas» at the end of a right-click menu. `n` is the object
/// under the click, if any; `interface` adds what only the UI document has.
pub fn advanced_node(app: &mut App, ui: &mut egui::Ui, n: Option<&creativity_document::Node>, interface: bool) {
    ui.separator();
    ui.menu_button("Opciones avanzadas", |ui| {
        let doc = app.doc().cloned();
        if let Some(n) = n {
            for (label, text) in [("Copiar id", n.id.to_string()), ("Copiar nombre", n.name.clone()), ("Copiar propiedades (JSON)", serde_json::to_string_pretty(&n.properties).unwrap_or_default())] {
                if ui.button(label).clicked() {
                    ui.ctx().copy_text(text);
                    ui.close();
                }
            }
        }
        if !interface {
            return;
        }
        let Some(doc) = doc else { return };
        ui.separator();
        let luau = match n {
            Some(n) => creativity_ui_editor::code::node_source(&doc, &n.id),
            None => Some(creativity_ui_editor::code::emit(&doc)),
        };
        if ui.add_enabled(luau.is_some(), egui::Button::new(if n.is_some() { "Copiar como Luau" } else { "Copiar la interfaz como Luau" })).clicked() {
            ui.ctx().copy_text(luau.unwrap_or_default());
            ui.close();
        }
        if ui.button(if n.is_some() { "Ver en el código" } else { "Ver el código" }).clicked() {
            app.show_left(crate::app::LeftTab::Code);
            ui.close();
        }
        if let Some(n) = n {
            let clear: Vec<creativity_commands::Command> = n.properties.keys().map(|p| creativity_commands::Command::SetProperty { id: n.id.clone(), property: p.clone(), value: None }).collect();
            if ui.add_enabled(!clear.is_empty(), egui::Button::new("Quitar todas las propiedades")).on_hover_text("Vuelve a los valores de Roblox; se puede deshacer").clicked() {
                app.exec(creativity_commands::Command::Group { label: format!("Quitar propiedades de {}", n.name), commands: clear });
                ui.close();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_broken_settings_fall_back_to_defaults() {
        assert_eq!(Settings::load(None), Settings::default());
        assert_eq!(Settings::load(Some("{nope".into())), Settings::default());
        let s = Settings::load(Some(r#"{"snap": 8}"#.into()));
        assert_eq!((s.snap, s.reopen_last, s.code_pause_ms), (8, true, 400));
        let back = Settings::load(Some(serde_json::to_string(&s).unwrap()));
        assert_eq!(back, s);
    }

    #[test]
    fn a_new_port_is_used_by_the_next_project_without_restarting() {
        let mut app = App::blank();
        let before = app.settings.clone();
        app.settings.port = 34999;
        app.settings.snap = 16;
        apply_changes(&mut app, &before);
        assert_eq!((app.port, app.snap), (34999, 16));
    }
}
