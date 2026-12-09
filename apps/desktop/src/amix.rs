//! Layers, constraints, clips in use, other rigs, adapting and diagnosis: what
//! can be done with them in the window, and their panels.

use crate::anim::{self, Anim};
use crate::apanel::muted;
use crate::app::App;
use crate::gpanel::item_label;
use crate::ribbon::small_button;
use crate::theme::{self, icon_button};
use creativity_animation::clip::{self, Clip, Kind, Rule};
use creativity_animation::diagnose;
use creativity_animation::{mix, ops, retarget};
use creativity_commands::Command;
use creativity_core::{DocumentId, NodeId, Value};
use creativity_document::Node;
use creativity_graphics::{schema, temporal};
use creativity_scene::rig;
use egui::{RichText, Ui};

/// Frames a lock takes to come and go.
const FADE: f64 = 3.0;
/// Frames of a cross-fade.
const CROSS: f64 = 8.0;

fn joint(a: &Anim) -> Result<NodeId, String> {
    a.who.iter().rfind(|w| w.0 == Kind::Joint).map(|w| w.1.clone()).ok_or_else(|| "elige antes una unión del rig".into())
}

impl App {
    /// Run something that adds a node, and select it.
    fn a_add(&mut self, op: impl FnOnce(&creativity_document::Document, &creativity_animation::Bound, &Anim) -> Result<(NodeId, Command), String>) -> Option<NodeId> {
        let mut id = None;
        let done = self.a_op(None, |d, b, a| {
            let (i, c) = op(d, b, a)?;
            id = Some(i);
            Ok(c)
        });
        let id = id.filter(|_| done)?;
        let a = self.an_mut()?;
        (a.sel, a.who) = (vec![id.clone()], Vec::new());
        Some(id)
    }

    /// A new layer, which takes the keys from now on.
    pub fn a_layer(&mut self, additive: bool) {
        let name = std::mem::take(&mut self.ainputs.layer);
        let n = self.an().and_then(|a| Clip::read(&a.s.doc).ok()).map_or(1, |c| c.layers.len() + 1);
        let name = if name.trim().is_empty() { format!("Capa {n}") } else { name };
        let who = self.an().map(|a| a.who.clone()).unwrap_or_default();
        if let Some(id) = self.a_add(|d, _, _| mix::add_layer(d, &name, additive)) {
            let a = self.an_mut().unwrap();
            (a.layer, a.who) = (Some(id), who);
        }
    }

    pub fn a_constraint(&mut self, rule: Rule) {
        if let Some(id) = self.a_add(|d, b, a| mix::add_constraint(d, b, rule, &joint(a)?, a.frame, None)) {
            if rule != Rule::Limit {
                self.an_mut().unwrap().who = vec![(Kind::Goal, id)];
            }
        }
    }

    /// Hold a part where it is now for some frames.
    pub fn a_lock(&mut self) {
        let long = self.ainputs.lock.unwrap_or(10.0);
        self.a_op(None, |d, b, a| {
            let to = (a.frame + long).min(b.clip.length);
            mix::lock(d, b, &joint(a)?, a.frame, to, FADE)
        });
    }

    pub fn a_use(&mut self, source: &DocumentId, actor: Option<&NodeId>) {
        let Some(from) = self.anims.iter().find(|a| a.id() == source).map(|a| a.s.doc.clone()) else {
            return;
        };
        self.a_add(|d, b, a| mix::add_ref(d, b, actor, &from, a.frame));
    }

    pub fn a_actor(&mut self, model: &NodeId) {
        if self.a_add(|d, b, _| mix::add_actor(d, b, model)).is_some() {
            self.an_mut().unwrap().who = vec![(Kind::Model, model.clone())];
        }
    }

    pub fn a_cue(&mut self) {
        let (kind, target) = self.ainputs.cue.clone();
        let kind = if kind.is_empty() { temporal::CUES[0].to_string() } else { kind };
        if target.trim().is_empty() {
            return self.toast("Escribe a qué se refiere el aviso: el nombre del emisor, sonido, luz u objeto", true);
        }
        self.a_add(|d, _, a| mix::add_cue(d, a.frame, &kind, target.trim(), 1.0));
    }

    pub fn a_flatten(&mut self) {
        if self.a_op(None, |d, b, _| mix::flatten(d, b)) {
            self.toast("Capas, restricciones y clips usados son ahora claves del clip", false);
        }
    }

