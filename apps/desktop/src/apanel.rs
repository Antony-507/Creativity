//! Panels of animation documents: ribbon tab, transport, rig tree, properties,
//! and the clips of the project with their delivery to Studio.

use crate::anim::{self, Anim, Who, TOOLS};
use crate::app::App;
use crate::atime::{ease_menu, kind_label};
use crate::ribbon::{group, small_button};
use crate::theme::{self, icon_button, ribbon_button};
use creativity_animation::clip::{self, Clip, Kind};
use creativity_animation::{ops, template};
use creativity_commands::Command;
use creativity_core::{DocumentId, NodeId, Value};
use creativity_document::{Document, Node};
use creativity_graphics::schema;
use creativity_scene::xf::{from_euler, to_euler, Xf};
use egui::{Color32, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo};

const ROW: f32 = 22.0;

pub fn muted(t: impl Into<String>) -> RichText {
    RichText::new(t).small().color(theme::MUTED)
}

fn title(ui: &mut Ui, t: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(t).font(theme::bold(12.5)));
}

/// Strip above the viewport: tools and transport.
pub fn toolbar(app: &mut App, ui: &mut Ui) {
    egui::Frame::new().fill(theme::HEADER).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            let (mut grid, mut snap) = (app.grid3, app.snap3);
            let Some(a) = app.an_mut() else { return };
            for (t, i, l, k) in TOOLS {
                let r = icon_button(ui, i, &format!("{l} ({k})"), true);
                if a.tool == t {
                    ui.painter().rect_stroke(r.rect, 3.0, Stroke::new(1.0, theme::ACCENT), StrokeKind::Inside);
                }
                if r.clicked() {
                    a.tool = t;
                }
            }
            ui.separator();
            if ui.selectable_label(a.local, "Ejes locales").on_hover_text("Los manipuladores siguen el giro de la unión (Ctrl+L)").clicked() {
                a.local = !a.local;
            }
            ui.add(egui::DragValue::new(&mut snap.0).range(0.0..=64.0).speed(0.05).suffix(" studs")).on_hover_text("Ajuste al mover. 0 lo desactiva");
            ui.add(egui::DragValue::new(&mut snap.1).range(0.0..=90.0).speed(0.5).suffix("°")).on_hover_text("Ajuste al girar. 0 lo desactiva");
            ui.separator();
            let Ok(c) = Clip::read(&a.s.doc) else { return };
            if !c.layers.is_empty() {
                crate::amix::layer_menu(a, &c, ui);
                ui.separator();
            }
            let mut step = None;
            for (i, tip) in [("first", "Ir al inicio (Inicio)"), ("prev", "Clave anterior (,)")] {
                if icon_button(ui, i, tip, true).clicked() {
                    step = Some(i);
                }
            }
            let (icon, tip) = if a.playing { ("pause", "Pausar (Espacio)") } else { ("play", "Reproducir (Espacio)") };
            if icon_button(ui, icon, tip, true).clicked() {
                step = Some("play");
            }
            for (i, tip) in [("next", "Clave siguiente (.)"), ("last", "Ir al final (Fin)")] {
                if icon_button(ui, i, tip, true).clicked() {
                    step = Some(i);
                }
            }
            let mut f = a.frame;
            if ui.add(egui::DragValue::new(&mut f).range(0.0..=c.length).speed(0.25).max_decimals(2)).on_hover_text("Fotograma").changed() {
                (a.playing, a.frame) = (false, f);
            }
            // Only with room for what is on the right.
            if ui.available_width() > 380.0 {
                ui.label(muted(format!("de {} a {} fps", c.length, c.fps)));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, "fit", "Encuadrar (F)", true).clicked() {
                    a.fit = true;
                }
                if icon_button(ui, "grid", "Cuadrícula", true).clicked() {
                    grid = !grid;
                }
                let cam = c.tracks.iter().any(|t| t.kind == Kind::Camera);
                if ui.add_enabled(cam, egui::Button::selectable(a.through, "Cámara")).on_hover_text("Ver por la cámara animada").clicked() {
                    a.through = !a.through;
                }
                ui.selectable_value(&mut a.curves, true, "Curvas");
                ui.selectable_value(&mut a.curves, false, "Claves");
            });
            (app.grid3, app.snap3) = (grid, snap);
            match step {
                Some("play") => app.a_play(),
                Some("prev") => app.a_step_key(false),
                Some("next") => app.a_step_key(true),
                Some(i) => {
                    let a = app.an_mut().unwrap();
                    (a.playing, a.frame) = (false, if i == "first" { 0.0 } else { c.length });
                }
                None => {}
            }
        });
    });
}

