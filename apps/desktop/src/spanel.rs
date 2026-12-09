//! Panels of scene documents: ribbon tab, toolbar, outliner, properties,
//! scenes of the project, diagnostics, import and variant comparison.

use crate::app::App;
use crate::ribbon::{group, small_button};
use crate::scene::{tally, Orbit, TOOLS};
use crate::theme::{self, icon_button, ribbon_button};
use creativity_commands::Command;
use creativity_core::{DocumentId, NodeId, Value};
use creativity_document::{Document, Node};
use creativity_graphics::schema;
use creativity_graphics::spatial::INTENTS;
use creativity_roblox::is_base_part;
use creativity_scene::contract::{Finding, Level};
use creativity_scene::render::{self, Mode};
use creativity_scene::scene::{self, PROFILES};
use creativity_scene::xf::Xf;
use creativity_scene::{build, link, ops, rig, studio};
use creativity_ui_editor::ops as comp;
use egui::{Color32, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo};
use std::collections::{HashMap, HashSet};

const ROW: f32 = 22.0;

pub const TOOLBOX: [(&str, &[(&str, &str)]); 3] = [
    ("Piezas", &[("Block", "Bloque"), ("Ball", "Esfera"), ("Cylinder", "Cilindro"), ("Wedge", "Cuña")]),
    ("Modelo", &[("Model", "Modelo"), ("SurfaceAppearance", "Material"), ("Attachment", "Socket"), ("Render", "Cámara")]),
    ("Uniones", &[("WeldConstraint", "Soldadura"), ("Motor6D", "Motor6D")]),
];

fn muted(t: impl Into<String>) -> RichText {
    RichText::new(t).small().color(theme::MUTED)
}

fn mb(bytes: u64) -> String {
    format!("{:.2} MB", bytes as f64 / 1048576.0)
}

fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Shaded => "Sombreado",
        Mode::Wire => "Malla",
        Mode::Uv => "UV",
        Mode::Normals => "Normales",
    }
}

/// Strip above the viewport.
pub fn toolbar(app: &mut App, ui: &mut Ui) {
    egui::Frame::new().fill(theme::HEADER).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            let (mut grid, mut snap) = (app.grid3, app.snap3);
            let Some(sp) = app.sp_mut() else { return };
            for (t, i, l, k) in TOOLS {
                let r = icon_button(ui, i, &format!("{l} ({k})"), true);
                if sp.tool == t {
                    ui.painter().rect_stroke(r.rect, 3.0, Stroke::new(1.0, theme::ACCENT), StrokeKind::Inside);
                }
                if r.clicked() {
                    sp.tool = t;
                }
            }
            ui.separator();
            if ui.selectable_label(sp.local, "Ejes locales").on_hover_text("Los manipuladores siguen el giro de la selección (Ctrl+L)").clicked() {
                sp.local = !sp.local;
            }
            ui.add(egui::DragValue::new(&mut snap.0).range(0.0..=64.0).speed(0.05).suffix(" studs")).on_hover_text("Ajuste al mover. 0 lo desactiva");
            ui.add(egui::DragValue::new(&mut snap.1).range(0.0..=90.0).speed(0.5).suffix("°")).on_hover_text("Ajuste al girar. 0 lo desactiva");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, "fit", "Encuadrar la selección (F)", true).clicked() {
                    sp.fit = true;
                }
                let g = icon_button(ui, "grid", "Cuadrícula", true);
                if g.clicked() {
                    grid = !grid;
                }
                let shown = if sp.rendered { "Render" } else { mode_name(sp.mode) };
                egui::ComboBox::from_id_salt("s-mode").width(92.0).selected_text(shown).show_ui(ui, |ui| {
                    for m in [Mode::Shaded, Mode::Wire, Mode::Uv, Mode::Normals] {
                        if ui.selectable_label(!sp.rendered && sp.mode == m, mode_name(m)).clicked() {
                            sp.mode = m;
                            sp.rendered = false;
                        }
                    }
                    ui.separator();
                    if ui
                        .selectable_label(sp.rendered, "Render")
                        .on_hover_text("Trazado de rayos con la luz, el entorno y la lente del panel Efectos → Render por CPU; se afina mientras la vista está quieta")
                        .clicked()
                    {
                        sp.rendered = true;
                    }
                })
                .response
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "Modo de vista"));
                ui.menu_button("Vista", |ui| {
                    let half = std::f32::consts::FRAC_PI_2;
                    for (name, yaw, pitch) in
                        [("Perspectiva", 0.62, -0.45), ("Frente", 0.0, 0.0), ("Atrás", 2.0 * half, 0.0), ("Derecha", half, 0.0), ("Izquierda", -half, 0.0), ("Arriba", 0.0, -1.55), ("Abajo", 0.0, 1.55)]
                    {
                        if ui.button(name).clicked() {
                            sp.orbit = Orbit { yaw, pitch, ..sp.orbit };
                            sp.through = None;
                            ui.close();
                        }
                    }
                    let cams: Vec<(NodeId, String)> = link::renders(&sp.s.doc).into_iter().map(|n| (n.id.clone(), n.name.clone())).collect();
                    if !cams.is_empty() {
                        ui.separator();
                    }
                    for (id, name) in cams {
                        if ui.button(name).clicked() {
                            sp.through = Some(id);
                            ui.close();
                        }
                    }
                });
                ui.menu_button("Luz", |ui| {
                    ui.add(egui::Slider::new(&mut sp.light.yaw, -180.0..=180.0).text("Dirección"));
                    ui.add(egui::Slider::new(&mut sp.light.pitch, -90.0..=90.0).text("Altura"));
                    ui.add(egui::Slider::new(&mut sp.light.power, 0.0..=4.0).text("Intensidad"));
                    ui.add(egui::Slider::new(&mut sp.light.ambient, 0.0..=2.0).text("Ambiente"));
                    ui.checkbox(&mut sp.light.shadows, "Sombras");
                    ui.label(muted("Solo en esta vista. Studio usa la luz del lugar."));
                });
            });
            (app.grid3, app.snap3) = (grid, snap);
        });
    });
}

