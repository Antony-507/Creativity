//! Panels of graphic documents: document tabs, ribbon tab, layers,
//! properties, outputs and states.

use crate::app::App;
use crate::gcanvas::{Tool, TOOLS};
use crate::graphic::{uses, Inputs};
use crate::ribbon::{group, small_button};
use crate::theme::{self, icon_button, ribbon_button};
use creativity_commands::Command;
use creativity_core::{Color3, DocumentId, NodeId, Value};
use creativity_document::{Document, Node};
use creativity_graphics::{derive, geom, ops, presets, schema};
use egui::{Color32, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo};

const ROW: f32 = 22.0;
/// States most interfaces need (plan §6.3).
const STATES: [&str; 5] = ["Encima", "Pulsado", "Seleccionado", "Bloqueado", "Daño"];

/// Tabs of the interface and the open graphics and scenes.
pub fn tabs(app: &mut App, ui: &mut Ui) {
    let open: Vec<(Option<DocumentId>, String, bool)> = std::iter::once((None, app.doc().map(|d| d.name.clone()).unwrap_or_default(), false))
        .chain(app.graphics.iter().filter(|g| g.open).map(|g| (Some(g.id().clone()), g.s.doc.name.clone(), g.s.dirty())))
        .chain(app.scenes.iter().filter(|g| g.open).map(|g| (Some(g.id().clone()), g.s.doc.name.clone(), g.s.dirty())))
        .chain(app.videos.iter().filter(|v| v.open).map(|v| (Some(v.id().clone()), v.s.doc.name.clone(), v.s.dirty())))
        .chain(app.anims.iter().filter(|a| a.open).map(|a| (Some(a.id().clone()), a.s.doc.name.clone(), a.s.dirty())))
        .collect();
    if open.len() < 2 {
        return;
    }
    egui::Frame::new().fill(theme::BAR).show(ui, |ui| {
        egui::ScrollArea::horizontal().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                for (id, name, dirty) in open {
                    let on = app.active == id;
                    let g = ui.painter().layout_no_wrap(if dirty { format!("{name} •") } else { name.clone() }, egui::FontId::proportional(12.5), if on { Color32::WHITE } else { theme::MUTED });
                    let extra = if id.is_some() { 52.0 } else { 34.0 };
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + extra, 26.0), Sense::click());
                    resp.widget_info(|| WidgetInfo::selected(egui::Role::Tab, true, on, format!("Documento {name}")));
                    ui.painter().rect_filled(
                        r,
                        0.0,
                        if on {
                            theme::HEADER
                        } else if resp.hovered() {
                            theme::HOVER
                        } else {
                            theme::BAR
                        },
                    );
                    if on {
                        ui.painter().hline(r.x_range(), r.top() + 1.0, Stroke::new(2.0, theme::ACCENT));
                    }
                    let icon = match &id {
                        Some(i) if app.scenes.iter().any(|s| s.id() == i) => "Scene",
                        Some(i) if app.anims.iter().any(|a| a.id() == i) => "Clip",
                        Some(i) if app.videos.iter().any(|v| v.id() == i) => "film",
                        Some(_) => "Artboard",
                        None => "ScreenGui",
                    };
                    theme::icon(ui.painter(), Rect::from_center_size(r.left_center() + Vec2::new(15.0, 0.0), Vec2::splat(14.0)), icon, theme::icon_color(icon));
                    ui.painter().galley(egui::pos2(r.left() + 27.0, r.center().y - g.size().y / 2.0), g, theme::TEXT);
                    let mut close = false;
                    if id.is_some() {
                        let x = Rect::from_center_size(r.right_center() - Vec2::new(12.0, 0.0), Vec2::splat(16.0));
                        let c = ui.interact(x, resp.id.with("close"), Sense::click()).on_hover_text("Cerrar pestaña");
                        c.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, format!("Cerrar {name}")));
                        if c.hovered() {
                            ui.painter().rect_filled(x, 2.0, theme::LINE);
                        }
                        theme::icon(ui.painter(), x.shrink(3.0), "x", theme::MUTED);
                        close = c.clicked() || resp.middle_clicked();
                    }
                    if close {
                        app.close_graphic(&id.unwrap());
                    } else if resp.clicked() {
                        app.show_graphic(id);
                    }
                }
            });
        });
    });
}

/// Strip above the canvas.
pub fn toolbar(app: &mut App, ui: &mut Ui) {
    egui::Frame::new().fill(theme::HEADER).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            let mut pick = None;
            if let Some(g) = app.g() {
                for (t, i, l, k) in TOOLS {
                    let on = g.tool == *t;
                    let r = icon_button(ui, i, &format!("{l} ({})", k.name()), true);
                    if on {
                        ui.painter().rect_stroke(r.rect, 3.0, Stroke::new(1.0, theme::ACCENT), StrokeKind::Inside);
                    }
                    if r.clicked() {
                        pick = Some(*t);
                    }
                }
            }
            if let Some(t) = pick {
                app.set_tool(t);
            }
            ui.separator();
            let tool = app.g().map(|g| g.tool);
            if matches!(tool, Some(Tool::Brush | Tool::Eraser)) {
                ui.add(egui::DragValue::new(&mut app.brush.size).range(1.0..=1000.0).prefix("Grosor ").suffix(" px"));
                percent(ui, "Dureza", &mut app.brush.hardness);
                percent(ui, "Transparencia", &mut app.brush.transparency);
            }
            if app.g().is_some_and(|g| g.area.is_some()) {
                if ui.button("Rellenar área").clicked() {
                    app.g_area(false);
                }
                if ui.button("Borrar área").clicked() {
                    app.g_area(true);
                }
                if ui.button("Quitar área").clicked() {
                    if let Some(g) = app.g_mut() {
                        g.area = None;
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, "fit", "Encajar (F)", true).clicked() {
                    app.fit();
                }
                crate::ribbon::snap_combo(app, ui);
                state_combo(app, ui);
            });
        });
    });
}

fn percent(ui: &mut Ui, label: &str, v: &mut f64) {
    ui.add(
        egui::DragValue::new(v)
            .range(0.0..=1.0)
            .speed(0.01)
            .prefix(format!("{label} "))
            .custom_formatter(|x, _| format!("{:.0} %", x * 100.0))
            .custom_parser(|s| s.trim().trim_end_matches('%').trim().parse::<f64>().ok().map(|x| x / 100.0)),
    );
}

fn state_combo(app: &mut App, ui: &mut Ui) {
    let Some(g) = app.g_mut() else { return };
    let names: Vec<String> = g.s.doc.design.scenarios.iter().map(|s| s.name.clone()).collect();
    if names.is_empty() {
        return;
    }
    egui::ComboBox::from_id_salt("g-state").width(120.0).selected_text(g.state.as_deref().unwrap_or("Normal")).show_ui(ui, |ui| {
        ui.selectable_value(&mut g.state, None, "Normal");
        for n in names {
            ui.selectable_value(&mut g.state, Some(n.clone()), n);
        }
    });
}