pub fn ribbon(app: &mut App, ui: &mut Ui, has: bool) {
    group(ui, "Documento", |ui| {
        let r = ribbon_button(ui, "new", "Animación", has, false, "Nueva animación sobre un rig del proyecto o una plantilla");
        if has {
            egui::Popup::menu(&r).show(|ui| new_menu(app, ui));
        }
    });
    let Some(a) = app.an() else {
        ui.label(RichText::new("Crea o abre una animación para ver sus herramientas.").color(theme::MUTED));
        return;
    };
    let (any, keys, playing, ghosts, trails, live, busy) = (!a.sel.is_empty(), !a.keys().is_empty(), a.playing, a.ghosts, a.trails, a.live, !a.jobs.is_empty());
    let looped = Clip::read(&a.s.doc).is_ok_and(|c| c.looped);
    let studio = app.target().is_some_and(|t| t.connected);
    group(ui, "Reproducir", |ui| {
        if ribbon_button(ui, if playing { "pause" } else { "play" }, if playing { "Pausar" } else { "Reproducir" }, true, playing, "Espacio").clicked() {
            app.a_play();
        }
        if ribbon_button(ui, "live", "Bucle", true, looped, "El clip vuelve a empezar al terminar").clicked() {
            app.a_edit(|d, _| Ok(ops::set(&clip::root(d).ok_or("el documento no tiene clip")?.id, "Loop", Value::Bool(!looped))));
        }
    });
    group(ui, "Claves", |ui| {
        if ribbon_button(ui, "Key", "Insertar", true, false, "Clave de lo elegido, o de toda la pose si no hay nada elegido (K)").clicked() {
            app.a_key();
        }
        if ribbon_button(ui, "Render", "Cámara", true, false, "Clave de cámara con la vista actual").clicked() {
            app.a_camera();
        }
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                if small_button(ui, "duplicate", "Copiar", any, "Ctrl+C").clicked() {
                    if let Some(t) = app.a_copy() {
                        ui.ctx().copy_text(t);
                    }
                }
                if small_button(ui, "import", "Pegar", true, "Pegar en el fotograma actual (Ctrl+V)").clicked() {
                    app.a_paste(None, false);
                }
            });
            ui.horizontal(|ui| {
                if small_button(ui, "mask", "Reflejar", true, "Cambia la pose de un lado al otro en este fotograma").clicked() {
                    app.a_op(None, |d, b, a| ops::mirror_pose(d, b, a.layer.as_ref(), a.frame));
                }
                if small_button(ui, "mask", "Pegar espejo", true, "Pega las claves en el otro lado del cuerpo (Ctrl+Mayús+V)").clicked() {
                    app.a_paste(None, true);
                }
            });
        });
    });
    group(ui, "Tiempo", |ui| {
        let r = ribbon_button(ui, "curve", "Aceleración", keys, false, "Cómo se llega a la clave siguiente");
        if keys {
            egui::Popup::menu(&r).show(|ui| ease_menu(app, ui));
        }
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                let mut k = app.ainputs.factor.unwrap_or(100.0);
                if ui.add_enabled(any, egui::DragValue::new(&mut k).range(5.0..=1000.0).speed(1.0).suffix(" %")).on_hover_text("Escala de tiempo de la selección").changed() {
                    app.ainputs.factor = Some(k);
                }
                if small_button(ui, "scale", "Escalar", any, "Estira o encoge las claves elegidas desde la primera").clicked() {
                    let done = app.a_edit(|d, a| {
                        let first = a.sel.iter().filter_map(|i| d.get(i)).filter(|n| matches!(n.class.as_str(), "Key" | "Marker")).map(|n| schema::num(n, "Frame")).fold(f64::MAX, f64::min);
                        ops::stretch(d, &a.sel, first, k / 100.0, true)
                    });
                    if done {
                        app.ainputs.factor = None;
                    }
                }
            });
            ui.horizontal(|ui| {
                if small_button(ui, "Marker", "Marcador", true, "Evento en el fotograma actual (M)").clicked() {
                    app.a_marker();
                }
                if small_button(ui, "grid", "Ajustar", true, "Lleva las claves a fotogramas enteros").clicked() {
                    let mut worst = 0.0;
                    if app.a_edit(|d, _| {
                        let (w, c) = ops::to_whole_frames(d)?;
                        worst = w;
                        Ok(c)
                    }) {
                        app.toast(format!("Claves ajustadas; el mayor cambio es de {:.1} ms", worst * 1000.0), false);
                    }
                }
            });
        });
    });
    group(ui, "Revisar", |ui| {
        if ribbon_button(ui, "duplicate", "Fantasmas", true, ghosts, "Poses de las claves vecinas").clicked() {
            app.an_mut().unwrap().ghosts = !ghosts;
        }
        if ribbon_button(ui, "Path", "Recorrido", true, trails, "Recorrido de lo elegido").clicked() {
            app.an_mut().unwrap().trails = !trails;
        }
    });
    group(ui, "Mezclar", |ui| crate::amix::ribbon(app, ui));
    group(ui, "Studio", |ui| {
        if ribbon_button(ui, "live", "Vista previa", studio || live, live, "Muestra la pose en una copia del rig en Studio").clicked() {
            app.a_live(!live);
        }
        if ribbon_button(ui, "eye", "Comparar", studio && !busy, false, "Studio evalúa el clip y se compara en diez instantes").clicked() {
            app.a_compare();
        }
        if ribbon_button(ui, "send", "Enviar clip", studio && !busy, false, "Crea o actualiza en Studio la secuencia editable de cada rig. Publicarlas se hace allí").clicked() {
            app.a_install();
        }
    });
    group(ui, "Archivo", |ui| {
        if ribbon_button(ui, "export", "Exportar", true, false, "Secuencia .rbxmx en exports/").clicked() {
            app.a_export();
        }
    });
}

