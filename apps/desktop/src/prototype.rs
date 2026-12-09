//! Prototypes in the window: the inspector's «Prototipo» section, the
//! presentation that plays the design full size, and the Luau export.

use crate::app::{App, PRESETS};
use crate::theme;
use creativity_core::NodeId;
use creativity_document::{Action, Document, Easing, Interaction, Motion, Transition, Trigger};
use creativity_ui_editor::layout::{self, R};
use creativity_ui_editor::prototype::{self as proto, Player};
use egui::{Color32, Pos2, Rect, Sense, Vec2};

fn name(doc: &Document, id: &NodeId) -> String {
    doc.get(id).map(|n| n.name.clone()).unwrap_or_else(|| "(borrado)".into())
}

/// The likeliest place to go: a hidden screen (shown only by navigating),
/// else any other screen.
fn destination(doc: &Document, screens: &[NodeId], here: Option<&NodeId>) -> Option<NodeId> {
    let hidden = |s: &&NodeId| doc.get(s).and_then(|n| n.get("Visible")).and_then(creativity_core::Value::as_bool) == Some(false);
    let others: Vec<&NodeId> = screens.iter().filter(|s| Some(*s) != here).collect();
    others.iter().find(|s| hidden(s)).or(others.first()).map(|s| (*s).clone())
}

