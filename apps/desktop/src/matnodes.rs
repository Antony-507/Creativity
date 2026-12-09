//! Node material editor: a floating window with the graph, the chosen node's
//! settings and its picture. «Aplicar a la selección» bakes the maps into the
//! project and puts them in each mesh's SurfaceAppearance, which the path
//! tracer, the 3D view and Roblox all read.

use crate::app::App;
use crate::theme;
use creativity_commands::Command;
use creativity_core::{NodeId, Value};
use creativity_document::Node;
use creativity_scene::scene;
use creativity_texturing::graph::{Graph, Kind, Maps};
use egui::{Color32, Pos2, Rect, Sense, Stroke, Vec2};
use std::path::PathBuf;

const NODE_W: f32 = 150.0;
const ROW: f32 = 20.0;
const HEAD: f32 = 24.0;
const SIZES: [u32; 4] = [256, 512, 1024, 2048];

pub struct Editor {
    pub graph: Graph,
    pub selected: Option<u32>,
    /// Output being dragged towards an input.
    pub wiring: Option<u32>,
    pub size: u32,
    pan: Vec2,
    /// Picture of the chosen node (or of the material), with what it shows.
    preview: Option<(String, egui::TextureHandle)>,
    pub file: Option<PathBuf>,
}

impl Editor {
    pub fn new(graph: Graph) -> Self {
        Editor { graph, selected: None, wiring: None, size: 512, pan: Vec2::ZERO, preview: None, file: None }
    }
}

fn node_rect(origin: Pos2, k: &Kind, pos: [f32; 2]) -> Rect {
    let rows = k.inputs().len().max(1) as f32;
    Rect::from_min_size(origin + Vec2::new(pos[0], pos[1]), Vec2::new(NODE_W, HEAD + rows * ROW + 6.0))
}

fn input_at(r: Rect, i: usize) -> Pos2 {
    Pos2::new(r.left(), r.top() + HEAD + ROW * (i as f32 + 0.5))
}

fn output_at(r: Rect) -> Pos2 {
    Pos2::new(r.right(), r.top() + HEAD + ROW * 0.5)
}

fn wire(p: &egui::Painter, a: Pos2, b: Pos2, color: Color32) {
    let dx = ((b.x - a.x).abs() * 0.5).max(40.0);
    let pts = [a, a + Vec2::new(dx, 0.0), b - Vec2::new(dx, 0.0), b];
    p.add(egui::epaint::CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, Stroke::new(2.0, color)));
}

/// The settings of one node.
fn settings(ui: &mut egui::Ui, k: &mut Kind) -> bool {
    let mut changed = false;
    let mut colour = |ui: &mut egui::Ui, label: &str, c: &mut [f32; 3]| {
        ui.horizontal(|ui| {
            ui.label(label);
            changed |= ui.color_edit_button_rgb(c).changed();
        });
    };
    match k {
        Kind::Color { rgb } => colour(ui, "Color", rgb),
        Kind::Ramp { from, to } => {
            colour(ui, "Desde", from);
            colour(ui, "Hasta", to);
        }
        _ => {}
    }
    match k {
        Kind::Value { v } => changed |= ui.add(egui::Slider::new(v, 0.0..=1.0).text("Valor")).changed(),
        Kind::Noise { scale, octaves, seed } => {
            changed |= ui.add(egui::Slider::new(scale, 1.0..=64.0).text("Escala")).changed();
            changed |= ui.add(egui::Slider::new(octaves, 1..=8).text("Detalle")).changed();
            changed |= ui.add(egui::DragValue::new(seed).prefix("Semilla ")).changed();
        }
        Kind::Cells { scale, seed } => {
            changed |= ui.add(egui::Slider::new(scale, 1.0..=64.0).text("Escala")).changed();
            changed |= ui.add(egui::DragValue::new(seed).prefix("Semilla ")).changed();
        }
        Kind::Bricks { rows, cols, mortar, offset } => {
            changed |= ui.add(egui::Slider::new(rows, 1..=64).text("Filas")).changed();
            changed |= ui.add(egui::Slider::new(cols, 1..=64).text("Columnas")).changed();
            changed |= ui.add(egui::Slider::new(mortar, 0.0..=0.5).text("Junta")).changed();
            changed |= ui.add(egui::Slider::new(offset, 0.0..=1.0).text("Desplazamiento")).changed();
        }
        Kind::Checker { n } => changed |= ui.add(egui::Slider::new(n, 1..=64).text("Casillas")).changed(),
        Kind::Gradient { vertical } => changed |= ui.checkbox(vertical, "Vertical").changed(),
        Kind::Levels { low, high, invert } => {
            changed |= ui.add(egui::Slider::new(low, 0.0..=1.0).text("Negro en")).changed();
            changed |= ui.add(egui::Slider::new(high, 0.0..=1.0).text("Blanco en")).changed();
            changed |= ui.checkbox(invert, "Invertir").changed();
        }
        _ => {}
    }
    changed
}

