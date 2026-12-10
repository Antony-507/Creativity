//! Shell pieces added in Phase 1: recovery prompt, command palette, jobs
//! panel and asset library.

use crate::app::{App, LeftTab};
use crate::theme;
use creativity_commands::Command;
use creativity_jobs::JobState;
use creativity_sync::Policy;

/// Every palette entry maps to the same functions the menus call.
#[derive(Clone, Copy)]
pub enum Action {
    New,
    Fit,
    Live,
    InstallPlugin,
    LaunchStudio,
    Save,
    Undo,
    Redo,
    Duplicate,
    Delete,
    Insert(&'static str),
    Send,
    Force,
    NewCode,
    Export,
    Library,
    Hierarchy,
    Open,
    Component,
    Detach,
    Reset,
    Rehearse,
    LongText,
    Figma,
    Png,
    Luau,
    Design,
    Template(&'static str),
    Graphic(&'static str),
    Svg,
    Graphics,
    UpdateUses,
    ExportGraphic,
    Scene,
    Import3d,
    Scenes,
    Export3d,
    MeshFile,
    MeshUpload,
    Rig,
    Animate(&'static str),
    Anims,
    Play,
    Compare,
    SendClip,
    ExportClip,
    Video,
    Videos,
    ImportMedia,
    ExportVideo,
}

const ACTIONS: &[(&str, Action)] = &[
    ("Nuevo proyecto", Action::New),
    ("Encajar la pantalla en la vista", Action::Fit),
    ("Activar o desactivar el envío en vivo", Action::Live),
    ("Instalar plugin en Roblox Studio", Action::InstallPlugin),
    ("Abrir Roblox Studio", Action::LaunchStudio),
    ("Insertar UIGridLayout", Action::Insert("UIGridLayout")),
    ("Insertar UIAspectRatioConstraint", Action::Insert("UIAspectRatioConstraint")),
    ("Guardar", Action::Save),
    ("Deshacer", Action::Undo),
    ("Rehacer", Action::Redo),
    ("Duplicar selección", Action::Duplicate),
    ("Eliminar selección", Action::Delete),
    ("Insertar ScreenGui", Action::Insert("ScreenGui")),
    ("Insertar Frame", Action::Insert("Frame")),
    ("Insertar TextLabel", Action::Insert("TextLabel")),
    ("Insertar TextButton", Action::Insert("TextButton")),
    ("Insertar ImageLabel", Action::Insert("ImageLabel")),
    ("Insertar ImageButton", Action::Insert("ImageButton")),
    ("Insertar UICorner", Action::Insert("UICorner")),
    ("Insertar UIStroke", Action::Insert("UIStroke")),
    ("Insertar UIPadding", Action::Insert("UIPadding")),
    ("Insertar UIListLayout", Action::Insert("UIListLayout")),
    ("Enviar a Studio", Action::Send),
    ("Forzar Creativity en Studio", Action::Force),
    ("Nuevo código de emparejamiento", Action::NewCode),
    ("Exportar .rbxmx", Action::Export),
    ("Mostrar biblioteca de imágenes", Action::Library),
    ("Mostrar el Explorador", Action::Hierarchy),
    ("Abrir proyecto", Action::Open),
    ("Crear componente con la selección", Action::Component),
    ("Desvincular instancia", Action::Detach),
    ("Restablecer instancia", Action::Reset),
    ("Ensayar en todas las pantallas", Action::Rehearse),
    ("Ver con texto largo", Action::LongText),
    ("Importar o actualizar desde Figma", Action::Figma),
    ("Exportar PNG", Action::Png),
    ("Exportar código Luau de los componentes", Action::Luau),
    ("Mostrar componentes, tokens y estados", Action::Design),
    ("Nuevo gráfico vacío", Action::Graphic("blank")),
    ("Nuevo gráfico: icono con estados", Action::Graphic("icon")),
    ("Nuevo gráfico: emblema", Action::Graphic("emblem")),
    ("Nuevo gráfico: botón de nueve segmentos", Action::Graphic("panel")),
    ("Nuevo gráfico: atlas de iconos", Action::Graphic("atlas")),
    ("Nuevo gráfico: miniatura del juego", Action::Graphic("thumbnail")),
    ("Nuevo gráfico: calcomanía", Action::Graphic("decal")),
    ("Nuevo gráfico: banner", Action::Graphic("banner")),
    ("Importar SVG o EPS", Action::Svg),
    ("Mostrar los gráficos y sus salidas", Action::Graphics),
    ("Actualizar las imágenes que usan gráficos", Action::UpdateUses),
    ("Exportar todas las salidas del gráfico", Action::ExportGraphic),
    ("Nueva escena 3D", Action::Scene),
    ("Importar modelo 3D (GLB, glTF, OBJ)", Action::Import3d),
    ("Mostrar las escenas y su diagnóstico", Action::Scenes),
    ("Exportar modelo 3D (GLB u OBJ)", Action::Export3d),
    ("Guardar las mallas sin publicar para importarlas a mano", Action::MeshFile),
    ("Subir las mallas sin publicar a Roblox", Action::MeshUpload),
    ("Exportar el rig del modelo", Action::Rig),
    ("Nueva animación con un rig R15", Action::Animate("R15")),
    ("Nueva animación con un rig R6", Action::Animate("R6")),
    ("Mostrar las animaciones y su entrega", Action::Anims),
    ("Reproducir o pausar", Action::Play),
    ("Comparar la animación con Studio en diez instantes", Action::Compare),
    ("Enviar la animación a Studio", Action::SendClip),
    ("Exportar la animación (.rbxmx)", Action::ExportClip),
    ("Nuevo vídeo horizontal (1920×1080)", Action::Video),
    ("Mostrar los vídeos, archivos y exportación", Action::Videos),
    ("Importar vídeos, sonidos o imágenes", Action::ImportMedia),
    ("Exportar el vídeo (MP4)", Action::ExportVideo),
    ("Actualizar volúmenes e imágenes derivadas", Action::UpdateUses),
    ("Plantilla: barra de vida", Action::Template("health")),
    ("Plantilla: habilidades", Action::Template("abilities")),
    ("Plantilla: inventario", Action::Template("inventory")),
    ("Plantilla: tienda", Action::Template("shop")),
    ("Plantilla: selector de personaje", Action::Template("characters")),
];

pub fn run(app: &mut App, a: Action) {
    match a {
        Action::New => app.new_project_dialog(),
        Action::Fit => app.fit(),
        Action::Live => app.toggle_live(),
        Action::InstallPlugin => crate::studio::install_plugin(app),
        Action::LaunchStudio => crate::studio::launch(app),
        Action::Save => app.save(),
        Action::Undo => app.undo(),
        Action::Redo => app.redo(),
        Action::Duplicate => app.duplicate_selected(),
        Action::Delete => app.delete_selected(),
        Action::Insert(c) => app.insert(c),
        Action::Send => {
            app.save();
            app.send(Policy::Merge)
        }
        Action::Force => app.send(Policy::ForceCreativity),
        Action::NewCode => {
            if let Some(b) = app.open.as_ref().and_then(|o| o.bridge.clone()) {
                b.regenerate_code();
            }
        }
        Action::Export => app.export_rbxmx(),
        Action::Library => show_left(app, LeftTab::Library),
        Action::Hierarchy => app.show.explorer = true,
        Action::Open => app.open_project_dialog(),
        Action::Component => app.make_component(),
        Action::Detach => app.detach(),
        Action::Reset => app.reset_instance(),
        Action::Rehearse => app.rehearse(),
        Action::LongText => app.long_text = !app.long_text,
        Action::Figma => app.import_figma_dialog(),
        Action::Png => app.png = app.open.is_some(),
        Action::Luau => app.export_luau(),
        Action::Design => app.show_design(),
        Action::Template(t) => app.insert_template(t),
        Action::Graphic(p) => app.new_graphic(p),
        Action::Svg => app.import_svg_dialog(),
        Action::Graphics => app.show_graphics_panel(),
        Action::UpdateUses => app.update_all(),
        Action::ExportGraphic => app.export_graphic(),
        Action::Scene => app.new_scene("Escena"),
        Action::Import3d => app.import_model_dialog(None),
        Action::Scenes => app.show_scenes_panel(),
        Action::Export3d => app.export_model(),
        Action::MeshFile => app.save_mesh_bundle(),
        Action::MeshUpload => app.upload_meshes(),
        Action::Rig => app.export_rig(),
        Action::Animate(t) if app.open.is_some() => app.new_anim_template(t),
        Action::Animate(_) => {}
        Action::Anims => app.show_anims_panel(),
        Action::Play if app.vd().is_some() => app.v_play(),
        Action::Play => app.a_play(),
        Action::Video => {
            app.new_video("Vídeo", 1920, 1080, creativity_timeline::Rate::new(30, 1));
        }
        Action::Videos => app.show_videos_panel(),
        Action::ImportMedia if app.open.is_some() => {
            let files = App::v_pick_files();
            if !files.is_empty() {
                app.v_import(files, crate::video::After::Keep);
            }
        }
        Action::ImportMedia => {}
        Action::ExportVideo => app.v_export(crate::video::Out::File(&creativity_timeline::export::PRESETS[0])),
        Action::Compare => app.a_compare(),
        Action::SendClip => app.a_install(),
        Action::ExportClip => app.a_export(),
    }
}

pub fn palette(app: &mut App, ctx: &egui::Context) {
    if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::K)) {
        app.palette = if app.palette.is_some() { None } else { Some(String::new()) };
    }
    let Some(mut query) = app.palette.clone() else {
        return;
    };
    let mut chosen = None;
    let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    egui::Window::new("Comandos").collapsible(false).resizable(false).title_bar(false).anchor(egui::Align2::CENTER_TOP, [0.0, 80.0]).fixed_size([420.0, 360.0]).show(ctx, |ui| {
        let r = ui.add(egui::TextEdit::singleline(&mut query).hint_text("Escribe un comando…  (Ctrl+K)").desired_width(f32::INFINITY));
        r.request_focus();
        let q = query.to_lowercase();
        let matches: Vec<&(&str, Action)> = ACTIONS.iter().filter(|(n, _)| q.split_whitespace().all(|w| n.to_lowercase().contains(w))).collect();
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            chosen = matches.first().map(|(_, a)| *a);
        }
        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            for (name, a) in matches {
                if ui.selectable_label(false, *name).clicked() {
                    chosen = Some(*a);
                }
            }
        });
    });
    if let Some(a) = chosen {
        close = true;
        app.palette = None;
        run(app, a);
    }
    app.palette = if close { None } else { Some(query) };
}

