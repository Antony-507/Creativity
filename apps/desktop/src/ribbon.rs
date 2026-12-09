//! Menu row, ribbon tabs and status bar, laid out like Roblox Studio.

use crate::app::{App, LeftTab, PRESETS};
use crate::shell::{run, Action};
use crate::theme::{self, icon_button, ribbon_button};
use egui::{Align, Color32, Layout, RichText, Sense, Stroke, Ui, Vec2, WidgetInfo};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Home,
    Ui,
    Design,
    Graphic,
    Scene,
    Anim,
    Video,
    View,
    Studio,
}

const TABS: [(Tab, &str); 9] = [
    (Tab::Home, "Inicio"),
    (Tab::Ui, "Interfaz"),
    (Tab::Design, "Diseño"),
    (Tab::Graphic, "Gráfico"),
    (Tab::Scene, "Escena 3D"),
    (Tab::Anim, "Animación"),
    (Tab::Video, "Vídeo"),
    (Tab::View, "Ver"),
    (Tab::Studio, "Studio"),
];

pub fn top(app: &mut App, ui: &mut Ui) {
    let has = app.open.is_some();
    egui::Panel::top("menu").exact_size(30.0).frame(egui::Frame::new().fill(theme::BAR).inner_margin(egui::Margin::symmetric(8, 3))).show(ui, |ui| {
        ui.horizontal(|ui| {
            app.menu_bar(ui);
            ui.separator();
            let (u, r) = app.history().map(|h| (h.can_undo(), h.can_redo())).unwrap_or_default();
            for (i, tip, a, en) in [("save", "Guardar (Ctrl+S)", Action::Save, has), ("undo", "Deshacer (Ctrl+Z)", Action::Undo, u), ("redo", "Rehacer (Ctrl+Y)", Action::Redo, r)] {
                if icon_button(ui, i, tip, en).clicked() {
                    run(app, a);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_sized([220.0, 22.0], egui::Button::new(RichText::new("Buscar comandos (Ctrl+K)").color(theme::MUTED)).fill(theme::FIELD)).clicked() {
                    app.palette = Some(String::new());
                }
                if let Some(o) = &app.open {
                    let star = if app.dirty() { "Sin guardar" } else { "Guardado" };
                    ui.label(RichText::new(star).color(theme::MUTED));
                    ui.label(RichText::new(&o.s.project.manifest.name).font(theme::bold(12.5)));
                }
            });
        });
    });
    egui::Panel::top("tabs").exact_size(28.0).frame(egui::Frame::new().fill(theme::BAR).inner_margin(egui::Margin::symmetric(6, 0))).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (t, name) in TABS {
                let on = app.tab == t;
                let g = ui.painter().layout_no_wrap(name.into(), egui::FontId::proportional(12.5), if on { Color32::WHITE } else { theme::MUTED });
                let (r, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 28.0, 28.0), Sense::click());
                resp.widget_info(|| WidgetInfo::selected(egui::Role::Tab, true, on, name));
                if on {
                    ui.painter().rect_filled(r, 0.0, theme::BG);
                    ui.painter().hline(r.x_range(), r.top() + 1.0, Stroke::new(2.0, theme::ACCENT));
                } else if resp.hovered() || resp.has_focus() {
                    ui.painter().rect_filled(r, 0.0, theme::HOVER);
                }
                ui.painter().galley(r.center() - g.size() / 2.0, g, theme::TEXT);
                if resp.clicked() {
                    app.tab = t;
                    // Each tab brings its own panel; «Ver» keeps the current one.
                    if let Some(l) = crate::shell::left_for(t) {
                        app.show.left = true;
                        app.left_tab = l;
                    }
                }
            }
        });
    });
    egui::Panel::top("ribbon").exact_size(88.0).frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(6, 3))).show(ui, |ui| {
        // The bar must not take height from the buttons.
        ui.spacing_mut().scroll = egui::style::ScrollStyle::floating();
        egui::ScrollArea::horizontal().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                match app.tab {
                    Tab::Home => home(app, ui, has),
                    Tab::Ui => interface(app, ui, has),
                    Tab::Design => design(app, ui, has),
                    Tab::Graphic => crate::gpanel::ribbon(app, ui, has),
                    Tab::Scene => crate::spanel::ribbon(app, ui, has),
                    Tab::Anim => crate::apanel::ribbon(app, ui, has),
                    Tab::Video => crate::vpanel::ribbon(app, ui, has),
                    Tab::View => view(app, ui, has),
                    Tab::Studio => studio(app, ui, has),
                }
            })
        });
    });
}