/// Shows the editor while it is open.
pub fn window(app: &mut App, ctx: &egui::Context) {
    let Some(mut ed) = app.matnodes.take() else { return };
    let mut open = true;
    let mut apply = false;
    let mut message: Option<(String, bool)> = None;
    egui::Window::new("Material por nodos").open(&mut open).default_size([920.0, 560.0]).resizable(true).show(ctx, |ui| {
        ui.horizontal(|ui| {
            let l = ui.label("Nombre").id;
            ui.add(egui::TextEdit::singleline(&mut ed.graph.name).desired_width(140.0)).labelled_by(l);
            let l = ui.label("Tamaño").id;
            egui::ComboBox::from_id_salt("matnodes-size")
                .selected_text(format!("{} px", ed.size))
                .show_ui(ui, |ui| {
                    for s in SIZES {
                        ui.selectable_value(&mut ed.size, s, format!("{s} px"));
                    }
                })
                .response
                .labelled_by(l);
            ui.add(egui::Slider::new(&mut ed.graph.bump, 0.0..=16.0).text("Relieve"));
            ui.separator();
            ui.menu_button("Plantilla", |ui| {
                if ui.button("Ladrillo").clicked() {
                    ed.graph = Graph::brick(&ed.graph.name);
                    ed.selected = None;
                    ui.close();
                }
                if ui.button("Vacío").clicked() {
                    ed.graph = Graph::new(&ed.graph.name);
                    ed.selected = None;
                    ui.close();
                }
            });
            if ui.button("Abrir…").clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("Material por nodos", &["json"]).pick_file() {
                    match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str::<Graph>(&t).map_err(|e| e.to_string())) {
                        Ok(g) => {
                            ed.graph = g;
                            ed.selected = None;
                            ed.file = Some(p);
                        }
                        Err(e) => message = Some((format!("No se pudo abrir: {e}"), true)),
                    }
                }
            }
            if ui.button("Guardar…").clicked() {
                let name = format!("{}.material.json", creativity_graphics::derive::clean(&ed.graph.name));
                if let Some(p) = rfd::FileDialog::new().add_filter("Material por nodos", &["json"]).set_file_name(name).save_file() {
                    let text = serde_json::to_string_pretty(&ed.graph).unwrap_or_default();
                    message = Some(match std::fs::write(&p, text) {
                        Ok(()) => (format!("Material guardado en {}", p.display()), false),
                        Err(e) => (format!("No se pudo guardar: {e}"), true),
                    });
                    ed.file = Some(p);
                }
            }
            apply = ui.button("Aplicar a la selección").on_hover_text("Hornea los mapas en assets/materials del proyecto y los pone en el SurfaceAppearance de cada malla elegida").clicked();
        });
        ui.separator();
        let side = 230.0;
        ui.horizontal_top(|ui| {
            let size = Vec2::new((ui.available_width() - side - 8.0).max(200.0), ui.available_height().max(200.0));
            let (resp, painter) = ui.allocate_painter(size, Sense::click_and_drag());
            canvas(ui, &mut ed, &resp, &painter, &mut message);
            ui.vertical(|ui| {
                ui.set_width(side);
                side_panel(ui, &mut ed);
            });
        });
    });
    if apply {
        app.apply_node_material(&ed.graph, ed.size);
    }
    if let Some((m, e)) = message {
        app.toast(m, e);
    }
    if open {
        app.matnodes = Some(ed);
    }
}