pub fn ribbon(app: &mut App, ui: &mut Ui, has: bool) {
    group(ui, "Documento", |ui| {
        if ribbon_button(ui, "new", "Escena", has, false, "Nueva escena 3D").clicked() {
            app.new_scene("Escena");
        }
        if ribbon_button(ui, "import", "Importar", has, false, "Importar un modelo GLB, glTF u OBJ. Los .blend y .fbx necesitan Blender instalado").clicked() {
            app.import_model_dialog(None);
        }
    });
    if app.sp().is_none() {
        ui.label(RichText::new("Crea o abre una escena, o importa un modelo, para ver sus herramientas.").color(theme::MUTED));
        return;
    }
    let sp = app.sp().unwrap();
    let d = &sp.s.doc;
    let n = sp.sel.len();
    let one = sp.sel.first().and_then(|i| d.get(i)).filter(|_| n == 1).cloned();
    let class = one.as_ref().map(|n| n.class.clone()).unwrap_or_default();
    let model = class == "Model";
    let imported = one.as_ref().and_then(|n| build::import_root(d, &n.id));
    let sockets = n == 2 && sp.sel.iter().all(|i| d.nodes[i].class == "Attachment");
    group(ui, "Insertar", |ui| {
        for (c, l) in TOOLBOX[0].1 {
            if ribbon_button(ui, c, l, true, false, &format!("Insertar {}", l.to_lowercase())).clicked() {
                app.s_insert(c);
            }
        }
        let r = ribbon_button(ui, "Attachment", "Socket", n > 0, false, "Punto de montaje, colocado según su uso");
        if n > 0 {
            egui::Popup::menu(&r).show(|ui| {
                for i in INTENTS {
                    if ui.button(*i).clicked() {
                        app.s_insert(&format!("Socket:{i}"));
                    }
                }
            });
        }
        if ribbon_button(ui, "SurfaceAppearance", "Material", n > 0, false, "Texturas PBR para una malla").clicked() {
            app.s_insert("SurfaceAppearance");
        }
        if ribbon_button(ui, "SurfaceAppearance", "Por nodos", true, false, "Editor de materiales por nodos: ruido, celdas, ladrillos, mezclas y rampas que se hornean en texturas").clicked() {
            app.open_node_material();
        }
        if ribbon_button(ui, "Render", "Cámara", true, false, "Imagen de la selección desde esta vista, para usarla en la interfaz").clicked() {
            app.s_insert("Render");
        }
    });
    group(ui, "Modelo", |ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                if small_button(ui, "Group", "Agrupar", n > 0, "Agrupar en un modelo (Ctrl+G)").clicked() {
                    app.s_group();
                }
                if small_button(ui, "ungroup", "Desagrupar", model, "Desagrupar (Ctrl+Mayús+G)").clicked() {
                    app.s_ungroup();
                }
            });
            ui.horizontal(|ui| {
                if small_button(ui, "down", "Al suelo", n > 0, "Apoyar la selección en el suelo").clicked() {
                    app.s_keep(ops::to_floor);
                }
                for (which, l) in [("Centro", "Pivote al centro"), ("Base", "Pivote a la base")] {
                    if small_button(ui, "fit", l, model, "Mueve el pivote sin mover las piezas").clicked() {
                        app.s_keep(|d, s| ops::set_pivot(d, &s[0], ops::pivot_at(d, &s[0], which).ok_or("el modelo no tiene piezas")?));
                    }
                }
            });
        });
    });
    group(ui, "Alinear", |ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.spacing_mut().interact_size.y = 19.0;
            ui.spacing_mut().button_padding.y = 0.0;
            for (a, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(muted(axis));
                    for (side, l) in [(-1i8, "mín"), (0, "centro"), (1, "máx")] {
                        if ui.add_enabled(n > 1, egui::Button::new(RichText::new(l).small()).small()).on_hover_text(format!("Alinear con lo primero seleccionado: {l} en {axis}")).clicked() {
                            app.s_keep(|d, s| ops::align(d, s, a, side));
                        }
                    }
                });
            }
        });
    });
    group(ui, "Unir", |ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                if small_button(ui, "WeldConstraint", "Soldar", n == 2, "Soldar dos piezas").clicked() {
                    app.s_insert("WeldConstraint");
                }
                if small_button(ui, "Motor6D", "Motor6D", n == 2, "Unión articulada: la primera pieza mueve a la segunda").clicked() {
                    app.s_insert("Motor6D");
                }
            });
            ui.horizontal(|ui| {
                if small_button(ui, "link", "Montar", sockets, "Lleva el primer socket al segundo y suelda las piezas").clicked() {
                    app.s_mount();
                }
                if small_button(ui, "code", "Exportar rig", model, "Uniones del modelo como archivo JSON").clicked() {
                    app.export_rig();
                }
            });
        });
    });
    group(ui, "Variantes", |ui| {
        let r = ribbon_button(ui, "devices", "Variante", model, false, "Copia enlazada para un tipo de dispositivo");
        if model {
            egui::Popup::menu(&r).show(|ui| {
                for p in &PROFILES[..2] {
                    if ui.button(format!("{}: {:.0} % del detalle, texturas de {} px", crate::gpanel::item_label(p.name), p.ratio * 100.0, p.side)).clicked() {
                        app.s_variant(p.name);
                    }
                }
            });
        }
        if ribbon_button(ui, "image", "Comparar", model, false, "Coste medido de cada variante").clicked() {
            app.sinputs.compare = one.as_ref().map(|n| n.id.clone());
        }
    });
    group(ui, "Archivo", |ui| {
        if ribbon_button(ui, "live", "Actualizar", imported.is_some(), false, "Traer una versión nueva del archivo importado").clicked() {
            app.import_model_dialog(imported.clone());
        }
        if ribbon_button(ui, "export", "Exportar", true, false, "GLB u OBJ de la selección o de toda la escena").clicked() {
            app.export_model();
        }
    });
}

// ---- outliner -------------------------------------------------------------

pub fn outliner(app: &mut App, ui: &mut Ui) {
    theme::filter_field(ui, &mut app.explorer_filter, "Filtrar por nombre o clase");
    let Some(sp) = app.sp() else { return };
    let doc = sp.s.doc.clone();
    let keep = crate::explorer::filtered(&doc, &app.explorer_filter);
    let warn = warnings(app);
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for id in &doc.roots {
            row(app, ui, &doc, id, 0, &keep, &warn);
        }
    });
}

/// First problem of each node.
fn warnings(app: &mut App) -> HashMap<NodeId, (Level, String)> {
    let mut out = HashMap::new();
    for f in findings(app) {
        out.entry(f.node).or_insert((f.level, f.message));
    }
    out
}

fn findings(app: &mut App) -> Vec<Finding> {
    let (images, meshes) = (app.images.clone(), app.meshes.clone());
    let Some(sp) = app.sp_mut() else {
        return Vec::new();
    };
    let p = creativity_document::Project { root: sp.s.project.root.clone(), manifest: sp.s.project.manifest.clone() };
    sp.findings(&scene::Ctx { project: Some(&p), images: &images, meshes: &meshes }).to_vec()
}