pub fn new_menu(app: &mut App, ui: &mut Ui) {
    for (scene, model, name) in anim::rigs(&app.scenes) {
        if ui.button(name).clicked() {
            app.new_anim(&scene, &model);
            ui.close();
        }
    }
    ui.separator();
    for t in template::NAMES {
        if ui.button(format!("Con un rig {t} nuevo")).clicked() {
            app.new_anim_template(t);
            ui.close();
        }
    }
}

// ---- rig tree -----------------------------------------------------------------

pub fn outliner(app: &mut App, ui: &mut Ui) {
    theme::filter_field(ui, &mut app.explorer_filter, "Filtrar por nombre");
    let q = app.explorer_filter.trim().to_lowercase();
    let Some(a) = app.an() else { return };
    let mut rows: Vec<(usize, Who, String, &'static str)> = Vec::new();
    let b = match anim::bound(&app.scenes, &app.anims, &a.s.doc) {
        Ok(b) => b,
        Err(e) => {
            ui.label(RichText::new(crate::design::upper(&e)).color(theme::WARN));
            return;
        }
    };
    let model = b.scene.get(&b.clip.rig).map_or(String::new(), |n| n.name.clone());
    rows.push((0, (Kind::Model, b.clip.rig.clone()), model, "Model"));
    let mut depth = std::collections::HashMap::new();
    let mut kids: Vec<(usize, &creativity_scene::rig::Joint)> = Vec::new();
    for j in &b.rig.joints {
        let d = j.parent.as_ref().and_then(|p| depth.get(p)).map_or(1, |d| d + 1);
        depth.insert(j.id.clone(), d);
        // After its parent and its parent's children.
        let at = j.parent.as_ref().and_then(|p| kids.iter().position(|k| &k.1.id == p)).map_or(kids.len(), |i| kids[i + 1..].iter().position(|k| k.0 < d).map_or(kids.len(), |n| i + 1 + n));
        kids.insert(at, (d, j));
    }
    rows.extend(kids.into_iter().map(|(d, j)| (d, (Kind::Joint, j.id.clone()), b.part_name(j), if j.id == j.part1 { "Bone" } else { "Motor6D" })));
    rows.extend(b.clip.constraints.iter().map(|c| (0, (Kind::Goal, c.id.clone()), c.name.clone(), "lock")));
    rows.push((0, (Kind::Camera, NodeId::from_raw("")), "Cámara".into(), "Render"));
    rows.extend(b.clip.actors.iter().map(|a| (0, (Kind::Model, a.rig.clone()), a.name.clone(), "Model")));
    let cast = |r: &NodeId| b.clip.actors.iter().any(|a| &a.rig == r);
    for r in b.scene.roots.iter().filter(|r| **r != b.clip.rig && !cast(r) && matches!(b.scene.nodes[*r].class.as_str(), "Model" | "Part" | "MeshPart")) {
        rows.push((0, (Kind::Prop, r.clone()), b.scene.nodes[r].name.clone(), "Part"));
    }
    let state = |w: &Who| {
        let t = anim::track(&b.clip, a.layer.as_ref(), w);
        (t.is_some(), t.is_some_and(|t| t.key_at(a.frame).is_some()))
    };
    let rows: Vec<_> = rows.into_iter().filter(|r| q.is_empty() || r.2.to_lowercase().contains(&q)).map(|(d, w, n, i)| (d, n, i, state(&w), a.who.contains(&w), w)).collect();
    let mut picked = None;
    let reveal = std::mem::take(&mut app.reveal);
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (depth, name, icon, (has, now), on, w) in rows {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::click());
            resp.widget_info(|| WidgetInfo::selected(egui::Role::TreeItem, true, on, format!("{name} {}", kind_label(w.0))));
            if on {
                ui.painter().rect_filled(r, 0.0, theme::SELECT);
                if reveal {
                    resp.scroll_to_me(None);
                }
            } else if resp.hovered() {
                ui.painter().rect_filled(r, 0.0, theme::HOVER);
            }
            if resp.has_focus() {
                ui.painter().rect_stroke(r, 0.0, Stroke::new(1.0, theme::ACCENT), StrokeKind::Inside);
            }
            let x = r.left() + 12.0 + depth as f32 * 12.0;
            theme::icon(ui.painter(), Rect::from_center_size(egui::pos2(x + 6.0, r.center().y), Vec2::splat(14.0)), icon, theme::icon_color(icon));
            ui.painter().with_clip_rect(r.shrink2(Vec2::new(24.0, 0.0))).text(egui::pos2(x + 20.0, r.center().y), egui::Align2::LEFT_CENTER, &name, egui::FontId::proportional(12.5), theme::TEXT);
            if has {
                let c = egui::pos2(r.right() - 14.0, r.center().y);
                theme::icon(ui.painter(), Rect::from_center_size(c, Vec2::splat(12.0)), "Key", if now { theme::WARN } else { theme::MUTED });
            }
            if resp.clicked() {
                picked = Some(w);
            }
        }
    });
    if let Some(w) = picked {
        let add = ui.input(|i| i.modifiers.command || i.modifiers.shift);
        let a = app.an_mut().unwrap();
        match a.who.iter().position(|x| x == &w) {
            Some(i) if add => {
                a.who.remove(i);
            }
            _ => {
                if !add {
                    a.who.clear();
                }
                a.who.push(w);
            }
        }
        // The settings of a constraint come with its goal.
        a.sel = a.who.iter().filter(|w| w.0 == Kind::Goal).map(|w| w.1.clone()).collect();
    }
}