    /// This clip on another rig, as a new one.
    pub fn a_retarget(&mut self, scene: &DocumentId, model: &NodeId) {
        let Some(a) = self.an() else { return };
        let made = anim::strict(&self.scenes, &self.anims, &a.s.doc).and_then(|b| {
            let sp = self.scenes.iter().find(|s| s.id() == scene).ok_or("esa escena ya no está en el proyecto")?;
            let to = sp.s.doc.get(model).map_or("", |n| n.name.as_str());
            let base = format!("{} en {to}", a.s.doc.name);
            let free = |n: &String| !self.anims.iter().any(|x| &x.s.doc.name == n);
            let name = (1..).map(|k| if k == 1 { base.clone() } else { format!("{base} {k}") }).find(free).unwrap();
            retarget::retarget(&a.s.doc, &b, &sp.s.doc, model, &name, &[])
        });
        match made {
            Ok((d, map)) => {
                if self.a_adopt(Ok(d)) {
                    self.toast(format!("Adaptado con {} parejas de uniones", map.pairs.len()), false);
                    if !map.lost.is_empty() {
                        self.toast(format!("Sin pareja en este rig: {}. Puedes emparejarlas en «Adaptar».", map.lost.join(", ")), true);
                    }
                }
            }
            Err(e) => self.toast(format!("No se pudo adaptar: {e}"), true),
        }
    }

    /// Bring the changes of the clip this one was adapted from, with one more
    /// pair chosen by hand if asked.
    pub fn a_refresh(&mut self, pair: Option<(String, String)>) {
        let Some(a) = self.an() else { return };
        let res = || -> Result<Command, String> {
            let (of, _) = retarget::origin(&a.s.doc).ok_or("el clip no se adaptó de otro")?;
            let from = self.anims.iter().find(|x| x.id().to_string() == of).ok_or("el clip del que se adaptó ya no está en el proyecto")?;
            let source = anim::bound(&self.scenes, &self.anims, &from.s.doc)?;
            let mut d = a.s.doc.clone();
            let mut out = Vec::new();
            if let Some((src, dst)) = pair {
                let c = clip::root(&d).ok_or("el documento no tiene clip")?;
                let mut all = retarget::parsed(&anim::text(c, "RetargetMap"));
                all.retain(|p| p.0 != src);
                all.push((src, dst));
                let text = all.iter().map(|(a, b)| format!("{a}={b}")).collect::<Vec<_>>().join(";");
                let set = ops::set(&c.id, "RetargetMap", Value::String(text));
                set.clone().apply(&mut d).map_err(|e| e.to_string())?;
                out.push(set);
            }
            let b = anim::bound(&self.scenes, &self.anims, &d)?;
            out.push(retarget::refresh(&d, &b, &from.s.doc, &source)?.0);
            Ok(ops::group("Actualizar desde el origen", out))
        }();
        self.a_result(res, None);
    }

    pub fn a_diagnose(&mut self) {
        let Some(a) = self.an() else { return };
        match anim::bound(&self.scenes, &self.anims, &a.s.doc) {
            Ok(b) => {
                let found = diagnose::diagnose(&a.s.doc, &b);
                let a = self.an_mut().unwrap();
                a.found = Some((a.s.doc.revision, found));
            }
            Err(e) => self.toast(crate::design::upper(&e), true),
        }
    }

    pub fn a_fix(&mut self, f: &diagnose::Found) {
        if self.a_op(None, |d, b, _| diagnose::fix(d, b, f)) {
            self.a_diagnose();
        }
    }
}

// ---- in the ribbon and the toolbar --------------------------------------------------

pub fn ribbon(app: &mut App, ui: &mut Ui) {
    let picked = app.an().is_some_and(|a| joint(a).is_ok());
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            if small_button(ui, "duplicate", "Capa", true, "Capa nueva que se suma a lo de abajo; las claves irán a ella").clicked() {
                app.a_layer(true);
            }
            if small_button(ui, "lock", "IK", picked, "Objetivo que arrastra la pieza elegida y dobla las uniones de encima").clicked() {
                app.a_constraint(Rule::Ik);
            }
        });
        ui.horizontal(|ui| {
            if small_button(ui, "eye", "Diagnosticar", true, "Busca pies que deslizan, piezas que se atraviesan y errores al exportar").clicked() {
                app.show_anims_panel();
                app.a_diagnose();
                app.ainputs.show_found = true;
            }
            if small_button(ui, "lock", "Bloquear", picked, "La pieza elegida se queda donde está durante unos fotogramas").clicked() {
                app.a_lock();
            }
        });
    });
}

