use crate::app::App;
use crate::{edit, theme};
use creativity_commands::Command;
use creativity_core::{Color3, UDim, UDim2, Value, ValueKind, Vector2};

pub fn panel(app: &mut App, ui: &mut egui::Ui) {
    if app.sp().is_some() {
        return crate::spanel::properties(app, ui);
    }
    if app.an().is_some() {
        return crate::apanel::properties(app, ui);
    }
    if app.vd().is_some() {
        return crate::vpanel::properties(app, ui);
    }
    if app.active.is_some() {
        return crate::gpanel::properties(app, ui);
    }
    let count = app.selection().len();
    let title = match app.selected.as_ref().and_then(|s| app.open.as_ref()?.s.doc.get(s)) {
        Some(_) if count > 1 => format!("Propiedades: {count} objetos"),
        Some(n) => format!("Propiedades: {} \"{}\"", n.class, n.name),
        None => "Propiedades".into(),
    };
    if theme::panel_header(ui, &title) {
        app.show.properties = false;
    }
    if app.selected.is_some() {
        theme::filter_field(ui, &mut app.prop_filter, "Filtrar propiedades");
    }
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| inspector(app, ui));
    });
}

fn inspector(app: &mut App, ui: &mut egui::Ui) {
    let Some(sel) = app.selected.clone() else {
        ui.label("Selecciona un objeto en el lienzo o en el Explorador.");
        return;
    };
    let all = app.selection();
    if all.len() > 1 {
        return several(app, ui, &all);
    }
    let Some(doc) = app.view_doc() else { return };
    let Some(node) = doc.get(&sel).cloned() else {
        return;
    };
    let Some(spec) = creativity_roblox::class_spec(&node.class) else {
        ui.label(format!("La clase {} no es editable en esta versión.", node.class));
        return;
    };

    let mut name = node.name.clone();
    ui.horizontal(|ui| {
        ui.label("Nombre");
        let r = ui.text_edit_singleline(&mut name);
        if r.changed() && !name.is_empty() {
            app.exec_coalesced(Command::Rename { id: sel.clone(), name: name.clone() }, Some(&format!("rename:{sel}")));
        }
        if r.lost_focus() {
            if let Some(o) = &mut app.open {
                o.s.history.seal();
            }
        }
    });
    ui.label(egui::RichText::new(format!("Id {}", node.id)).small().weak());

    let mut meta = node.meta.clone();
    ui.horizontal(|ui| {
        let a = ui.checkbox(&mut meta.locked, "Bloqueado").changed();
        let b = ui.checkbox(&mut meta.editor_hidden, "Oculto en el editor").changed();
        if a || b {
            app.exec(Command::SetMeta { id: sel.clone(), meta: meta.clone() });
        }
    });

    if let Some(s) = &app.scenario {
        ui.colored_label(theme::WARN, format!("Editando el estado «{s}»"));
    }
    crate::design::component_section(app, ui, &sel);
    crate::prototype::section(app, ui, &sel);

    if node.class.starts_with("Image") {
        ui.separator();
        ui.label(egui::RichText::new("Imagen").strong());
        crate::gpanel::image_section(app, ui, &node);
        ui.label(node.meta.local_image.clone().unwrap_or_else(|| "Sin archivo local".into()));
        if ui.button("Importar PNG/JPEG…").clicked() {
            app.import_image(sel.clone());
        }
        if node.meta.local_image.is_some() {
            ui.horizontal(|ui| {
                ui.label("Propietario");
                ui.add(egui::TextEdit::singleline(&mut app.owner).hint_text("user:123 o group:456").desired_width(140.0));
            });
            let label = if app.uploading { "Subiendo…" } else { "Subir a Roblox y asignar ID" };
            if ui.add_enabled(!app.uploading, egui::Button::new(label)).clicked() {
                app.start_upload(sel.clone());
            }
        }
        crate::assist::image_section(app, ui, &node);
    }

    let q = app.prop_filter.trim().to_lowercase();
    for cat in edit::CATEGORIES {
        let props: Vec<_> = spec.properties().filter(|p| edit::category(p.name) == cat && p.name.to_lowercase().contains(&q)).collect();
        if props.is_empty() {
            continue;
        }
        egui::CollapsingHeader::new(egui::RichText::new(cat).font(theme::bold(12.5))).id_salt(cat).default_open(true).show_unindented(ui, |ui| {
            let half = (ui.available_width() * 0.42).max(90.0);
            for p in props {
                let current = node.get(p.name).cloned();
                let shown = current.clone().unwrap_or_else(|| edit::default_value(&node.class, p.name, p.kind));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let token = node.meta.bindings.get(p.name);
                    let own = creativity_ui_editor::ops::overridden(&doc, &sel, p.name);
                    let color = match () {
                        _ if token.is_some() => theme::icon_color("token"),
                        _ if own => theme::ACCENT,
                        _ if current.is_some() => theme::TEXT,
                        _ => theme::MUTED,
                    };
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(half, 22.0), egui::Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, p.name));
                    ui.painter().with_clip_rect(r).text(r.left_center(), egui::Align2::LEFT_CENTER, p.name, egui::FontId::proportional(12.5), color);
                    let tip = match (token, own) {
                        (Some(t), _) => format!("{} usa el token «{t}»", p.name),
                        (_, true) => format!("{}: propio de esta instancia", p.name),
                        _ => p.name.to_string(),
                    };
                    resp.context_menu(|ui| crate::design::property_menu(app, ui, &sel, p.name, current.as_ref()));
                    resp.on_hover_text(tip);
                    if current.is_some() {
                        if theme::icon_button(ui, "x", "Volver al valor por defecto de Roblox", true).clicked() {
                            app.exec(Command::SetProperty { id: sel.clone(), property: p.name.into(), value: None });
                        }
                    } else {
                        // The same room as the reset button, and the same automatic id, so the
                        // field keeps its id (and the keyboard) when the button appears.
                        ui.allocate_exact_size(egui::Vec2::splat(22.0), egui::Sense::hover());
                    }
                    let focus = p.name == "Text" && std::mem::take(&mut app.focus_text);
                    if let Some(v) = edit_value(ui, p.name, p.kind, p.enum_type, Some(&shown), focus) {
                        app.exec_coalesced(Command::SetProperty { id: sel.clone(), property: p.name.into(), value: Some(v) }, Some(&format!("prop:{sel}:{}", p.name)));
                    }
                });
            }
        });
    }
    app.focus_text = false;

    let Some(view) = app.view() else { return };
    let issues: Vec<_> = view.report.issues.iter().filter(|i| i.node_id == sel.as_str()).collect();
    if !issues.is_empty() {
        ui.separator();
        ui.label(egui::RichText::new("Fidelidad Roblox").strong());
        for i in issues {
            ui.colored_label(theme::WARN, format!("{} {}", i.property.as_deref().unwrap_or(""), i.message));
        }
    }
}