// ---- properties -----------------------------------------------------------------

/// Edited elsewhere, or through operations that keep the clip coherent.
fn hidden(doc: &Document, n: &Node, p: &str) -> bool {
    match n.class.as_str() {
        "Clip" => !matches!(p, "Loop" | "Priority" | "RootMotion" | "BakeStuds" | "BakeDegrees"),
        "Actor" => p != "Enabled",
        "ClipRef" => p == "Source",
        "Constraint" => match p {
            "Type" | "Target" | "Part" | "GoalNode" => true,
            "Chain" | "Pole" | "Orient" => schema::get(n, "Type") != "IK",
            "Axis" => schema::get(n, "Type") != "Aim",
            "Min" | "Max" => schema::get(n, "Type") != "Limit",
            _ => false,
        },
        "Key" if p == "Weight" => n.parent.as_ref().and_then(|t| doc.get(t)).is_none_or(|t| schema::get(t, "Kind") != "Goal"),
        "Track" => p != "Enabled",
        "Key" | "Marker" | "Cue" => p == "Frame",
        _ => false,
    }
}

pub fn properties(app: &mut App, ui: &mut Ui) {
    let Some(a) = app.an() else { return };
    let doc = a.s.doc.clone();
    let mut sel = a.sel.clone();
    let alone = sel.is_empty() && a.who.is_empty();
    if alone {
        sel.extend(clip::root(&doc).map(|n| n.id.clone()));
    }
    let node = sel.first().and_then(|s| doc.get(s)).cloned();
    let head = match (&sel[..], &node) {
        ([_], Some(n)) => format!("Propiedades: {} \"{}\"", schema::class(&n.class).map_or("", |c| c.label), n.name),
        ([], _) => "Propiedades".into(),
        (many, _) => format!("Propiedades: {} elementos", many.len()),
    };
    if theme::panel_header(ui, &head) {
        app.show.properties = false;
    }
    let none = creativity_document::Design::default();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
            transform(app, ui);
            let Some(node) = node else { return };
            let Some(class) = schema::class(&node.class) else {
                return;
            };
            // Values of different kinds are not edited together.
            let sel: Vec<NodeId> = sel.into_iter().filter(|i| doc.get(i).is_some_and(|n| n.class == node.class)).collect();
            if sel.len() == 1 && !matches!(node.class.as_str(), "Key" | "Clip") {
                let mut name = node.name.clone();
                ui.horizontal(|ui| {
                    ui.label("Nombre");
                    if ui.text_edit_singleline(&mut name).changed() && !name.trim().is_empty() {
                        app.a_exec_coalesced(Command::Rename { id: node.id.clone(), name }, Some(&format!("rename:{}", node.id)));
                    }
                });
            }
            if node.class == "Clip" {
                timing(app, ui, &doc);
            }
            if node.class == "Constraint" && sel.len() == 1 {
                crate::amix::follow(app, ui, &node);
            }
            if matches!(node.class.as_str(), "Key" | "Marker" | "Cue") && sel.len() == 1 {
                frame(app, ui, &node);
            }
            let mut groups: Vec<&str> = Vec::new();
            for p in class.props() {
                if !groups.contains(&p.group) {
                    groups.push(p.group);
                }
            }
            for gr in groups {
                let props: Vec<_> = class.props().filter(|p| p.group == gr && !hidden(&doc, &node, p.name) && (sel.len() == 1 || !matches!(p.name, "CFrame"))).collect();
                if props.is_empty() {
                    continue;
                }
                egui::CollapsingHeader::new(RichText::new(gr).font(theme::bold(12.5))).id_salt(("a", gr)).default_open(true).show_unindented(ui, |ui| {
                    for p in props {
                        crate::gpanel::property(app, ui, &doc, &doc, &sel, &node, p, &none, None);
                    }
                });
            }
        });
    });
    app.focus_text = false;
}