pub fn ribbon(app: &mut App, ui: &mut Ui, has: bool) {
    group(ui, "Documento", |ui| {
        let r = ribbon_button(ui, "new", "Nuevo", has, false, "Nuevo gráfico a partir de una plantilla");
        if has {
            egui::Popup::menu(&r).show(|ui| {
                for p in presets::PRESETS {
                    if ui.button(p.name).on_hover_text(p.summary).clicked() {
                        app.new_graphic(p.id);
                    }
                }
            });
        }
        if ribbon_button(ui, "import", "SVG", has, false, "Importar un SVG o un EPS como capas editables").clicked() {
            app.import_svg_dialog();
        }
    });
    let on = app.g().is_some();
    if !on {
        ui.label(RichText::new("Crea o abre un gráfico para ver sus herramientas.").color(theme::MUTED));
        return;
    }
    let n = app.g().map_or(0, |g| g.sel.len());
    group(ui, "Insertar", |ui| {
        for (c, l) in [("Artboard", "Mesa"), ("Text", "Texto"), ("Adjust", "Ajuste")] {
            if ribbon_button(ui, c, l, true, false, &format!("Insertar {}", schema::class(c).map_or(c, |c| c.label).to_lowercase())).clicked() {
                app.g_insert(c);
            }
        }
        if ribbon_button(ui, "Image", "Imagen", true, false, "Importar PNG o JPEG como capa").clicked() {
            app.g_import_image();
        }
        ui.vertical(|ui| {
            ui.add_space(8.0);
            let mut rgb = [app.brush.color.r, app.brush.color.g, app.brush.color.b];
            if ui.color_edit_button_rgb(&mut rgb).on_hover_text("Color de las capas nuevas y del pincel").changed() {
                app.brush.color = Color3 { r: rgb[0], g: rgb[1], b: rgb[2] };
            }
            ui.label(RichText::new("Color").small());
        });
    });
    group(ui, "Organizar", |ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                if small_button(ui, "Group", "Agrupar", n > 0, "Agrupar (Ctrl+G)").clicked() {
                    app.g_group();
                }
                if small_button(ui, "ungroup", "Desagrupar", n == 1, "Desagrupar (Ctrl+Mayús+G)").clicked() {
                    app.g_ungroup();
                }
            });
            ui.horizontal(|ui| {
                if small_button(ui, "up", "Subir", n > 0, "Subir una posición (Ctrl+])").clicked() {
                    app.g_order(true);
                }
                if small_button(ui, "down", "Bajar", n > 0, "Bajar una posición (Ctrl+[)").clicked() {
                    app.g_order(false);
                }
                if small_button(ui, "mask", "Máscara", n == 1, "La capa recorta a las que tiene encima en su grupo").clicked() {
                    app.g_mask();
                }
            });
        });
    });
    group(ui, "Alinear", |ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                for (e, l) in &ops::ALIGNS[..3] {
                    if icon_button(ui, &format!("align-{e}"), &format!("Alinear: {}", l.to_lowercase()), n > 0).clicked() {
                        app.g_align(e);
                    }
                }
                if icon_button(ui, "spread-h", "Repartir en horizontal", n > 2).clicked() {
                    app.g_distribute(false);
                }
            });
            ui.horizontal(|ui| {
                for (e, l) in &ops::ALIGNS[3..] {
                    if icon_button(ui, &format!("align-{e}"), &format!("Alinear: {}", l.to_lowercase()), n > 0).clicked() {
                        app.g_align(e);
                    }
                }
                if icon_button(ui, "spread-v", "Repartir en vertical", n > 2).clicked() {
                    app.g_distribute(true);
                }
            });
        });
    });
    group(ui, "Forma", |ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                for (op, i, l) in [("Union", "union", "Unir"), ("Subtract", "subtract", "Restar las de encima"), ("Intersect", "intersect", "Dejar lo común"), ("Exclude", "exclude", "Quitar lo común")] {
                    if icon_button(ui, i, l, n > 1).clicked() {
                        app.g_boolean(op);
                    }
                }
            });
            ui.horizontal(|ui| {
                if small_button(ui, "Path", "Trazado", n == 1, "Convertir en trazado editable").clicked() {
                    app.g_to_path();
                }
                if small_button(ui, "curve", "En curva", n == 2, "El texto sigue el contorno de la forma").clicked() {
                    app.g_text_on_curve();
                }
            });
            ui.horizontal(|ui| {
                if small_button(ui, "Path", "Contornear", n == 1, "El trazo pasa a ser una forma rellena").clicked() {
                    app.g_outline_stroke();
                }
                ui.add_enabled_ui(n == 1, |ui| {
                    ui.menu_button("Desplazar", |ui| offset_menu(app, ui)).response.on_hover_text("Una copia de la forma más grande o más pequeña");
                    ui.menu_button("Calcar", |ui| trace_menu(app, ui)).response.on_hover_text("La imagen elegida se convierte en formas vectoriales");
                    ui.menu_button("Pinceles", |ui| brush_menu(app, ui)).response.on_hover_text("El trazo de la forma se dibuja con un pincel artístico");
                });
            });
        });
    });
    group(ui, "Volumen", |ui| crate::spanel::extrude_button(app, ui));
    group(ui, "Salidas", |ui| {
        if ribbon_button(ui, "Output", "Salida", true, false, "Añadir una salida a la mesa, en el estado mostrado").clicked() {
            app.g_insert("Output");
            app.show_graphics_panel();
        }
        if ribbon_button(ui, "Atlas", "Atlas", true, false, "Reunir las mesas en una sola imagen").clicked() {
            app.g_insert("Atlas");
            app.show_graphics_panel();
        }
        if ribbon_button(ui, "slice", "9 segmentos", true, false, "Poner o quitar las guías de nueve segmentos de la mesa").clicked() {
            app.g_slice();
        }
        if ribbon_button(ui, "export", "Exportar todo", true, false, "Todas las salidas y atlas a exports/").clicked() {
            app.export_graphic();
        }
    });
}

/// Layer tree, topmost first.
pub fn layers(app: &mut App, ui: &mut Ui) {
    theme::filter_field(ui, &mut app.explorer_filter, "Filtrar por nombre o clase");
    let Some(g) = app.g() else { return };
    let doc = g.s.doc.clone();
    let keep = crate::explorer::filtered(&doc, &app.explorer_filter);
    let warn: std::collections::HashMap<NodeId, String> = schema::check(&doc).into_iter().collect();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for id in &doc.roots {
            row(app, ui, &doc, id, 0, &keep, &warn);
        }
    });
}