pub fn group(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        let r = ui
            .horizontal(|ui| {
                // Rows of small buttons are lower than the large ones.
                ui.set_min_height(60.0);
                add(ui)
            })
            .response
            .rect;
        let (l, _) = ui.allocate_exact_size(Vec2::new(r.width(), 15.0), Sense::hover());
        ui.painter().text(l.center(), egui::Align2::CENTER_CENTER, name, egui::FontId::proportional(11.0), theme::MUTED);
    });
    let (r, _) = ui.allocate_exact_size(Vec2::new(9.0, 76.0), Sense::hover());
    ui.painter().vline(r.center().x, r.y_range(), Stroke::new(1.0, theme::LINE));
}

/// Icon and label on one line, for dense groups.
pub fn small_button(ui: &mut Ui, icon: &str, label: &str, enabled: bool, tip: &str) -> egui::Response {
    let color = if enabled { theme::TEXT } else { Color32::from_gray(110) };
    let g = ui.painter().layout_no_wrap(label.into(), egui::FontId::proportional(11.5), color);
    let (r, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 28.0, 26.0), if enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if enabled && (resp.hovered() || resp.has_focus()) {
        ui.painter().rect_filled(r, 3.0, theme::HOVER);
    }
    theme::icon(ui.painter(), egui::Rect::from_center_size(r.left_center() + Vec2::new(12.0, 0.0), Vec2::splat(15.0)), icon, if enabled { theme::icon_color(icon) } else { Color32::from_gray(95) });
    ui.painter().galley(egui::pos2(r.left() + 23.0, r.center().y - g.size().y / 2.0), g, color);
    resp.on_hover_text(tip)
}

fn act(app: &mut App, ui: &mut Ui, icon: &str, label: &str, en: bool, tip: &str, a: Action) {
    if ribbon_button(ui, icon, label, en, false, tip).clicked() {
        run(app, a);
    }
}

fn tools(app: &mut App, ui: &mut Ui, has: bool) {
    use crate::canvas::Tool;
    group(ui, "Herramientas", |ui| {
        for (t, i, l, k) in [(Tool::Select, "select", "Seleccionar", "Ctrl+1"), (Tool::Move, "move", "Mover", "Ctrl+2"), (Tool::Scale, "scale", "Escalar", "Ctrl+3")] {
            if ribbon_button(ui, i, l, has, has && app.tool == t, &format!("{l} ({k})")).clicked() {
                app.tool = t;
            }
        }
    });
}