/// A value typed and committed when the field is left.
fn frame(app: &mut App, ui: &mut Ui, n: &Node) {
    let now = schema::num(n, "Frame");
    let mut f = now;
    ui.horizontal(|ui| {
        ui.label("Fotograma");
        let r = ui.add(egui::DragValue::new(&mut f).speed(0.1).max_decimals(3));
        if r.changed() && f != now && f.is_finite() {
            app.a_exec_coalesced(ops::set(&n.id, "Frame", Value::Number(f)), Some(&format!("frame:{}", n.id)));
        }
    });
}

fn timing(app: &mut App, ui: &mut Ui, doc: &Document) {
    let Ok(c) = Clip::read(doc) else { return };
    let mut length = c.length;
    let mut fps = c.fps;
    ui.horizontal(|ui| {
        ui.label("Duración");
        if ui.add(egui::DragValue::new(&mut length).range(1.0..=c.fps * clip::MAX_SECONDS).speed(0.25).suffix(" fot.").update_while_editing(false)).changed() && length != c.length {
            app.a_edit(|d, _| ops::set_length(d, length));
        }
        ui.label(muted(anim::clock(c.length, c.fps)));
    });
    ui.horizontal(|ui| {
        ui.label("Por segundo");
        if ui.add(egui::DragValue::new(&mut fps).range(1.0..=240.0).speed(0.1).max_decimals(0).update_while_editing(false)).on_hover_text("Cambia los fotogramas sin mover nada en el tiempo").changed() && fps != c.fps {
            let mut off = 0;
            if app.a_edit(|d, _| {
                let (n, c) = ops::set_fps(d, fps)?;
                off = n;
                Ok(c)
            }) && off > 0
            {
                app.toast(format!("{off} claves caen entre fotogramas"), false);
            }
        }
        ui.menu_button("Estirar", |ui| {
            for k in [0.5, 0.75, 1.5, 2.0] {
                if ui.button(format!("{:.0} %", k * 100.0)).clicked() {
                    app.a_edit(|d, _| ops::retime(d, (c.length * k).round().max(1.0)));
                    ui.close();
                }
            }
        });
    });
    for (_, why) in clip::check(doc) {
        ui.colored_label(theme::ERR, crate::design::upper(&why));
    }
}

