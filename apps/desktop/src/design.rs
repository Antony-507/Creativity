//! Design panel: components, tokens, simulated states, responsive rehearsal,
//! and the Figma import dialog.

use crate::app::{App, LeftTab};
use crate::canvas::View;
use crate::{inspector, theme};
use creativity_commands::Command;
use creativity_core::{Color3, NodeId, Value, ValueKind};
use creativity_document::{Document, BASE_MODE};
use creativity_ui_editor::{figma, luau, ops, rehearsal, templates};
use egui::{RichText, Ui};
use std::collections::BTreeSet;
use std::rc::Rc;

pub struct FigmaDialog {
    pub import: figma::Import,
    pub file: String,
    pub parent: NodeId,
    pub take: BTreeSet<(NodeId, String)>,
}

/// Text fields of the panel.
#[derive(Default)]
pub struct Inputs {
    pub token: String,
    pub token_kind: usize,
    pub mode: String,
    pub scenario: String,
    pub variant: String,
}

const TOKEN_KINDS: [(&str, ValueKind); 3] = [("Color", ValueKind::Color3), ("Número", ValueKind::Number), ("Texto", ValueKind::String)];

impl App {
    pub fn doc(&self) -> Option<&Document> {
        self.open.as_ref().map(|o| &o.s.doc)
    }

    /// The document as edited right now: in a simulated state, that state.
    pub fn view_doc(&self) -> Option<Rc<Document>> {
        Some(self.view()?.shown.clone())
    }

    /// What the window draws of the document, worked out once per change.
    pub fn view(&self) -> Option<Rc<View>> {
        let o = self.open.as_ref()?;
        let key = (o.s.doc.revision, self.scenario.clone(), self.long_text, self.preset);
        let mut slot = o.view.borrow_mut();
        if slot.as_ref().is_none_or(|v| v.key != key) {
            *slot = Some(Rc::new(View::new(&o.s.doc, key)));
        }
        slot.clone()
    }

    /// Run an operation and report why it was refused. Returns success.
    pub fn design(&mut self, op: impl FnOnce(&Document) -> Result<Command, String>) -> bool {
        let Some(d) = self.doc() else { return false };
        match op(d) {
            Ok(c) => {
                self.exec_document(c);
                true
            }
            Err(e) => {
                self.toast(upper(&e), true);
                false
            }
        }
    }

    pub fn show_design(&mut self) {
        self.show_left(LeftTab::Design);
    }

    pub fn make_component(&mut self) {
        let Some(id) = self.selected.clone() else {
            self.toast("Selecciona primero el objeto que será el componente", true);
            return;
        };
        if self.design(|d| ops::make_component(d, &id)) {
            self.show_design();
        }
    }

    pub fn insert_instance(&mut self, main: &NodeId) {
        let Some(d) = self.doc() else { return };
        let parent = d.get(main).and_then(|n| n.parent.clone());
        match ops::instantiate(d, main, parent) {
            Ok((id, c)) => {
                self.exec_document(Command::Group { label: c.label(), commands: vec![shift(c)] });
                self.select(id);
            }
            Err(e) => self.toast(upper(&e), true),
        }
    }

    pub fn detach(&mut self) {
        if let Some(root) = self.selected_instance() {
            self.design(|d| ops::detach(d, &root));
        }
    }

    pub fn reset_instance(&mut self) {
        if let Some(root) = self.selected_instance() {
            self.design(|d| ops::reset(d, &root));
        }
    }

    pub fn selected_instance(&self) -> Option<NodeId> {
        ops::instance_root(self.doc()?, self.selected.as_ref()?)
    }

    pub fn select(&mut self, id: NodeId) {
        if self.doc().is_some_and(|d| d.contains(&id)) {
            self.selected = Some(id);
            self.reveal = true;
        }
    }

    /// The ScreenGui that holds the selection, or the first one.
    pub fn screen_gui(&self) -> Option<NodeId> {
        let d = self.doc()?;
        let mut cur = self.selected.clone();
        while let Some(c) = cur {
            let n = d.get(&c)?;
            if n.class == "ScreenGui" {
                return Some(c);
            }
            cur = n.parent.clone();
        }
        d.roots.iter().find(|r| d.nodes[*r].class == "ScreenGui").cloned()
    }