fn row(app: &mut App, ui: &mut Ui, doc: &Document, id: &NodeId, depth: usize, keep: &Option<std::collections::HashSet<NodeId>>, warn: &std::collections::HashMap<NodeId, String>) {
    if keep.as_ref().is_some_and(|k| !k.contains(id)) {
        return;
    }
    let Some(n) = doc.get(id) else { return };
    // Strokes are the paint layer's own content.
    let kids: Vec<&NodeId> = if n.class == "Paint" { Vec::new() } else { n.children.iter().collect() };
    let Some(g) = app.g() else { return };
    let (open, selected) = (keep.is_some() || !g.collapsed.contains(id), g.sel.contains(id));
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
    if !kids.is_empty() {
        let arrow = at(0.0, 16.0);
        theme::icon(ui.painter(), arrow.shrink(2.0), if open { "down" } else { "right" }, theme::MUTED);
        if ui.interact(arrow, resp.id.with("arrow"), Sense::click()).clicked() {
            if let Some(g) = app.g_mut() {
                if !g.collapsed.remove(id) {
                    g.collapsed.insert(id.clone());
                }
            }
        }
    }
    let layer = schema::is_layer(&n.class);
    let hidden = n.meta.editor_hidden || (layer && !schema::flag(n, "Visible"));
    theme::icon(ui.painter(), at(16.0, 15.0), &n.class, if hidden { Color32::from_gray(110) } else { theme::icon_color(&n.class) });
    let label = Rect::from_min_max(egui::pos2(x + 28.0, r.top()), r.right_bottom() - Vec2::new(44.0, 0.0));
    if app.renaming.as_ref().is_some_and(|(i, _)| i == id) {
        let (_, text) = app.renaming.as_mut().unwrap();
        let e = ui.put(label.shrink2(Vec2::new(0.0, 1.0)), egui::TextEdit::singleline(text));
        if !e.has_focus() && !e.lost_focus() {
            e.request_focus();
        }
        if e.lost_focus() {
            let (_, text) = app.renaming.take().unwrap();
            if !ui.input(|i| i.key_pressed(egui::Key::Escape)) && !text.trim().is_empty() && text != n.name {
                app.g_exec(Command::Rename { id: id.clone(), name: text });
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
    // Eye and lock.
    let mut slot = r.right() - 14.0;
    if layer {
        let eye = Rect::from_center_size(egui::pos2(slot, r.center().y), Vec2::splat(16.0));
        let e = ui.interact(eye, resp.id.with("eye"), Sense::click()).on_hover_text(if hidden { "Mostrar" } else { "Ocultar" });
        e.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, format!("Visibilidad de {}", n.name)));
        if hidden || resp.hovered() || e.hovered() {
            theme::icon(ui.painter(), eye.shrink(2.0), if hidden { "hidden" } else { "eye" }, theme::MUTED);
        }
        if e.clicked() {
            app.g_exec(ops::set(id, "Visible", Value::Bool(!schema::flag(n, "Visible"))));
        }
        slot -= 18.0;
        if n.meta.locked {
            theme::icon(ui.painter(), Rect::from_center_size(egui::pos2(slot, r.center().y), Vec2::splat(12.0)), "lock", theme::MUTED);
            slot -= 18.0;
        }
        if schema::flag(n, "Mask") {
            theme::icon(ui.painter(), Rect::from_center_size(egui::pos2(slot, r.center().y), Vec2::splat(12.0)), "mask", theme::ACCENT);
            slot -= 18.0;
        }
    }
    if let Some(w) = warn.get(id) {
        let b = Rect::from_center_size(egui::pos2(slot, r.center().y), Vec2::splat(13.0));
        theme::icon(ui.painter(), b, "warn", theme::WARN);
        ui.interact(b, resp.id.with("warn"), Sense::hover()).on_hover_text(w);
    }

    if resp.clicked() || (resp.secondary_clicked() && !selected) {
        let add = ui.input(|i| i.modifiers.command || i.modifiers.shift);
        if let Some(g) = app.g_mut() {
            if !add {
                g.sel = vec![id.clone()];
            } else if selected {
                g.sel.retain(|s| s != id);
            } else {
                g.sel.push(id.clone());
            }
        }
    }
    if resp.double_clicked() {
        app.renaming = Some((id.clone(), n.name.clone()));
    }
    resp.dnd_set_drag_payload(id.clone());
    if let Some(src) = resp.dnd_hover_payload::<NodeId>() {
        if let Some((parent, _)) = drop_place(doc, &src, id) {
            if parent.as_ref() == Some(id) {
                ui.painter().rect_stroke(r, 0.0, Stroke::new(1.5, theme::ACCENT), StrokeKind::Inside);
            } else {
                ui.painter().hline(r.x_range(), r.top(), Stroke::new(2.0, theme::ACCENT));
            }
        }
    }
    if let Some(src) = resp.dnd_release_payload::<NodeId>() {
        if let Some((parent, index)) = drop_place(doc, &src, id) {
            app.g_exec(Command::Reparent { id: (*src).clone(), parent, index });
        }
    }
    resp.context_menu(|ui| menu_with_advanced(app, ui));

    if open {
        // Outputs read better under the layers.
        let (outs, lay): (Vec<&NodeId>, Vec<&NodeId>) = kids.into_iter().partition(|c| matches!(doc.nodes[*c].class.as_str(), "Output" | "AtlasItem"));
        for c in lay.into_iter().rev().chain(outs) {
            row(app, ui, doc, c, depth + 1, keep, warn);
        }
    }
}

/// Where a dragged layer lands: inside a container, or just above a layer.
fn drop_place(doc: &Document, src: &NodeId, over: &NodeId) -> Option<(Option<NodeId>, Option<usize>)> {
    let (s, o) = (doc.get(src)?, doc.get(over)?);
    if src == over || doc.is_ancestor(src, over) {
        return None;
    }
    if schema::can_hold(Some(&o.class), &s.class) && o.class != "Boolean" {
        return Some((Some(over.clone()), None));
    }
    let class = o.parent.as_ref().and_then(|p| doc.get(p)).map(|p| p.class.as_str());
    if !schema::can_hold(class, &s.class) {
        return None;
    }
    let sib = doc.children_of(o.parent.as_ref());
    let at = sib.iter().position(|c| c == over)?;
    // Taking the layer out first shifts the ones after it.
    let before = sib.iter().position(|c| c == src).is_some_and(|i| i < at);
    Some((o.parent.clone(), Some(if before { at } else { at + 1 })))
}

/// Layer actions, for the tree and the canvas.
pub fn menu_with_advanced(app: &mut App, ui: &mut Ui) {
    menu(app, ui);
    let n = app.g().and_then(|g| g.sel.first().and_then(|s| g.s.doc.get(s)).cloned());
    crate::settings::advanced_node(app, ui, n.as_ref(), false);
}

pub fn menu(app: &mut App, ui: &mut Ui) {
    let Some(g) = app.g() else { return };
    let Some(n) = g.sel.first().and_then(|s| g.s.doc.get(s)).cloned() else {
        for (c, l) in [("Artboard", "Nueva mesa de trabajo"), ("Text", "Insertar texto")] {
            if ui.button(l).clicked() {
                app.g_insert(c);
                ui.close();
            }
        }
        return;
    };
    let many = g.sel.len();
    let mut item = |ui: &mut Ui, on: bool, label: &str, f: &mut dyn FnMut(&mut App)| {
        if ui.add_enabled(on, egui::Button::new(label)).clicked() {
            f(app);
            ui.close();
        }
    };
    item(ui, true, "Duplicar  (Ctrl+D)", &mut |a| a.g_duplicate());
    item(ui, true, "Eliminar  (Supr)", &mut |a| a.g_delete());
    item(ui, true, "Cambiar nombre  (F2)", &mut |a| a.renaming = Some((n.id.clone(), n.name.clone())));
    if schema::is_layer(&n.class) {
        ui.separator();
        item(ui, true, "Agrupar  (Ctrl+G)", &mut |a| a.g_group());
        item(ui, many == 1 && n.class == "Group", "Desagrupar", &mut |a| a.g_ungroup());
        item(ui, true, "Subir", &mut |a| a.g_order(true));
        item(ui, true, "Bajar", &mut |a| a.g_order(false));
        item(ui, many == 1, if schema::flag(&n, "Mask") { "Dejar de ser máscara" } else { "Usar como máscara" }, &mut |a| a.g_mask());
        item(ui, many == 1 && schema::is_shape(&n.class) && n.class != "Path", "Convertir en trazado", &mut |a| a.g_to_path());
        if many == 1 && schema::is_shape(&n.class) {
            item(ui, schema::num(&n, "Thickness") > 0.0, "Contornear trazo", &mut |a| a.g_outline_stroke());
            ui.menu_button("Desplazar trazado", |ui| {
                for (l, d) in OFFSETS {
                    item(ui, true, l, &mut |a| a.g_offset(d));
                }
            });
            ui.menu_button("Pincel artístico", |ui| {
                for b in creativity_graphics::brush::library() {
                    item(ui, true, b.name, &mut |a| a.g_brush(b.id));
                }
            });
        }
        if many == 1 && n.class == "Image" {
            ui.menu_button("Calcar imagen", |ui| {
                for (l, k) in TRACES {
                    item(ui, true, l, &mut |a| a.g_trace(k));
                }
            });
        }
        ui.separator();
        let mut meta = n.meta.clone();
        meta.locked = !meta.locked;
        item(ui, true, if n.meta.locked { "Desbloquear" } else { "Bloquear en el lienzo" }, &mut |a| a.g_exec(Command::SetMeta { id: n.id.clone(), meta: meta.clone() }));
    }
    match n.class.as_str() {
        "Artboard" => {
            ui.separator();
            item(ui, true, "Añadir salida", &mut |a| a.g_insert("Output"));
            item(ui, true, "Poner o quitar nueve segmentos", &mut |a| a.g_slice());
        }
        "Atlas" => {
            ui.separator();
            item(ui, true, "Añadir una mesa al atlas", &mut |a| a.g_insert("AtlasItem"));
        }
        _ => {}
    }
}

/// Spanish names of enum items.
pub fn item_label(i: &str) -> &str {
    match i {
        "None" => "Ninguno",
        "Constant" => "Escalonada",
        "Cubic" => "Cúbica",
        "Elastic" => "Elástica",
        "Bounce" => "Rebote",
        "Bezier" => "Bézier",
        "In" => "Al salir",
        "Out" => "Al llegar",
        "InOut" => "Al salir y al llegar",
        "Override" => "Reemplaza",
        "Additive" => "Se suma",
        "Aim" => "Apuntar",
        "Limit" => "Limitar",
        "Vfx" => "Partículas",
        "Sound" => "Sonido",
        "Light" => "Luz",
        "Focus" => "Foco",
        "InPlace" => "En el sitio",
        "Controlled" => "Controlado por el clip",
        "Movil" => "Móvil",
        "Estandar" => "Estándar",
        "Block" => "Bloque",
        "Ball" => "Esfera",
        "Cylinder" => "Cilindro",
        "Wedge" => "Cuña",
        "Box" => "Caja",
        "Hull" => "Casco convexo",
        "Default" => "Normal",
        "PreciseConvexDecomposition" => "Precisa",
        "Automatic" => "Automático",
        "Performance" => "Rendimiento",
        "Precise" => "Exacto",
        "Transparency" => "Transparencia",
        "Solid" => "Liso",
        "Linear" => "Degradado lineal",
        "Gaussian" => "Normal",
        "Motion" => "De movimiento",
        "Zoom" => "De acercamiento",
        "Spin" => "De giro",
        "Twirl" => "Remolino",
        "Bulge" => "Abombado",
        "Ripple" => "Ondas circulares",
        "Wave" => "Ondas",
        "All" => "Todo",
        "Radial" => "Degradado radial",
        "Multiply" => "Multiplicar",
        "Screen" => "Trama",
        "Overlay" => "Superponer",
        "Darken" => "Oscurecer",
        "Lighten" => "Aclarar",
        "ColorDodge" => "Sobreexponer",
        "ColorBurn" => "Subexponer",
        "HardLight" => "Luz fuerte",
        "SoftLight" => "Luz suave",
        "Difference" => "Diferencia",
        "Add" => "Sumar",
        "Union" => "Unir",
        "Subtract" => "Restar",
        "Intersect" => "Intersecar",
        "Exclude" => "Excluir",
        "Contain" => "Entera",
        "Cover" => "Llenar",
        "Stretch" => "Estirar",
        "Edit" => "De montaje",
        "Game" => "Del juego",
        "Png" => "PNG",
        "Jpeg" => "JPEG",
        "Svg" => "SVG",
        "Eps" => "EPS",
        "Left" => "Izquierda",
        "Center" => "Centro",
        "Right" => "Derecha",
        "Round" => "Redondas",
        "Miter" => "En punta",
        "Bevel" => "Biseladas",
        "SegoeUI" => "Segoe UI",
        "SegoeUIBold" => "Segoe UI negrita",
        "ArialBlack" => "Arial Black",
        "ArialBold" => "Arial negrita",
        "TrebuchetBold" => "Trebuchet negrita",
        "VerdanaBold" => "Verdana negrita",
        "GeorgiaBold" => "Georgia negrita",
        "ComicSansBold" => "Comic Sans negrita",
        "ConsolasBold" => "Consolas negrita",
        i => i,
    }
}

pub fn properties(app: &mut App, ui: &mut Ui) {
    let tokens = app.tokens();
    let Some(g) = app.g() else { return };
    let title = match &g.sel[..] {
        [one] => g.s.doc.get(one).map_or("Propiedades".into(), |n| format!("Propiedades: {} \"{}\"", schema::class(&n.class).map_or("", |c| c.label), n.name)),
        [] => "Propiedades".into(),
        many => format!("Propiedades: {} capas", many.len()),
    };
    let (doc, sel, state) = (g.view(&tokens), g.sel.clone(), g.state.clone());
    let raw = g.s.doc.clone();
    if theme::panel_header(ui, &title) {
        app.show.properties = false;
    }
    let Some(node) = sel.first().and_then(|s| doc.get(s)).cloned() else {
        egui::Frame::new().inner_margin(8).show(ui, |ui| ui.label("Selecciona una capa en el lienzo o en Capas."));
        // The panel would shrink to its text and stay small.
        ui.take_available_space();
        return;
    };
    let Some(class) = schema::class(&node.class) else {
        return;
    };
    theme::filter_field(ui, &mut app.prop_filter, "Filtrar propiedades");
    let q = app.prop_filter.trim().to_lowercase();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
            if sel.len() == 1 {
                let mut name = raw.nodes[&node.id].name.clone();
                ui.horizontal(|ui| {
                    ui.label("Nombre");
                    let r = ui.text_edit_singleline(&mut name);
                    if r.changed() && !name.is_empty() {
                        app.g_exec_coalesced(Command::Rename { id: node.id.clone(), name }, Some(&format!("rename:{}", node.id)));
                    }
                });
            }
            if let Some(s) = &state {
                ui.colored_label(theme::WARN, format!("Editando el estado «{s}»"));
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
                egui::CollapsingHeader::new(RichText::new(gr).font(theme::bold(12.5))).id_salt(("g", gr)).default_open(!matches!(gr, "Efectos" | "Revelado" | "Curva" | "Color por tonos" | "LUT")).show_unindented(ui, |ui| {
                    for p in props {
                        property(app, ui, &doc, &raw, &sel, &node, p, &tokens, state.as_deref());
                    }
                });
            }
            if node.class == "Text" && !schema::get(&node, "Curve").is_empty() && ui.button("Quitar la curva").clicked() {
                app.g_exec(ops::set_all(&raw, std::slice::from_ref(&node.id), "Curve", None));
            }
            if node.class == "Paint" {
                ui.label(RichText::new(format!("{} trazos", node.children.len())).color(theme::MUTED));
            }
            if matches!(node.class.as_str(), "Image" | "Adjust") {
                ui.horizontal(|ui| {
                    if node.class == "Image" && ui.button("Niveles automáticos").on_hover_text("Estira los tonos de la foto a toda la gama").clicked() {
                        app.g_auto_levels();
                    }
                    if ui.button("Cargar LUT…").on_hover_text("Un aspecto de color de un archivo .cube").clicked() {
                        app.g_load_lut_dialog();
                    }
                    let lut = schema::get(&node, "Lut");
                    if !lut.is_empty() && ui.button("Quitar LUT").on_hover_text(lut.as_str()).clicked() {
                        app.g_clear_lut();
                    }
                    let developed = schema::DEVELOP.iter().any(|k| node.get(k).is_some());
                    if ui.add_enabled(developed, egui::Button::new("Restablecer revelado")).clicked() {
                        app.g_reset_develop();
                    }
                });
            }
            if node.class == "Adjust" {
                ui.label(RichText::new("Con el ajuste seleccionado, el pincel pinta dónde actúa; también puedes arrastrar capas dentro de él para que hagan de máscara.").small().color(theme::MUTED));
            }
            if node.class == "Image" {
                ui.label(RichText::new(node.meta.local_image.clone().unwrap_or_else(|| "Sin archivo".into())).small().color(theme::MUTED));
            }
        });
    });
    app.focus_text = false;
}