#[allow(clippy::too_many_arguments)]
fn row(app: &mut App, ui: &mut Ui, doc: &Document, id: &NodeId, depth: usize, keep: &Option<HashSet<NodeId>>, warn: &HashMap<NodeId, (Level, String)>) {
    if keep.as_ref().is_some_and(|k| !k.contains(id)) {
        return;
    }
    let (Some(n), Some(sp)) = (doc.get(id), app.sp()) else {
        return;
    };
    let (open, selected) = (keep.is_some() || !sp.collapsed.contains(id), sp.sel.contains(id));
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::click_and_drag());
    resp.widget_info(|| WidgetInfo::selected(egui::Role::TreeItem, true, selected, format!("{} {}", n.name, n.class)));
    if selected {
        ui.painter().rect_filled(r, 0.0, theme::SELECT);
        if app.reveal {
            resp.scroll_to_me(None);
            app.reveal = false;
        }
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 0.0, theme::HOVER);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(r, 0.0, Stroke::new(1.0, theme::ACCENT), StrokeKind::Inside);
    }
    let x = r.left() + 10.0 + depth as f32 * 14.0;
    let at = |dx: f32, size: f32| Rect::from_center_size(egui::pos2(x + dx, r.center().y), Vec2::splat(size));
    if !n.children.is_empty() {
        let arrow = at(0.0, 16.0);
        theme::icon(ui.painter(), arrow.shrink(2.0), if open { "down" } else { "right" }, theme::MUTED);
        if ui.interact(arrow, resp.id.with("arrow"), Sense::click()).clicked() {
            if let Some(sp) = app.sp_mut() {
                if !sp.collapsed.remove(id) {
                    sp.collapsed.insert(id.clone());
                }
            }
        }
    }
    let hidden = !ops::visible(doc, id);
    let icon = match n.class.as_str() {
        "Part" => schema::get(n, "Shape"),
        "Model" if n.meta.component.is_some() => "component".into(),
        "Model" if n.meta.source.is_some() && comp::instance_root(doc, id).as_ref() == Some(id) => "instance".into(),
        c => c.to_string(),
    };
    theme::icon(ui.painter(), at(16.0, 15.0), &icon, if hidden { Color32::from_gray(110) } else { theme::icon_color(&icon) });
    let label = Rect::from_min_max(egui::pos2(x + 28.0, r.top()), r.right_bottom() - Vec2::new(62.0, 0.0));
    if app.renaming.as_ref().is_some_and(|(i, _)| i == id) {
        let (_, text) = app.renaming.as_mut().unwrap();
        let e = ui.put(label.shrink2(Vec2::new(0.0, 1.0)), egui::TextEdit::singleline(text));
        if !e.has_focus() && !e.lost_focus() {
            e.request_focus();
        }
        if e.lost_focus() {
            let (_, text) = app.renaming.take().unwrap();
            if !ui.input(|i| i.key_pressed(egui::Key::Escape)) && !text.trim().is_empty() && text != n.name {
                app.s_exec(Command::Rename { id: id.clone(), name: text });
            }
        }
    } else {
        let color = if selected {
            Color32::WHITE
        } else if hidden {
            Color32::from_gray(125)
        } else {
            theme::TEXT
        };
        ui.painter().with_clip_rect(label).text(label.left_center(), egui::Align2::LEFT_CENTER, &n.name, egui::FontId::proportional(12.5), color);
    }
    let mut slot = r.right() - 14.0;
    let mut toggle = |ui: &mut Ui, on: bool, icon: &str, label: &str, tip: &str| {
        let b = Rect::from_center_size(egui::pos2(slot, r.center().y), Vec2::splat(16.0));
        slot -= 18.0;
        let e = ui.interact(b, resp.id.with(label), Sense::click()).on_hover_text(tip);
        e.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, format!("{label} de {}", n.name)));
        if on || resp.hovered() || e.hovered() {
            theme::icon(ui.painter(), b.shrink(2.0), icon, theme::MUTED);
        }
        e.clicked()
    };
    let mut meta = n.meta.clone();
    if toggle(ui, n.meta.editor_hidden, if n.meta.editor_hidden { "hidden" } else { "eye" }, "Visibilidad", if n.meta.editor_hidden { "Mostrar en el editor" } else { "Ocultar en el editor" }) {
        meta.editor_hidden = !meta.editor_hidden;
    }
    if toggle(ui, n.meta.locked, "lock", "Bloqueo", if n.meta.locked { "Desbloquear" } else { "Bloquear: no se selecciona en la vista" }) {
        meta.locked = !meta.locked;
    }
    if meta != n.meta {
        app.s_exec(Command::SetMeta { id: id.clone(), meta });
    }
    if let Some((level, text)) = warn.get(id) {
        let b = Rect::from_center_size(egui::pos2(slot, r.center().y), Vec2::splat(13.0));
        theme::icon(ui.painter(), b, "warn", if *level == Level::Error { theme::ERR } else { theme::WARN });
        ui.interact(b, resp.id.with("warn"), Sense::hover()).on_hover_text(text);
    }
    if resp.clicked() || (resp.secondary_clicked() && !selected) {
        let add = ui.input(|i| i.modifiers.command || i.modifiers.shift);
        if let Some(sp) = app.sp_mut() {
            if !add {
                sp.sel = vec![id.clone()];
            } else if selected {
                sp.sel.retain(|s| s != id);
            } else {
                sp.sel.push(id.clone());
            }
        }
    }
    if resp.double_clicked() {
        app.renaming = Some((id.clone(), n.name.clone()));
    }
    resp.dnd_set_drag_payload(id.clone());
    let place = |src: &NodeId| drop_place(doc, src, id);
    if let Some(src) = resp.dnd_hover_payload::<NodeId>() {
        if let Some((p, _)) = place(&src) {
            if p.as_ref() == Some(id) {
                ui.painter().rect_stroke(r, 0.0, Stroke::new(1.5, theme::ACCENT), StrokeKind::Inside);
            } else {
                ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(2.0, theme::ACCENT));
            }
        }
    }
    if let Some(src) = resp.dnd_release_payload::<NodeId>() {
        if let Some((p, i)) = place(&src) {
            app.s_keep(|d, _| ops::reparent(d, &src, p, i));
        }
    }
    resp.context_menu(|ui| menu(app, ui));
    if open {
        for c in &n.children {
            row(app, ui, doc, c, depth + 1, keep, warn);
        }
    }
}