/// Which layer takes the keys.
pub fn layer_menu(a: &mut Anim, c: &Clip, ui: &mut Ui) {
    let now = c.layers.iter().find(|l| Some(&l.id) == a.layer.as_ref()).map_or("Clip", |l| &l.name);
    ui.menu_button(format!("Capa: {now}"), |ui| {
        let all = std::iter::once((None, "Clip")).chain(c.layers.iter().map(|l| (Some(l.id.clone()), l.name.as_str())));
        for (id, name) in all {
            if ui.selectable_label(a.layer == id, name).clicked() {
                a.layer = id;
                ui.close();
            }
        }
    })
    .response
    .on_hover_text("Dónde se ponen las claves de las uniones");
}

/// What the goal of a constraint is attached to.
pub fn follow(app: &mut App, ui: &mut Ui, n: &Node) {
    if schema::get(n, "Type") == "Limit" {
        return;
    }
    let Some(a) = app.an() else { return };
    let Ok(b) = anim::bound(&app.scenes, &app.anims, &a.s.doc) else {
        return;
    };
    let now = schema::get(n, "GoalNode");
    let name = b.scene.get(&NodeId::from_raw(&now)).map_or("Nada".to_string(), |x| x.name.clone());
    let places: Vec<(NodeId, String)> = b.scene.walk().into_iter().map(|i| &b.scene.nodes[&i]).filter(|x| matches!(x.class.as_str(), "Part" | "MeshPart" | "Attachment")).map(|x| (x.id.clone(), x.name.clone())).collect();
    let mut to = None;
    ui.horizontal(|ui| {
        ui.label("Seguir a");
        ui.menu_button(name, |ui| {
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                if ui.button("Nada").on_hover_text("El objetivo tiene su sitio en el rig").clicked() {
                    to = Some(String::new());
                }
                for (id, name) in places {
                    if ui.button(name).clicked() {
                        to = Some(id.to_string());
                    }
                }
            });
        });
    });
    if let Some(v) = to {
        app.a_exec(ops::set(&n.id, "GoalNode", Value::String(v)));
        ui.close();
    }
}

// ---- panels ------------------------------------------------------------------------

/// One node of the clip: on or off, its name, a note, and drop it.
fn row(app: &mut App, ui: &mut Ui, id: &NodeId, name: &str, note: &str, on: bool, more: impl FnOnce(&mut App, &mut Ui)) {
    ui.horizontal(|ui| {
        let mut v = on;
        if ui.checkbox(&mut v, "").on_hover_text("Activar o silenciar").changed() {
            app.a_exec(ops::set(id, "Enabled", Value::Bool(v)));
        }
        let picked = app.an().is_some_and(|a| a.sel.contains(id));
        if ui.selectable_label(picked, name).clicked() {
            let a = app.an_mut().unwrap();
            (a.sel, a.who) = (vec![id.clone()], Vec::new());
        }
        ui.label(muted(note));
        more(app, ui);
        if icon_button(ui, "x", &format!("Quitar {name}"), true).clicked() {
            app.a_edit(|d, _| Ok(ops::delete(d, std::slice::from_ref(id))));
        }
    });
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let Some(c) = app.an().and_then(|a| Clip::read(&a.s.doc).ok()) else {
        return;
    };
    let a = app.an().unwrap();
    let (adapted, checked) = (retarget::origin(&a.s.doc).is_some(), a.found.is_some());
    section(ui, "Capas", !c.layers.is_empty(), |ui| layers(app, ui, &c));
    section(ui, "Restricciones", !c.constraints.is_empty(), |ui| constraints(app, ui, &c));
    section(ui, "Clips usados", !c.refs.is_empty(), |ui| uses(app, ui, &c));
    section(ui, "Escena", !(c.actors.is_empty() && c.cues.is_empty()), |ui| stage(app, ui, &c));
    section(ui, "Adaptar", adapted, |ui| adapt(app, ui, &c));
    let at = ui.cursor().top();
    section(ui, "Diagnóstico", checked, |ui| findings(app, ui));
    if checked && std::mem::take(&mut app.ainputs.show_found) {
        let r = egui::Rect::from_min_max(egui::pos2(ui.min_rect().left(), at), egui::pos2(ui.min_rect().right(), at + 24.0));
        ui.scroll_to_rect(r, Some(egui::Align::TOP));
    }
}