/// One interaction's controls. Returns the edited interaction.
fn row(ui: &mut egui::Ui, doc: &Document, index: usize, i: &Interaction) -> Option<Interaction> {
    let mut out = i.clone();
    let screens = proto::screens(doc);
    let here = proto::screen_of(doc, &i.node);
    ui.push_id(("interaccion", index), |ui| {
        ui.horizontal(|ui| {
            let label_cuando = ui.label("Cuándo").id;
            let kinds = [Trigger::Click, Trigger::PointerEnter, Trigger::PointerLeave, Trigger::AfterDelay { secs: 1.0 }, Trigger::Key { key: "E".into() }];
            let label = |t: &Trigger| match t {
                Trigger::AfterDelay { .. } => "Tras un tiempo en pantalla".to_string(),
                Trigger::Key { .. } => "Al pulsar una tecla".to_string(),
                t => proto::trigger_label(t),
            };
            egui::ComboBox::from_id_salt("cuando").width(170.0).selected_text(label(&out.trigger)).show_ui(ui, |ui| {
                for k in kinds {
                    let same = std::mem::discriminant(&k) == std::mem::discriminant(&out.trigger);
                    if ui.selectable_label(same, label(&k)).clicked() && !same {
                        out.trigger = k;
                    }
                }
            })
            .response
            .labelled_by(label_cuando);
            match &mut out.trigger {
                Trigger::AfterDelay { secs } => {
                    ui.add(egui::DragValue::new(secs).range(0.0..=60.0).speed(0.05).suffix(" s"));
                }
                Trigger::Key { key } => {
                    egui::ComboBox::from_id_salt("tecla").width(80.0).selected_text(key.clone()).show_ui(ui, |ui| {
                        for k in proto::KEYS {
                            ui.selectable_value(key, k.to_string(), *k);
                        }
                    });
                }
                _ => {}
            }
        });
        ui.horizontal(|ui| {
            let label_que = ui.label("Qué").id;
            let first = destination(doc, &screens, here.as_ref());
            let mut kinds = vec![Action::Back, Action::CloseOverlay];
            if let Some(f) = &first {
                kinds.insert(0, Action::OpenOverlay { to: f.clone() });
                kinds.insert(0, Action::Navigate { to: f.clone() });
            }
            kinds.push(Action::Toggle { target: i.node.clone() });
            let label = |a: &Action| match a {
                Action::Navigate { .. } => "Ir a la pantalla",
                Action::Back => "Volver atrás",
                Action::OpenOverlay { .. } => "Abrir encima",
                Action::CloseOverlay => "Cerrar lo de encima",
                Action::Toggle { .. } => "Mostrar u ocultar",
            };
            egui::ComboBox::from_id_salt("que").width(150.0).selected_text(label(&out.action)).show_ui(ui, |ui| {
                for k in kinds {
                    let same = std::mem::discriminant(&k) == std::mem::discriminant(&out.action);
                    if ui.selectable_label(same, label(&k)).clicked() && !same {
                        out.action = k;
                    }
                }
            })
            .response
            .labelled_by(label_que);
            match &mut out.action {
                Action::Navigate { to } | Action::OpenOverlay { to } => {
                    egui::ComboBox::from_id_salt("destino").width(120.0).selected_text(name(doc, to)).show_ui(ui, |ui| {
                        for s in &screens {
                            ui.selectable_value(to, s.clone(), name(doc, s));
                        }
                    });
                }
                Action::Toggle { target } => {
                    // Objects on the same screen, the screen itself first.
                    let mut options = Vec::new();
                    if let Some(h) = &here {
                        let mut stack = vec![h.clone()];
                        while let Some(id) = stack.pop() {
                            if let Some(n) = doc.get(&id) {
                                if creativity_roblox::is_gui_object(&n.class) {
                                    options.push(id.clone());
                                }
                                stack.extend(n.children.iter().rev().cloned());
                            }
                        }
                    }
                    egui::ComboBox::from_id_salt("objetivo").width(120.0).selected_text(name(doc, target)).show_ui(ui, |ui| {
                        for s in &options {
                            ui.selectable_value(target, s.clone(), name(doc, s));
                        }
                    });
                }
                _ => {}
            }
        });
        if !matches!(out.action, Action::Toggle { .. }) {
            ui.horizontal(|ui| {
                let label_como = ui.label("Cómo").id;
                let t = &mut out.transition;
                egui::ComboBox::from_id_salt("como").width(170.0).selected_text(proto::motion_label(t.motion)).show_ui(ui, |ui| {
                    for m in proto::motions() {
                        ui.selectable_value(&mut t.motion, m, proto::motion_label(m));
                    }
                })
                .response
                .labelled_by(label_como);
                if t.motion != Motion::Instant {
                    ui.add(egui::DragValue::new(&mut t.secs).range(0.05..=5.0).speed(0.01).suffix(" s"));
                }
            });
            if out.transition.motion != Motion::Instant {
                ui.horizontal(|ui| {
                    let label_curva = ui.label("Curva").id;
                    let t = &mut out.transition;
                    egui::ComboBox::from_id_salt("curva").width(170.0).selected_text(proto::easing_label(t.easing)).show_ui(ui, |ui| {
                        for e in Easing::ALL {
                            ui.selectable_value(&mut t.easing, e, proto::easing_label(e));
                        }
                    })
                    .response
                    .labelled_by(label_curva);
                });
            }
        }
    });
    (out != *i).then_some(out)
}