/// Edited on the canvas or meaningless with the current values.
fn hidden_prop(n: &Node, p: &str) -> bool {
    let fill = schema::get(n, "Fill");
    match p {
        "D" | "Natural" | "Clip" | "Curve" | "Lut" => true,
        "LutAmount" => schema::get(n, "Lut").is_empty(),
        "Color" if n.class != "Stroke" => fill == "None",
        "FillTransparency" => fill == "None",
        "Color2" | "FillTransparency2" => !matches!(fill.as_str(), "Linear" | "Radial"),
        "GradientAngle" => fill != "Linear",
        "StrokeColor" | "StrokeTransparency" | "Join" => schema::num(n, "Thickness") <= 0.0,
        "ShadowColor" | "ShadowOffset" | "ShadowBlur" => schema::num(n, "ShadowTransparency") >= 1.0,
        "BlurKind" => schema::num(n, "Blur") <= 0.0,
        "BlurAngle" => schema::num(n, "Blur") <= 0.0 || schema::get(n, "BlurKind") != "Motion",
        "GlowRadius" | "GlowThreshold" | "GlowColor" => schema::num(n, "Glow") <= 0.0,
        "DistortAmount" => schema::get(n, "Distort") == "None",
        "DistortSize" => !matches!(schema::get(n, "Distort").as_str(), "Ripple" | "Wave"),
        "EffectCenter" => !matches!(schema::get(n, "Distort").as_str(), "Twirl" | "Bulge" | "Ripple") && !(schema::num(n, "Blur") > 0.0 && matches!(schema::get(n, "BlurKind").as_str(), "Zoom" | "Spin")),
        "AreaFrom" | "AreaTo" => schema::get(n, "Area") == "All",
        "AreaInvert" => schema::get(n, "Area") == "All" && n.children.is_empty(),
        "AreaFeather" => schema::get(n, "Area") != "Radial",
        "Quality" => schema::get(n, "Format") != "Jpeg",
        "Align" => schema::get(n, "Curve").is_empty() && !schema::get(n, "Text").contains('\n'),
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn property(app: &mut App, ui: &mut Ui, doc: &Document, raw: &Document, sel: &[NodeId], node: &Node, p: &schema::Prop, tokens: &creativity_document::Design, state: Option<&str>) {
    let shown = schema::value(node, p.name).unwrap_or_else(|| p.value());
    let own = raw.nodes.get(&node.id).is_some_and(|n| n.get(p.name).is_some());
    let token = raw.nodes.get(&node.id).and_then(|n| n.meta.bindings.get(p.name)).cloned();
    let in_state = state.is_some_and(|s| raw.design.scenarios.iter().any(|x| x.name == s && x.overrides.iter().any(|o| o.node == node.id && o.property == p.name)));
    let mut new: Option<Option<Value>> = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let half = (ui.available_width() * 0.42).max(90.0);
        let color = match () {
            _ if in_state => theme::WARN,
            _ if token.is_some() => theme::icon_color("token"),
            _ if creativity_ui_editor::ops::overridden(doc, &node.id, p.name) => theme::ACCENT,
            _ if own => theme::TEXT,
            _ => theme::MUTED,
        };
        let (r, resp) = ui.allocate_exact_size(Vec2::new(half, 22.0), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, p.name));
        ui.painter().with_clip_rect(r).text(r.left_center(), egui::Align2::LEFT_CENTER, p.label, egui::FontId::proportional(12.5), color);
        let tip = match (&token, in_state) {
            (_, true) => format!("{}: valor propio de este estado", p.label),
            (Some(t), _) => format!("{} usa el token «{t}»", p.label),
            _ => p.label.to_string(),
        };
        resp.context_menu(|ui| {
            let fits: Vec<&String> = tokens.tokens.keys().filter(|t| tokens.resolve(t).is_some_and(|v| schema::check_property(&node.class, p.name, v).is_ok())).collect();
            ui.add_enabled_ui(!fits.is_empty(), |ui| {
                ui.menu_button("Usar token", |ui| {
                    for t in fits {
                        if ui.selectable_label(token.as_ref() == Some(t), t).clicked() {
                            app.g_op(|_, s| ops::bind(raw, tokens, &node.id, p.name, Some(t)).map(|c| (s.to_vec(), c)));
                            ui.close();
                        }
                    }
                });
            });
            if token.is_some() && ui.button("Dejar de usar el token").clicked() {
                app.g_op(|_, s| ops::bind(raw, tokens, &node.id, p.name, None).map(|c| (s.to_vec(), c)));
                ui.close();
            }
        });
        resp.on_hover_text(tip);
        if own || in_state {
            if icon_button(ui, "x", if in_state { "Quitar de este estado" } else { "Volver al valor por defecto" }, true).clicked() {
                new = Some(None);
            }
        } else {
            // The same room as the reset button, and the same automatic id, so the
            // field keeps its id (and the keyboard) when the button appears.
            ui.allocate_exact_size(egui::Vec2::splat(22.0), egui::Sense::hover());
        }
        let focus = p.name == "Text" && std::mem::take(&mut app.focus_text);
        ui.push_id(p.name, |ui| {
            let names = |ui: &mut Ui, cur: &str, none: &str, names: Vec<(String, String)>| {
                let mut out = None;
                let text = names.iter().find(|n| n.0 == cur).map(|n| n.1.clone()).unwrap_or_else(|| if cur.is_empty() { none.into() } else { format!("{cur} (no existe)") });
                // Room for the import button of files; long names are cut.
                let room = ui.available_width() - if p.name.ends_with("File") { 34.0 } else { 0.0 };
                ui.scope(|ui| {
                    ui.set_max_width(room.clamp(60.0, 170.0));
                    egui::ComboBox::from_id_salt(p.name).width(room.clamp(60.0, 130.0)).truncate().selected_text(text).show_ui(ui, |ui| {
                        if !none.is_empty() && ui.selectable_label(cur.is_empty(), none).clicked() {
                            out = Some(String::new());
                        }
                        for (v, l) in names {
                            if ui.selectable_label(cur == v, l).clicked() {
                                out = Some(v);
                            }
                        }
                    });
                });
                out
            };
            match (&shown, p.name) {
                (Value::Ref(cur), _) => {
                    // Cameras frame models; joints hold parts.
                    let fits = |n: &Node| {
                        if p.name == "Target" {
                            matches!(n.class.as_str(), "Model" | "Part" | "MeshPart")
                        } else {
                            matches!(n.class.as_str(), "Part" | "MeshPart")
                        }
                    };
                    let list: Vec<(String, String)> = doc.walk().iter().map(|i| &doc.nodes[i]).filter(|n| fits(n)).map(|n| (n.id.to_string(), n.name.clone())).collect();
                    new = names(ui, cur.as_str(), "Ninguno", list).map(|v| if v.is_empty() { None } else { Some(Value::Ref(NodeId::from_raw(v))) }).or(new.take());
                }
                (Value::Vector3(v), _) => {
                    let mut v = *v;
                    let mut ch = false;
                    let w = thirds(ui);
                    for (c, l) in [(&mut v.x, "X"), (&mut v.y, "Y"), (&mut v.z, "Z")] {
                        ch |= ui.add_sized(w, egui::DragValue::new(c).speed(0.05).max_decimals(3)).on_hover_text(l).changed();
                    }
                    if ch {
                        new = Some(Some(Value::Vector3(v)));
                    }
                }
                (Value::CFrame(c), _) => {
                    let (mut at, mut turn) = ([c.x, c.y, c.z], creativity_scene::xf::to_euler(*c));
                    let mut ch = false;
                    ui.vertical(|ui| {
                        for (v, suffix, speed) in [(&mut at, "", 0.05), (&mut turn, "°", 0.5)] {
                            ui.horizontal(|ui| {
                                let w = thirds(ui);
                                for (c, l) in v.iter_mut().zip(["X", "Y", "Z"]) {
                                    ch |= ui.add_sized(w, egui::DragValue::new(c).speed(speed).max_decimals(3).suffix(suffix)).on_hover_text(l).changed();
                                }
                            });
                        }
                    });
                    if ch && at.iter().chain(&turn).all(|v| v.is_finite()) {
                        new = Some(Some(Value::CFrame(creativity_scene::xf::from_euler(at, turn))));
                    }
                }
                (Value::String(cur), n) if n.ends_with("File") => {
                    let list: Vec<(String, String)> = app.library_images().into_iter().map(|a| (a.rel_path.clone(), a.name)).collect();
                    new = names(ui, cur, "Ninguna", list).map(|v| Some(Value::String(v))).or(new.take());
                    if ui.small_button("…").on_hover_text("Importar PNG o JPEG").clicked() {
                        if let Some(rel) = app.pick_image() {
                            new = Some(Some(Value::String(rel)));
                        }
                    }
                }
                (Value::String(cur), "State") => {
                    let list = raw.design.scenarios.iter().map(|s| (s.name.clone(), s.name.clone())).collect();
                    new = names(ui, cur, "Normal", list).map(|v| Some(Value::String(v))).or(new.take());
                }
                (Value::String(cur), "Artboard") => {
                    let list = doc.roots.iter().filter(|r| doc.nodes[*r].class == "Artboard").map(|r| (r.to_string(), doc.nodes[r].name.clone())).collect();
                    new = names(ui, cur, "", list).map(|v| Some(Value::String(v))).or(new.take());
                }
                (Value::Enum { r#enum, item }, _) => {
                    let list = p.items.map(|(_, i)| i).unwrap_or(&[]).iter().map(|i| (i.to_string(), if r#enum == "AnmEase" { crate::atime::ease_label(i) } else { item_label(i) }.to_string())).collect();
                    new = names(ui, item, "", list).map(|v| Some(Value::enum_item(r#enum, &v))).or(new.take());
                }
                (Value::String(cur), "Text") => {
                    let mut s = cur.clone();
                    let r = ui.add(egui::TextEdit::multiline(&mut s).desired_rows(1).desired_width(f32::INFINITY));
                    if focus {
                        r.request_focus();
                    }
                    if r.changed() {
                        new = Some(Some(Value::String(s)));
                    }
                }
                (Value::Number(v), _) => {
                    let mut v = *v;
                    let mut d = egui::DragValue::new(&mut v);
                    d = match p.range {
                        Some((lo, hi)) if hi - lo <= 2.0 => d.range(lo..=hi).speed(0.01).fixed_decimals(2),
                        Some((lo, hi)) => d.range(lo..=hi).speed(0.5),
                        None => d.speed(0.5),
                    };
                    if p.name.starts_with("Max") {
                        d = d.max_decimals(0).custom_formatter(|v, _| if v == 0.0 { "sin límite".into() } else { format!("{v:.0}") });
                    }
                    if ui.add(d).changed() {
                        new = Some(Some(Value::Number(v)));
                    }
                }
                (Value::Vector2(v), _) => {
                    let mut v = *v;
                    let speed = if matches!(p.name, "Scale" | "CropMin" | "CropMax") { 0.01 } else { 0.5 };
                    let a = ui.add(egui::DragValue::new(&mut v.x).speed(speed).prefix("x ")).changed();
                    let b = ui.add(egui::DragValue::new(&mut v.y).speed(speed).prefix("y ")).changed();
                    if a || b {
                        new = Some(Some(Value::Vector2(v)));
                    }
                }
                _ => {
                    if let Some(v) = crate::inspector::edit_value(ui, p.name, p.kind(), None, Some(&shown), false) {
                        new = Some(Some(v));
                    }
                }
            }
        });
    });
    if let Some(v) = new {
        // Sizes have to stay positive: they divide.
        let v = match (p.name, v) {
            ("Size", Some(Value::Vector3(s))) => Some(Value::Vector3(crate::scene::solid(s))),
            ("Size", Some(Value::Vector2(s))) => Some(Value::Vector2(creativity_core::Vector2 { x: s.x.max(1.0), y: s.y.max(1.0) })),
            (_, v) => v,
        };
        let key = v.is_some().then(|| format!("prop:{sel:?}:{}", p.name));
        let c = ops::set_all(raw, sel, p.name, v);
        if app.sp().is_some() {
            app.s_exec_coalesced(c, key.as_deref());
        } else if app.an().is_some() {
            app.a_exec_coalesced(c, key.as_deref());
        } else if app.vd().is_some() {
            app.v_exec_coalesced(c, key.as_deref());
        } else {
            app.g_exec_coalesced(c, key.as_deref());
        }
    }
}

/// Classes for the Toolbox while a graphic is shown.
pub const TOOLBOX: [(&str, &[(&str, &str)]); 2] = [
    ("Formas", &[("Rectangle", "Rectángulo"), ("Ellipse", "Elipse"), ("Polygon", "Polígono"), ("Text", "Texto")]),
    ("Mesa y salidas", &[("Artboard", "Mesa"), ("Adjust", "Ajuste"), ("Output", "Salida"), ("Atlas", "Atlas")]),
];

fn kb(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / 1048576.0)
    } else {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    }
}

/// Graphics of the project, their outputs, states and uses.
pub fn panel(app: &mut App, ui: &mut Ui) {
    let Some(o) = &app.open else { return };
    let (ui_doc, tokens, images) = (o.s.doc.clone(), o.s.doc.design.clone(), app.images.clone());
    let project = creativity_document::Project { root: o.s.project.root.clone(), manifest: o.s.project.manifest.clone() };
    ui.horizontal_wrapped(|ui| {
        ui.menu_button("Nuevo gráfico", |ui| {
            for p in presets::PRESETS {
                if ui.button(p.name).on_hover_text(p.summary).clicked() {
                    app.new_graphic(p.id);
                    ui.close();
                }
            }
        });
        if ui.button("Importar SVG o EPS…").clicked() {
            app.import_svg_dialog();
        }
    });
    let mut volumes = 0;
    let mut outdated: Vec<DocumentId> = Vec::new();
    let mut names = Vec::new();
    for g in &mut app.graphics {
        let info = g.info(&tokens, &project, &images).clone();
        let u = uses(&ui_doc, &g.s.doc, &info);
        if !u.outdated.is_empty() {
            outdated.push(g.id().clone());
            names.extend(u.outdated.iter().map(|n| ui_doc.nodes[n].name.clone()));
        }
    }
    let (meshes, images) = (app.meshes.clone(), app.images.clone());
    for sp in &mut app.scenes {
        volumes += sp.stale(&ui_doc, &app.graphics, &creativity_scene::scene::Ctx { project: Some(&project), images: &images, meshes: &meshes }).parts.len();
    }
    if volumes > 0 {
        ui.colored_label(theme::WARN, format!("{volumes} volúmenes 3D salen de vectores que cambiaron"));
        if ui.button("Actualizar volúmenes y usos").clicked() {
            app.update_all();
        }
    }
    if !outdated.is_empty() {
        let what = names.iter().take(8).cloned().collect::<Vec<_>>().join(", ");
        let more = if names.len() > 8 { format!(" y {} más", names.len() - 8) } else { String::new() };
        egui::Frame::new().fill(Color32::from_rgb(70, 54, 24)).corner_radius(3).inner_margin(6).show(ui, |ui| {
            ui.label(RichText::new(format!("Cambian {} imágenes: {what}{more}", names.len())).color(theme::WARN));
            ui.label(RichText::new("Se actualizan juntas y se puede deshacer.").small().color(theme::MUTED));
            if ui.button(format!("Actualizar usos ({})", names.len())).clicked() {
                app.update_uses(&outdated);
            }
        });
    }
    if !app.waiting.is_empty() {
        waiting(app, ui);
    }
    if app.graphics.is_empty() {
        ui.add_space(6.0);
        ui.label("Crea un gráfico para dibujar iconos, emblemas o fondos y usarlos en la interfaz. Al cambiarlo se actualizan todas las imágenes que lo muestran.");
    }
    let target = app.selected.clone().filter(|s| app.active.is_none() && ui_doc.get(s).is_some_and(|n| n.class.starts_with("Image")));
    let ids: Vec<DocumentId> = app.graphics.iter().map(|g| g.id().clone()).collect();
    for id in ids {
        ui.add_space(4.0);
        ui.separator();
        one(app, ui, &id, &ui_doc, &tokens, &project, target.as_ref());
    }
    compare(app, ui.ctx());
}

/// Size of each of three fields that share a row.
fn thirds(ui: &mut Ui) -> egui::Vec2 {
    ui.spacing_mut().item_spacing.x = 3.0;
    ui.spacing_mut().button_padding.x = 2.0;
    egui::vec2(((ui.available_width() - 8.0) / 3.0).clamp(30.0, 70.0), ui.spacing().interact_size.y)
}

/// Files that must be uploaded before some images can change.
fn waiting(app: &mut App, ui: &mut Ui) {
    egui::Frame::new().fill(theme::FIELD).corner_radius(3).inner_margin(6).show(ui, |ui| {
        ui.label(RichText::new("Pendiente de subir").strong());
        ui.label(RichText::new("Estas imágenes publicadas dependen de su recorte: cambian cuando subas el archivo nuevo.").small().color(theme::MUTED));
        ui.horizontal(|ui| {
            ui.label("Propietario");
            ui.add(egui::TextEdit::singleline(&mut app.owner).hint_text("user:123 o group:456").desired_width(130.0));
        });
        for rel in app.waiting.clone() {
            ui.horizontal(|ui| {
                if ui.add_enabled(!app.uploading, egui::Button::new("Subir")).clicked() {
                    app.upload_file(&rel, None);
                }
                ui.label(RichText::new(rel.rsplit('/').next().unwrap_or(&rel)).small());
            });
        }
    });
}

fn one(app: &mut App, ui: &mut Ui, id: &DocumentId, ui_doc: &Document, tokens: &creativity_document::Design, project: &creativity_document::Project, target: Option<&NodeId>) {
    let images = app.images.clone();
    let Some(g) = app.graphics.iter_mut().find(|g| g.id() == id) else {
        return;
    };
    let info = g.info(tokens, project, &images).clone();
    let (doc, u) = (g.s.doc.clone(), uses(ui_doc, &g.s.doc, &info));
    let active = app.active.as_ref() == Some(id);
    ui.horizontal(|ui| {
        theme_icon(ui, "Artboard");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.menu_button("…", |ui| {
                if ui.button("Cambiar nombre").clicked() {
                    app.ginputs.rename = Some((id.clone(), doc.name.clone()));
                    ui.close();
                }
                if ui.button("Quitar del proyecto").clicked() {
                    app.ginputs.remove = Some(id.clone());
                    ui.close();
                }
            });
            ui.label(RichText::new(crate::design::uses(u.total)).small().color(theme::MUTED));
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
                } else if ui.add(egui::Button::selectable(active, RichText::new(&doc.name).font(theme::bold(12.5))).truncate()).on_hover_text("Abrir este gráfico").clicked() {
                    app.show_graphic(Some(id.clone()));
                }
            });
        });
    });
    if app.ginputs.remove.as_ref() == Some(id) {
        ui.colored_label(theme::WARN, format!("{} imágenes lo usan. ¿Quitar «{}»?", u.total, doc.name));
        ui.horizontal(|ui| {
            if ui.button("Quitar").clicked() {
                app.ginputs.remove = None;
                app.remove_graphic(id);
            }
            if ui.button("Cancelar").clicked() {
                app.ginputs.remove = None;
            }
        });
    }
    if !u.orphans.is_empty() {
        ui.colored_label(theme::ERR, format!("{} imágenes muestran una salida eliminada", u.orphans.len()));
    }
    let outs: Vec<&Node> = derive::outputs(&doc).into_iter().chain(derive::recipes(&doc).into_iter().filter(|n| n.class == "AtlasItem")).collect();
    let mut total = (0u64, 0u64);
    let mut sheets = std::collections::HashSet::new();
    for n in outs {
        let Some(i) = info.get(&n.id) else { continue };
        if sheets.insert(i.file.clone().unwrap_or_else(|| n.id.to_string())) {
            total.0 += i.bytes;
            total.1 += if schema::is_vector(&schema::get(n, "Format")) { 0 } else { i.size.0 as u64 * i.size.1 as u64 * 4 };
        }
        output(app, ui, id, &doc, n, i, ui_doc, target);
    }
    if total.0 > 0 {
        ui.label(RichText::new(format!("En total {} en disco y {} de memoria de textura. El rendimiento se mide en Studio.", kb(total.0), kb(total.1))).small().color(theme::MUTED));
    }
    if active {
        ui.horizontal(|ui| {
            if ui.button("Comparar salidas").clicked() {
                app.ginputs.compare = !app.ginputs.compare;
            }
        });
        states(app, ui);
    }
}