/// A part of the panel, closed until there is something in it.
fn section(ui: &mut Ui, name: &str, some: bool, add: impl FnOnce(&mut Ui)) {
    egui::CollapsingHeader::new(RichText::new(name).font(theme::bold(12.5))).id_salt((name, some)).default_open(some).show_unindented(ui, add);
}

fn layers(app: &mut App, ui: &mut Ui, c: &Clip) {
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.ainputs.layer).hint_text("Nombre").desired_width(100.0));
        if ui.button("Aditiva").on_hover_text("Se suma a lo que hay debajo").clicked() {
            app.a_layer(true);
        }
        if ui.button("De reemplazo").on_hover_text("Sustituye lo que hay debajo en las uniones que anima").clicked() {
            app.a_layer(false);
        }
    });
    for l in &c.layers {
        let note = format!("{} {:.0} %", if l.additive { "suma" } else { "reemplaza" }, l.weight * 100.0);
        row(app, ui, &l.id, &l.name, &note, l.enabled, |app, ui| {
            let a = app.an_mut().unwrap();
            let on = a.layer.as_ref() == Some(&l.id);
            if ui.selectable_label(on, "Editar").on_hover_text("Las claves de las uniones van a esta capa").clicked() {
                a.layer = (!on).then(|| l.id.clone());
            }
        });
    }
    if !c.plain() && ui.button("Convertir todo en claves").on_hover_text("Capas, restricciones y clips usados pasan a ser claves del clip, dentro de su tolerancia. Se puede deshacer").clicked() {
        app.a_flatten();
    }
}

fn constraints(app: &mut App, ui: &mut Ui, c: &Clip) {
    let picked = app.an().is_some_and(|a| joint(a).is_ok());
    ui.horizontal_wrapped(|ui| {
        for (rule, label, tip) in [
            (Rule::Ik, "IK", "Un objetivo arrastra la pieza y dobla las uniones de encima"),
            (Rule::Aim, "Apuntar", "La pieza mira hacia un objetivo"),
            (Rule::Limit, "Limitar", "La unión no gira más allá de unos ángulos"),
        ] {
            if ui.add_enabled(picked, egui::Button::new(label)).on_hover_text(tip).clicked() {
                app.a_constraint(rule);
            }
        }
        if ui.add_enabled(picked, egui::Button::new("Bloquear aquí")).on_hover_text("La pieza se queda donde está desde el fotograma actual").clicked() {
            app.a_lock();
        }
        let mut long = app.ainputs.lock.unwrap_or(10.0);
        if ui.add(egui::DragValue::new(&mut long).range(1.0..=10_000.0).speed(0.25).max_decimals(0).suffix(" fot.")).on_hover_text("Cuánto dura el bloqueo").changed() {
            app.ainputs.lock = Some(long);
        }
    });
    if !picked && c.constraints.is_empty() {
        ui.label(muted("Elige una unión en la vista o en el árbol."));
    }
    for k in &c.constraints {
        let what = match k.rule {
            Rule::Ik => "IK",
            Rule::Aim => "Aim",
            Rule::Limit => "Limit",
        };
        row(app, ui, &k.id, &k.name, item_label(what), k.enabled, |app, ui| {
            if k.rule != Rule::Limit && ui.small_button("Objetivo").on_hover_text("Moverlo en la vista").clicked() {
                let a = app.an_mut().unwrap();
                (a.who, a.sel, a.tool) = (vec![(Kind::Goal, k.id.clone())], vec![k.id.clone()], crate::scene::Tool::Move);
            }
        });
    }
}

/// Clips of the project for a rig.
fn use_menu(app: &mut App, ui: &mut Ui, c: &Clip, rig: &NodeId, actor: Option<&NodeId>, label: &str) {
    let me = app.an().unwrap().id().clone();
    let all: Vec<(DocumentId, String, bool)> = app
        .anims
        .iter()
        .filter(|a| a.id() != &me)
        .filter_map(|a| Some((a.id().clone(), a.s.doc.name.clone(), Clip::read(&a.s.doc).ok()?)))
        .filter(|x| x.2.refs.is_empty() && x.2.actors.is_empty())
        .map(|(i, n, x)| (i, n, x.scene == c.scene && &x.rig == rig))
        .collect();
    ui.menu_button(label, |ui| {
        if all.is_empty() {
            ui.label(muted("No hay otras animaciones en el proyecto"));
        }
        for (id, name, fits) in all {
            let r = ui.add_enabled(fits, egui::Button::new(name)).on_disabled_hover_text("Es de otro rig: adáptala antes a este");
            if r.clicked() {
                app.a_use(&id, actor);
                ui.close();
            }
        }
    });
}