/// Inside what can hold it, or just after a sibling.
fn drop_place(doc: &Document, src: &NodeId, over: &NodeId) -> Option<(Option<NodeId>, Option<usize>)> {
    use creativity_graphics::spatial::can_hold;
    let (s, o) = (doc.get(src)?, doc.get(over)?);
    if src == over || doc.is_ancestor(src, over) {
        return None;
    }
    if can_hold(Some(&o.class), &s.class) && (o.class == "Model" || !is_base_part(&s.class)) {
        return Some((Some(over.clone()), None));
    }
    let up = o.parent.as_ref().and_then(|p| doc.get(p)).map(|p| p.class.as_str());
    if !can_hold(up, &s.class) {
        return None;
    }
    let sib = doc.children_of(o.parent.as_ref());
    let at = sib.iter().position(|c| c == over)?;
    let before = sib.iter().position(|c| c == src).is_some_and(|i| i < at);
    Some((o.parent.clone(), Some(if before { at } else { at + 1 })))
}

/// Context menu of the viewport and the outliner.
pub fn menu(app: &mut App, ui: &mut Ui) {
    let Some(sp) = app.sp() else { return };
    let (n, d) = (sp.sel.len(), &sp.s.doc);
    let one = sp.sel.first().and_then(|i| d.get(i)).filter(|_| n == 1).cloned();
    let model = one.as_ref().is_some_and(|n| n.class == "Model");
    let import = one.as_ref().and_then(|n| build::import_root(d, &n.id));
    let instance = one.as_ref().and_then(|n| comp::instance_root(d, &n.id));
    let item = |ui: &mut Ui, on: bool, l: &str| {
        let c = ui.add_enabled(on, egui::Button::new(l)).clicked();
        if c {
            ui.close();
        }
        c
    };
    if item(ui, n > 0, "Encuadrar  (F)") {
        app.sp_mut().unwrap().fit = true;
    }
    if item(ui, n > 0, "Duplicar  (Ctrl+D)") {
        app.s_duplicate();
    }
    if item(ui, n > 0, "Eliminar  (Supr)") {
        app.s_delete();
    }
    ui.separator();
    if item(ui, n > 0, "Agrupar  (Ctrl+G)") {
        app.s_group();
    }
    if item(ui, model, "Desagrupar  (Ctrl+Mayús+G)") {
        app.s_ungroup();
    }
    if item(ui, n > 0, "Apoyar en el suelo") {
        app.s_keep(ops::to_floor);
    }
    ui.add_enabled_ui(n > 0, |ui| {
        ui.menu_button("Añadir socket", |ui| {
            for i in INTENTS {
                if ui.button(*i).clicked() {
                    app.s_insert(&format!("Socket:{i}"));
                    ui.close();
                }
            }
        });
    });
    if item(ui, n > 0, "Cámara con esta vista") {
        app.s_insert("Render");
    }
    ui.separator();
    if item(ui, import.is_some(), "Actualizar desde archivo…") {
        app.import_model_dialog(import);
    }
    if let Some(root) = instance {
        if item(ui, true, "Restablecer variante") {
            app.s_keep(|d, _| comp::reset(d, &root));
        }
        if item(ui, true, "Desvincular variante") {
            app.s_keep(|d, _| comp::detach(d, &root));
        }
    }
    if item(ui, n > 0, "Exportar GLB u OBJ…") {
        app.export_model();
    }
}

// ---- properties -----------------------------------------------------------

/// Properties that do not apply right now.
pub fn hidden_prop(n: &Node, p: &str) -> bool {
    match p {
        "Mesh" => true,
        "Depth" | "Bevel" | "PixelsPerStud" | "LinkColor" => n.meta.graphic.is_none(),
        "Margin" => !schema::flag(n, "Fit"),
        "Background" if n.class == "Render" => schema::num(n, "BackgroundTransparency") >= 1.0,
        _ => false,
    }
}

pub fn properties(app: &mut App, ui: &mut Ui) {
    let Some(sp) = app.sp() else { return };
    let (doc, sel) = (sp.s.doc.clone(), sp.sel.clone());
    let title = match &sel[..] {
        [one] => doc.get(one).map_or("Propiedades".into(), |n| format!("Propiedades: {} \"{}\"", schema::class(&n.class).map_or("", |c| c.label), n.name)),
        [] => "Propiedades".into(),
        many => format!("Propiedades: {} elementos", many.len()),
    };
    if theme::panel_header(ui, &title) {
        app.show.properties = false;
    }
    let Some(node) = sel.first().and_then(|s| doc.get(s)).cloned() else {
        egui::Frame::new().inner_margin(8).show(ui, |ui| ui.label("Selecciona algo en la vista o en el Explorador."));
        ui.take_available_space();
        return;
    };
    let Some(class) = schema::class(&node.class) else {
        return;
    };
    theme::filter_field(ui, &mut app.prop_filter, "Filtrar propiedades");
    let q = app.prop_filter.trim().to_lowercase();
    let none = creativity_document::Design::default();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
            if sel.len() == 1 {
                let mut name = node.name.clone();
                ui.horizontal(|ui| {
                    ui.label("Nombre");
                    if ui.text_edit_singleline(&mut name).changed() && !name.is_empty() {
                        app.s_exec_coalesced(Command::Rename { id: node.id.clone(), name }, Some(&format!("rename:{}", node.id)));
                    }
                });
                section(app, ui, &doc, &node);
            }
            let mut groups: Vec<&str> = Vec::new();
            for p in class.props() {
                if !groups.contains(&p.group) {
                    groups.push(p.group);
                }
            }
            for gr in groups {
                let props: Vec<_> = class.props().filter(|p| p.group == gr && !hidden_prop(&node, p.name) && (p.name.to_lowercase().contains(&q) || p.label.to_lowercase().contains(&q))).collect();
                if props.is_empty() {
                    continue;
                }
                egui::CollapsingHeader::new(RichText::new(gr).font(theme::bold(12.5))).id_salt(("s", gr)).default_open(true).show_unindented(ui, |ui| {
                    for p in props {
                        crate::gpanel::property(app, ui, &doc, &doc, &sel, &node, p, &none, None);
                    }
                });
            }
        });
    });
    app.focus_text = false;
}