fn theme_icon(ui: &mut Ui, name: &str) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
    theme::icon(ui.painter(), r, name, theme::icon_color(name));
}

#[allow(clippy::too_many_arguments)]
fn output(app: &mut App, ui: &mut Ui, id: &DocumentId, doc: &Document, n: &Node, i: &crate::graphic::Info, ui_doc: &Document, target: Option<&NodeId>) {
    let usable = !(n.class == "Output" && schema::is_vector(&schema::get(n, "Format")));
    let used: Vec<&Node> = ui_doc.nodes.values().filter(|c| c.meta.graphic.as_ref().is_some_and(|g| &g.document == id && g.output == n.id)).collect();
    let stale = used.iter().any(|c| c.meta.graphic.as_ref().is_some_and(|g| i.hash.as_ref().is_some_and(|h| *h != g.hash)));
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.vertical(|ui| {
            let name = derive::label(doc, &n.id);
            ui.horizontal(|ui| {
                if ui.add(egui::Label::new(&name).sense(Sense::click())).on_hover_text("Seleccionar la salida").clicked() && app.active.as_ref() == Some(id) {
                    if let Some(g) = app.g_mut() {
                        g.sel = vec![n.id.clone()];
                    }
                }
                let (text, color, tip) = match () {
                    _ if i.hash.is_none() => ("no se puede generar", theme::ERR, "Revisa su mesa de trabajo, su estado y su tamaño"),
                    _ if stale => ("usos por actualizar", theme::WARN, "El gráfico cambió después de colocarlo"),
                    _ if !used.is_empty() => ("al día", theme::OK, "Las imágenes muestran la última versión"),
                    _ => ("", theme::MUTED, ""),
                };
                if !text.is_empty() {
                    ui.label(RichText::new(text).small().color(color)).on_hover_text(tip);
                }
            });
            let weight = if i.bytes > 0 { kb(i.bytes) } else { "sin generar".into() };
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{} × {}, {weight}", i.size.0, i.size.1)).small().color(theme::MUTED));
                if !used.is_empty() {
                    let who = used.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ");
                    ui.label(RichText::new(crate::design::uses(used.len())).small().color(theme::MUTED)).on_hover_text(who);
                }
                if usable && i.hash.is_some() {
                    if let Some(t) = target {
                        if ui.small_button("Usar en la selección").clicked() {
                            app.place_output(id, &n.id, t);
                        }
                    } else if ui.small_button("Insertar").on_hover_text("Insertar una imagen con esta salida en la interfaz").clicked() {
                        app.insert_output(id, &n.id);
                    }
                }
            });
        });
    });
}

