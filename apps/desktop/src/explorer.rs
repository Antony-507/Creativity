//! Explorer: class icons, filter, collapse, rename, drag to reparent and
//! context menu.

use crate::app::App;
use crate::shell::{run, Action};
use crate::theme;
use creativity_commands::Command;
use creativity_core::NodeId;
use creativity_document::Document;
use egui::{Color32, Rect, Sense, Stroke, Ui, Vec2, WidgetInfo};
use std::collections::HashSet;

const ROW: f32 = 22.0;
const INDENT: f32 = 14.0;

/// Nodes to show for a filter: matches (by name or class) and their ancestors.
/// `None` means no filter.
pub fn filtered(doc: &Document, query: &str) -> Option<HashSet<NodeId>> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return None;
    }
    let mut keep = HashSet::new();
    for (id, n) in &doc.nodes {
        if n.name.to_lowercase().contains(&q) || n.class.to_lowercase().contains(&q) {
            let mut cur = Some(id.clone());
            while let Some(c) = cur {
                cur = doc.get(&c).and_then(|n| n.parent.clone());
                keep.insert(c);
            }
        }
    }
    Some(keep)
}

pub fn explorer(app: &mut App, ui: &mut Ui) {
    let Some(view) = app.view() else { return };
    let doc = &*view.doc;
    theme::filter_field(ui, &mut app.explorer_filter, "Filtrar por nombre o clase");
    let keep = filtered(doc, &app.explorer_filter);
    // Rows on screen: the tree flattened, so a thousand nodes cost what fits.
    let mut rows: Vec<(&NodeId, usize)> = Vec::new();
    let mut todo: Vec<(&NodeId, usize)> = doc.roots.iter().rev().map(|r| (r, 1)).collect();
    while let Some((id, depth)) = todo.pop() {
        let Some(n) = doc.get(id).filter(|_| keep.as_ref().is_none_or(|k| k.contains(id))) else {
            continue;
        };
        rows.push((id, depth));
        if keep.is_some() || !app.collapsed.contains(id) {
            todo.extend(n.children.iter().rev().map(|c| (c, depth + 1)));
        }
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, ROW, rows.len() + 1, |ui, range| {
        if std::mem::take(&mut app.reveal) {
            if let Some(i) = rows.iter().position(|(id, _)| app.selected.as_ref() == Some(*id)) {
                let y = ui.max_rect().top() + (i as f32 + 1.0 - range.start as f32) * ROW;
                ui.scroll_to_rect(Rect::from_min_size(egui::pos2(ui.max_rect().left(), y), Vec2::new(1.0, ROW)), None);
            }
        }
        if range.start == 0 {
            starter(app, ui);
        }
        for (id, depth) in &rows[range.start.saturating_sub(1)..range.end.saturating_sub(1)] {
            row(app, ui, doc, id, *depth, keep.is_some(), &view.warn);
        }
    });
}

fn starter(app: &mut App, ui: &mut Ui) {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::click());
    theme::icon(ui.painter(), Rect::from_center_size(r.left_center() + Vec2::new(14.0, 0.0), Vec2::splat(15.0)), "StarterGui", theme::ACCENT);
    ui.painter().text(r.left_center() + Vec2::new(28.0, 0.0), egui::Align2::LEFT_CENTER, "StarterGui", egui::FontId::proportional(12.5), theme::TEXT);
    if resp.clicked() {
        app.selected = None;
    }
    resp.context_menu(|ui| {
        if ui.button("Insertar ScreenGui").clicked() {
            app.insert("ScreenGui");
            ui.close();
        }
        crate::settings::advanced_node(app, ui, None, true);
    });
}