    pub fn insert_template(&mut self, id: &str) {
        let Some(t) = templates::template(id) else {
            return;
        };
        let Some(gui) = self.screen_gui() else {
            self.toast("Inserta primero un ScreenGui", true);
            return;
        };
        let (root, c) = t.insert(gui);
        self.exec_document(c);
        self.select(root);
    }

    pub fn rehearse(&mut self) {
        let Some(d) = self.doc() else { return };
        let f = rehearsal::rehearse(d);
        let msg = if f.is_empty() { "Ensayo sin problemas en todas las pantallas".to_string() } else { format!("Ensayo: {} problemas", f.len()) };
        self.findings = Some(f);
        self.toast(msg, false);
        self.show_design();
    }

    pub fn export_luau(&mut self) {
        let Some(o) = &self.open else { return };
        let dir = o.s.project.root.join("exports").join("luau");
        match luau::write_all(&o.s.doc, &dir) {
            Ok((files, warnings)) => {
                for w in warnings {
                    self.toast(upper(&w), true);
                }
                self.toast(format!("{} archivos Luau en {}", files.len(), dir.display()), false);
            }
            Err(e) => self.toast(upper(&e), true),
        }
    }

    pub fn import_figma_dialog(&mut self) {
        if self.open.is_none() {
            return;
        }
        let Some(file) = rfd::FileDialog::new().set_title("Importar de Figma").add_filter("Figma (JSON)", &["json"]).pick_file() else {
            return;
        };
        self.import_figma(&file);
    }

    pub fn import_figma(&mut self, file: &std::path::Path) {
        let Some(parent) = self.screen_gui() else {
            self.toast("Inserta primero un ScreenGui", true);
            return;
        };
        match std::fs::read(file).map_err(|e| e.to_string()).and_then(|b| figma::parse(&b)) {
            Ok(import) => {
                let file = file.file_name().unwrap_or_default().to_string_lossy().to_string();
                self.figma = Some(FigmaDialog { import, file, parent, take: BTreeSet::new() })
            }
            Err(e) => self.toast(format!("No se pudo importar: {e}"), true),
        }
    }

    pub fn apply_figma(&mut self) {
        let Some(dlg) = self.figma.take() else { return };
        let Some(o) = &self.open else { return };
        let merge = match figma::merge(&o.s.doc, &dlg.import, &dlg.parent, &dlg.take) {
            Ok(m) => m,
            Err(e) => return self.toast(upper(&e), true),
        };
        if let Err(e) = dlg.import.write_images(&o.s.project) {
            return self.toast(upper(&e), true);
        }
        if let Ok(cat) = creativity_assets::Catalog::open(&o.s.project) {
            for rel in dlg.import.images.keys() {
                let _ = cat.register(&o.s.project, rel);
            }
        }
        self.library = None;
        let msg = match merge.command {
            Some(c) => {
                self.exec_document(c);
                format!("Figma: {} nuevos, {} actualizados, {} eliminados", merge.created, merge.updated, merge.removed)
            }
            None => "Figma: ya estaba al día".into(),
        };
        self.toast(msg, false);
        if let Some(r) = merge.root {
            self.select(r);
        }
    }

    /// Keep Studio's values in a hidden copy and send Creativity's.
    pub fn conflict_as_variant(&mut self, node: &NodeId) {
        let keys: Vec<(String, Option<Value>)> = self.conflicts.iter().filter(|c| &c.node_id == node && !c.key.starts_with('$')).map(|c| (c.key.clone(), c.studio.clone())).collect();
        let Some(d) = self.doc() else { return };
        match ops::duplicate_with(d, node, &keys) {
            Ok((id, c)) => {
                self.exec_document(c);
                for (k, _) in keys {
                    self.resolutions.insert((node.clone(), k), creativity_sync::Resolution::KeepCreativity);
                }
                self.select(id);
                self.toast("La versión de Studio queda en una copia oculta", false);
            }
            Err(e) => self.toast(upper(&e), true),
        }
    }
}

pub fn uses(n: usize) -> String {
    if n == 1 {
        "1 uso".into()
    } else {
        format!("{n} usos")
    }
}