/// Simulated states of the active graphic, side by side.
fn states(app: &mut App, ui: &mut Ui) {
    ui.add_space(6.0);
    ui.label(RichText::new("Estados").font(theme::bold(12.5)));
    let tokens = app.tokens();
    let images = app.images.clone();
    let ctx = ui.ctx().clone();
    let Some(g) = app.g_mut() else { return };
    let names: Vec<Option<String>> = std::iter::once(None).chain(g.s.doc.design.scenarios.iter().map(|s| Some(s.name.clone()))).collect();
    let board = g.board();
    let rev = g.s.doc.revision;
    ui.horizontal_wrapped(|ui| {
        for s in &names {
            let on = g.state == *s;
            let (r, resp) = ui.allocate_exact_size(Vec2::new(74.0, 88.0), Sense::click());
            let label = s.as_deref().unwrap_or("Normal");
            resp.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, on, format!("Estado {label}")));
            ui.painter().rect_filled(r, 3.0, if resp.hovered() { theme::HOVER } else { theme::BAR });
            if let Some(b) = &board {
                let key = (b.clone(), s.clone().unwrap_or_default());
                // While something is being dragged the old picture is enough.
                let stale = g.thumbs.get(&key).is_none_or(|(r, t, _)| *r != rev || !crate::graphic::same_tokens(t, &tokens));
                if stale && (g.drag.is_none() || !g.thumbs.contains_key(&key)) {
                    let d = derive::resolved(&g.s.doc, &tokens, &key.1);
                    let box_ = geom::artboard_rect(&d.nodes[b]);
                    let w = if box_.width() >= box_.height() { 128.0 } else { 128.0 * box_.width() / box_.height() };
                    let src = creativity_graphics::render::Source { project: Some(&g.s.project), images: &images };
                    if let Ok(img) = creativity_graphics::render::artboard(&d, b, w.round().max(1.0) as u32, &src) {
                        g.thumbs.insert(key.clone(), (rev, tokens.clone(), crate::gcanvas::texture(&ctx, "state", &img)));
                    }
                }
                if let Some((_, _, t)) = g.thumbs.get(&key) {
                    let size = t.resolution_vec2();
                    let k = 62.0 / size.x.max(size.y);
                    let at = Rect::from_center_size(egui::pos2(r.center().x, r.top() + 36.0), size * k);
                    ui.painter().image(t.id(), at, Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), Color32::WHITE);
                }
            }
            ui.painter().with_clip_rect(r).text(egui::pos2(r.center().x, r.bottom() - 9.0), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(11.0), theme::TEXT);
            if on {
                ui.painter().rect_stroke(r, 3.0, Stroke::new(1.5, theme::ACCENT), StrokeKind::Inside);
            }
            if resp.clicked() {
                g.state = s.clone();
            }
        }
    });
    let state = g.state.clone();
    let free: Vec<&str> = STATES.into_iter().filter(|s| !names.iter().any(|n| n.as_deref() == Some(s))).collect();
    ui.horizontal(|ui| {
        ui.menu_button("Añadir estado", |ui| {
            for s in free {
                if ui.button(s).clicked() {
                    app.add_state(s);
                    ui.close();
                }
            }
            ui.add(egui::TextEdit::singleline(&mut app.ginputs.state).hint_text("Otro nombre").desired_width(120.0));
            if ui.add_enabled(!app.ginputs.state.trim().is_empty(), egui::Button::new("Crear")).clicked() {
                let name = std::mem::take(&mut app.ginputs.state);
                app.add_state(&name);
                ui.close();
            }
        });
        if let Some(s) = state {
            if ui.button(format!("Eliminar «{s}»")).clicked() {
                if let Some(g) = app.g_mut() {
                    let c = creativity_ui_editor::ops::delete_scenario(&g.s.doc, &s);
                    g.state = None;
                    app.g_exec(c);
                }
            }
        }
    });
    ui.label(RichText::new("Elige un estado y cambia propiedades: solo se guardan ahí.").small().color(theme::MUTED));
}