fn used(app: &mut App, ui: &mut Ui, refs: &[clip::ClipRef]) {
    for (i, r) in refs.iter().enumerate() {
        row(app, ui, &r.id, &r.name, &format!("desde {:.0}", r.start), r.enabled, |app, ui| {
            if i > 0 && ui.small_button("Mezclar").on_hover_text("Funde este clip con el anterior").clicked() {
                app.a_op(None, |_, b, _| mix::crossfade(b, &r.id, CROSS));
            }
        });
    }
}

fn uses(app: &mut App, ui: &mut Ui, c: &Clip) {
    use_menu(app, ui, c, &c.rig, None, "Usar clip aquí");
    used(app, ui, &c.refs);
}

/// Other rigs, and what the scene does.
fn stage(app: &mut App, ui: &mut Ui, c: &Clip) {
    let free: Vec<(NodeId, String)> = match app.scenes.iter().find(|s| s.id().to_string() == c.scene) {
        Some(s) => {
            let d = &s.s.doc;
            let ok = |n: &&Node| n.class == "Model" && n.id != c.rig && !c.actors.iter().any(|a| a.rig == n.id) && rig::read(d, &n.id).is_ok_and(|r| !r.joints.is_empty());
            d.nodes.values().filter(ok).map(|n| (n.id.clone(), n.name.clone())).collect()
        }
        None => Vec::new(),
    };
    ui.menu_button("Añadir actor", |ui| {
        if free.is_empty() {
            ui.label(muted("No hay más rigs en la escena de este clip"));
        }
        for (id, name) in free {
            if ui.button(name).clicked() {
                app.a_actor(&id);
                ui.close();
            }
        }
    });
    for a in &c.actors {
        row(app, ui, &a.id, &a.name, "", a.enabled, |app, ui| {
            if ui.small_button("Mover").on_hover_text("Recorrido del actor, desde su sitio en la escena").clicked() {
                let x = app.an_mut().unwrap();
                (x.who, x.sel, x.tool) = (vec![(Kind::Model, a.rig.clone())], vec![a.id.clone()], crate::scene::Tool::Move);
            }
            use_menu(app, ui, c, &a.rig, Some(&a.id), "Usar clip");
        });
        ui.indent(&a.id, |ui| used(app, ui, &a.refs));
    }
    ui.horizontal(|ui| {
        let kind = if app.ainputs.cue.0.is_empty() { temporal::CUES[0].to_string() } else { app.ainputs.cue.0.clone() };
        ui.menu_button(item_label(&kind), |ui| {
            for k in temporal::CUES {
                if ui.button(item_label(k)).clicked() {
                    app.ainputs.cue.0 = k.to_string();
                    ui.close();
                }
            }
        });
        ui.add(egui::TextEdit::singleline(&mut app.ainputs.cue.1).hint_text("Destino").desired_width(90.0));
        if ui.button("Avisar aquí").on_hover_text("El controlador exportado avisa a tu código en este fotograma").clicked() {
            app.a_cue();
        }
    });
    for q in &c.cues {
        ui.horizontal(|ui| {
            if ui.small_button(format!("{:.0}", q.frame)).on_hover_text("Ir a este fotograma").clicked() {
                let a = app.an_mut().unwrap();
                (a.playing, a.frame, a.sel, a.who) = (false, q.frame, vec![q.id.clone()], Vec::new());
            }
            ui.label(&q.target);
            ui.label(muted(item_label(&q.kind)));
            if icon_button(ui, "x", "Quitar este aviso", true).clicked() {
                app.a_edit(|d, _| Ok(ops::delete(d, std::slice::from_ref(&q.id))));
            }
        });
    }
}