pub fn upper(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Offset a new instance so it does not hide the main.
fn shift(c: Command) -> Command {
    let Command::Group { label, mut commands } = c else {
        return c;
    };
    if let Some(Command::CreateNode { node, .. }) = commands.first_mut() {
        let mut p = node.get("Position").and_then(Value::as_udim2).unwrap_or(creativity_core::UDim2::from_offset(0, 0));
        p.x.offset += 24;
        p.y.offset += 24;
        node.properties.insert("Position".into(), Value::UDim2(p));
    }
    Command::Group { label, commands }
}

fn section(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    egui::CollapsingHeader::new(RichText::new(name).font(theme::bold(12.5))).default_open(true).show_unindented(ui, |ui| {
        add(ui);
        ui.add_space(8.0);
    });
}

fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).small().color(theme::MUTED));
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let Some(doc) = app.doc().cloned() else {
        return;
    };
    section(ui, "Componentes", |ui| components(app, ui, &doc));
    section(ui, "Tokens", |ui| tokens(app, ui, &doc));
    section(ui, "Estados", |ui| scenarios(app, ui, &doc));
    section(ui, "Ensayo en pantallas", |ui| rehearsal_list(app, ui));
}

fn components(app: &mut App, ui: &mut Ui, doc: &Document) {
    let all = ops::components(doc);
    if all.is_empty() {
        hint(ui, "Un componente se reutiliza: al cambiarlo cambian todas sus instancias.");
    }
    for (id, c) in all {
        let n = ops::instances(doc, id).len();
        ui.horizontal(|ui| {
            if ui.selectable_label(app.selected.as_ref() == Some(id), &c.name).on_hover_text("Ir al componente").clicked() {
                app.select(id.clone());
            }
            ui.label(RichText::new(if n == 1 { "1 instancia".into() } else { format!("{n} instancias") }).small().color(theme::MUTED));
            if ui.small_button("Insertar").on_hover_text(format!("Insertar una instancia de {}", c.name)).clicked() {
                app.insert_instance(id);
            }
        });
    }
    hint(ui, "Para crear uno, selecciona un objeto y pulsa «Crear» arriba.");
}

fn tokens(app: &mut App, ui: &mut Ui, doc: &Document) {
    let d = &doc.design;
    ui.horizontal(|ui| {
        ui.label("Modo");
        egui::ComboBox::from_id_salt("token-mode").width(100.0).selected_text(d.active_mode()).show_ui(ui, |ui| {
            for m in std::iter::once(None).chain(d.modes.iter().map(Some)) {
                let name = m.map_or(BASE_MODE, |s| s.as_str());
                if ui.selectable_label(d.active_mode() == name, name).clicked() {
                    app.exec_document(ops::set_mode(doc, m.map(|s| s.as_str())));
                }
            }
        });
    });
    for name in d.tokens.keys() {
        let Some(v) = d.resolve(name) else { continue };
        let uses = doc.nodes.values().flat_map(|n| n.meta.bindings.values()).filter(|t| *t == name).count();
        ui.horizontal(|ui| {
            ui.add_sized([90.0, 18.0], egui::Label::new(name).truncate()).on_hover_text(crate::design::uses(uses));
            if let Some(v) = inspector::edit_value(ui, &format!("token {name}"), v.kind(), None, Some(v), false) {
                if let Ok(c) = ops::set_token(doc, name, v) {
                    app.exec_document_coalesced(c, Some(&format!("token:{name}")));
                }
            }
            if theme::icon_button(ui, "x", &format!("Eliminar el token {name} (los objetos conservan su valor)"), true).clicked() {
                app.exec_document(ops::delete_token(doc, name));
            }
        });
    }
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.inputs.token).hint_text("Nombre").desired_width(90.0));
        egui::ComboBox::from_id_salt("token-kind").width(70.0).selected_text(TOKEN_KINDS[app.inputs.token_kind].0).show_ui(ui, |ui| {
            for (i, (n, _)) in TOKEN_KINDS.iter().enumerate() {
                ui.selectable_value(&mut app.inputs.token_kind, i, *n);
            }
        });
        if ui.button("Añadir").on_hover_text("Añadir token").clicked() {
            let name = app.inputs.token.trim().to_string();
            let v = match TOKEN_KINDS[app.inputs.token_kind].1 {
                ValueKind::Color3 => Value::Color3(Color3::rgb8(0, 120, 215)),
                ValueKind::Number => Value::Number(14.0),
                _ => Value::String("Texto".into()),
            };
            if d.tokens.contains_key(&name) {
                app.toast("Ya hay un token con ese nombre", true);
            } else if app.design(|d| ops::set_token(d, &name, v)) {
                app.inputs.token.clear();
            }
        }
    });
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.inputs.mode).hint_text("Modo (p. ej. Noche)").desired_width(140.0));
        if ui.button("Añadir modo").clicked() {
            let name = app.inputs.mode.clone();
            if app.design(|d| ops::add_mode(d, &name)) {
                app.inputs.mode.clear();
            }
        }
    });
    hint(ui, "Para usar uno: clic derecho sobre el nombre de la propiedad.");
}