/// Outputs at real size with what each costs.
fn compare(app: &mut App, ctx: &egui::Context) {
    if !app.ginputs.compare {
        return;
    }
    let tokens = app.tokens();
    let images = app.images.clone();
    if app.active.is_none() {
        app.ginputs.compare = false;
        return;
    }
    let Some(o) = app.open.as_ref().map(|o| creativity_document::Project { root: o.s.project.root.clone(), manifest: o.s.project.manifest.clone() }) else {
        return;
    };
    let Some(g_id) = app.active.clone() else {
        return;
    };
    let mut open = true;
    let mut build = false;
    let rows: Vec<(String, crate::graphic::Info)> = {
        let Some(g) = app.graphics.iter_mut().find(|g| g.id() == &g_id) else {
            return;
        };
        let info = g.info(&tokens, &o, &images).clone();
        derive::outputs(&g.s.doc).into_iter().filter_map(|n| info.get(&n.id).map(|i| (derive::label(&g.s.doc, &n.id), i.clone()))).collect()
    };
    egui::Window::new("Comparar salidas").open(&mut open).default_size([640.0, 420.0]).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label("Tamaño real de cada archivo. El rendimiento en el juego se mide en Studio.");
            build = ui.button("Generar las que faltan").clicked();
        });
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                for (name, i) in &rows {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(name).strong());
                        ui.label(RichText::new(format!("{} × {}", i.size.0, i.size.1)).small());
                        if i.bytes > 0 {
                            ui.label(RichText::new(format!("{} en disco", kb(i.bytes))).small());
                        }
                        ui.label(RichText::new(format!("{} de memoria", kb(i.size.0 as u64 * i.size.1 as u64 * 4))).small());
                        match i.file.as_ref().filter(|f| !f.ends_with(".svg")) {
                            Some(f) => {
                                if let Some(t) = app.texture(ctx, f) {
                                    ui.add(egui::Image::new(&t).fit_to_exact_size(t.resolution_vec2() / ctx.pixels_per_point()));
                                }
                            }
                            None => {
                                ui.label(RichText::new(if i.file.is_some() { "Vectorial" } else { "Sin generar" }).color(theme::MUTED));
                            }
                        }
                    });
                    ui.separator();
                }
            });
        });
    });
    if build {
        let mut errors = Vec::new();
        if let Some(g) = app.graphics.iter_mut().find(|g| g.id() == &g_id) {
            for n in derive::outputs(&g.s.doc) {
                if let Err(e) = derive::build_output(&g.s.doc, &tokens, &o, &images, &n.id) {
                    errors.push(e);
                }
            }
            g.built();
        }
        for e in errors {
            app.toast(e, true);
        }
    }
    app.ginputs.compare = open;
}