fn adapt(app: &mut App, ui: &mut Ui, c: &Clip) {
    let all = anim::rigs(&app.scenes);
    ui.menu_button("Adaptar a otro rig", |ui| {
        for (scene, model, name) in all.into_iter().filter(|(s, m, _)| s.to_string() != c.scene || m != &c.rig) {
            if ui.button(name).clicked() {
                app.a_retarget(&scene, &model);
                ui.close();
            }
        }
    });
    let a = app.an().unwrap();
    let Some((of, rev)) = retarget::origin(&a.s.doc) else {
        return;
    };
    let Some(from) = app.anims.iter().find(|x| x.id().to_string() == of) else {
        ui.label(muted("El clip del que se adaptó ya no está en el proyecto."));
        return;
    };
    let name = from.s.doc.name.clone();
    if from.s.doc.revision > rev {
        ui.colored_label(theme::WARN, format!("«{name}» cambió después de adaptarlo"));
    } else {
        ui.label(muted(format!("Adaptado de «{name}»")));
    }
    let manual = clip::root(&a.s.doc).map(|n| retarget::parsed(&anim::text(n, "RetargetMap"))).unwrap_or_default();
    let map = anim::bound(&app.scenes, &app.anims, &from.s.doc).and_then(|source| {
        let b = anim::bound(&app.scenes, &app.anims, &a.s.doc)?;
        let m = retarget::map(&source, b.scene, &b.rig, &manual)?;
        let part = |j: &NodeId, b: &creativity_animation::Bound| b.joint(j).map_or(String::new(), |j| b.part_name(j));
        let pairs: Vec<(String, String, String)> = m.pairs.iter().map(|(x, y, l)| (part(x, &source), part(y, &b), l.clone())).collect();
        Ok((pairs, m.lost, b.rig.joints.iter().map(|j| b.part_name(j)).collect::<Vec<_>>()))
    });
    if ui.button("Actualizar").on_hover_text("Vuelve a copiar el clip de origen; lo añadido aquí en capas se queda").clicked() {
        app.a_refresh(None);
    }
    let (pairs, lost, parts) = match map {
        Ok(m) => m,
        Err(e) => {
            ui.colored_label(theme::WARN, crate::design::upper(&e));
            return;
        }
    };
    let mut chosen = None;
    egui::CollapsingHeader::new(format!("{} parejas, {} sin pareja", pairs.len(), lost.len())).id_salt("pairs").default_open(!lost.is_empty()).show(ui, |ui| {
        let rows = lost.into_iter().map(|l| (l, None)).chain(pairs.into_iter().map(|(a, b, l)| (a, Some((b, l)))));
        for (src, to) in rows {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&src).color(if to.is_some() { theme::TEXT } else { theme::WARN }));
                let (now, what) = to.unwrap_or(("Sin pareja".into(), String::new()));
                ui.menu_button(now, |ui| {
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        for p in std::iter::once("").chain(parts.iter().map(String::as_str)) {
                            if ui.button(if p.is_empty() { "Sin pareja" } else { p }).clicked() {
                                chosen = Some((src.clone(), p.to_string()));
                                ui.close();
                            }
                        }
                    });
                });
                ui.label(muted(what));
            });
        }
    });
    if chosen.is_some() {
        app.a_refresh(chosen);
    }
}

fn findings(app: &mut App, ui: &mut Ui) {
    if ui.button("Revisar contactos y horneado").clicked() {
        app.a_diagnose();
    }
    let a = app.an().unwrap();
    let Some((rev, found)) = a.found.clone() else {
        return;
    };
    if rev != a.s.doc.revision {
        ui.label(muted("El clip cambió desde esta revisión."));
    }
    if found.is_empty() {
        ui.colored_label(theme::OK, "Sin problemas: contactos, alcance y horneado dentro de lo tolerado");
    }
    for f in found {
        ui.horizontal_wrapped(|ui| {
            if ui.small_button(format!("{:.0}", f.from)).on_hover_text("Ir a este fotograma").clicked() {
                let a = app.an_mut().unwrap();
                let who = if a.s.doc.contains(&f.id) { Kind::Goal } else { Kind::Joint };
                (a.playing, a.frame, a.sel, a.who) = (false, f.from, Vec::new(), vec![(who, f.id.clone())]);
            }
            if f.fixable && ui.small_button("Corregir").clicked() {
                app.a_fix(&f);
            }
            ui.colored_label(theme::WARN, f.kind.label());
            ui.label(crate::design::upper(&f.message));
        });
    }
}