fn row(app: &mut App, ui: &mut Ui, doc: &Document, id: &NodeId, depth: usize, all: bool, warn: &HashSet<String>) {
    let Some(n) = doc.get(id) else { return };
    let open = all || !app.collapsed.contains(id);
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::click_and_drag());
    let selected = app.selected.as_ref() == Some(id);
    resp.widget_info(|| WidgetInfo::selected(egui::Role::TreeItem, true, selected, format!("{} {}", n.name, n.class)));
    if selected {
        ui.painter().rect_filled(r, 0.0, theme::SELECT);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 0.0, theme::HOVER);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(r, 0.0, Stroke::new(1.0, theme::ACCENT), egui::StrokeKind::Inside);
    }
    let x = r.left() + 4.0 + depth as f32 * INDENT;
    let at = |dx: f32, size: f32| Rect::from_center_size(egui::pos2(x + dx, r.center().y), Vec2::splat(size));

    if !n.children.is_empty() {
        let arrow = at(0.0, 16.0);
        theme::icon(ui.painter(), arrow.shrink(2.0), if open { "down" } else { "right" }, theme::MUTED);
        if ui.interact(arrow, resp.id.with("arrow"), Sense::click()).clicked() && !app.collapsed.remove(id) {
            app.collapsed.insert(id.clone());
        }
    }
    let dim = n.meta.editor_hidden;
    theme::icon(ui.painter(), at(16.0, 15.0), &n.class, if dim { Color32::from_gray(110) } else { theme::icon_color(&n.class) });

    let label = Rect::from_min_max(egui::pos2(x + 28.0, r.top()), r.right_bottom());
    if app.renaming.as_ref().is_some_and(|(i, _)| i == id) {
        let (_, text) = app.renaming.as_mut().unwrap();
        let e = ui.put(label.shrink2(Vec2::new(0.0, 1.0)), egui::TextEdit::singleline(text));
        if !e.has_focus() && !e.lost_focus() {
            e.request_focus();
        }
        if e.lost_focus() {
            let (_, text) = app.renaming.take().unwrap();
            let cancelled = ui.input(|i| i.key_pressed(egui::Key::Escape));
            if !cancelled && !text.trim().is_empty() && text != n.name {
                app.exec(Command::Rename { id: id.clone(), name: text });
            }
        }
    } else {
        let color = if selected {
            Color32::WHITE
        } else if dim {
            Color32::from_gray(125)
        } else {
            theme::TEXT
        };
        ui.painter().with_clip_rect(label).text(label.left_center(), egui::Align2::LEFT_CENTER, &n.name, egui::FontId::proportional(12.5), color);
        let mut badge = r.right() - 12.0;
        let kind = if n.meta.component.is_some() { "component" } else { "instance" };
        let linked = n.meta.component.is_some() || creativity_ui_editor::ops::instance_root(doc, id).as_ref() == Some(id);
        for (on, name, c) in [(linked, kind, theme::icon_color("component")), (warn.contains(id.as_str()), "warn", theme::WARN), (n.meta.locked, "lock", theme::MUTED), (dim, "hidden", theme::MUTED)] {
            if on {
                theme::icon(ui.painter(), Rect::from_center_size(egui::pos2(badge, r.center().y), Vec2::splat(12.0)), name, c);
                badge -= 17.0;
            }
        }
    }

    if resp.clicked() || resp.secondary_clicked() {
        app.selected = Some(id.clone());
    }
    if resp.double_clicked() {
        app.renaming = Some((id.clone(), n.name.clone()));
    }
    resp.dnd_set_drag_payload(id.clone());
    if let Some(src) = resp.dnd_hover_payload::<NodeId>() {
        if app.can_reparent(&src, id) {
            ui.painter().rect_stroke(r, 0.0, Stroke::new(1.5, theme::ACCENT), egui::StrokeKind::Inside);
        }
    }
    if let Some(src) = resp.dnd_release_payload::<NodeId>() {
        if app.can_reparent(&src, id) {
            app.exec(Command::Reparent { id: (*src).clone(), parent: Some(id.clone()), index: None });
            app.collapsed.remove(id);
        }
    }
    resp.context_menu(|ui| menu(app, ui, n));
}

/// Shared by the Explorer and the canvas.
pub fn menu(app: &mut App, ui: &mut Ui, n: &creativity_document::Node) {
    if creativity_roblox::class_spec(&n.class).is_some_and(|c| !c.modifier) {
        ui.menu_button("Insertar objeto", |ui| {
            for c in creativity_roblox::CLASSES.iter().filter(|c| c.check_parent(Some(&n.class)).is_ok()) {
                if ui.button(c.name).clicked() {
                    app.insert(c.name);
                    ui.close();
                }
            }
        });
        ui.separator();
    }
    for (t, a) in [("Duplicar  (Ctrl+D)", Action::Duplicate), ("Eliminar  (Supr)", Action::Delete)] {
        if ui.button(t).clicked() {
            run(app, a);
            ui.close();
        }
    }
    if ui.button("Cambiar nombre  (F2)").clicked() {
        app.renaming = Some((n.id.clone(), n.name.clone()));
        ui.close();
    }
    ui.separator();
    for (t, fwd) in [("Subir en el orden", false), ("Bajar en el orden", true)] {
        if ui.button(t).clicked() {
            app.reorder(&n.id, fwd);
            ui.close();
        }
    }
    ui.separator();
    let instance = app.selected_instance().is_some();
    if creativity_roblox::is_gui_object(&n.class) && n.meta.component.is_none() && !instance && ui.button("Crear componente").clicked() {
        run(app, Action::Component);
        ui.close();
    }
    if n.meta.component.is_some() && ui.button("Insertar instancia").clicked() {
        app.insert_instance(&n.id);
        ui.close();
    }
    if instance {
        for (t, a) in [("Restablecer instancia", Action::Reset), ("Desvincular instancia", Action::Detach)] {
            if ui.button(t).clicked() {
                run(app, a);
                ui.close();
            }
        }
    }
    ui.separator();
    let mut meta = n.meta.clone();
    if ui.button(if meta.locked { "Desbloquear" } else { "Bloquear en el lienzo" }).clicked() {
        meta.locked = !meta.locked;
        app.exec(Command::SetMeta { id: n.id.clone(), meta });
        ui.close();
    } else if ui.button(if meta.editor_hidden { "Mostrar en el lienzo" } else { "Ocultar en el lienzo" }).clicked() {
        meta.editor_hidden = !meta.editor_hidden;
        app.exec(Command::SetMeta { id: n.id.clone(), meta });
        ui.close();
    }
    crate::settings::advanced_node(app, ui, Some(n), true);
}

#[cfg(test)]
mod tests {
    #[test]
    fn filter_keeps_ancestors() {
        let d = creativity_roblox::hud_template(creativity_core::ProjectId::new());
        assert!(super::filtered(&d, "  ").is_none());
        let k = super::filtered(&d, "healthlabel").unwrap();
        let mut names: Vec<_> = k.iter().map(|i| d.nodes[i].name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["CreativityHUD", "HealthBar", "HealthLabel"]);
        assert!(super::filtered(&d, "nada").unwrap().is_empty());
    }
}