pub fn recovery_modal(app: &mut App, ctx: &egui::Context) {
    let main = app.open.as_ref().and_then(|o| o.recovery.clone());
    let found: Vec<(String, creativity_session::Recovery)> = main
        .map(|r| (app.doc().map(|d| d.name.clone()).unwrap_or_default(), r))
        .into_iter()
        .chain(app.graphics.iter().filter_map(|g| g.recovery.clone().map(|r| (g.s.doc.name.clone(), r))))
        .chain(app.scenes.iter().filter_map(|g| g.recovery.clone().map(|r| (g.s.doc.name.clone(), r))))
        .chain(app.anims.iter().filter_map(|a| a.recovery.clone().map(|r| (a.s.doc.name.clone(), r))))
        .chain(app.videos.iter().filter_map(|v| v.recovery.clone().map(|r| (v.s.doc.name.clone(), r))))
        .collect();
    if found.is_empty() {
        return;
    }
    let mut choice = None;
    egui::Modal::new(egui::Id::unique("creativity-recovery")).show(ctx, |ui| {
        ui.set_width(420.0);
        ui.heading("Recuperar cambios");
        ui.label("La última sesión se cerró sin guardar.");
        for (name, rec) in &found {
            ui.label(format!("{name}: {} cambios después de la revisión {}.", rec.entries, rec.base_revision));
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button(egui::RichText::new("Recuperar").strong()).clicked() {
                choice = Some(true);
            }
            if ui.button("Descartar").on_hover_text("Se guarda una copia en journal/ por si acaso").clicked() {
                choice = Some(false);
            }
        });
    });
    if let Some(c) = choice {
        app.resolve_recovery(c);
    }
}