fn insert(app: &mut App, ui: &mut Ui, has: bool, name: &str, items: &[(&'static str, &str)]) {
    group(ui, name, |ui| {
        for (class, label) in items {
            act(app, ui, class, label, has, &format!("Insertar {class}"), Action::Insert(class));
        }
    });
}

fn home(app: &mut App, ui: &mut Ui, has: bool) {
    let sel = app.any_selected();
    let has_ui = has && app.active.is_none();
    group(ui, "Proyecto", |ui| {
        act(app, ui, "new", "Nuevo", true, "Nuevo proyecto con la plantilla HUD", Action::New);
        act(app, ui, "open", "Abrir", true, "Abrir un proyecto", Action::Open);
    });
    if app.sp().is_some() {
        crate::spanel::tools(app, ui);
    } else {
        tools(app, ui, has_ui);
    }
    group(ui, "Edición", |ui| {
        act(app, ui, "duplicate", "Duplicar", sel, "Duplicar (Ctrl+D)", Action::Duplicate);
        act(app, ui, "delete", "Eliminar", sel, "Eliminar (Supr)", Action::Delete);
    });
    group(ui, "Roblox Studio", |ui| studio_actions(app, ui, has));
}

fn interface(app: &mut App, ui: &mut Ui, has: bool) {
    // These act on the interface, not on a graphic.
    let has = has && app.active.is_none();
    tools(app, ui, has);
    insert(app, ui, has, "Contenedores", &[("ScreenGui", "ScreenGui"), ("Frame", "Frame")]);
    insert(app, ui, has, "Contenido", &[("TextLabel", "TextLabel"), ("TextButton", "TextButton"), ("ImageLabel", "ImageLabel"), ("ImageButton", "ImageButton")]);
    insert(app, ui, has, "Aspecto", &[("UICorner", "UICorner"), ("UIStroke", "UIStroke")]);
    insert(app, ui, has, "Distribución", &[("UIPadding", "Relleno"), ("UIListLayout", "Lista"), ("UIGridLayout", "Cuadrícula"), ("UIAspectRatioConstraint", "Proporción")]);
}

fn design(app: &mut App, ui: &mut Ui, has: bool) {
    let has = has && app.active.is_none();
    let sel = has && app.selected.is_some();
    let inst = has && app.selected_instance().is_some();
    group(ui, "Componentes", |ui| {
        act(app, ui, "component", "Crear", sel, "Crear un componente con la selección", Action::Component);
        act(app, ui, "reset", "Restablecer", inst, "Quitar los cambios propios de la instancia", Action::Reset);
        act(app, ui, "instance", "Desvincular", inst, "Convertir la instancia en objetos normales", Action::Detach);
    });
    group(ui, "Comprobar", |ui| {
        act(app, ui, "devices", "Ensayar", has, "Probar cada pantalla, estado y textos más largos", Action::Rehearse);
        if ribbon_button(ui, "TextLabel", "Texto largo", has, app.long_text, "Ver la interfaz con textos un 40 % más largos").clicked() {
            app.long_text = !app.long_text;
        }
        if ribbon_button(ui, "warn", "Fidelidad", has, app.show_fidelity, "Marcar lo que no llega igual a Roblox").clicked() {
            app.show_fidelity = !app.show_fidelity;
        }
    });
    group(ui, "Figma", |ui| act(app, ui, "import", "Importar", has, "Importar o actualizar desde un archivo de Figma", Action::Figma));
    group(ui, "Exportar", |ui| {
        act(app, ui, "image", "PNG", has, "Guardar esta pantalla como PNG transparente", Action::Png);
        act(app, ui, "code", "Luau", has, "Generar el código de los componentes", Action::Luau);
        act(app, ui, "export", "Modelo", has, "Guardar como .rbxmx", Action::Export);
    });
}

fn view(app: &mut App, ui: &mut Ui, has: bool) {
    group(ui, "Paneles", |ui| {
        for (i, l, on) in
            [("explorer", "Explorador", &mut app.show.explorer), ("properties", "Propiedades", &mut app.show.properties), ("toolbox", "Herramientas", &mut app.show.left), ("output", "Salida", &mut app.show.output)]
        {
            if ribbon_button(ui, i, l, true, *on, &format!("Mostrar u ocultar {l}")).clicked() {
                *on = !*on;
            }
        }
    });
    group(ui, "Lienzo", |ui| {
        let grid = if app.sp().is_some() || app.an().is_some() { &mut app.grid3 } else { &mut app.grid };
        if ribbon_button(ui, "grid", "Cuadrícula", has, *grid, "Mostrar la cuadrícula de ajuste").clicked() {
            *grid = !*grid;
        }
        if ribbon_button(ui, "warn", "Fidelidad", has, app.show_fidelity, "Marcar lo que no llega igual a Roblox").clicked() {
            app.show_fidelity = !app.show_fidelity;
        }
        act(app, ui, "fit", "Encajar", has, "Encajar la pantalla en la vista (F)", Action::Fit);
    });
    group(ui, "Dispositivo", |ui| {
        ui.vertical(|ui| {
            ui.set_min_size(Vec2::new(220.0, 60.0));
            ui.add_space(6.0);
            device_combo(app, ui, "ribbon-device");
            snap_combo(app, ui);
        });
    });
}

pub fn device_combo(app: &mut App, ui: &mut Ui, id: &str) {
    egui::ComboBox::from_id_salt(id).width(190.0).selected_text(PRESETS[app.preset].0).show_ui(ui, |ui| {
        for (i, p) in PRESETS.iter().enumerate() {
            if ui.selectable_value(&mut app.preset, i, p.0).clicked() {
                app.fit();
            }
        }
    });
}

pub fn snap_combo(app: &mut App, ui: &mut Ui) {
    let text = |g: i32| {
        if g <= 1 {
            "Ajuste: 1 px".to_string()
        } else {
            format!("Ajuste: {g} px")
        }
    };
    egui::ComboBox::from_id_salt("snap").width(110.0).selected_text(text(app.snap)).show_ui(ui, |ui| {
        for g in [1, 4, 8, 16, 32] {
            ui.selectable_value(&mut app.snap, g, text(g));
        }
    });
}

fn studio_actions(app: &mut App, ui: &mut Ui, has: bool) {
    let ready = app.target().is_some_and(|t| crate::studio::can_send(&t));
    act(app, ui, "send", "Enviar", has && ready, if ready { "Enviar los cambios a Studio (Ctrl+Enter)" } else { "Conecta Studio para enviar" }, Action::Send);
    if ribbon_button(ui, "live", "En vivo", has, app.live, "Enviar cada cambio a Studio automáticamente. Nunca pisa lo editado en Studio.").clicked() {
        app.toggle_live();
    }
}

fn studio(app: &mut App, ui: &mut Ui, has: bool) {
    group(ui, "Sincronizar", |ui| {
        studio_actions(app, ui, has);
        let diverged = app.target().is_some_and(|t| crate::studio::can_send(&t) && matches!(t.status, creativity_sync::Status::Diverged { .. }));
        act(app, ui, "force", "Forzar", diverged, "Hacer que Studio coincida con Creativity", Action::Force);
    });
    group(ui, "Conexión", |ui| {
        act(app, ui, "plugin", "Instalar plugin", true, "Instalar Creativity Bridge en Roblox Studio", Action::InstallPlugin);
        act(app, ui, "studio", "Abrir Studio", true, "Abrir Roblox Studio", Action::LaunchStudio);
    });
    group(ui, "Archivo", |ui| {
        act(app, ui, "export", "Exportar modelo", has, "Guardar como .rbxmx para insertarlo sin conexión", Action::Export);
    });
}

pub fn status_bar(app: &mut App, ui: &mut Ui) {
    egui::Panel::bottom("status").exact_size(24.0).frame(egui::Frame::new().fill(theme::BAR).inner_margin(egui::Margin::symmetric(8, 2))).show(ui, |ui| {
        ui.horizontal(|ui| {
            let (color, text) = crate::studio::summary(app);
            let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 4.0, color);
            if ui.add(egui::Label::new(text).sense(Sense::click())).on_hover_text("Ver la conexión con Studio").clicked() {
                app.show_left(LeftTab::Studio);
            }
            if app.live {
                ui.label(RichText::new("En vivo").color(theme::OK));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if app.sp().is_none() && app.an().is_none() && app.vd().is_none() {
                    ui.label(RichText::new(format!("{:.0} %", app.view_scale * 100.0)).color(theme::MUTED));
                }
                let doc = app.g().map(|g| &g.s.doc).or(app.sp().map(|s| &s.s.doc)).or(app.an().map(|a| &a.s.doc)).or(app.vd().map(|v| &v.s.doc)).or(app.doc());
                if let Some(d) = doc {
                    ui.label(RichText::new(format!("{} {}", d.nodes.len(), if app.g().is_some() { "capas" } else { "objetos" })).color(theme::MUTED));
                    ui.label(RichText::new(format!("Revisión {}", d.revision)).color(theme::MUTED));
                }
            });
        });
    });
}