/// What is special about one node.
fn section(app: &mut App, ui: &mut Ui, doc: &Document, n: &Node) {
    if let Some(root) = comp::instance_root(doc, &n.id) {
        let main = comp::main_of(doc, &root).and_then(|m| doc.get(&m)).map_or("?", |m| &m.name);
        ui.label(muted(format!("Variante enlazada de «{main}». Los cambios propios se marcan en azul.")));
    }
    if let Some(r) = build::import_root(doc, &n.id) {
        let o = doc.nodes[&r].meta.origin.as_ref().unwrap();
        ui.horizontal(|ui| {
            ui.label(muted(format!("Importado de {}", o.source)));
            if ui.small_button("Actualizar…").on_hover_text("Elige la versión nueva del archivo").clicked() {
                app.import_model_dialog(Some(r.clone()));
            }
        });
    }
    match n.class.as_str() {
        "Model" => {
            let s = app.with_ctx(|c| scene::stats(doc, c, &n.id, scene::profile(doc, &n.id)));
            ui.label(muted(format!("{} piezas, {} triángulos, {} texturas, {}", s.parts, s.triangles, s.textures, mb(s.memory()))));
            match rig::read(doc, &n.id) {
                Ok(r) => {
                    let off = rig::off_rest(doc, &r).len();
                    ui.label(muted(if off == 0 { format!("Rig de {} uniones, en reposo", r.joints.len()) } else { format!("Rig de {} uniones; {off} piezas fuera de su reposo", r.joints.len()) }));
                }
                Err(e) if doc.subtree(&n.id).iter().any(|i| doc.nodes[i].class == "Motor6D") => {
                    ui.colored_label(theme::WARN, format!("Rig: {e}"));
                }
                Err(_) => {}
            }
            ui.collapsing("Se verá distinto en Studio", |ui| {
                for d in studio::differences(doc, &n.id) {
                    ui.label(muted(format!("• {d}")));
                }
            });
        }
        "MeshPart" => {
            match app.with_ctx(|c| c.meshes.shown(c.project, n, scene::profile(doc, &n.id)).map(|s| (s.mesh.triangles.len(), s.mesh.positions.len()))) {
                Ok((t, v)) => {
                    ui.label(muted(format!("{t} triángulos, {v} vértices")));
                }
                Err(e) => {
                    ui.colored_label(theme::ERR, format!("Falta la malla: {e}"));
                }
            }
            if let Some(g) = &n.meta.graphic {
                let name = app.graphics.iter().find(|x| x.id() == &g.document).map(|x| x.s.doc.name.clone());
                ui.horizontal(|ui| {
                    match name {
                        Some(name) => {
                            ui.label(muted(format!("Volumen de «{name}»")));
                            if ui.small_button("Editar vector").clicked() {
                                app.show_graphic(Some(g.document.clone()));
                                if let Some(x) = app.g_mut() {
                                    x.sel = vec![g.output.clone()];
                                    x.fix();
                                }
                            }
                        }
                        None => {
                            ui.colored_label(theme::WARN, "El gráfico de este volumen ya no está");
                        }
                    }
                    if ui.small_button("Desvincular").on_hover_text("Conserva la forma y deja de seguir al vector").clicked() {
                        let mut meta = n.meta.clone();
                        meta.graphic = None;
                        app.s_exec(Command::SetMeta { id: n.id.clone(), meta });
                    }
                });
            }
        }
        "SurfaceAppearance" => {
            let cams: HashSet<NodeId> = n.parent.iter().flat_map(|p| scene::renders_of(doc, p)).collect();
            if !cams.is_empty() {
                ui.label(muted(format!("Cambiarlo afecta a las cámaras que lo ven ({}) y a las imágenes que las muestran", cams.len())));
            }
            texture_of(app, ui, n);
        }
        "Attachment" => {
            let up = n.parent.as_ref().and_then(|p| doc.get(p)).map_or("?", |p| &p.name);
            ui.label(muted(format!("En la pieza «{up}»")));
        }
        "Render" => camera(app, ui, doc, n),
        _ => {}
    }
}

/// Phase 6: which graphic paints this material, and a menu to choose one.
fn texture_of(app: &mut App, ui: &mut Ui, n: &Node) {
    let graphics: Vec<(DocumentId, String)> = app.graphics.iter().map(|g| (g.id().clone(), g.s.doc.name.clone())).collect();
    match &n.meta.graphic {
        Some(g) => {
            let name = graphics.iter().find(|(id, _)| id == &g.document).map(|(_, n)| n.clone());
            match name {
                Some(name) => {
                    let stale = app.sp().and_then(|s| s.stale.as_ref()).is_some_and(|s| s.1.textures.contains(&n.id));
                    ui.label(muted(format!("El mapa de color sigue al gráfico «{name}»")));
                    if stale {
                        ui.colored_label(theme::WARN, "El gráfico cambió: pulsa «Actualizar todo»");
                    }
                }
                None => {
                    ui.colored_label(theme::WARN, "El gráfico de esta textura ya no está");
                }
            }
            if ui.small_button("Desvincular").on_hover_text("Conserva la textura actual y deja de seguir al gráfico").clicked() {
                if let Some(c) = app.sp().and_then(|s| creativity_scene::texture::unlink(&s.s.doc, &n.id)) {
                    app.s_exec(c);
                }
            }
        }
        None if !graphics.is_empty() => {
            ui.menu_button("Pintar con un gráfico…", |ui| {
                for (id, name) in &graphics {
                    if ui.button(name).on_hover_text("El mapa de color sigue al gráfico; al pintarlo, «Actualizar» cambia solo este material").clicked() {
                        ui.close();
                        app.paint_with_graphic(&n.id, id);
                    }
                }
            });
        }
        None => {
            ui.label(muted("Crea un gráfico para pintar esta textura con capas"));
        }
    }
}

fn camera(app: &mut App, ui: &mut Ui, doc: &Document, n: &Node) {
    let rev = doc.revision;
    let ctx = ui.ctx().clone();
    let fresh = app.sp().is_some_and(|s| s.drag.is_none() && s.thumbs.get(&n.id).is_none_or(|t| t.0 != rev));
    if fresh {
        let mut small = n.clone();
        let (w, h) = (schema::num(n, "Width"), schema::num(n, "Height"));
        let k = (200.0 / w.max(h)).min(1.0);
        small.properties.insert("Width".into(), Value::Number((w * k).max(1.0)));
        small.properties.insert("Height".into(), Value::Number((h * k).max(1.0)));
        if let Ok(img) = app.with_ctx(|c| render::picture(doc, c, &small)) {
            let t = crate::gcanvas::texture(&ctx, "camera", &img);
            if let Some(sp) = app.sp_mut() {
                sp.thumbs.insert(n.id.clone(), (rev, t));
            }
        }
    }
    if let Some((_, t)) = app.sp().and_then(|s| s.thumbs.get(&n.id)) {
        egui::Frame::new().fill(Color32::from_rgb(46, 48, 54)).corner_radius(3).inner_margin(4).show(ui, |ui| {
            ui.add(egui::Image::new(t).fit_to_exact_size(t.resolution_vec2()));
        });
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button("Ver desde la cámara").clicked() {
            app.sp_mut().unwrap().through = Some(n.id.clone());
        }
        if ui.button("Usar esta vista").on_hover_text("La cámara toma la posición de la vista").clicked() {
            let cam = app.sp().unwrap().orbit.camera();
            let set = |p: &str, v: Value| ops::set(&n.id, p, v);
            app.s_exec(Command::Group { label: "Mover cámara".into(), commands: vec![set("CFrame", ops::cf(Xf::new(cam.at.p, cam.at.q))), set("Fov", Value::Number(cam.fov as f64)), set("Fit", Value::Bool(false))] });
        }
        if ui.button("Insertar en la interfaz").on_hover_text("Crea una imagen que muestra esta cámara y se actualiza con ella").clicked() {
            let id = app.sp().unwrap().id().clone();
            app.insert_render(&id, &n.id);
        }
    });
}