/// The inspector's «Prototipo» section for one object.
pub fn section(app: &mut App, ui: &mut egui::Ui, sel: &NodeId) {
    let Some(doc) = app.doc().cloned() else { return };
    if proto::screen_of(&doc, sel).is_none() {
        return;
    }
    ui.separator();
    egui::CollapsingHeader::new(egui::RichText::new("Prototipo").font(theme::bold(12.5))).id_salt("prototipo").default_open(true).show_unindented(ui, |ui| {
        let list = proto::on(&doc, sel);
        if list.is_empty() {
            ui.label(egui::RichText::new("Este objeto no hace nada al presentar el diseño.").weak());
        }
        for (index, i) in list {
            let mut remove = false;
            let edited = egui::Frame::group(ui.style()).show(ui, |ui| {
                let e = row(ui, &doc, index, i);
                if ui.small_button("Quitar interacción").clicked() {
                    remove = true;
                }
                e
            });
            if remove {
                app.exec(proto::remove(&doc, index));
                return;
            }
            if let Some(e) = edited.inner {
                app.exec_coalesced(proto::replace(&doc, index, e), Some(&format!("interaccion:{index}")));
            }
        }
        if ui.button("Añadir interacción").clicked() {
            let screens = proto::screens(&doc);
            let here = proto::screen_of(&doc, sel);
            let action = match destination(&doc, &screens, here.as_ref()) {
                Some(to) => Action::Navigate { to: to.clone() },
                None => Action::Back,
            };
            app.exec(proto::add(&doc, Interaction { node: sel.clone(), trigger: Trigger::Click, action, transition: Transition::default() }));
        }
        ui.add_space(4.0);
        let screens = proto::screens(&doc);
        let mut start = doc.design.start.clone();
        ui.horizontal(|ui| {
            let label_inicio = ui.label("Empieza en").id;
            egui::ComboBox::from_id_salt("inicio").width(150.0).selected_text(start.as_ref().map(|s| name(&doc, s)).unwrap_or_else(|| "La primera visible".into())).show_ui(ui, |ui| {
                ui.selectable_value(&mut start, None, "La primera visible");
                for s in &screens {
                    ui.selectable_value(&mut start, Some(s.clone()), name(&doc, s));
                }
            })
            .response
            .labelled_by(label_inicio);
        });
        if start != doc.design.start {
            app.exec(proto::set_start(&doc, start));
        }
        for p in proto::problems(&doc) {
            ui.colored_label(theme::WARN, p);
        }
        if ui.button("Presentar (Ctrl+Alt+Intro)").clicked() {
            app.start_presentation();
        }
    });
}

/// The egui key as the prototype names it.
fn key_name(k: egui::Key) -> Option<String> {
    use egui::Key;
    let digit = |d: u8| Some(d.to_string());
    match k {
        Key::Space => Some("Space".into()),
        Key::Enter => Some("Enter".into()),
        Key::Tab => Some("Tab".into()),
        Key::Backspace => Some("Backspace".into()),
        Key::ArrowLeft => Some("Left".into()),
        Key::ArrowRight => Some("Right".into()),
        Key::ArrowUp => Some("Up".into()),
        Key::ArrowDown => Some("Down".into()),
        Key::Num0 => digit(0),
        Key::Num1 => digit(1),
        Key::Num2 => digit(2),
        Key::Num3 => digit(3),
        Key::Num4 => digit(4),
        Key::Num5 => digit(5),
        Key::Num6 => digit(6),
        Key::Num7 => digit(7),
        Key::Num8 => digit(8),
        Key::Num9 => digit(9),
        k => {
            let n = k.name();
            (n.len() == 1 && n.chars().all(|c| c.is_ascii_alphabetic())).then(|| n.to_string())
        }
    }
}