fn show_left(app: &mut App, t: LeftTab) {
    app.show_left(t);
}

/// The panel each ribbon tab brings; «Ver» has none and keeps the current one.
pub fn left_for(t: crate::ribbon::Tab) -> Option<LeftTab> {
    use crate::ribbon::Tab;
    Some(match t {
        Tab::Home => LeftTab::Toolbox,
        Tab::Ui => LeftTab::Code,
        Tab::Design => LeftTab::Design,
        Tab::Graphic => LeftTab::Graphics,
        Tab::Scene => LeftTab::Scenes,
        Tab::Anim => LeftTab::Anims,
        Tab::Video => LeftTab::Videos,
        Tab::Studio => LeftTab::Studio,
        Tab::View => return None,
    })
}

pub fn tab_for(l: LeftTab) -> crate::ribbon::Tab {
    use crate::ribbon::Tab;
    match l {
        LeftTab::Toolbox | LeftTab::Library | LeftTab::Team | LeftTab::Effects => Tab::Home,
        LeftTab::Code => Tab::Ui,
        LeftTab::Design => Tab::Design,
        LeftTab::Graphics => Tab::Graphic,
        LeftTab::Scenes => Tab::Scene,
        LeftTab::Anims => Tab::Anim,
        LeftTab::Videos => Tab::Video,
        LeftTab::Studio => Tab::Studio,
    }
}