// ---- scenes of the project --------------------------------------------------

pub fn panel(app: &mut App, ui: &mut Ui) {
    if app.open.is_none() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button("Nueva escena").clicked() {
            app.new_scene("Escena");
        }
        if ui.button("Importar modelo…").clicked() {
            app.import_model_dialog(None);
        }
    });
    inbox(app, ui);
    stale(app, ui);
    if app.scenes.is_empty() {
        ui.add_space(6.0);
        ui.label("Crea una escena para montar props con piezas y mallas, o importa un GLB. También puedes dar volumen a un vector desde su gráfico.");
        return;
    }
    let ids: Vec<(DocumentId, String)> = app.scenes.iter().map(|s| (s.id().clone(), s.s.doc.name.clone())).collect();
    for (id, name) in ids {
        ui.add_space(4.0);
        ui.separator();
        one(app, ui, &id, &name);
    }
    ui.separator();
    delivery(app, ui);
    if app.sp().is_some() {
        ui.separator();
        diagnostics(app, ui);
    }
}

/// Files the Blender add-on left for this project.
fn inbox(app: &mut App, ui: &mut Ui) {
    let Some(o) = &app.open else { return };
    let Ok(dir) = std::fs::read_dir(o.s.project.root.join("inbox")) else {
        return;
    };
    let mut files: Vec<_> = dir.flatten().map(|f| f.path()).filter(|p| creativity_scene::import::supported(p) && !p.to_string_lossy().ends_with(".part.glb")).collect();
    files.sort();
    if files.is_empty() {
        return;
    }
    ui.label(RichText::new("Recibido de Blender").font(theme::bold(12.5)));
    for f in files {
        let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string();
        let root = app.sp().and_then(|s| s.s.doc.roots.iter().find(|r| s.s.doc.nodes[*r].meta.origin.as_ref().is_some_and(|o| o.source == name && o.id.is_empty())).cloned());
        ui.horizontal(|ui| {
            if ui.small_button(if root.is_some() { "Actualizar" } else { "Importar" }).clicked() {
                app.start_import(f.clone(), root);
            }
            ui.label(RichText::new(name).small());
        });
    }
}

/// Volumes and pictures that changed at their source.
fn stale(app: &mut App, ui: &mut Ui) {
    let (images, meshes) = (app.images.clone(), app.meshes.clone());
    let Some(o) = &app.open else { return };
    let (mut parts, mut pics, mut tex) = (0, 0, 0);
    for sp in &mut app.scenes {
        let p = creativity_document::Project { root: sp.s.project.root.clone(), manifest: sp.s.project.manifest.clone() };
        let s = sp.stale(&o.s.doc, &app.graphics, &scene::Ctx { project: Some(&p), images: &images, meshes: &meshes });
        parts += s.parts.len();
        pics += s.images.len();
        tex += s.textures.len();
    }
    if parts + pics + tex == 0 {
        return;
    }
    egui::Frame::new().fill(Color32::from_rgb(70, 54, 24)).corner_radius(3).inner_margin(6).show(ui, |ui| {
        let what = if tex > 0 { format!("{parts} volúmenes, {tex} texturas y {pics} imágenes por actualizar") } else { format!("{parts} volúmenes y {pics} imágenes por actualizar") };
        ui.label(RichText::new(what).color(theme::WARN));
        ui.label(muted("Se actualizan en orden: vectores, volúmenes e imágenes de la interfaz."));
        if ui.button("Actualizar todo").clicked() {
            app.update_all();
        }
    });
}

fn one(app: &mut App, ui: &mut Ui, id: &DocumentId, name: &str) {
    let active = app.active.as_ref() == Some(id);
    let Some(sp) = app.scenes.iter().find(|s| s.id() == id) else {
        return;
    };
    let cams: Vec<(NodeId, String, String)> = link::renders(&sp.s.doc).into_iter().map(|n| (n.id.clone(), n.name.clone(), format!("{} × {}", schema::num(n, "Width"), schema::num(n, "Height")))).collect();
    let uses = app.doc().map_or(0, |d| d.nodes.values().filter(|n| n.meta.graphic.as_ref().is_some_and(|g| &g.document == id)).count());
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
        theme::icon(ui.painter(), r, "Scene", theme::icon_color("Scene"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.menu_button("…", |ui| {
                if ui.button("Cambiar nombre").clicked() {
                    app.ginputs.rename = Some((id.clone(), name.into()));
                    ui.close();
                }
                if ui.button("Quitar del proyecto").clicked() {
                    app.sinputs.remove = Some(id.clone());
                    ui.close();
                }
            });
            ui.label(muted(crate::design::uses(uses)));
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if app.ginputs.rename.as_ref().is_some_and(|r| &r.0 == id) {
                    let (_, text) = app.ginputs.rename.as_mut().unwrap();
                    let e = ui.add(egui::TextEdit::singleline(text).desired_width(140.0));
                    if !e.has_focus() && !e.lost_focus() {
                        e.request_focus();
                    }
                    if e.lost_focus() {
                        let (_, text) = app.ginputs.rename.take().unwrap();
                        if !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            app.rename_graphic(id, &text);
                        }
                    }
                } else if ui.add(egui::Button::selectable(active, RichText::new(name).font(theme::bold(12.5))).truncate()).on_hover_text("Abrir esta escena").clicked() {
                    app.show_graphic(Some(id.clone()));
                }
            });
        });
    });
    if app.sinputs.remove.as_ref() == Some(id) {
        ui.colored_label(theme::WARN, format!("{uses} imágenes la usan y sus piezas se borrarán de Studio en el próximo envío. ¿Quitar «{name}»?"));
        ui.horizontal(|ui| {
            if ui.button("Quitar").clicked() {
                app.sinputs.remove = None;
                app.remove_graphic(id);
            }
            if ui.button("Cancelar").clicked() {
                app.sinputs.remove = None;
            }
        });
    }
    let target = app.selected.clone().filter(|s| app.active.is_none() && app.doc().and_then(|d| d.get(s)).is_some_and(|n| n.class.starts_with("Image")));
    for (cam, name, size) in cams {
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(name);
            ui.label(muted(size));
            if let Some(t) = &target {
                if ui.small_button("Usar en la selección").clicked() {
                    app.place_render(id, &cam, t);
                }
            } else if ui.small_button("Insertar").on_hover_text("Insertar una imagen con esta cámara en la interfaz").clicked() {
                app.insert_render(id, &cam);
            }
        });
    }
}