/// Value at the playhead of what is picked.
fn transform(app: &mut App, ui: &mut Ui) {
    let Some(a) = app.an() else { return };
    let Some(w) = a.active().cloned() else { return };
    let found = anim::bound(&app.scenes, &app.anims, &a.s.doc)
        .ok()
        .and_then(|b| anim::value(&b, &w, a.frame).map(|v| (v, anim::track(&b.clip, a.layer.as_ref(), &w).map(|t| (t.id.clone(), t.key_at(a.frame).map(|k| k.id.clone()))))));
    let Some(((_, x, name), track)) = found else {
        if w.0 == Kind::Camera {
            ui.label("La cámara todavía no tiene claves.");
            if ui.button("Clave con esta vista").clicked() {
                app.a_camera();
            }
        }
        return;
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new(name).font(theme::bold(12.5)));
        ui.label(muted(format!("{} en el fotograma {:.0}", kind_label(w.0), a.frame)));
    });
    let cf = creativity_core::CFrame::from(x);
    let (mut at, mut turn) = ([cf.x, cf.y, cf.z], to_euler(cf));
    let mut changed = false;
    for (label, v, suffix, speed) in [("Posición", &mut at, "", 0.02), ("Giro", &mut turn, "°", 0.5)] {
        ui.horizontal(|ui| {
            ui.add_sized([60.0, 20.0], egui::Label::new(label));
            let each = Vec2::new((ui.available_width() - 12.0) / 3.0, 20.0);
            for (c, l) in v.iter_mut().zip(["X", "Y", "Z"]) {
                changed |= ui.add_sized(each, egui::DragValue::new(c).speed(speed).max_decimals(3).suffix(suffix)).on_hover_text(l).changed();
            }
        });
    }
    if changed && at.iter().chain(&turn).all(|v| v.is_finite()) {
        app.a_set(&w, Xf::from(from_euler(at, turn)), Some(&format!("value:{}", w.1)));
    }
    ui.horizontal_wrapped(|ui| {
        match &track {
            Some((_, Some(k))) => {
                if ui.button("Quitar clave").clicked() {
                    let k = k.clone();
                    app.a_edit(|d, _| Ok(ops::delete(d, &[k])));
                }
            }
            _ => {
                if ui.button("Insertar clave").clicked() {
                    app.a_set(&w, x, None);
                }
            }
        }
        if ui.button("Al reposo").on_hover_text("Clave en la pose base").clicked() {
            let rest = match w.0 {
                Kind::Prop => None,
                _ => Some(Xf::ID),
            };
            let of = app.an().and_then(|a| anim::bound(&app.scenes, &app.anims, &a.s.doc).ok()).and_then(|b| b.scene.get(&w.1).map(|n| Xf::from(schema::cframe(n, "CFrame"))));
            if let Some(x) = rest.or(of) {
                app.a_set(&w, x, None);
            }
        }
        if let Some((t, _)) = &track {
            if ui.button("Elegir sus claves").clicked() {
                let a = app.an_mut().unwrap();
                a.sel = a.s.doc.nodes[t].children.clone();
            }
        }
    });
    ui.separator();
}

// ---- animations of the project -----------------------------------------------

pub fn panel(app: &mut App, ui: &mut Ui) {
    if app.open.is_none() {
        return;
    }
    ui.menu_button("Nueva animación", |ui| new_menu(app, ui));
    received(app, ui);
    if app.anims.is_empty() {
        ui.add_space(6.0);
        ui.label("Crea una animación con un rig R6 o R15 de plantilla, con un modelo tuyo que tenga Motor6D o huesos, o envía un rig desde Studio con «Enviar rig seleccionado».");
        return;
    }
    let ids: Vec<(DocumentId, String)> = app.anims.iter().map(|s| (s.id().clone(), s.s.doc.name.clone())).collect();
    ui.separator();
    for (id, name) in ids {
        one(app, ui, &id, &name);
    }
    if app.an().is_none() {
        return;
    }
    ui.separator();
    rig_version(app, ui);
    poses(app, ui);
    crate::amix::panel(app, ui);
    cues(app, ui);
    references(app, ui);
    delivery(app, ui);
}

fn received(app: &mut App, ui: &mut Ui) {
    let rigs: Vec<(String, usize)> = app.ainputs.rigs.iter().map(|r| (r.model.clone(), r.joints.len())).collect();
    if rigs.is_empty() {
        return;
    }
    title(ui, "Rigs enviados desde Studio");
    for (i, (name, joints)) in rigs.into_iter().enumerate() {
        ui.horizontal(|ui| {
            if ui.small_button("Importar").clicked() {
                app.import_rig(i);
            }
            ui.label(name);
            ui.label(muted(format!("{joints} uniones")));
        });
    }
}

fn one(app: &mut App, ui: &mut Ui, id: &DocumentId, name: &str) {
    let active = app.active.as_ref() == Some(id);
    let Some(a) = app.anims.iter().find(|s| s.id() == id) else {
        return;
    };
    let time = Clip::read(&a.s.doc).map_or(String::new(), |c| anim::clock(c.length, c.fps));
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
        theme::icon(ui.painter(), r, "Clip", theme::icon_color("Clip"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.menu_button("…", |ui| {
                if ui.button("Cambiar nombre").clicked() {
                    app.ginputs.rename = Some((id.clone(), name.into()));
                    ui.close();
                }
                if ui.button("Quitar del proyecto").clicked() {
                    app.ainputs.remove = Some(id.clone());
                    ui.close();
                }
            });
            ui.label(muted(time));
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
                } else if ui.add(egui::Button::selectable(active, RichText::new(name).font(theme::bold(12.5))).truncate()).on_hover_text("Abrir esta animación").clicked() {
                    app.show_graphic(Some(id.clone()));
                }
            });
        });
    });
    if app.ainputs.remove.as_ref() == Some(id) {
        ui.colored_label(theme::WARN, format!("¿Quitar «{name}» del proyecto? Lo que haya en Studio no cambia."));
        ui.horizontal(|ui| {
            if ui.button("Quitar").clicked() {
                app.ainputs.remove = None;
                app.remove_graphic(id);
            }
            if ui.button("Cancelar").clicked() {
                app.ainputs.remove = None;
            }
        });
    }
}