/// Left dock: Toolbox, images and the Studio connection.
pub fn left(app: &mut App, ui: &mut egui::Ui) {
    let title = match app.left_tab {
        LeftTab::Toolbox => "Caja de herramientas",
        LeftTab::Code => "Código Luau",
        LeftTab::Library => "Imágenes",
        LeftTab::Design => "Diseño",
        LeftTab::Graphics => "Gráficos",
        LeftTab::Scenes => "Escenas",
        LeftTab::Anims => "Animaciones",
        LeftTab::Videos => "Vídeos",
        LeftTab::Studio => "Roblox Studio",
        LeftTab::Team => "Equipo",
        LeftTab::Effects => "Efectos",
    };
    if theme::panel_header(ui, title) {
        app.show.left = false;
    }
    egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.spacing_mut().button_padding.x = 5.0;
            ui.selectable_value(&mut app.left_tab, LeftTab::Toolbox, "Objetos");
            ui.selectable_value(&mut app.left_tab, LeftTab::Library, "Imágenes");
            ui.selectable_value(&mut app.left_tab, LeftTab::Design, "Diseño");
            ui.selectable_value(&mut app.left_tab, LeftTab::Graphics, "Gráficos");
            ui.selectable_value(&mut app.left_tab, LeftTab::Scenes, "Escenas");
            ui.selectable_value(&mut app.left_tab, LeftTab::Anims, "Animación");
            ui.selectable_value(&mut app.left_tab, LeftTab::Videos, "Vídeos");
            ui.selectable_value(&mut app.left_tab, LeftTab::Studio, "Studio");
            ui.selectable_value(&mut app.left_tab, LeftTab::Team, "Equipo");
            ui.selectable_value(&mut app.left_tab, LeftTab::Effects, "Efectos");
        });
        ui.separator();
        match app.left_tab {
            LeftTab::Toolbox => toolbox(app, ui),
            LeftTab::Code => crate::code::panel(app, ui),
            LeftTab::Library => {
                if ui.link("← Objetos y plantillas").clicked() {
                    app.left_tab = LeftTab::Toolbox;
                }
                library(app, ui);
            }
            LeftTab::Design => {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| crate::design::panel(app, ui));
            }
            LeftTab::Graphics => {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| crate::gpanel::panel(app, ui));
            }
            LeftTab::Scenes => {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| crate::spanel::panel(app, ui));
            }
            LeftTab::Anims => {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| crate::apanel::panel(app, ui));
            }
            LeftTab::Videos => {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| crate::vpanel::panel(app, ui));
            }
            LeftTab::Studio => {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| crate::studio::panel(app, ui));
            }
            LeftTab::Team => {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| crate::tpanel::panel(app, ui));
            }
            LeftTab::Effects => {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| crate::fxpanel::panel(app, ui));
            }
        }
    });
}