/// The design played full size on the device: clicks, the pointer, keys and
/// time run its interactions. Escape goes back to editing.
pub fn present(app: &mut App, ui: &mut egui::Ui) {
    let Some(doc) = app.doc().cloned() else {
        app.player = None;
        return;
    };
    let Some(mut player) = app.player.take() else { return };
    let (device, w, h) = PRESETS[app.preset];
    let mut stop = false;
    egui::Frame::new().fill(theme::HEADER).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(format!("Presentando «{}»", name(&doc, &player.screen))).font(theme::bold(12.5)));
            ui.label(egui::RichText::new(device).weak());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Volver a editar (Esc)").clicked() {
                    stop = true;
                }
                if ui.button("Desde el principio").clicked() {
                    if let Some(p) = Player::new(&doc) {
                        player = p;
                    }
                }
                if ui.add_enabled(player.can_go_back(), egui::Button::new("Atrás")).clicked() {
                    player.back();
                }
            });
        });
    });
    let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click());
    let area = resp.rect;
    painter.rect_filled(area, 0.0, Color32::from_rgb(18, 18, 18));
    let scale = ((area.width() - 32.0) / w).min((area.height() - 32.0) / h).max(0.02);
    let screen = Rect::from_center_size(area.center(), Vec2::new(w, h) * scale);
    app.screen_rect = screen;
    app.view_scale = scale;

    let dt = ui.input(|i| i.stable_dt).min(0.1);
    if player.tick(&doc, dt) {
        ui.ctx().request_repaint();
    }
    let shown = player.view(&doc, (w, h));
    let placed = layout::layout(&shown, R { x: 0.0, y: 0.0, w, h });
    let items = crate::canvas::items(&shown, &placed);
    let clip = painter.with_clip_rect(screen.intersect(area));
    crate::canvas::backdrop(&clip, screen);
    let ctx = ui.ctx().clone();
    crate::canvas::draw(&clip, &shown, &items, screen.min, scale, &mut |rel| app.texture(&ctx, rel), &mut |_, _, _| {});

    let at = |p: Pos2| {
        let l = (p - screen.min) / scale;
        items.iter().rev().find(|it| it.p.rect.contains(l.x, l.y)).map(|it| it.p.id.clone())
    };
    let hover = resp.hover_pos().filter(|p| screen.contains(*p)).and_then(at);
    let mut changed = player.hover(&doc, hover.as_ref());
    if let Some(id) = &hover {
        if doc.design.interactions.iter().any(|i| i.node == *id || doc.is_ancestor(&i.node, id)) {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }
    if resp.clicked() {
        let hit = resp.interact_pointer_pos().filter(|p| screen.contains(*p)).and_then(at);
        changed |= player.click(&doc, hit.as_ref());
    }
    let keys: Vec<egui::Key> = ui.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Key { key, pressed: true, repeat: false, .. } = e { Some(*key) } else { None }).collect());
    for k in keys {
        if k == egui::Key::Escape {
            stop = true;
        } else if let Some(n) = key_name(k) {
            changed |= player.key(&doc, &n);
        }
    }
    if changed {
        ctx.request_repaint();
    }
    if !stop {
        app.player = Some(player);
    }
}

impl App {
    pub fn start_presentation(&mut self) {
        let Some(doc) = self.doc() else { return };
        match Player::new(doc) {
            Some(p) => {
                self.player = Some(p);
                self.drag = None;
            }
            None => self.toast("No hay pantallas que presentar: el prototipo usa los hijos directos de una ScreenGui", true),
        }
    }

    pub fn export_prototype_dialog(&mut self) {
        let Some(name) = self.doc().map(|d| d.name.clone()) else { return };
        let file = format!("{}Prototipo.client.luau", creativity_ui_editor::luau::ident(&name));
        if let Some(path) = rfd::FileDialog::new().set_title("Exportar prototipo a Luau").set_file_name(file).add_filter("LocalScript de Luau", &["luau", "lua"]).save_file() {
            self.export_prototype_to(&path);
        }
    }

    /// Writes the LocalScript that plays the prototype in Roblox.
    pub fn export_prototype_to(&mut self, path: &std::path::Path) {
        let Some(doc) = self.doc() else { return };
        let host = |s: &proto::Script| doc.get(&s.host).map(|n| n.name.clone()).unwrap_or_default();
        match proto::luau(doc).map(|s| (host(&s), s)) {
            Ok((gui, s)) => match creativity_document::write_atomic(path, s.source.as_bytes()) {
                Ok(()) => {
                    for w in &s.warnings {
                        self.log.push_back((format!("Prototipo: {w}"), true));
                    }
                    let extra = if s.warnings.is_empty() { String::new() } else { format!(" ({} avisos en el registro)", s.warnings.len()) };
                    self.toast(format!("Prototipo exportado: ponlo como LocalScript dentro de «{gui}»{extra}"), false);
                }
                Err(e) => self.toast(format!("No se pudo escribir el prototipo: {e}"), true),
            },
            Err(e) => self.toast(format!("No se pudo exportar el prototipo: {e}"), true),
        }
    }
}