/// The rig changed since it was animated, or is gone.
fn rig_version(app: &mut App, ui: &mut Ui) {
    let a = app.an().unwrap();
    let Ok(c) = Clip::read(&a.s.doc) else { return };
    let problem = match anim::bound(&app.scenes, &app.anims, &a.s.doc) {
        Ok(b) if b.clip.fingerprint == b.rig.fingerprint => {
            for (_, why) in b.problems() {
                ui.colored_label(theme::WARN, crate::design::upper(&why));
            }
            return;
        }
        Ok(b) => b.problems().into_iter().next().map_or("El rig cambió desde que se animó: no se puede exportar hasta aceptarlo.".into(), |p| crate::design::upper(&p.1)),
        Err(e) => crate::design::upper(&e),
    };
    let all = anim::rigs(&app.scenes);
    let same: Vec<_> = all.iter().filter(|(s, m, _)| s.to_string() == c.scene && m == &c.rig).cloned().collect();
    egui::Frame::new().fill(Color32::from_rgb(70, 54, 24)).corner_radius(3).inner_margin(6).show(ui, |ui| {
        ui.colored_label(theme::WARN, problem);
        for (s, m, _) in &same {
            if ui.button("Aceptar el rig como está ahora").on_hover_text("Las claves se conservan; mira después cada pose").clicked() {
                app.a_relink(s, m);
            }
        }
        ui.menu_button("Usar otro rig", |ui| {
            for (s, m, name) in all {
                if ui.button(name).clicked() {
                    app.a_relink(&s, &m);
                    ui.close();
                }
            }
        });
    });
}

fn poses(app: &mut App, ui: &mut Ui) {
    title(ui, "Poses");
    let a = app.an().unwrap();
    let saved: Vec<(NodeId, String, usize)> = a.s.doc.nodes.values().filter(|n| n.class == "SavedPose").map(|n| (n.id.clone(), n.name.clone(), n.children.len())).collect();
    let picked = a.who.iter().filter(|w| w.0 == Kind::Joint).count();
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.ainputs.pose).hint_text("Nombre").desired_width(120.0));
        let what = if picked > 0 { format!("Guarda las {picked} uniones elegidas") } else { "Guarda la pose entera".into() };
        if ui.button("Guardar pose").on_hover_text(what).clicked() {
            app.a_save_pose();
        }
    });
    for (id, name, n) in saved {
        ui.horizontal(|ui| {
            if ui.small_button("Aplicar").on_hover_text("Claves en el fotograma actual").clicked() {
                app.a_apply_pose(&id, false);
            }
            if ui.small_button("Reflejada").clicked() {
                app.a_apply_pose(&id, true);
            }
            ui.label(name);
            ui.label(muted(format!("{n}")));
            if icon_button(ui, "x", "Eliminar esta pose", true).clicked() {
                app.a_edit(|d, _| Ok(ops::delete(d, &[id])));
            }
        });
    }
}

fn cues(app: &mut App, ui: &mut Ui) {
    title(ui, "Marcadores");
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.ainputs.marker).hint_text("Evento").desired_width(120.0));
        if ui.button("Añadir aquí").clicked() {
            app.a_marker();
        }
    });
    let Ok(c) = Clip::read(&app.an().unwrap().s.doc) else {
        return;
    };
    for m in c.markers {
        ui.horizontal(|ui| {
            if ui.small_button(format!("{:.0}", m.frame)).on_hover_text("Ir a este fotograma").clicked() {
                let a = app.an_mut().unwrap();
                (a.playing, a.frame, a.sel, a.who) = (false, m.frame, vec![m.id.clone()], Vec::new());
            }
            ui.label(m.name);
            ui.label(muted(m.value));
        });
    }
}

fn references(app: &mut App, ui: &mut Ui) {
    title(ui, "Referencias");
    if ui.button("Añadir imagen…").on_hover_text("Se ve sobre la vista y no se exporta").clicked() {
        if let Some(rel) = app.pick_image() {
            app.a_reference(&rel);
        }
    }
    let refs: Vec<(NodeId, String)> = app.an().unwrap().s.doc.nodes.values().filter(|n| n.class == "Reference").map(|n| (n.id.clone(), n.name.clone())).collect();
    for (id, name) in refs {
        ui.horizontal(|ui| {
            if ui.selectable_label(app.an().unwrap().sel.contains(&id), name).clicked() {
                let a = app.an_mut().unwrap();
                (a.sel, a.who) = (vec![id.clone()], Vec::new());
            }
            if icon_button(ui, "x", "Quitar esta referencia", true).clicked() {
                app.a_edit(|d, _| Ok(ops::delete(d, &[id])));
            }
        });
    }
}