/// One change of a property applied to every selected object: one undo step.
pub fn set_on_all(ids: &[creativity_core::NodeId], property: &str, value: Option<Value>) -> Command {
    Command::Group { label: format!("Cambiar {property} en {} objetos", ids.len()), commands: ids.iter().map(|id| Command::SetProperty { id: id.clone(), property: property.into(), value: value.clone() }).collect() }
}

/// The properties the selected objects share, with their values: one per
/// object, its own or the Roblox default.
pub fn shared(doc: &creativity_document::Document, ids: &[creativity_core::NodeId]) -> Vec<(&'static str, ValueKind, Option<&'static str>, Vec<Value>)> {
    let nodes: Vec<_> = ids.iter().filter_map(|i| doc.get(i)).collect();
    let specs: Vec<_> = nodes.iter().filter_map(|n| creativity_roblox::class_spec(&n.class)).collect();
    let (Some(first), true) = (specs.first(), specs.len() == nodes.len()) else { return Vec::new() };
    first
        .properties()
        .filter(|p| specs.iter().all(|s| s.properties().any(|q| q.name == p.name && q.kind == p.kind)))
        .map(|p| (p.name, p.kind, p.enum_type, nodes.iter().map(|n| n.get(p.name).cloned().unwrap_or_else(|| edit::default_value(&n.class, p.name, p.kind))).collect()))
        .collect()
}