fn scenarios(app: &mut App, ui: &mut Ui, doc: &Document) {
    ui.radio_value(&mut app.scenario, None, "Diseño base");
    for s in &doc.design.scenarios {
        ui.horizontal(|ui| {
            ui.radio_value(&mut app.scenario, Some(s.name.clone()), &s.name);
            ui.label(RichText::new(format!("{} cambios", s.overrides.len())).small().color(theme::MUTED));
            if theme::icon_button(ui, "x", &format!("Eliminar el estado {}", s.name), true).clicked() {
                app.exec_document(ops::delete_scenario(doc, &s.name));
                app.scenario = None;
            }
        });
    }
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.inputs.scenario).hint_text("Estado (p. ej. Sin vida)").desired_width(140.0));
        if ui.button("Añadir estado").clicked() {
            let name = app.inputs.scenario.trim().to_string();
            if app.design(|d| ops::add_scenario(d, &name)) {
                app.inputs.scenario.clear();
                app.scenario = Some(name);
            }
        }
    });
    hint(ui, "Con un estado activo, los cambios se guardan en él y no llegan a Studio.");
}

fn rehearsal_list(app: &mut App, ui: &mut Ui) {
    let Some(found) = app.findings.clone() else {
        hint(ui, "Pulsa «Ensayar» arriba: prueba cinco pantallas, cada estado y textos un 40 % más largos.");
        return;
    };
    if found.is_empty() {
        ui.colored_label(theme::OK, "Sin problemas");
    }
    for f in found {
        let r = ui.add(egui::Button::selectable(app.selected.as_ref() == Some(&f.node), format!("{}: {}", f.kind.label(), f.name)).wrap());
        if r.clicked() {
            if let Some(i) = rehearsal::SCREENS.iter().position(|(n, ..)| f.cases.first().is_some_and(|c| c.starts_with(n))) {
                app.preset = i;
                app.fit();
            }
            let case = f.cases.first().cloned().unwrap_or_default();
            app.long_text = case.ends_with("texto largo");
            app.scenario = app.doc().and_then(|d| d.design.scenarios.iter().find(|s| case.contains(&format!(", {}", s.name))).map(|s| s.name.clone()));
            app.select(f.node.clone());
        }
        let more = if f.cases.len() > 1 { format!(" y {} casos más", f.cases.len() - 1) } else { String::new() };
        r.on_hover_text(f.cases.join("\n"));
        hint(ui, &format!("{}. {}{more}", upper(&f.detail), f.cases.first().map_or("", |c| c.as_str())));
    }
}

