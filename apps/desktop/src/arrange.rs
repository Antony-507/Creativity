//! Align, distribute, nudge and select several interface objects at once.

use crate::app::{App, PRESETS};
use creativity_core::NodeId;
use creativity_ui_editor::arrange::{self, Align};
use creativity_ui_editor::layout::R;

impl App {
    /// The device screen, in its own units.
    pub fn device(&self) -> R {
        let (_, w, h) = PRESETS[self.preset];
        R { x: 0.0, y: 0.0, w, h }
    }

    /// Select these objects, the first one as the main selection.
    pub fn set_selection(&mut self, ids: Vec<NodeId>) {
        self.selected = ids.first().cloned();
        self.also = ids.into_iter().skip(1).collect();
        self.also_of = self.selected.clone();
        self.reveal = true;
    }

    pub fn align_selected(&mut self, how: Align) {
        let ids = self.selection();
        let Some(view) = self.view() else { return };
        match arrange::align(&view.shown, view.placed(), self.device(), &ids, how) {
            Some(c) => self.exec(c),
            None if ids.is_empty() => self.toast("Selecciona lo que quieres alinear", true),
            None => {}
        }
    }

    pub fn distribute_selected(&mut self, horizontal: bool) {
        let ids = self.selection();
        let Some(view) = self.view() else { return };
        match arrange::distribute(&view.shown, view.placed(), &ids, horizontal) {
            Some(c) => self.exec(c),
            None if ids.len() < 3 => self.toast("Para distribuir hacen falta tres objetos o más", true),
            None => {}
        }
    }

    /// Arrow keys: the whole selection moves, coalesced into one undo step per key run.
    pub fn nudge_selected(&mut self, dx: i32, dy: i32) {
        let ids = self.selection();
        let Some(doc) = self.view_doc() else { return };
        let moves: Vec<_> = ids.iter().filter(|i| doc.get(i).is_some_and(|n| !n.meta.locked && creativity_roblox::is_gui_object(&n.class))).map(|i| (i.clone(), dx as f32, dy as f32)).collect();
        if let Some(c) = arrange::move_by(&doc, &moves, "Mover con el teclado") {
            let key = format!("nudge:{}", ids.iter().map(|i| i.as_str()).collect::<Vec<_>>().join(","));
            self.exec_coalesced(c, Some(&key));
        }
    }

    /// Shift+A: the selection in a row or column, as auto layout.
    pub fn add_auto_layout_selected(&mut self) {
        let ids = self.selection();
        let Some(view) = self.view() else { return };
        match creativity_ui_editor::autolayout::add_auto_layout(&view.shown, view.placed(), self.device(), &ids) {
            Ok((c, frame)) => {
                self.exec(c);
                self.set_selection(vec![frame]);
                self.toast("Disposición automática añadida: arrastra los huecos rosas para cambiar el espaciado y los bordes para los márgenes", false);
            }
            Err(e) => self.toast(e, true),
        }
    }

    /// Alt+A/H/D/W/V/S align; Alt+Shift+H/V distribute.
    pub fn arrange_shortcuts(&mut self, ctx: &egui::Context) {
        use egui::Key;
        if ctx.input(|i| i.modifiers.shift && !i.modifiers.alt && !i.modifiers.command && i.key_pressed(Key::A)) {
            self.add_auto_layout_selected();
        }
        let (align, dist) = ctx.input(|i| {
            if !i.modifiers.alt || i.modifiers.command {
                return (None, None);
            }
            if i.modifiers.shift {
                return (None, [(Key::H, true), (Key::V, false)].into_iter().find(|(k, _)| i.key_pressed(*k)).map(|x| x.1));
            }
            let keys = [Key::A, Key::H, Key::D, Key::W, Key::V, Key::S];
            (keys.into_iter().zip(Align::ALL).find(|(k, _)| i.key_pressed(*k)).map(|x| x.1), None)
        });
        if let Some(a) = align {
            self.align_selected(a);
        }
        if let Some(h) = dist {
            self.distribute_selected(h);
        }
    }

    pub fn export_selection_dialog(&mut self) {
        if self.selection().is_empty() {
            self.toast("Selecciona lo que quieres exportar", true);
            return;
        }
        let name = self.selected.as_ref().and_then(|s| self.doc()?.get(s).map(|n| n.name.clone())).unwrap_or_else(|| "Selección".into());
        let Some(path) = rfd::FileDialog::new().set_title("Exportar selección").set_file_name(format!("{name}.png")).add_filter("Imagen PNG (doble resolución)", &["png"]).add_filter("Vector SVG", &["svg"]).add_filter("Documento PDF", &["pdf"]).add_filter("Vector EPS", &["eps"]).save_file() else {
            return;
        };
        self.export_selection_to(&path);
    }

    /// The selection with everything inside it, alone on a transparent
    /// background the size of its box: PNG at twice the size, SVG, PDF or EPS by
    /// the file's extension.
    pub fn export_selection_to(&mut self, path: &std::path::Path) {
        use creativity_graphics::{eps, from_ui, pdf, render, svg};
        let ids = self.selection();
        let (Some(view), Some(o)) = (self.view(), self.open.as_ref()) else { return };
        let doc = view.drawn();
        let Some(b) = arrange::bounds(view.placed(), &ids) else {
            self.toast("Lo seleccionado no se ve en el lienzo", true);
            return;
        };
        let inside = |id: &NodeId| ids.iter().any(|s| s == id || doc.is_ancestor(s, id));
        let items: Vec<from_ui::UiItem> = view.items().iter().filter(|i| inside(&i.p.id)).map(|i| from_ui::UiItem { node: &doc.nodes[&i.p.id], rect: [i.p.rect.x, i.p.rect.y, i.p.rect.w, i.p.rect.h], corner: i.p.corner, stroke: i.p.stroke }).collect();
        let (g, ab) = from_ui::from_ui(doc.project_id.clone(), "Selección", &items, [b.x, b.y, b.w, b.h]);
        let src = render::Source { project: Some(&o.s.project), images: &self.images };
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("png").to_lowercase();
        let width = (b.w * 2.0).round().max(1.0) as u32;
        let out: Result<(Vec<u8>, Vec<String>), String> = match ext.as_str() {
            "svg" => svg::export(&g, &ab, b.w.round().max(1.0) as u32, &src).map(|(s, w)| (s.into_bytes(), w)),
            "pdf" => pdf::export(&g, &ab, &src),
            "eps" => eps::export(&g, &ab, &src),
            _ => render::artboard(&g, &ab, width, &src).and_then(|i| render::png(&i)).map(|p| (p, Vec::new())),
        };
        match out.and_then(|(bytes, warnings)| std::fs::write(path, bytes).map(|_| warnings).map_err(|e| e.to_string())) {
            Ok(warnings) => {
                for w in &warnings {
                    self.log.push_back((format!("Exportar: {w}"), true));
                }
                let extra = if warnings.is_empty() { String::new() } else { format!(" ({} avisos en el registro)", warnings.len()) };
                self.toast(format!("Exportado {}{extra}", path.display()), false);
            }
            Err(e) => self.toast(format!("No se pudo exportar: {e}"), true),
        }
    }
}