/// In the Properties of an image of the interface: which output it shows.
pub fn image_section(app: &mut App, ui: &mut Ui, node: &Node) {
    let tokens = app.tokens();
    let Some(o) = &app.open else { return };
    let project = creativity_document::Project { root: o.s.project.root.clone(), manifest: o.s.project.manifest.clone() };
    let images = app.images.clone();
    let mut pick = None;
    let mut status = None;
    let mut list: Vec<(DocumentId, NodeId, String)> = Vec::new();
    for g in &mut app.graphics {
        for n in derive::recipes(&g.s.doc) {
            list.push((g.id().clone(), n.id.clone(), format!("{}: {}", g.s.doc.name, derive::label(&g.s.doc, &n.id))));
        }
        if let Some(r) = node.meta.graphic.as_ref().filter(|r| &r.document == g.id()) {
            let exists = g.s.doc.contains(&r.output);
            let fresh = g.info(&tokens, &project, &images).get(&r.output).and_then(|i| i.hash.clone()).is_none_or(|h| h == r.hash);
            status = Some((g.id().clone(), exists, fresh));
        }
    }
    let o = app.open.as_ref().unwrap();
    let meshes = app.meshes.clone();
    for sp in &mut app.scenes {
        for r in creativity_scene::link::renders(&sp.s.doc) {
            list.push((sp.id().clone(), r.id.clone(), format!("{}: {}", sp.s.doc.name, r.name)));
        }
        if let Some(r) = node.meta.graphic.as_ref().filter(|r| &r.document == sp.id()) {
            let exists = sp.s.doc.contains(&r.output);
            let stale = sp.stale(&o.s.doc, &app.graphics, &creativity_scene::scene::Ctx { project: Some(&project), images: &images, meshes: &meshes });
            status = Some((sp.id().clone(), exists, !stale.images.contains(&node.id)));
        }
    }
    if list.is_empty() && node.meta.graphic.is_none() {
        return;
    }
    let cur = node.meta.graphic.as_ref();
    let text = match cur {
        None => "Ninguno".to_string(),
        Some(r) => list.iter().find(|l| l.0 == r.document && l.1 == r.output).map_or("Salida eliminada".into(), |l| l.2.clone()),
    };
    ui.horizontal(|ui| {
        ui.label("Muestra");
        egui::ComboBox::from_id_salt("image-graphic").width(190.0).selected_text(text).show_ui(ui, |ui| {
            for l in &list {
                if ui.selectable_label(cur.is_some_and(|r| r.document == l.0 && r.output == l.1), &l.2).clicked() {
                    pick = Some((l.0.clone(), l.1.clone()));
                }
            }
        });
    });
    if let Some((g, n)) = pick {
        if app.scenes.iter().any(|s| s.id() == &g) {
            app.place_render(&g, &n, &node.id);
        } else {
            app.place_output(&g, &n, &node.id);
        }
    }
    if let Some((g, exists, fresh)) = status {
        ui.horizontal(|ui| {
            if ui.button(if app.scenes.iter().any(|s| s.id() == &g) { "Editar escena" } else { "Editar gráfico" }).clicked() {
                app.show_graphic(Some(g.clone()));
            }
            if !exists {
                ui.colored_label(theme::ERR, "La salida ya no existe");
            } else if fresh {
                ui.colored_label(theme::OK, "Al día");
            } else if ui.button(RichText::new("Actualizar usos").color(theme::WARN)).on_hover_text("El gráfico cambió").clicked() {
                app.update_uses(std::slice::from_ref(&g));
            }
            if ui.button("Desvincular").on_hover_text("Conserva la imagen actual y deja de seguir al gráfico").clicked() {
                let mut meta = node.meta.clone();
                meta.graphic = None;
                app.exec(Command::SetMeta { id: node.id.clone(), meta });
            }
        });
    }
    let key = (node.meta.local_image.clone(), node.get("Image").cloned());
    if !app.upload_state.as_ref().is_some_and(|(k, _)| *k == key) {
        let old = app.open.as_ref().is_some_and(|o| creativity_assets::Catalog::open(&o.s.project).is_ok_and(|c| derive::outdated_upload(&c, node)));
        app.upload_state = Some((key, old));
    }
    if app.upload_state.as_ref().is_some_and(|u| u.1) {
        ui.colored_label(theme::WARN, "Roblox sigue mostrando la versión anterior: sube la nueva.");
    }
}

impl Inputs {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

const OFFSETS: [(&str, f64); 7] = [("Hacia fuera 2", 2.0), ("Hacia fuera 4", 4.0), ("Hacia fuera 8", 8.0), ("Hacia fuera 16", 16.0), ("Hacia dentro 2", -2.0), ("Hacia dentro 4", -4.0), ("Hacia dentro 8", -8.0)];
const TRACES: [(&str, usize); 4] = [("Blanco y negro", 2), ("4 colores", 4), ("8 colores", 8), ("16 colores", 16)];

fn offset_menu(app: &mut App, ui: &mut Ui) {
    for (label, d) in OFFSETS {
        if ui.button(label).clicked() {
            app.g_offset(d);
            ui.close();
        }
    }
}

/// The brush library by kind; a brush draws the selected shape's stroke.
fn brush_menu(app: &mut App, ui: &mut Ui) {
    use creativity_graphics::brush::{library, Kind};
    let mut last = "";
    for b in library() {
        let kind = match b.kind {
            Kind::Calligraphic { .. } => "Caligráficos",
            Kind::Art { .. } => "De arte",
            Kind::Scatter { .. } => "De dispersión",
            Kind::Pattern { .. } => "De motivo",
        };
        if kind != last {
            if !last.is_empty() {
                ui.separator();
            }
            ui.label(RichText::new(kind).small().weak());
            last = kind;
        }
        if ui.button(b.name).clicked() {
            app.g_brush(b.id);
            ui.close();
        }
    }
}

fn trace_menu(app: &mut App, ui: &mut Ui) {
    for (label, k) in TRACES {
        if ui.button(label).clicked() {
            app.g_trace(k);
            ui.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropping_on_a_layer_puts_it_just_above() {
        let mut d = Document::new_graphic(creativity_core::ProjectId::new(), "g");
        let a = Node::new("Artboard", "a");
        let aid = a.id.clone();
        d.insert(a, None, None).unwrap();
        let ids: Vec<NodeId> = ["Rectangle", "Ellipse", "Text"]
            .into_iter()
            .map(|c| {
                let n = Node::new(c, c);
                let id = n.id.clone();
                d.insert(n, Some(aid.clone()), None).unwrap();
                id
            })
            .collect();
        for (src, over, want) in [(0, 2, [1, 2, 0]), (2, 0, [0, 2, 1])] {
            let (p, i) = drop_place(&d, &ids[src], &ids[over]).unwrap();
            let mut t = d.clone();
            t.reparent(&ids[src], p, i).unwrap();
            assert_eq!(t.nodes[&aid].children, want.map(|k| ids[k].clone()));
        }
        assert!(drop_place(&d, &aid, &ids[0]).is_none());
        assert_eq!(drop_place(&d, &ids[0], &aid), Some((Some(aid.clone()), None)));
        // Every property of the schema has a name and its kind can be edited.
        for c in schema::CLASSES {
            assert!(c.props().all(|p| !p.label.is_empty() && p.kind() != creativity_core::ValueKind::UDim));
        }
    }
}