/// The inspector for several objects: the properties they share. A value
/// that differs between them is marked «valores distintos»; editing it gives
/// every object the new value in one undoable step.
fn several(app: &mut App, ui: &mut egui::Ui, ids: &[creativity_core::NodeId]) {
    let Some(doc) = app.view_doc() else { return };
    let mut classes: Vec<&str> = ids.iter().filter_map(|i| doc.get(i)).map(|n| n.class.as_str()).collect();
    classes.sort();
    classes.dedup();
    ui.label(format!("{} objetos seleccionados ({}). Ctrl+clic en el Explorador añade o quita.", ids.len(), classes.join(", ")));
    let props = shared(&doc, ids);
    if props.is_empty() {
        ui.label(egui::RichText::new("No comparten propiedades editables.").weak());
        return;
    }
    let q = app.prop_filter.trim().to_lowercase();
    let key = ids.iter().map(|i| i.as_str()).collect::<Vec<_>>().join(",");
    for cat in edit::CATEGORIES {
        let rows: Vec<_> = props.iter().filter(|p| edit::category(p.0) == cat && p.0.to_lowercase().contains(&q)).collect();
        if rows.is_empty() {
            continue;
        }
        egui::CollapsingHeader::new(egui::RichText::new(cat).font(theme::bold(12.5))).id_salt(("varios", cat)).default_open(true).show_unindented(ui, |ui| {
            let half = (ui.available_width() * 0.42).max(90.0);
            for (name, kind, enum_type, values) in rows {
                let mixed = values.iter().any(|v| v != &values[0]);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(half, 22.0), egui::Sense::hover());
                    let label = if mixed { format!("{name} (valores distintos)") } else { name.to_string() };
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &label));
                    let color = if mixed { theme::WARN } else { theme::TEXT };
                    ui.painter().with_clip_rect(r).text(r.left_center(), egui::Align2::LEFT_CENTER, if mixed { format!("{name} ≠") } else { name.to_string() }, egui::FontId::proportional(12.5), color);
                    if mixed {
                        resp.on_hover_text("Los objetos tienen valores distintos. Se muestra el del primero; al cambiarlo, todos reciben el nuevo.");
                    }
                    if theme::icon_button(ui, "x", "Volver al valor por defecto de Roblox en todos", true).clicked() {
                        app.exec(set_on_all(ids, name, None));
                    }
                    if let Some(v) = edit_value(ui, name, *kind, *enum_type, Some(&values[0]), false) {
                        app.exec_coalesced(set_on_all(ids, name, Some(v)), Some(&format!("prop:{key}:{name}")));
                    }
                });
            }
        });
    }
}

const ENUM_ITEMS: &[(&str, &[&str])] = &[
    ("Font", &["Gotham", "GothamMedium", "GothamBold", "GothamBlack", "SourceSans", "SourceSansBold", "Arial", "ArialBold", "FredokaOne", "LuckiestGuy", "Bangers", "Cartoon", "Code"]),
    ("TextXAlignment", &["Left", "Center", "Right"]),
    ("TextYAlignment", &["Top", "Center", "Bottom"]),
    ("ScaleType", &["Stretch", "Slice", "Tile", "Fit", "Crop"]),
    ("ZIndexBehavior", &["Global", "Sibling"]),
    ("ApplyStrokeMode", &["Contextual", "Border"]),
    ("FillDirection", &["Horizontal", "Vertical"]),
    ("SortOrder", &["Name", "LayoutOrder"]),
    ("HorizontalAlignment", &["Center", "Left", "Right"]),
    ("VerticalAlignment", &["Center", "Top", "Bottom"]),
    ("AutomaticSize", &["None", "X", "Y", "XY"]),
];