fn delivery(app: &mut App, ui: &mut Ui) {
    title(ui, "Entrega a Studio");
    let studio = app.target().is_some_and(|t| t.connected);
    let a = app.an().unwrap();
    let (rev, busy) = (a.s.doc.revision, !a.jobs.is_empty());
    ui.horizontal_wrapped(|ui| {
        if ui.button("Revisar exportación").clicked() {
            app.a_bake();
        }
        if ui.add_enabled(studio && !busy, egui::Button::new("Comparar en Studio")).clicked() {
            app.a_compare();
        }
        if ui.add_enabled(studio && !busy, egui::Button::new("Enviar clip")).clicked() {
            app.a_install();
        }
    });
    if !studio {
        ui.label(muted("Conecta Studio para comparar o enviar. Exportar funciona sin conexión."));
    } else if busy {
        ui.label(muted("Esperando a Studio…"));
    }
    let a = app.an().unwrap();
    let (r, list) = a.baked.as_ref().map_or((0, &[][..]), |(r, l)| (*r, l));
    for b in list {
        if list.len() > 1 {
            ui.label(RichText::new(&b.rig.model).font(theme::bold(12.5)));
        }
        let old = if r == rev { "" } else { " (de una versión anterior)" };
        let worst = b.errors.iter().max_by(|x, y| x.degrees.total_cmp(&y.degrees));
        ui.label(format!("{} fotogramas clave, {} tramos horneados{old}", b.sequence.frames.len(), b.baked));
        if let Some(w) = worst {
            ui.label(muted(format!("Mayor diferencia: {:.4} studs y {:.3}° en {}. Tolerancia {} studs y {}°", w.studs, w.degrees, w.part, b.tolerance.0, b.tolerance.1)));
        }
        for e in b.out_of_tolerance() {
            ui.colored_label(theme::WARN, format!("{}: {:.3} studs, {:.2}°", e.part, e.studs, e.degrees));
        }
        for n in &b.notes {
            ui.label(muted(n));
        }
    }
    if let Some((r, c)) = &a.compared {
        comparison(ui, c, *r == rev);
    }
    published(app, ui);
}

fn comparison(ui: &mut Ui, c: &creativity_animation::studio::Comparison, fresh: bool) {
    ui.colored_label(if c.ok() { theme::OK } else { theme::ERR }, format!("{}{}", c.summary(), if fresh { "" } else { " (de una versión anterior)" }));
    for p in &c.problems {
        ui.colored_label(theme::WARN, crate::design::upper(p));
    }
    if c.markers.1 > 0 {
        ui.label(muted(format!("Marcadores disparados: {} de {}", c.markers.0, c.markers.1)));
    }
    for i in &c.instants {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{:.2} s", i.time)).color(if i.off.is_empty() { theme::OK } else { theme::ERR }));
            ui.label(muted(format!("{:.4} studs, {:.3}° en {}", i.worst.studs, i.worst.degrees, i.worst.part)));
        });
    }
}

fn published(app: &mut App, ui: &mut Ui) {
    title(ui, "Publicación");
    let doc: &Anim = app.an().unwrap();
    let Some(n) = clip::root(&doc.s.doc) else {
        return;
    };
    let (id, rev, mark) = (anim::text(n, "PublishedId"), schema::num(n, "PublishedRevision") as u64, anim::text(n, "PublishedFingerprint"));
    let (now, print) = (doc.s.doc.revision, anim::text(n, "Fingerprint"));
    if id.is_empty() {
        ui.label(muted("Publica la secuencia a mano en Studio y pega aquí el AnimationId."));
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut app.ainputs.published).hint_text("rbxassetid://…").desired_width(130.0));
            if ui.button("Registrar").clicked() {
                app.a_published();
            }
        });
        return;
    }
    ui.label(format!("rbxassetid://{id}"));
    if mark != print {
        ui.colored_label(theme::WARN, "Se publicó con otra versión del rig");
    } else if now > rev + 1 {
        ui.label(muted("El clip cambió después de publicarlo. Vuelve a publicarlo en Studio si quieres que se note."));
    }
    if ui.small_button("Quitar AnimationId").clicked() {
        app.a_unpublish();
    }
}