/// What has to be published before Studio can show everything.
fn delivery(app: &mut App, ui: &mut Ui) {
    let rep = app.report();
    ui.label(RichText::new("Entrega a Studio").font(theme::bold(12.5)));
    if rep.complete() {
        ui.colored_label(theme::OK, "Todo lo de las escenas se puede enviar");
        return;
    }
    for (_, p) in &rep.problems {
        ui.colored_label(theme::ERR, p);
    }
    if !rep.textures.is_empty() || !rep.meshes.is_empty() {
        ui.label(muted("Roblox solo muestra mallas y texturas publicadas. Al enviar se omite lo que falta; no se publica nada sin que lo pidas."));
        ui.horizontal(|ui| {
            ui.label("Propietario");
            ui.add(egui::TextEdit::singleline(&mut app.owner).hint_text("user:123 o group:456").desired_width(130.0));
        });
    }
    if !rep.meshes.is_empty() {
        let n = rep.meshes.iter().map(|m| &m.hash).collect::<HashSet<_>>().len();
        ui.colored_label(theme::WARN, format!("{n} mallas sin publicar"));
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(!app.uploading, egui::Button::new("Subir mallas")).on_hover_text("Sube un modelo con las mallas a Open Cloud; el plugin lee sus identificadores").clicked() {
                app.upload_meshes();
            }
            if ui.button("Guardar para importar a mano").on_hover_text("GLB para el Importador 3D de Studio").clicked() {
                app.save_mesh_bundle();
            }
        });
        ui.collapsing("Importar a mano, paso a paso", |ui| {
            for s in [
                "1. Pulsa «Guardar para importar a mano».",
                "2. En Studio: Inicio, Importar 3D, elige el archivo de exports/. Deja los nombres como están.",
                "3. Selecciona las mallas importadas y pulsa «Vincular mallas seleccionadas» en el plugin.",
                "4. Vuelve a pulsar Enviar. Puedes borrar lo importado.",
            ] {
                ui.label(muted(s));
            }
        });
        for m in rep.meshes.iter().take(12) {
            ui.label(muted(format!("• {}", m.name)));
        }
    }
    if !rep.textures.is_empty() {
        let mut files: Vec<&String> = rep.textures.iter().map(|t| &t.rel).collect();
        files.sort();
        files.dedup();
        ui.colored_label(theme::WARN, format!("{} texturas sin publicar", files.len()));
        let all: Vec<String> = files.iter().map(|s| s.to_string()).collect();
        if ui.button("Subir desde Studio").on_hover_text("El complemento las publica con tu sesión de Studio; no hace falta clave de Open Cloud").clicked() {
            app.upload_via_studio(&all);
        }
        for rel in files {
            ui.horizontal(|ui| {
                if ui.add_enabled(!app.uploading, egui::Button::new("Subir").small()).clicked() {
                    app.upload_file(rel, None);
                }
                ui.label(muted(rel.rsplit('/').next().unwrap_or(rel)));
            });
        }
    }
}

/// Contract and mesh problems, with the faces and the fix at hand.
fn diagnostics(app: &mut App, ui: &mut Ui) {
    let all = findings(app);
    let (e, w) = tally(&all);
    ui.label(RichText::new("Diagnóstico").font(theme::bold(12.5)));
    if all.is_empty() {
        ui.colored_label(theme::OK, "Sin problemas");
        return;
    }
    ui.label(muted(format!("{e} errores, {w} avisos. Cada arreglo se puede deshacer.")));
    for (k, f) in all.iter().enumerate().take(60) {
        ui.push_id(("f", k), |ui| {
            let color = if f.level == Level::Error { theme::ERR } else { theme::WARN };
            if ui.add(egui::Label::new(RichText::new(&f.message).color(color)).sense(Sense::click())).on_hover_text("Seleccionar").clicked() {
                if let Some(sp) = app.sp_mut() {
                    sp.sel = vec![f.node.clone()];
                    sp.fix();
                }
                app.reveal = true;
            }
            ui.horizontal(|ui| {
                if !f.faces.is_empty() && ui.small_button(format!("Ver {} caras", f.faces.len())).clicked() {
                    if let Some(sp) = app.sp_mut() {
                        sp.sel = vec![f.node.clone()];
                        sp.marked = [(f.node.clone(), f.faces.clone())].into();
                        sp.fit = true;
                    }
                }
                if let Some((label, c)) = &f.fix {
                    if ui.small_button(label).clicked() {
                        app.s_exec(c.clone());
                    }
                }
            });
        });
    }
}

// ---- windows ----------------------------------------------------------------

pub fn windows(app: &mut App, ctx: &egui::Context) {
    app.poll_import();
    import_window(app, ctx);
    compare_window(app, ctx);
}