/// Component section of the Properties panel.
pub fn component_section(app: &mut App, ui: &mut Ui, id: &NodeId) {
    let Some(doc) = app.doc().cloned() else {
        return;
    };
    if let Some(c) = doc.get(id).and_then(|n| n.meta.component.as_ref()) {
        ui.separator();
        ui.label(RichText::new(format!("Componente {}", c.name)).strong());
        ui.label(format!("{} instancias, {} variantes", ops::instances(&doc, id).len(), c.variants.len()));
        for v in &c.variants {
            ui.horizontal(|ui| {
                ui.label(&v.name);
                if theme::icon_button(ui, "x", &format!("Eliminar la variante {}", v.name), true).clicked() {
                    app.design(|d| ops::delete_variant(d, id, &v.name));
                }
            });
        }
        for e in &c.exposed {
            ui.horizontal(|ui| {
                ui.label(format!("set{}", luau::ident(&e.name)));
                if theme::icon_button(ui, "x", "Quitar del código Luau", true).clicked() {
                    app.design(|d| ops::expose(d, &e.node, &e.property, false));
                }
            });
        }
        ui.horizontal(|ui| {
            if ui.button("Insertar instancia").clicked() {
                app.insert_instance(id);
            }
            if ui.button("Quitar componente").on_hover_text("Las instancias quedan como objetos normales").clicked() {
                app.design(|d| ops::remove_component(d, id));
            }
        });
        return;
    }
    let Some(root) = ops::instance_root(&doc, id) else {
        return;
    };
    let Some(main) = doc.nodes[&root].meta.source.clone() else {
        return;
    };
    let Some(c) = doc.get(&main).and_then(|n| n.meta.component.as_ref()) else {
        return;
    };
    ui.separator();
    ui.label(RichText::new(format!("Instancia de {}", c.name)).strong());
    let current = doc.nodes[&root].meta.variant.clone();
    ui.horizontal(|ui| {
        ui.label("Variante");
        egui::ComboBox::from_id_salt("variant").width(120.0).selected_text(current.as_deref().unwrap_or(BASE_MODE)).show_ui(ui, |ui| {
            for v in std::iter::once(None).chain(c.variants.iter().map(|v| Some(v.name.as_str()))) {
                if ui.selectable_label(current.as_deref() == v, v.unwrap_or(BASE_MODE)).clicked() {
                    app.design(|d| ops::apply_variant(d, &root, v));
                }
            }
        });
    });
    let changes = ops::differences(&doc, &root).len();
    if changes > 0 {
        ui.label(RichText::new(format!("{changes} propiedades propias")).small().color(theme::MUTED));
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut app.inputs.variant).hint_text(current.as_deref().unwrap_or("Nombre de variante")).desired_width(120.0));
            if ui.button("Guardar variante").clicked() {
                let typed = app.inputs.variant.trim().to_string();
                let name = if typed.is_empty() { current.clone().unwrap_or_default() } else { typed };
                if app.design(|d| ops::save_variant(d, &root, &name)) {
                    app.inputs.variant.clear();
                }
            }
        });
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button("Ir al componente").clicked() {
            app.select(main.clone());
        }
    });
}

/// Right-click menu of a property name.
pub fn property_menu(app: &mut App, ui: &mut Ui, id: &NodeId, property: &str, value: Option<&Value>) {
    let Some(doc) = app.doc().cloned() else {
        return;
    };
    let node = &doc.nodes[id];
    let bound = node.meta.bindings.get(property);
    if ops::overridden(&doc, id, property) && ui.button("Volver al valor del componente").clicked() {
        let main = node.meta.source.as_ref().and_then(|s| doc.get(s)).and_then(|m| m.get(property)).cloned();
        app.exec_document(Command::SetProperty { id: id.clone(), property: property.into(), value: main });
        ui.close();
    }
    let fits: Vec<&String> = doc.design.tokens.keys().filter(|t| doc.design.resolve(t).is_some_and(|v| creativity_roblox::validate_property(&node.class, property, v).is_ok())).collect();
    ui.add_enabled_ui(!fits.is_empty(), |ui| {
        ui.menu_button("Usar token", |ui| {
            for t in fits {
                if ui.selectable_label(bound == Some(t), t).clicked() {
                    app.design(|d| ops::bind_token(d, id, property, Some(t)));
                    ui.close();
                }
            }
        });
    });
    if let Some(v) = value {
        if ui.button("Crear token con este valor").clicked() {
            let mut name = property.to_string();
            let mut i = 2;
            while doc.design.tokens.contains_key(&name) {
                name = format!("{property} {i}");
                i += 1;
            }
            app.design(|d| {
                let set = ops::set_token(d, &name, v.clone())?;
                let mut next = d.clone();
                set.clone().apply(&mut next).map_err(|e| e.to_string())?;
                let bind = ops::bind_token(&next, id, property, Some(&name))?;
                Ok(Command::Group { label: format!("Crear token {name}"), commands: vec![set, bind] })
            });
            app.show_design();
            ui.close();
        }
    }
    if bound.is_some() && ui.button("Dejar de usar el token").clicked() {
        app.design(|d| ops::bind_token(d, id, property, None));
        ui.close();
    }
    if let Some(main) = ops::main_of(&doc, id) {
        let on = doc.nodes[&main].meta.component.as_ref().is_some_and(|c| c.exposed.iter().any(|e| &e.node == id && e.property == property));
        if ui.button(if on { "Quitar del código Luau" } else { "Exponer en Luau" }).clicked() {
            app.design(|d| ops::expose(d, id, property, !on));
            ui.close();
        }
    }
    ui.separator();
    ui.menu_button("Opciones avanzadas", |ui| {
        if let Some(v) = value {
            for (label, text) in [("Copiar valor como Luau", creativity_ui_editor::code::value_source(v)), ("Copiar valor (JSON)", serde_json::to_string(v).unwrap_or_default())] {
                if ui.button(label).clicked() {
                    ui.ctx().copy_text(text);
                    ui.close();
                }
            }
        }
        if ui.add_enabled(node.get(property).is_some(), egui::Button::new("Volver al valor de Roblox")).on_hover_text("Quita el valor propio; Roblox usa el suyo por defecto").clicked() {
            app.exec(Command::SetProperty { id: id.clone(), property: property.into(), value: None });
            ui.close();
        }
        if ui.button("Ver en el código").clicked() {
            app.show_left(LeftTab::Code);
            ui.close();
        }
    });
}