fn canvas(ui: &mut egui::Ui, ed: &mut Editor, resp: &egui::Response, painter: &egui::Painter, message: &mut Option<(String, bool)>) {
    let area = resp.rect;
    let painter = painter.with_clip_rect(area);
    painter.rect_filled(area, 4.0, Color32::from_rgb(28, 29, 32));
    // Dots every 24 points.
    let origin = area.min + ed.pan;
    let step = 24.0;
    let (sx, sy) = (origin.x.rem_euclid(step), origin.y.rem_euclid(step));
    let mut y = area.top() + sy;
    while y < area.bottom() {
        let mut x = area.left() + sx;
        while x < area.right() {
            painter.circle_filled(Pos2::new(x, y), 0.8, Color32::from_gray(60));
            x += step;
        }
        y += step;
    }
    // Background drag pans.
    if resp.dragged_by(egui::PointerButton::Middle) || (resp.dragged_by(egui::PointerButton::Primary) && ed.wiring.is_none()) {
        ed.pan += resp.drag_delta();
    }
    let rects: Vec<(u32, Rect)> = ed.graph.nodes.iter().map(|n| (n.id, node_rect(origin, &n.kind, n.pos))).collect();
    let rect_of = |id: u32| rects.iter().find(|r| r.0 == id).map(|r| r.1);
    for l in &ed.graph.links {
        if let (Some(a), Some(b)) = (rect_of(l.from), rect_of(l.to)) {
            wire(&painter, output_at(a), input_at(b, l.input), Color32::from_rgb(170, 180, 200));
        }
    }
    let pointer = ui.input(|i| i.pointer.interact_pos());
    let released = ui.input(|i| i.pointer.any_released());
    let mut drop_on: Option<(u32, usize)> = None;
    let mut remove: Option<u32> = None;
    let nodes: Vec<(u32, Kind, Rect)> = ed.graph.nodes.iter().map(|n| (n.id, n.kind.clone(), rect_of(n.id).unwrap())).collect();
    for (id, kind, r) in nodes {
        let body = ui.interact(r, resp.id.with(("matnode", id)), Sense::click_and_drag());
        if body.clicked() || body.drag_started() {
            ed.selected = Some(id);
        }
        if body.dragged() && ed.wiring.is_none() {
            if let Some(n) = ed.graph.node_mut(id) {
                n.pos[0] += body.drag_delta().x;
                n.pos[1] += body.drag_delta().y;
            }
        }
        body.context_menu(|ui| {
            if ui.add_enabled(kind != Kind::Output, egui::Button::new("Quitar nodo")).clicked() {
                remove = Some(id);
                ui.close();
            }
        });
        let selected = ed.selected == Some(id);
        painter.rect_filled(r, 5.0, Color32::from_rgb(48, 50, 56));
        let head = Rect::from_min_size(r.min, Vec2::new(r.width(), HEAD));
        let tone = if kind == Kind::Output { Color32::from_rgb(150, 80, 50) } else if kind.inputs().is_empty() { Color32::from_rgb(60, 110, 90) } else { Color32::from_rgb(70, 80, 130) };
        painter.rect_filled(head, egui::CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 }, tone);
        painter.text(head.left_center() + Vec2::new(8.0, 0.0), egui::Align2::LEFT_CENTER, kind.label(), egui::FontId::proportional(12.0), theme::TEXT);
        painter.rect_stroke(r, 5.0, Stroke::new(if selected { 2.0 } else { 1.0 }, if selected { theme::ACCENT } else { Color32::from_gray(80) }), egui::StrokeKind::Inside);
        for (i, name) in kind.inputs().iter().enumerate() {
            let at = input_at(r, i);
            let socket = ui.interact(Rect::from_center_size(at, Vec2::splat(14.0)), resp.id.with(("matin", id, i)), Sense::click());
            painter.circle_filled(at, 5.0, if socket.hovered() { theme::ACCENT } else { Color32::from_rgb(200, 200, 120) });
            painter.text(at + Vec2::new(10.0, 0.0), egui::Align2::LEFT_CENTER, *name, egui::FontId::proportional(11.0), theme::MUTED);
            if socket.clicked() {
                ed.graph.disconnect(id, i);
            }
            if released && ed.wiring.is_some() && pointer.is_some_and(|p| p.distance(at) < 12.0) {
                drop_on = Some((id, i));
            }
        }
        if kind.has_output() {
            let at = output_at(r);
            let socket = ui.interact(Rect::from_center_size(at, Vec2::splat(14.0)), resp.id.with(("matout", id)), Sense::drag());
            painter.circle_filled(at, 5.0, if socket.hovered() { theme::ACCENT } else { Color32::from_rgb(120, 200, 160) });
            if socket.drag_started() {
                ed.wiring = Some(id);
            }
        }
    }
    if let (Some(from), Some(p)) = (ed.wiring, pointer) {
        if let Some(r) = rect_of(from) {
            wire(&painter, output_at(r), p, theme::ACCENT);
        }
    }
    if let (Some(from), Some((to, input))) = (ed.wiring, drop_on) {
        if let Err(e) = ed.graph.connect(from, to, input) {
            *message = Some((format!("No se puede conectar: {e}"), true));
        }
    }
    if released {
        ed.wiring = None;
    }
    if let Some(id) = remove {
        ed.graph.remove(id);
        if ed.selected == Some(id) {
            ed.selected = None;
        }
    }
    let at = pointer.unwrap_or(area.center()) - origin;
    resp.context_menu(|ui| {
        ui.label(egui::RichText::new("Añadir nodo").strong());
        for k in Kind::palette() {
            if ui.button(k.label()).clicked() {
                let id = ed.graph.add(k, [at.x, at.y]);
                ed.selected = Some(id);
                ui.close();
            }
        }
    });
    if ed.graph.nodes.len() == 1 {
        painter.text(area.center_bottom() - Vec2::new(0.0, 24.0), egui::Align2::CENTER_CENTER, "Clic derecho para añadir nodos; arrastra de una salida a una entrada para unirlos", egui::FontId::proportional(12.0), theme::MUTED);
    }
}