pub fn edit_value(ui: &mut egui::Ui, name: &str, kind: ValueKind, enum_type: Option<&str>, v: Option<&Value>, focus: bool) -> Option<Value> {
    let mut out = None;
    ui.push_id(name, |ui| match kind {
        ValueKind::String => {
            let mut s = v.and_then(Value::as_str).unwrap_or("").to_string();
            let r = ui.add(egui::TextEdit::singleline(&mut s).desired_width(f32::INFINITY));
            if focus {
                r.request_focus();
            }
            if r.changed() {
                out = Some(Value::String(s));
            }
        }
        ValueKind::Content => {
            let mut s = v.and_then(Value::as_str).unwrap_or("").to_string();
            if ui.add(egui::TextEdit::singleline(&mut s).hint_text("rbxassetid://").desired_width(f32::INFINITY)).changed() {
                out = Some(Value::Content(s));
            }
        }
        ValueKind::Number => {
            let mut n = v.and_then(Value::as_f64).unwrap_or(0.0);
            let speed = if name.contains("Transparency") { 0.01 } else { 0.5 };
            let mut dv = egui::DragValue::new(&mut n).speed(speed);
            if name.contains("Transparency") {
                dv = dv.range(0.0..=1.0).fixed_decimals(2);
            }
            if ui.add(dv).changed() {
                out = Some(Value::Number(n));
            }
        }
        ValueKind::Bool => {
            let mut b = v.and_then(Value::as_bool).unwrap_or(false);
            if ui.checkbox(&mut b, "").changed() {
                out = Some(Value::Bool(b));
            }
        }
        ValueKind::Color3 => {
            let c = v.and_then(Value::as_color3).unwrap_or(Color3 { r: 1.0, g: 1.0, b: 1.0 });
            let mut rgb = [c.r, c.g, c.b];
            if ui.color_edit_button_rgb(&mut rgb).changed() {
                out = Some(Value::Color3(Color3 { r: rgb[0], g: rgb[1], b: rgb[2] }));
            }
        }
        ValueKind::UDim => {
            let mut u = v.and_then(Value::as_udim).unwrap_or(UDim { scale: 0.0, offset: 0 });
            ui.horizontal(|ui| {
                let a = ui.add(egui::DragValue::new(&mut u.scale).speed(0.01).prefix("s ")).changed();
                let b = ui.add(egui::DragValue::new(&mut u.offset).prefix("px ")).changed();
                if a || b {
                    out = Some(Value::UDim(u));
                }
            });
        }
        ValueKind::UDim2 => {
            let mut u = v.and_then(Value::as_udim2).unwrap_or(UDim2::from_offset(0, 0));
            ui.vertical(|ui| {
                let mut ch = false;
                ui.horizontal(|ui| {
                    ch |= ui.add(egui::DragValue::new(&mut u.x.scale).speed(0.01).prefix("X s ")).changed();
                    ch |= ui.add(egui::DragValue::new(&mut u.x.offset).prefix("px ")).changed();
                });
                ui.horizontal(|ui| {
                    ch |= ui.add(egui::DragValue::new(&mut u.y.scale).speed(0.01).prefix("Y s ")).changed();
                    ch |= ui.add(egui::DragValue::new(&mut u.y.offset).prefix("px ")).changed();
                });
                if ch {
                    out = Some(Value::UDim2(u));
                }
            });
        }
        ValueKind::Vector2 => {
            let mut p = v.and_then(Value::as_vector2).unwrap_or(Vector2 { x: 0.0, y: 0.0 });
            ui.horizontal(|ui| {
                let a = ui.add(egui::DragValue::new(&mut p.x).speed(0.01).prefix("x ")).changed();
                let b = ui.add(egui::DragValue::new(&mut p.y).speed(0.01).prefix("y ")).changed();
                if a || b {
                    out = Some(Value::Vector2(p));
                }
            });
        }
        ValueKind::Rect => {
            let zero = Vector2 { x: 0.0, y: 0.0 };
            let mut r = v.and_then(Value::as_rect).unwrap_or(creativity_core::Rect { min: zero, max: zero });
            ui.vertical(|ui| {
                let mut ch = false;
                for (p, pre) in [(&mut r.min, ["x0 ", "y0 "]), (&mut r.max, ["x1 ", "y1 "])] {
                    ui.horizontal(|ui| {
                        ch |= ui.add(egui::DragValue::new(&mut p.x).prefix(pre[0])).changed();
                        ch |= ui.add(egui::DragValue::new(&mut p.y).prefix(pre[1])).changed();
                    });
                }
                if ch {
                    out = Some(Value::Rect(r));
                }
            });
        }
        // Edited in the scene panel.
        ValueKind::Vector3 | ValueKind::CFrame | ValueKind::Ref => {
            ui.weak("se edita en la escena");
        }
        ValueKind::Enum => {
            let e = enum_type.unwrap_or("");
            let cur = match v {
                Some(Value::Enum { item, .. }) => item.clone(),
                _ => "(por defecto)".into(),
            };
            let items = ENUM_ITEMS.iter().find(|(n, _)| *n == e).map(|(_, i)| *i).unwrap_or(&[]);
            egui::ComboBox::from_id_salt(name).selected_text(cur.clone()).show_ui(ui, |ui| {
                for it in items {
                    if ui.selectable_label(cur == *it, *it).clicked() {
                        out = Some(Value::enum_item(e, it));
                    }
                }
            });
        }
    });
    out
}