fn toolbox(app: &mut App, ui: &mut egui::Ui) {
    if app.an().is_some() {
        ui.label("Una animación usa los objetos de su escena. Elige uniones en la vista o en el Explorador, gíralas y se crean sus claves.");
        return;
    }
    if app.vd().is_some() {
        ui.label("Un vídeo usa archivos, textos y documentos del proyecto. Añádelos desde la pestaña Vídeo de la cinta o el panel Vídeos.");
        return;
    }
    const GROUPS: [(&str, &[(&str, &str)]); 3] = [
        ("Contenedores", &[("ScreenGui", "ScreenGui"), ("Frame", "Frame")]),
        ("Contenido", &[("TextLabel", "TextLabel"), ("TextButton", "TextButton"), ("ImageLabel", "ImageLabel"), ("ImageButton", "ImageButton")]),
        (
            "Modificadores",
            &[("UICorner", "UICorner"), ("UIStroke", "UIStroke"), ("UIPadding", "UIPadding"), ("UIListLayout", "UIListLayout"), ("UIGridLayout", "UIGridLayout"), ("UIAspectRatioConstraint", "UIAspectRatio")],
        ),
    ];
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        let groups: Vec<_> = if app.sp().is_some() {
            crate::spanel::TOOLBOX.to_vec()
        } else if app.active.is_some() {
            crate::gpanel::TOOLBOX.to_vec()
        } else {
            GROUPS.to_vec()
        };
        for (name, items) in groups {
            ui.label(egui::RichText::new(name).font(theme::bold(12.5)));
            let w = (ui.available_width() - 6.0) / 2.0;
            egui::Grid::new(name).spacing([6.0, 6.0]).show(ui, |ui| {
                for (i, (class, label)) in items.iter().enumerate() {
                    if tile(ui, class, label, w).clicked() {
                        app.insert(class);
                    }
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
            ui.add_space(8.0);
        }
        ui.label(egui::RichText::new("Se inserta dentro de la selección.").small().color(theme::MUTED));
        if app.sp().is_some() {
            ui.label(egui::RichText::new("Las uniones necesitan dos piezas seleccionadas.").small().color(theme::MUTED));
            return;
        }
        if app.active.is_some() {
            ui.label(egui::RichText::new("O dibuja en el lienzo con las herramientas de arriba.").small().color(theme::MUTED));
            return;
        }
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Plantillas").font(theme::bold(12.5)));
        for t in creativity_ui_editor::templates::TEMPLATES {
            let b = egui::Button::new(t.name).min_size(egui::vec2(ui.available_width(), 24.0));
            if ui.add_enabled(app.open.is_some(), b).on_hover_text(t.summary).clicked() {
                app.insert_template(t.id);
            }
        }
        ui.add_space(8.0);
        if ui.add(egui::Button::new("Imágenes del proyecto…").min_size(egui::vec2(ui.available_width(), 24.0))).on_hover_text("Imágenes subidas a Roblox, para usarlas en la interfaz").clicked() {
            app.left_tab = LeftTab::Library;
        }
    });
}

fn tile(ui: &mut egui::Ui, class: &str, label: &str, w: f32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(w, 62.0), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Insertar {class}")));
    let lit = resp.hovered() || resp.has_focus();
    ui.painter().rect_filled(r, 3.0, if lit { theme::HOVER } else { theme::BAR });
    let c = egui::pos2(r.center().x, r.top() + 24.0);
    theme::icon(ui.painter(), egui::Rect::from_center_size(c, egui::Vec2::splat(26.0)), class, theme::icon_color(class));
    ui.painter().text(egui::pos2(r.center().x, r.bottom() - 12.0), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(11.5), theme::TEXT);
    resp.on_hover_text(format!("Insertar {class}"))
}

pub fn explorer_panel(app: &mut App, ui: &mut egui::Ui) {
    if theme::panel_header(ui, if app.g().is_some() { "Capas" } else { "Explorador" }) {
        app.show.explorer = false;
    }
    if app.sp().is_some() {
        return crate::spanel::outliner(app, ui);
    }
    if app.an().is_some() {
        return crate::apanel::outliner(app, ui);
    }
    if app.vd().is_some() {
        return crate::vpanel::outliner(app, ui);
    }
    if app.active.is_some() {
        return crate::gpanel::layers(app, ui);
    }
    crate::explorer::explorer(app, ui);
}

pub fn output(app: &mut App, ui: &mut egui::Ui) {
    if theme::panel_header(ui, "Salida") {
        app.show.output = false;
    }
    egui::Frame::new().fill(theme::FIELD).inner_margin(6).show(ui, |ui| {
        egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
            for (text, error) in &app.log {
                ui.label(egui::RichText::new(text).color(if *error { theme::ERR } else { theme::TEXT }));
            }
            jobs_list(app, ui);
        });
    });
}