fn import_window(app: &mut App, ctx: &egui::Context) {
    let Some(i) = &mut app.sinputs.importing else {
        return;
    };
    let name = i.path.file_name().and_then(|n| n.to_str()).unwrap_or("modelo").to_string();
    let (mut again, mut go, mut close) = (false, false, false);
    let update = i.root.is_some();
    egui::Window::new(if update { "Actualizar modelo" } else { "Importar modelo" }).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).fixed_size([460.0, 400.0]).show(ctx, |ui| {
        ui.label(RichText::new(&name).strong());
        if !update {
            ui.horizontal(|ui| {
                ui.label("Escala");
                let r = ui.add(egui::DragValue::new(&mut i.scale).range(0.001..=1000.0).speed(0.05).suffix(" studs por unidad"));
                again |= r.drag_stopped() || r.lost_focus();
                if ui.small_button("Metros").on_hover_text("1 m = 3,571 studs").clicked() {
                    i.scale = 3.571;
                    again = true;
                }
            });
        }
        if let Some(e) = &i.error {
            ui.colored_label(theme::ERR, e);
        } else if let Some(r) = &mut i.ready {
            ui.horizontal_top(|ui| {
                if let (None, Some(p)) = (&r.texture, &r.picture) {
                    r.texture = Some(crate::gcanvas::texture(ui.ctx(), "import", p));
                }
                if let Some(t) = &r.texture {
                    egui::Frame::new().fill(theme::FIELD).corner_radius(3).show(ui, |ui| ui.add(egui::Image::new(t).fit_to_exact_size(Vec2::splat(200.0))));
                }
                ui.vertical(|ui| {
                    ui.set_width(236.0);
                    for s in &r.plan.summary {
                        ui.label(s);
                    }
                });
            });
            egui::ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                for e in &r.plan.errors {
                    ui.colored_label(theme::ERR, e);
                }
                if !r.plan.errors.is_empty() {
                    ui.label(muted("Puedes importarlo igualmente y arreglarlo desde Diagnóstico."));
                }
                for l in &r.plan.losses {
                    ui.colored_label(theme::WARN, l);
                }
            });
        } else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Leyendo el archivo…");
            });
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let label = if update { "Actualizar" } else { "Importar" };
            let ok = i.ready.as_ref().is_some_and(|r| r.plan.command.is_some());
            go = ui.add_enabled(ok, egui::Button::new(RichText::new(label).strong())).clicked();
            close = ui.button("Cancelar").clicked();
        });
    });
    if again {
        app.prepare_import();
    }
    if go {
        app.finish_import();
    }
    if close {
        app.sinputs.importing = None;
    }
}

/// Measured cost of a model and its variants, side by side.
fn compare_window(app: &mut App, ctx: &egui::Context) {
    let Some(id) = app.sinputs.compare.clone() else {
        return;
    };
    let Some(sp) = app.sp().filter(|s| s.s.doc.contains(&id)) else {
        app.sinputs.compare = None;
        return;
    };
    let doc = sp.s.doc.clone();
    let main = comp::main_of(&doc, &id).unwrap_or(id);
    let list: Vec<NodeId> = std::iter::once(main.clone()).chain(comp::instances(&doc, &main)).collect();
    let mut thumbs = Vec::new();
    for v in &list {
        let cached = sp.thumbs.get(v).filter(|t| t.0 == doc.revision).map(|t| t.1.clone());
        thumbs.push(cached.or_else(|| app.with_ctx(|c| render::thumbnail(&doc, c, std::slice::from_ref(v), 130)).map(|i| crate::gcanvas::texture(ctx, "variant", &i))));
    }
    let mut open = true;
    egui::Window::new("Comparar variantes").open(&mut open).resizable(false).min_width(300.0).default_width(160.0 * list.len() as f32).default_pos(ctx.content_rect().center() - Vec2::new(220.0, 160.0)).show(ctx, |ui| {
        ui.horizontal_top(|ui| {
            for (v, t) in list.iter().zip(&thumbs) {
                let p = scene::profile(&doc, v);
                let s = app.with_ctx(|c| scene::stats(&doc, c, v, p));
                ui.vertical(|ui| {
                    ui.set_width(150.0);
                    if let Some(t) = t {
                        ui.add(egui::Image::new(t).fit_to_exact_size(Vec2::splat(130.0)));
                    }
                    ui.label(RichText::new(&doc.nodes[v].name).strong());
                    ui.label(muted(format!("Perfil {}", crate::gpanel::item_label(p.name))));
                    ui.label(format!("{} triángulos", s.triangles));
                    ui.label(format!("Textura de {} px", s.max_side));
                    ui.label(format!("{} de memoria", mb(s.memory())));
                    ui.label(format!("{} piezas, {} mallas", s.parts, s.meshes));
                });
            }
        });
        if list.len() == 1 {
            ui.label("Este modelo aún no tiene variantes. Crea una con Variante, en la cinta.");
        }
        ui.label(muted("Medido en las mallas y texturas que se envían. El rendimiento del juego se mide en Studio."));
    });
    if let Some(sp) = app.sp_mut() {
        for (v, t) in list.into_iter().zip(thumbs) {
            if let Some(t) = t {
                sp.thumbs.insert(v, (doc.revision, t));
            }
        }
    }
    if !open {
        app.sinputs.compare = None;
    }
}

/// Extrusion of the selected layers, in the ribbon of graphics.
pub fn extrude_button(app: &mut App, ui: &mut Ui) {
    let on = app.g().is_some_and(|g| g.sel.iter().any(|l| link::can_extrude(&g.s.doc, l)));
    let r = ribbon_button(ui, "extrude", "A 3D", on, false, "Dar volumen a las formas seleccionadas. El volumen sigue al vector");
    if on {
        egui::Popup::menu(&r).show(|ui| {
            if ui.button("Nueva escena").clicked() {
                app.extrude_selection(None);
            }
            let list: Vec<(DocumentId, String)> = app.scenes.iter().map(|s| (s.id().clone(), s.s.doc.name.clone())).collect();
            for (id, name) in list {
                if ui.button(format!("En {name}")).clicked() {
                    app.extrude_selection(Some(id));
                }
            }
        });
    }
}

/// Move tool of the ribbon's home tab.
pub fn tools(app: &mut App, ui: &mut Ui) {
    let Some(sp) = app.sp_mut() else { return };
    group(ui, "Herramientas", |ui| {
        for (t, i, l, k) in TOOLS {
            if ribbon_button(ui, i, l, true, sp.tool == t, &format!("{l} ({k})")).clicked() {
                sp.tool = t;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_drop_into_models_and_sockets_into_parts() {
        let mut d = Document::new_scene(creativity_core::ProjectId::new(), "e");
        let mut add = |class: &str, parent: Option<&NodeId>| {
            let n = Node::new(class, class);
            let id = n.id.clone();
            d.insert(n, parent.cloned(), None).unwrap();
            id
        };
        let m = add("Model", None);
        let a = add("Part", Some(&m));
        let b = add("Part", None);
        let s = add("Attachment", Some(&a));
        let cam = add("Render", None);
        assert_eq!(drop_place(&d, &b, &m), Some((Some(m.clone()), None)));
        // Next to a part, never inside it.
        assert_eq!(drop_place(&d, &b, &a), Some((Some(m.clone()), Some(1))));
        assert_eq!(drop_place(&d, &s, &b), Some((Some(b.clone()), None)));
        assert!(drop_place(&d, &m, &a).is_none());
        assert!(drop_place(&d, &cam, &m).is_some_and(|p| p.0.is_none()));
        for class in creativity_graphics::spatial::CLASSES {
            assert!(class.props().all(|p| !p.label.is_empty()));
        }
    }
}