fn side_panel(ui: &mut egui::Ui, ed: &mut Editor) {
    let shown = ed.selected.filter(|s| ed.graph.node(*s).is_some()).or(ed.graph.output());
    let Some(id) = shown else { return };
    let key = format!("{id}|{:?}|{:?}", ed.graph.nodes, ed.graph.links);
    if ed.preview.as_ref().is_none_or(|(k, _)| *k != key) {
        let side = 128;
        let rgba: Vec<u8> = ed.graph.image(id, side).iter().flat_map(|c| [c[0], c[1], c[2]].map(|v| (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8).into_iter().chain([255])).collect();
        let img = egui::ColorImage::from_rgba_unmultiplied([side as usize, side as usize], &rgba);
        let tex = ui.ctx().load_texture("matnodes-preview", img, egui::TextureOptions::LINEAR);
        ed.preview = Some((key, tex));
    }
    let label = ed.graph.node(id).map(|n| n.kind.label()).unwrap_or_default();
    ui.label(egui::RichText::new(label).strong());
    if let Some((_, t)) = &ed.preview {
        ui.image((t.id(), Vec2::splat(side_width(ui))));
    }
    if let Some(n) = ed.graph.node_mut(id) {
        settings(ui, &mut n.kind);
    }
    if ed.graph.node(id).is_some_and(|n| n.kind != Kind::Output) && ui.button("Quitar nodo").clicked() {
        ed.graph.remove(id);
        ed.selected = None;
    }
}

fn side_width(ui: &egui::Ui) -> f32 {
    ui.available_width().min(200.0)
}

/// Meshes the material goes on: those chosen, and those inside chosen models.
pub fn targets(doc: &creativity_document::Document, sel: &[NodeId]) -> Vec<NodeId> {
    let mut out: Vec<NodeId> = Vec::new();
    for s in sel {
        let mut add = |id: NodeId| {
            if doc.nodes.get(&id).is_some_and(|n| n.class == "MeshPart") && !out.contains(&id) {
                out.push(id);
            }
        };
        match doc.nodes.get(s).map(|n| n.class.as_str()) {
            Some("SurfaceAppearance") => {
                if let Some(p) = doc.nodes[s].parent.clone() {
                    add(p);
                }
            }
            Some("MeshPart") => add(s.clone()),
            _ => scene::parts(doc, s).into_iter().for_each(&mut add),
        }
    }
    out
}

impl App {
    pub fn open_node_material(&mut self) {
        if self.matnodes.is_none() {
            self.matnodes = Some(Editor::new(Graph::brick("Ladrillo")));
        }
    }

    /// Bakes `graph` and puts its maps in each selected mesh's
    /// SurfaceAppearance, in one undo step. Returns the files written.
    pub fn apply_node_material(&mut self, graph: &Graph, size: u32) -> Option<Vec<String>> {
        let res = (|| -> Result<(Vec<String>, Command), String> {
            let sp = self.sp().ok_or("abre una escena 3D")?;
            let meshes = targets(&sp.s.doc, &sp.sel);
            if meshes.is_empty() {
                return Err("selecciona una malla o un modelo con mallas: el material por nodos va en su SurfaceAppearance".into());
            }
            let maps: Maps = graph.evaluate(size)?;
            let files = maps.pngs().map_err(|e| e.to_string())?;
            let all: Vec<u8> = files.iter().flat_map(|f| f.1.iter().copied()).collect();
            let hash = &creativity_assets::sha256_hex(&all)[..10];
            let stem = creativity_graphics::derive::clean(&graph.name);
            let mut rels = Vec::new();
            for (suffix, bytes) in &files {
                let rel = format!("assets/materials/{stem}-{hash}_{suffix}.png");
                let path = sp.s.project.resolve(&rel).map_err(|e| e.to_string())?;
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                }
                std::fs::write(&path, bytes).map_err(|e| format!("no se pudo guardar {}: {e}", path.display()))?;
                rels.push(rel);
            }
            let props = [("ColorFile", &rels[0]), ("RoughnessFile", &rels[1]), ("MetalnessFile", &rels[2]), ("NormalFile", &rels[3])];
            let d = &sp.s.doc;
            let mut cmds = Vec::new();
            for m in &meshes {
                match scene::surface(d, &d.nodes[m]) {
                    Some(s) => {
                        for (p, rel) in props {
                            cmds.push(Command::SetProperty { id: s.id.clone(), property: p.into(), value: Some(Value::String(rel.clone())) });
                        }
                        cmds.push(Command::SetProperty { id: s.id.clone(), property: "NormalY".into(), value: None });
                    }
                    None => {
                        let mut n = Node::new("SurfaceAppearance", &graph.name);
                        for (p, rel) in props {
                            n = n.prop(p, Value::String(rel.clone()));
                        }
                        cmds.push(Command::CreateNode { node: n, parent: Some(m.clone()), index: None });
                    }
                }
            }
            Ok((rels, Command::Group { label: format!("Material «{}»", graph.name), commands: cmds }))
        })();
        match res {
            Ok((rels, cmd)) => {
                self.s_exec(cmd);
                self.toast(format!("Material «{}» aplicado", graph.name), false);
                Some(rels)
            }
            Err(e) => {
                self.toast(format!("No se pudo aplicar el material: {e}"), true);
                None
            }
        }
    }
}