pub fn figma_dialog(app: &mut App, ctx: &egui::Context) {
    let Some(dlg) = &app.figma else { return };
    let Some(doc) = app.doc() else { return };
    let merge = match figma::merge(doc, &dlg.import, &dlg.parent, &dlg.take) {
        Ok(m) => m,
        Err(e) => {
            app.figma = None;
            app.toast(upper(&e), true);
            return;
        }
    };
    // Conflicts with every choice cleared, so a chosen one stays listed.
    let conflicts = figma::merge(doc, &dlg.import, &dlg.parent, &BTreeSet::new()).map(|m| m.conflicts).unwrap_or_default();
    let (notes, file, total, mut take) = (dlg.import.notes.clone(), dlg.file.clone(), dlg.import.len(), dlg.take.clone());
    let (mut apply, mut cancel) = (false, false);
    egui::Modal::new(egui::Id::unique("creativity-figma")).show(ctx, |ui| {
        ui.set_width(560.0);
        ui.heading("Importar de Figma");
        ui.label(format!("{file}: {total} objetos. {} nuevos, {} por actualizar, {} por eliminar.", merge.created, merge.updated, merge.removed));
        if merge.kept_deleted > 0 {
            ui.label(format!("{} objetos que borraste aquí no se recuperan.", merge.kept_deleted));
        }
        egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
            if !conflicts.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new(format!("{} cambios en los dos lados", conflicts.len())).strong().color(theme::WARN));
                for c in &conflicts {
                    let key = (c.node.clone(), c.key.clone());
                    let what = if c.key == figma::REMOVED { format!("{}: eliminado en Figma", c.name) } else { format!("{}.{}", c.name, c.key) };
                    ui.horizontal(|ui| {
                        ui.label(what);
                        let mut figma_wins = take.contains(&key);
                        if ui.selectable_label(!figma_wins, "Conservar lo mío").clicked() {
                            figma_wins = false;
                        }
                        if ui.selectable_label(figma_wins, "Usar Figma").clicked() {
                            figma_wins = true;
                        }
                        if figma_wins {
                            take.insert(key);
                        } else {
                            take.remove(&key);
                        }
                    });
                }
            }
            for (level, title, color) in [(figma::Level::Lost, "No se importa", theme::ERR), (figma::Level::Approximate, "Se importa con diferencias", theme::WARN)] {
                let list: Vec<_> = notes.iter().filter(|n| n.level == level).collect();
                if !list.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new(format!("{title} ({})", list.len())).strong().color(color));
                    for n in list {
                        ui.label(format!("{}: {}", n.name, n.message));
                    }
                }
            }
            if notes.is_empty() && conflicts.is_empty() {
                ui.colored_label(theme::OK, "Todo tiene equivalente en Roblox");
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            apply = ui.add(egui::Button::new(RichText::new("Importar").color(egui::Color32::WHITE)).fill(theme::SELECT)).clicked();
            cancel = ui.button("Cancelar").clicked();
        });
    });
    if let Some(d) = &mut app.figma {
        d.take = take;
    }
    if apply {
        app.apply_figma();
    } else if cancel || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.figma = None;
    }
}