fn jobs_list(app: &mut App, ui: &mut egui::Ui) {
    let jobs = app.jobs.list();
    if jobs.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Trabajos").strong());
        if ui.small_button("Limpiar terminados").clicked() {
            app.jobs.clear_finished();
        }
    });
    for j in jobs.iter().rev().take(5) {
        ui.horizontal(|ui| {
            ui.label(&j.label);
            match &j.state {
                JobState::Queued => {
                    ui.label("en cola");
                }
                JobState::Running { progress, message } => {
                    ui.add(egui::ProgressBar::new(*progress).desired_width(160.0).text(message.as_str()));
                }
                JobState::Done { message } => {
                    ui.label(format!("listo: {message}"));
                }
                JobState::Failed { error } => {
                    ui.colored_label(theme::ERR, error);
                }
                JobState::Cancelled => {
                    ui.label("cancelado");
                }
            }
            if !j.state.finished() && ui.small_button("Cancelar").clicked() {
                app.jobs.cancel(j.id);
            }
        });
    }
}

pub fn library(app: &mut App, ui: &mut egui::Ui) {
    let Some(o) = &app.open else { return };
    ui.horizontal(|ui| {
        if ui.add(egui::TextEdit::singleline(&mut app.library_query).hint_text("Buscar imágenes").desired_width(f32::INFINITY)).changed() {
            app.library = None;
        }
    });
    if app.library.is_none() {
        app.library = creativity_assets::Catalog::open(&o.s.project).and_then(|c| c.search(&app.library_query)).ok();
    }
    let doc = o.s.doc.clone();
    let sel_image = app.selected.as_ref().and_then(|s| doc.get(s)).filter(|n| n.class.starts_with("Image")).map(|n| n.id.clone());
    if ui.button("Importar PNG/JPEG…").clicked() {
        if let Some(files) = rfd::FileDialog::new().add_filter("Imagen", &["png", "jpg", "jpeg"]).pick_files() {
            let project = &app.open.as_ref().unwrap().s.project;
            let res: Result<Vec<_>, String> = creativity_assets::Catalog::open(project).and_then(|c| files.iter().map(|f| c.import(project, f)).collect());
            match res {
                Ok(v) => {
                    let dups = v.iter().filter(|(_, d)| *d).count();
                    app.toast(format!("{} imágenes importadas{}", v.len(), if dups > 0 { format!(" ({dups} ya existían)") } else { String::new() }), false);
                }
                Err(e) => app.toast(e, true),
            }
            app.library = None;
            return;
        }
    }
    if ui.button("Reparar referencias rotas").on_hover_text("Busca por su contenido los archivos movidos fuera de Creativity y vuelve a enlazarlos").clicked() {
        app.repair_assets();
        return;
    }
    ui.separator();
    let items = app.library.clone().unwrap_or_default();
    if items.is_empty() {
        ui.label("Importa un PNG o JPEG para usarlo en el proyecto.");
    }
    egui::ScrollArea::vertical().show(ui, |ui| {
        for a in items {
            let uses = app.asset_uses(&a.rel_path);
            ui.horizontal(|ui| {
                if let Some(t) = app.texture(ui.ctx(), &a.rel_path) {
                    ui.add(egui::Image::new(&t).fit_to_exact_size(egui::vec2(40.0, 40.0)));
                }
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(&a.name).strong());
                    ui.label(egui::RichText::new(format!("{}×{} · {} KB · {}", a.width, a.height, a.bytes / 1024, crate::design::uses(uses))).small());
                    let moving = app.library_move.as_ref().is_some_and(|(f, _)| f == &a.rel_path);
                    if moving {
                        let mut go = false;
                        let l = ui.label("Nueva ruta");
                        if let Some((_, to)) = app.library_move.as_mut() {
                            let r = ui.add(egui::TextEdit::singleline(to).desired_width(ui.available_width())).labelled_by(l.id);
                            go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        }
                        ui.horizontal(|ui| {
                            go |= ui.small_button("Mover aquí").clicked();
                            if ui.small_button("Cancelar").clicked() {
                                app.library_move = None;
                            }
                        });
                        if go {
                            if let Some((from, to)) = app.library_move.take() {
                                app.relocate_asset(&from, &to);
                            }
                        }
                    } else if ui.small_button("Mover o renombrar").on_hover_text(&a.rel_path).clicked() {
                        app.library_move = Some((a.rel_path.clone(), a.rel_path.clone()));
                    }
                    if app.sp().is_some() {
                        let on = app.sp().and_then(|s| s.sel.first().and_then(|i| s.s.doc.get(i))).filter(|n| n.class == "SurfaceAppearance").map(|n| n.id.clone());
                        if let Some(id) = on {
                            if ui.small_button("Usar como color").clicked() {
                                app.s_exec(creativity_scene::ops::set(&id, "ColorFile", creativity_core::Value::String(a.rel_path.clone())));
                            }
                        }
                    } else if app.an().is_some() {
                        if ui.small_button("Usar como referencia").clicked() {
                            app.a_reference(&a.rel_path);
                        }
                    } else if app.vd().is_some() {
                        if ui.small_button("Añadir al vídeo").clicked() {
                            app.v_use_file(&a.rel_path, false);
                        }
                    } else if app.active.is_some() {
                        if ui.small_button("Añadir como capa").clicked() {
                            app.g_image(&a.rel_path);
                        }
                    } else if let Some(node) = &sel_image {
                        if ui.small_button("Asignar a la selección").clicked() {
                            let mut meta = doc.nodes[node].meta.clone();
                            meta.local_image = Some(a.rel_path.clone());
                            meta.graphic = None;
                            app.exec(Command::Group {
                                label: "Asignar imagen".into(),
                                commands: vec![Command::SetMeta { id: node.clone(), meta }, Command::SetProperty { id: node.clone(), property: "Image".into(), value: None }],
                            });
                        }
                    }
                });
            });
            ui.separator();
        }
    });
}
