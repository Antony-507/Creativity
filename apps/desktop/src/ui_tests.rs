//! Drives the whole window headlessly through real pointer and keyboard events.

use crate::app::App;
use creativity_core::{NodeId, UDim2, Value};
use egui::{Event, Modifiers, PointerButton, Pos2, Vec2};
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;

pub struct Dir(std::path::PathBuf, Option<std::sync::RwLockReadGuard<'static, ()>>);

/// Timing tests run alone; the other windows wait for them.
static ALONE: std::sync::RwLock<()> = std::sync::RwLock::new(());
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn window() -> (Harness<'static, App>, Dir) {
    let turn = ALONE.read().unwrap_or_else(|e| e.into_inner());
    let (h, mut d) = open_window();
    d.1 = Some(turn);
    (h, d)
}

fn open_window() -> (Harness<'static, App>, Dir) {
    let dir = std::env::temp_dir().join(NodeId::new().to_string());
    let mut p = creativity_document::Project::create(&dir, "Prueba").unwrap();
    let doc = creativity_roblox::hud_template(p.manifest.project_id.clone());
    p.add_document(&doc).unwrap();
    let mut h = Harness::builder().with_size(Vec2::new(1500.0, 900.0)).build_ui_state(
        |ui, app: &mut App| {
            // Fonts only exist from the frame after they are installed.
            if app.themed {
                app.frame(ui);
            } else {
                crate::theme::install(ui.ctx());
                app.themed = true;
            }
        },
        App::blank(),
    );
    h.state_mut().port = 0; // a free port per test
    h.state_mut().open_project(&dir);
    h.run_steps(4);
    (h, Dir(dir, None))
}

pub fn node(h: &Harness<'_, App>, name: &str) -> creativity_document::Node {
    h.state().open.as_ref().unwrap().s.doc.find_by_name(name).unwrap().clone()
}

fn count(h: &Harness<'_, App>) -> usize {
    h.state().open.as_ref().unwrap().s.doc.nodes.len()
}

pub fn button(h: &mut Harness<'_, App>, pos: Pos2, pressed: bool) {
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    h.run_steps(1);
}

pub fn drag(h: &mut Harness<'_, App>, from: Pos2, by: Vec2) {
    h.event(Event::PointerMoved(from));
    h.run_steps(2);
    button(h, from, true);
    for i in 1..=5 {
        h.event(Event::PointerMoved(from + by * (i as f32 / 5.0)));
        h.run_steps(1);
    }
    button(h, from + by, false);
    h.run_steps(2);
}

fn on_screen(h: &Harness<'_, App>, x: f32, y: f32) -> Pos2 {
    h.state().screen_rect.min + Vec2::new(x, y) * h.state().view_scale
}

#[test]
fn toolbox_inserts_into_selection_and_undo_removes_it() {
    let (mut h, _d) = window();
    let bar = node(&h, "HealthBar").id;
    h.state_mut().selected = Some(bar.clone());
    h.run_steps(2);
    let before = count(&h);
    h.get_by_label("Insertar UIPadding").click();
    h.run_steps(3);
    let id = h.state().selected.clone().unwrap();
    assert_eq!(h.state().open.as_ref().unwrap().s.doc.nodes[&id].parent, Some(bar));
    assert_eq!(count(&h), before + 1);
    h.state_mut().undo();
    assert_eq!(count(&h), before);
}

#[test]
fn modifier_on_screengui_is_refused() {
    let (mut h, _d) = window();
    let gui = node(&h, "CreativityHUD").id;
    h.state_mut().selected = Some(gui);
    let before = count(&h);
    h.state_mut().insert("UICorner");
    assert_eq!(count(&h), before);
    assert!(h.state().toasts.last().unwrap().error);
}

#[test]
fn explorer_click_selects_and_arrows_nudge() {
    let (mut h, _d) = window();
    h.get_by_label("HealthBar Frame").click();
    h.run_steps(3);
    assert_eq!(h.state().selected, Some(node(&h, "HealthBar").id));
    if let Some(f) = h.ctx.memory(|m| m.focused()) {
        h.ctx.memory_mut(|m| m.surrender_focus(f));
    }
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(2);
    assert_eq!(node(&h, "HealthBar").get("Position"), Some(&Value::UDim2(UDim2::new(0.0, 25, 1.0, -24))));
}

#[test]
fn canvas_drag_moves_and_is_one_undo_step() {
    let (mut h, _d) = window();
    h.state_mut().selected = Some(node(&h, "HealthBar").id);
    h.run_steps(2);
    // HealthBar spans x 24..344, y 1022..1056 on the 1920x1080 preset.
    let from = on_screen(&h, 100.0, 1040.0);
    let by = Vec2::new(100.0, -200.0) * h.state().view_scale;
    drag(&mut h, from, by);
    assert_eq!(node(&h, "HealthBar").get("Position"), Some(&Value::UDim2(UDim2::new(0.0, 124, 1.0, -224))));
    h.state_mut().undo();
    assert_eq!(node(&h, "HealthBar").get("Position"), Some(&Value::UDim2(UDim2::new(0.0, 24, 1.0, -24))));
}

#[test]
fn canvas_handle_resizes_from_the_top_with_bottom_anchor() {
    let (mut h, _d) = window();
    h.state_mut().selected = Some(node(&h, "HealthBar").id);
    h.run_steps(2);
    let from = on_screen(&h, 344.0, 1022.0); // top-right handle
    // Pulled 60 px up, the top edge lands 2 px from the ability button's top (960) and snaps to it.
    let by = Vec2::new(80.0, -60.0) * h.state().view_scale;
    drag(&mut h, from, by);
    let n = node(&h, "HealthBar");
    assert_eq!(n.get("Size"), Some(&Value::UDim2(UDim2::new(0.0, 400, 0.0, 96))));
    assert_eq!(n.get("Position"), Some(&Value::UDim2(UDim2::new(0.0, 24, 1.0, -24))));
    h.state_mut().undo();
    assert_eq!(node(&h, "HealthBar").get("Size"), Some(&Value::UDim2(UDim2::new(0.0, 320, 0.0, 34))));
}

#[test]
fn every_ribbon_tab_and_panel_renders() {
    let (mut h, _d) = window();
    h.state_mut().selected = Some(node(&h, "HealthLabel").id);
    for tab in ["Interfaz", "Diseño", "Ver", "Studio", "Inicio"] {
        h.get_by_role_and_label(egui::accesskit::Role::Tab, tab).click();
        h.run_steps(2);
    }
    for t in [crate::app::LeftTab::Library, crate::app::LeftTab::Design, crate::app::LeftTab::Studio] {
        h.state_mut().left_tab = t;
        h.run_steps(2);
    }
}

#[test]
fn live_sync_sends_edits_without_pressing_send() {
    let (mut h, _d) = window();
    let b = h.state().open.as_ref().unwrap().bridge.clone().unwrap();
    let post = |path: &str, token: &str, body: serde_json::Value| -> serde_json::Value {
        ureq::post(&format!("http://127.0.0.1:{}{path}", b.port)).set("X-Creativity-Token", token).send_json(body).unwrap().into_json().unwrap_or_default()
    };
    let pair = serde_json::json!({"code": b.pairing_code(), "protocol_versions": [1], "studio_session_id": "s", "place_name": "Place", "place_id": 0, "revision": 0, "snapshot": [], "duplicates": []});
    let token = post("/v1/pair", "", pair)["token"].as_str().unwrap().to_string();
    post("/v1/report", &token, serde_json::json!({"reason": "conexión", "revision": 0, "snapshot": [], "duplicates": [], "play_mode": false}));
    h.state_mut().toggle_live();
    let poll = |h: &mut Harness<'_, App>| {
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            h.run_steps(1);
            let r = post("/v1/poll", &token, serde_json::json!({}));
            if r["kind"] == "batch" {
                let batch = &r["batch"];
                post("/v1/ack", &token, serde_json::json!({"batch_id": batch["batch_id"], "ok": true, "applied_revision": batch["target_revision"], "errors": []}));
                return batch["operations"].as_array().unwrap().len();
            }
        }
        0
    };
    assert!(poll(&mut h) >= 10, "first batch creates the HUD");
    let id = node(&h, "HealthLabel").id;
    h.state_mut().exec(creativity_commands::Command::SetProperty { id, property: "Text".into(), value: Some(Value::String("55 / 100".into())) });
    assert_eq!(poll(&mut h), 1, "then only the edited property");
    assert_eq!(poll(&mut h), 0, "nothing is resent");
}

fn set_text(h: &mut Harness<'_, App>, id: &NodeId, text: &str) {
    h.state_mut().exec(creativity_commands::Command::SetProperty { id: id.clone(), property: "Text".into(), value: Some(Value::String(text.into())) });
}

fn text_of(h: &Harness<'_, App>, id: &NodeId) -> String {
    h.state().doc().unwrap().get(id).unwrap().get("Text").unwrap().as_str().unwrap().to_string()
}

#[test]
fn component_instances_follow_and_undo_from_the_window() {
    let (mut h, _d) = window();
    h.state_mut().selected = Some(node(&h, "HealthBar").id);
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "Diseño").click();
    h.run_steps(2);
    h.get_by_label("Crear").click();
    h.run_steps(3);
    let main = node(&h, "HealthBar");
    assert!(main.meta.component.is_some());
    h.get_by_label("Insertar instancia").click();
    h.run_steps(3);
    let inst = h.state().selected.clone().unwrap();
    let label = node(&h, "HealthLabel").id; // first by id order may be either copy
    let doc = h.state().doc().unwrap().clone();
    let main_label = if doc.is_ancestor(&main.id, &label) { label } else { doc.nodes[&label].meta.source.clone().unwrap() };
    let copy = creativity_ui_editor::ops::counterpart(&doc, &inst, &main_label).unwrap();
    set_text(&mut h, &main_label, "10 / 100");
    assert_eq!(text_of(&h, &copy), "10 / 100");
    h.state_mut().undo();
    assert_eq!(text_of(&h, &copy), "80 / 100");
    // Properties shows the instance section for a child of the instance.
    h.state_mut().selected = Some(copy.clone());
    set_text(&mut h, &copy, "propio");
    h.run_steps(3);
    h.get_by_label("Guardar variante");
    let root = h.state().selected_instance().unwrap();
    assert_eq!(root, inst);
}

#[test]
fn edits_in_a_state_stay_in_the_state() {
    let (mut h, _d) = window();
    let id = node(&h, "HealthLabel").id;
    h.state_mut().design(|d| creativity_ui_editor::ops::add_scenario(d, "Sin vida"));
    h.state_mut().scenario = Some("Sin vida".into());
    h.state_mut().selected = Some(id.clone());
    set_text(&mut h, &id, "0 / 100");
    h.run_steps(3);
    assert_eq!(text_of(&h, &id), "80 / 100");
    assert_eq!(h.state().view_doc().unwrap().get(&id).unwrap().get("Text"), Some(&Value::String("0 / 100".into())));
    for _ in 0..2 {
        h.state_mut().undo();
    }
    assert!(h.state().scenario.is_none(), "undoing the state leaves it");
    h.run_steps(2);
}

#[test]
fn figma_file_imports_through_the_dialog_and_updates_in_place() {
    let (mut h, d) = window();
    let file = d.0.join("pantalla.json");
    let json = |size: i32| {
        serde_json::json!({ "nodes": [{ "id": "1:1", "type": "FRAME", "name": "Menú", "absoluteBoundingBox": { "x": 0, "y": 0, "width": 300, "height": 200 }, "children": [
        { "id": "1:2", "type": "TEXT", "name": "Titular", "characters": "Hola", "absoluteBoundingBox": { "x": 10, "y": 10, "width": 200, "height": 40 }, "style": { "fontSize": size } }] }] })
        .to_string()
    };
    let import = |h: &mut Harness<'_, App>, size: i32| {
        std::fs::write(&file, json(size)).unwrap();
        h.state_mut().import_figma(&file);
        h.run_steps(3);
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Importar").click();
        h.run_steps(3);
        assert!(h.state().figma.is_none());
    };
    let before = count(&h);
    import(&mut h, 20);
    assert_eq!(count(&h), before + 2);
    let id = node(&h, "Titular").id;
    set_text(&mut h, &id, "Local");
    for size in [21, 22, 23] {
        import(&mut h, size);
        assert_eq!(count(&h), before + 2);
        assert_eq!(node(&h, "Titular").get("TextSize"), Some(&Value::Number(size as f64)));
        assert_eq!(text_of(&h, &id), "Local");
    }
}

#[test]
fn conflict_can_be_kept_as_a_hidden_copy() {
    let (mut h, _d) = window();
    let id = node(&h, "HealthLabel").id;
    h.state_mut().left_tab = crate::app::LeftTab::Studio;
    h.state_mut().conflicts = vec![creativity_sync::Conflict { node_id: id.clone(), key: "Text".into(), creativity: None, studio: Some(Value::String("De Studio".into())) }];
    h.run_steps(3);
    h.get_by_label("Duplicar como variante").click();
    h.run_steps(3);
    let copy = node(&h, "HealthLabel (Studio)");
    assert_eq!((copy.get("Text"), copy.get("Visible")), (Some(&Value::String("De Studio".into())), Some(&Value::Bool(false))));
    assert_eq!(text_of(&h, &id), "80 / 100");
    assert_eq!(h.state().resolutions.get(&(id, "Text".to_string())), Some(&creativity_sync::Resolution::KeepCreativity));
}

#[test]
fn rehearsal_opens_the_failing_screen() {
    let (mut h, _d) = window();
    let id = node(&h, "HealthBar").id;
    h.state_mut().exec(creativity_commands::Command::SetProperty { id: id.clone(), property: "Size".into(), value: Some(Value::UDim2(UDim2::from_offset(800, 34))) });
    h.state_mut().rehearse();
    h.run_steps(3);
    h.get_by_label("Fuera de pantalla: HealthBar").click();
    h.run_steps(3);
    assert_eq!(h.state().selected, Some(id));
    assert!(crate::app::PRESETS[h.state().preset].1 < 800.0);
}

#[test]
fn png_draws_every_visible_node() {
    let (h, _d) = window();
    let o = h.state().open.as_ref().unwrap();
    let (prims, mut delta) = crate::png::shapes(&o.s.doc, &o.s.project, 1920, 1080);
    let vertices: usize = prims.iter().map(|p| if let egui::epaint::Primitive::Mesh(m) = &p.primitive { m.vertices.len() } else { 0 }).sum();
    let uploaded = !delta.set.is_empty();
    assert!(uploaded, "fonts and images are uploaded");
    delta.clear();
    assert!(vertices > 100, "{vertices}");
}

pub fn graphic(h: &mut Harness<'_, App>, preset: &str) {
    h.state_mut().new_graphic(preset);
    h.run_steps(4);
    assert!(h.state().active.is_some(), "{:?}", h.state().toasts.last().map(|t| &t.text));
}

/// Screen position of a point of the first artboard.
fn on_board(h: &Harness<'_, App>, x: f64, y: f64) -> Pos2 {
    let g = h.state().g().unwrap();
    let b = creativity_graphics::geom::artboard_rect(&g.s.doc.nodes[&g.boards()[0]]);
    let d = (b.origin() + creativity_graphics::kurbo::Vec2::new(x, y) - g.center) * g.zoom as f64;
    g.canvas.center() + Vec2::new(d.x as f32, d.y as f32)
}

fn layer(h: &Harness<'_, App>) -> creativity_document::Node {
    let g = h.state().g().unwrap();
    assert_eq!(g.sel.len(), 1, "one layer selected");
    g.s.doc.nodes[&g.sel[0]].clone()
}

fn pos(n: &creativity_document::Node) -> (f32, f32) {
    let v = creativity_graphics::schema::vec2(n, "Position");
    (v.x, v.y)
}

fn board_drag(h: &mut Harness<'_, App>, a: (f64, f64), b: (f64, f64)) {
    let (from, to) = (on_board(h, a.0, a.1), on_board(h, b.0, b.1));
    drag(h, from, to - from);
}

#[test]
fn drawing_and_moving_a_shape_are_one_undo_step_each() {
    use crate::gcanvas::Tool;
    let (mut h, _d) = window();
    graphic(&mut h, "blank");
    let before = h.state().g().unwrap().s.doc.nodes.len();
    h.key_press(egui::Key::R);
    h.run_steps(2);
    assert_eq!(h.state().g().unwrap().tool, Tool::Rect);
    board_drag(&mut h, (100.0, 120.0), (300.0, 260.0));
    let n = layer(&h);
    assert_eq!((n.class.as_str(), h.state().g().unwrap().tool), ("Rectangle", Tool::Select));
    let size = creativity_graphics::schema::vec2(&n, "Size");
    assert!((size.x - 200.0).abs() <= 1.0 && (size.y - 140.0).abs() <= 1.0, "{size:?}");
    let at = pos(&n);

    board_drag(&mut h, (200.0, 200.0), (231.0, 247.0));
    let p = pos(&layer(&h));
    assert!((p.0 - at.0 - 31.0).abs() <= 7.0 && (p.1 - at.1 - 47.0).abs() <= 7.0, "{at:?} {p:?}");
    h.state_mut().undo();
    assert_eq!(pos(&layer(&h)), at);
    h.state_mut().undo();
    assert_eq!(h.state().g().unwrap().s.doc.nodes.len(), before);
    // The interface has its own history.
    assert!(!h.state().open.as_ref().unwrap().s.history.can_undo());
}

fn schema_vec(n: &creativity_document::Node, k: &str) -> (f64, f64) {
    let v = creativity_graphics::schema::vec2(n, k);
    (v.x as f64, v.y as f64)
}

/// With an adjustment selected the brush paints where it acts, and other new
/// layers still go on the artboard.
#[test]
fn the_brush_paints_the_mask_of_a_selected_adjustment() {
    use crate::gcanvas::Tool;
    let (mut h, _d) = window();
    graphic(&mut h, "blank");
    h.state_mut().g_insert("Rectangle");
    h.state_mut().g_insert("Adjust");
    let adj = layer(&h);
    assert_eq!(adj.class, "Adjust");
    h.state_mut().set_tool(Tool::Brush);
    board_drag(&mut h, (50.0, 200.0), (350.0, 220.0));
    let g = h.state().g().unwrap();
    let paint = g.s.doc.nodes.values().find(|n| n.class == "Paint").unwrap().clone();
    assert_eq!(paint.parent.as_ref(), Some(&adj.id), "the paint masks the adjustment");
    // A second stroke goes to the same mask.
    h.state_mut().g_mut().unwrap().sel = vec![adj.id.clone()];
    board_drag(&mut h, (50.0, 300.0), (350.0, 320.0));
    let g = h.state().g().unwrap();
    assert_eq!(g.s.doc.nodes.values().filter(|n| n.class == "Paint").count(), 1);
    assert_eq!(g.s.doc.nodes[&paint.id].children.len(), 2);
    // The zone is dragged on the canvas: its start carries the end along.
    let set = |h: &mut Harness<'_, App>, k: &str, v: Value| {
        let id = adj.id.clone();
        h.state_mut().g_exec(creativity_graphics::ops::set(&id, k, v));
    };
    set(&mut h, "Area", Value::enum_item("GfxArea", "Radial"));
    set(&mut h, "AreaFrom", Value::Vector2(creativity_core::Vector2 { x: 100.0, y: 100.0 }));
    set(&mut h, "AreaTo", Value::Vector2(creativity_core::Vector2 { x: 160.0, y: 100.0 }));
    h.state_mut().set_tool(Tool::Select);
    h.state_mut().g_mut().unwrap().sel = vec![adj.id.clone()];
    h.run_steps(2);
    board_drag(&mut h, (100.0, 100.0), (200.0, 150.0));
    let zone = |h: &Harness<'_, App>| {
        let n = &h.state().g().unwrap().s.doc.nodes[&adj.id];
        let (a, z) = (schema_vec(n, "AreaFrom"), schema_vec(n, "AreaTo"));
        (a, z)
    };
    let (a, z) = zone(&h);
    assert!((a.0 - 200.0).abs() < 2.0 && (a.1 - 150.0).abs() < 2.0, "{a:?}");
    assert!((z.0 - a.0 - 60.0).abs() < 0.5 && (z.1 - a.1).abs() < 0.5, "the edge came along: {z:?}");
    board_drag(&mut h, (z.0, z.1), (z.0 + 40.0, z.1));
    let (a2, z2) = zone(&h);
    assert_eq!(a2, a);
    assert!((z2.0 - z.0 - 40.0).abs() < 2.0, "only the edge moved: {z2:?}");
    for _ in 0..2 {
        h.state_mut().undo();
    }
    assert_eq!(zone(&h).0, (100.0, 100.0));
    h.state_mut().g_mut().unwrap().sel = vec![adj.id.clone()];
    h.state_mut().g_insert("Text");
    let text = layer(&h);
    assert_ne!(text.parent.as_ref(), Some(&adj.id), "a new layer does not become a mask by accident");
    for _ in 0..6 {
        h.state_mut().undo();
    }
    assert!(!h.state().g().unwrap().s.doc.nodes.values().any(|n| n.class == "Paint"));
}

#[test]
fn pen_brush_and_eraser_draw_on_the_artboard() {
    use crate::gcanvas::Tool;
    let (mut h, _d) = window();
    graphic(&mut h, "blank");
    h.state_mut().set_tool(Tool::Pen);
    for (x, y) in [(100.0, 100.0), (300.0, 100.0), (200.0, 300.0), (100.0, 100.0)] {
        let p = on_board(&h, x, y);
        h.event(Event::PointerMoved(p));
        h.run_steps(1);
        button(&mut h, p, true);
        button(&mut h, p, false);
        h.run_steps(1);
    }
    let n = layer(&h);
    assert_eq!(n.class, "Path");
    assert!(matches!(n.get("D"), Some(Value::String(s)) if s.to_lowercase().ends_with('z')), "closed: {:?}", n.get("D"));

    h.state_mut().set_tool(Tool::Brush);
    board_drag(&mut h, (50.0, 400.0), (350.0, 420.0));
    let paint = layer(&h);
    assert_eq!((paint.class.as_str(), paint.children.len()), ("Paint", 1));
    h.state_mut().set_tool(Tool::Eraser);
    board_drag(&mut h, (100.0, 380.0), (100.0, 440.0));
    let paint = layer(&h);
    assert_eq!(paint.children.len(), 2);
    let erase = &h.state().g().unwrap().s.doc.nodes[&paint.children[1]];
    assert_eq!(erase.get("Erase"), Some(&Value::Bool(true)));
    // The brush respects the marked area.
    h.state_mut().set_tool(Tool::Marquee);
    board_drag(&mut h, (200.0, 350.0), (300.0, 450.0));
    assert!(h.state().g().unwrap().area.is_some());
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(h.state().g().unwrap().area.is_none());
}

#[test]
fn points_of_a_path_can_be_moved_and_deleted() {
    use crate::gcanvas::Tool;
    use creativity_graphics::kurbo::Point;
    let (mut h, _d) = window();
    graphic(&mut h, "blank");
    {
        let app = h.state_mut();
        let g = app.g_mut().unwrap();
        g.pen_board = g.board();
        g.pen = [(100.0, 100.0), (300.0, 100.0), (300.0, 300.0), (100.0, 300.0)].map(|p| (Point::from(p), Default::default())).to_vec();
        app.finish_pen(true);
        app.set_tool(Tool::Nodes);
    }
    h.run_steps(2);
    board_drag(&mut h, (300.0, 300.0), (400.0, 380.0));
    let n = layer(&h);
    let b = creativity_graphics::geom::board_box(&h.state().g().unwrap().s.doc, &n.id);
    assert!((b.x1 - 400.0).abs() < 2.0 && (b.y1 - 380.0).abs() < 2.0, "{b:?}");
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    let g = h.state().g().unwrap();
    let path = creativity_graphics::geom::outline(&g.s.doc, &layer(&h));
    assert_eq!(creativity_graphics::ops::handles(&path).iter().filter(|h| h.anchor).count(), 3);
}

#[test]
fn changing_a_graphic_updates_the_interface_and_both_can_be_undone() {
    let (mut h, d) = window();
    graphic(&mut h, "icon");
    let (gid, out, bolt) = {
        let g = h.state().g().unwrap();
        let out = g.s.doc.nodes.values().find(|n| n.class == "Output" && n.name == "Normal").unwrap().id.clone();
        (g.id().clone(), out, g.s.doc.find_by_name("Rayo").unwrap().id.clone())
    };
    h.state_mut().insert_output(&gid, &out);
    h.run_steps(3);
    assert!(h.state().active.is_none(), "back to the interface");
    let img = h.state().selected.clone().unwrap();
    let shown = |h: &Harness<'_, App>| h.state().doc().unwrap().nodes[&img].meta.clone();
    let first = shown(&h).local_image.expect("the output was built");
    h.get_by_label("Al día");

    // Change it from its own tab.
    h.get_by_label("Editar gráfico").scroll_to_me();
    h.run_steps(4);
    h.get_by_label("Editar gráfico").click();
    h.run_steps(3);
    assert_eq!(h.state().active.as_ref(), Some(&gid));
    h.state_mut().g_exec(creativity_graphics::ops::set(&bolt, "Color", Value::Color3(creativity_core::Color3::rgb8(200, 20, 20))));
    h.run_steps(3);
    assert_eq!(shown(&h).local_image.as_ref(), Some(&first), "nothing moves on its own");
    h.state_mut().show_graphics_panel();
    h.run_steps(2);
    h.get_by_label_contains("Actualizar usos").click();
    h.run_steps(4);
    let second = shown(&h).local_image.unwrap();
    assert_ne!(first, second);
    assert!(d.0.join(&second).exists() && d.0.join(&first).exists());
    let p = &h.state().open.as_ref().unwrap().s.project;
    assert_eq!(creativity_graphics::derive::read_log(p).last().map(|t| t.to.clone()), Some(second));

    let tab = format!("Documento {}", h.state().doc().unwrap().name);
    h.get_by_role_and_label(egui::accesskit::Role::Tab, &tab).click();
    h.run_steps(3);
    assert!(h.state().active.is_none());
    h.state_mut().undo();
    assert_eq!(shown(&h).local_image, Some(first));
}

#[test]
fn states_are_edited_apart_and_shown_side_by_side() {
    let (mut h, _d) = window();
    graphic(&mut h, "icon");
    let bolt = h.state().g().unwrap().s.doc.find_by_name("Rayo").unwrap().id.clone();
    h.state_mut().add_state("Prueba");
    h.run_steps(3);
    h.get_by_label("Estado Prueba");
    let red = Value::Color3(creativity_core::Color3::rgb8(255, 0, 0));
    h.state_mut().g_exec(creativity_graphics::ops::set(&bolt, "Color", red.clone()));
    let seen = |h: &Harness<'_, App>| h.state().g().unwrap().view(&h.state().tokens()).nodes[&bolt].get("Color").cloned();
    assert_eq!(seen(&h), Some(red.clone()));
    h.get_by_label("Estado Normal").click();
    h.run_steps(2);
    assert_ne!(seen(&h), Some(red));
}

#[test]
fn graphics_are_saved_and_recovered_with_the_project() {
    let (mut h, d) = window();
    graphic(&mut h, "blank");
    h.state_mut().g_insert("Rectangle");
    let n = h.state().g().unwrap().s.doc.nodes.len();
    h.state_mut().save();
    assert!(!h.state().dirty());
    // Unsaved work of a graphic survives a crash.
    h.state_mut().g_insert("Ellipse");
    {
        // A crash: drop without saving.
        let app = h.state_mut();
        app.graphics.clear();
        app.active = None;
        app.open = None;
        app.open_project(&d.0);
    }
    h.run_steps(3);
    let g = &h.state().graphics[0];
    assert!(g.recovery.is_some());
    assert_eq!(g.s.doc.nodes.len(), n);
    h.get_by_label("Recuperar").click();
    h.run_steps(3);
    let g = &h.state().graphics[0];
    assert!(g.recovery.is_none());
    assert_eq!(g.s.doc.nodes.len(), n + 1);
    assert!(h.query_by_label("Recuperar cambios").is_none());
}

#[test]
fn every_panel_renders_with_a_graphic_open() {
    for preset in ["icon", "emblem", "panel", "atlas", "thumbnail", "decal", "banner"] {
        let (mut h, _d) = window();
        graphic(&mut h, preset);
        let ids: Vec<NodeId> = h.state().g().unwrap().s.doc.nodes.keys().cloned().collect();
        for id in ids {
            h.state_mut().g_mut().unwrap().sel = vec![id];
            h.run_steps(1);
        }
        for tab in ["Interfaz", "Diseño", "Gráfico", "Ver", "Studio", "Inicio"] {
            h.get_by_role_and_label(egui::accesskit::Role::Tab, tab).click();
            h.run_steps(2);
        }
        for t in [crate::app::LeftTab::Toolbox, crate::app::LeftTab::Library, crate::app::LeftTab::Design, crate::app::LeftTab::Graphics, crate::app::LeftTab::Studio] {
            h.state_mut().left_tab = t;
            h.run_steps(2);
        }
        h.state_mut().left_tab = crate::app::LeftTab::Graphics;
        h.state_mut().ginputs.compare = true;
        h.run_steps(3);
    }
}

#[test]
fn toolbox_and_layers_follow_the_open_document() {
    let (mut h, _d) = window();
    let n = count(&h);
    graphic(&mut h, "blank");
    h.state_mut().left_tab = crate::app::LeftTab::Toolbox;
    h.run_steps(3);
    assert!(h.query_by_label("Insertar UIPadding").is_none());
    h.get_by_label("Insertar Ellipse").click();
    h.run_steps(3);
    let e = layer(&h);
    assert_eq!(e.class, "Ellipse");
    h.get_by_label(&format!("{} Ellipse", e.name));
    // Delete, duplicate and undo act on the graphic.
    h.state_mut().duplicate_selected();
    assert!(layer(&h).name.ends_with("copia"));
    h.state_mut().delete_selected();
    h.run_steps(2);
    assert_eq!(count(&h), n, "the interface is untouched");
}

/// Plan §14: a screen with 1,000 simple nodes. What the window computes per
/// frame, without the GPU; the limits only count in release builds.
#[test]
fn a_thousand_nodes_stay_within_the_frame_budget() {
    let _alone = ALONE.write().unwrap_or_else(|e| e.into_inner());
    let (mut h, d) = open_window();
    let bar = node(&h, "CreativityHUD").id;
    let many = (0..1000)
        .map(|i| {
            let mut n = creativity_document::Node::new(if i % 3 == 0 { "TextLabel" } else { "Frame" }, &format!("N{i}"));
            n.properties.insert("Position".into(), Value::UDim2(UDim2::from_offset((i % 40) * 45, (i / 40) * 40)));
            n.properties.insert("Size".into(), Value::UDim2(UDim2::from_offset(40, 34)));
            creativity_commands::Command::CreateNode { node: n, parent: Some(bar.clone()), index: None }
        })
        .collect();
    h.state_mut().exec(creativity_commands::Command::Group { label: "mil".into(), commands: many });
    h.state_mut().save();
    h.run_steps(5);
    let c = h.state().screen_rect.center();
    h.event(Event::PointerMoved(c));
    let frame = |h: &mut Harness<'_, App>| {
        let t = std::time::Instant::now();
        h.run_steps(1);
        let shapes = h.output().shapes.clone();
        let n = h.ctx.tessellate(shapes, 1.0).len();
        assert!(n > 0);
        t.elapsed().as_secs_f64() * 1000.0
    };
    let at = |v: &mut Vec<f64>, p: f64| {
        v.sort_by(f64::total_cmp);
        v[((v.len() - 1) as f64 * p) as usize]
    };
    // Moving around: wheel zoom and panning. The best of three runs, since
    // the other tests share the processor.
    let mut nav: Vec<f64> = (0..3)
        .map(|_| {
            let mut v: Vec<f64> = (0..200)
                .map(|i| {
                    h.event(Event::PointerMoved(c + Vec2::new((i % 20) as f32 * 8.0, 0.0)));
                    h.event(Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: Vec2::new(0.0, if i % 20 < 10 { 1.0 } else { -1.0 }),
                        modifiers: Modifiers::NONE,
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                    });
                    frame(&mut h)
                })
                .collect();
            (at(&mut v, 0.95), v)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap()
        .1;
    // A command, until it is seen.
    let id = node(&h, "N500").id;
    let mut cmd: Vec<f64> = (0..100)
        .map(|i| {
            let t = std::time::Instant::now();
            h.state_mut().exec(creativity_commands::Command::SetProperty { id: id.clone(), property: "Position".into(), value: Some(Value::UDim2(UDim2::from_offset(i, i))) });
            frame(&mut h);
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    h.state_mut().save();
    let dir = h.state().open.as_ref().unwrap().s.project.root.clone();
    let t = std::time::Instant::now();
    h.state_mut().open_project(&dir);
    h.run_steps(1);
    let open = t.elapsed().as_secs_f64() * 1000.0;
    let (p95, p99, c95) = (at(&mut nav, 0.95), at(&mut nav, 0.99), at(&mut cmd, 0.95));
    println!("1.000 nodos: fotograma p95 {p95:.1} ms, p99 {p99:.1} ms; comando p95 {c95:.1} ms; abrir {open:.0} ms");
    if !cfg!(debug_assertions) {
        assert!(p95 < 16.7 && c95 < 100.0 && open < 3000.0);
    }
    drop(d);
}

/// Plan §18: damaged projects are refused with a message, never with a crash.
#[test]
fn damaged_projects_are_refused_and_the_window_goes_on() {
    let (mut h, _d) = window();
    let root = h.state().open.as_ref().unwrap().s.project.root.clone();
    let file = |sub: &str, ext: &str| std::fs::read_dir(root.join(sub)).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == ext)).unwrap();
    let (doc, manifest) = (file("documents", "json"), root.join("creativity.json"));
    let good = (std::fs::read(&doc).unwrap(), std::fs::read(&manifest).unwrap());
    let away = std::env::temp_dir().join(NodeId::new().to_string());
    std::fs::create_dir_all(&away).unwrap();
    let outside = String::from_utf8(good.1.clone()).unwrap().replace("documents/", "/documents/");
    let cases: Vec<(&str, &std::path::Path, Vec<u8>)> = vec![
        ("cut document", &doc, good.0[..good.0.len() / 2].to_vec()),
        ("empty document", &doc, vec![]),
        ("binary document", &doc, (0..=255).collect()),
        ("deep document", &doc, vec![b'['; 200_000]),
        ("future document", &doc, String::from_utf8(good.0.clone()).unwrap().replacen("\"schema_version\": ", "\"schema_version\": 9", 1).into_bytes()),
        ("cut manifest", &manifest, good.1[..good.1.len() / 2].to_vec()),
        ("manifest pointing outside", &manifest, outside.into_bytes()),
    ];
    for (what, path, bytes) in cases {
        // Leave the project first, so nothing is saved over the damage.
        h.state_mut().open_project(&away);
        std::fs::write(path, bytes).unwrap();
        h.state_mut().toasts.clear();
        h.state_mut().open_project(&root);
        h.run_steps(2);
        assert!(h.state().open.is_none(), "{what}");
        assert!(h.state().toasts.iter().any(|t| t.error), "{what} says why");
        std::fs::write(&doc, &good.0).unwrap();
        std::fs::write(&manifest, &good.1).unwrap();
    }
    // Damage that does not touch the work does not stop it.
    std::fs::write(root.join("catalog.sqlite"), b"not a database").unwrap();
    h.state_mut().open_project(&root);
    h.run_steps(2);
    assert!(h.state().open.is_some(), "a damaged catalog does not lose the project");
    let _ = std::fs::remove_dir_all(away);
}

#[test]
fn code_and_canvas_edit_the_same_button() {
    use creativity_commands::Command;
    let (mut h, _d) = window();
    h.state_mut().show.left = true;
    h.run_steps(2);
    h.get_by_label("Interfaz").click();
    h.run_steps(3);
    assert!(h.state().code.text.contains("AbilityButton"), "{}", h.state().code.text);

    // From the code: the button's width.
    let ability = node(&h, "AbilityButton").id;
    let text = h.state().code.text.replace("UDim2.fromOffset(96, 96)", "UDim2.fromOffset(150, 96)");
    h.state_mut().code.typed(text);
    h.state_mut().code.edited = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));
    h.run_steps(3);
    assert_eq!(node(&h, "AbilityButton").get("Size"), Some(&Value::UDim2(UDim2::from_offset(150, 96))));

    // From the inspector or canvas: the code follows.
    h.state_mut().exec(Command::SetProperty { id: ability, property: "Size".into(), value: Some(Value::UDim2(UDim2::from_offset(180, 96))) });
    h.run_steps(3);
    assert!(h.state().code.text.contains("UDim2.fromOffset(180, 96)"), "{}", h.state().code.text);

    // A typing error keeps the last valid view and says where.
    let rev = h.state().open.as_ref().unwrap().s.doc.revision;
    let broken = h.state().code.text.replace("UDim2.fromOffset(180, 96)", "UDim2.fromOffset(180,");
    h.state_mut().code.typed(broken);
    h.state_mut().code.edited = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));
    h.run_steps(3);
    assert!(h.state().code.error.is_some());
    assert_eq!(h.state().open.as_ref().unwrap().s.doc.revision, rev);
    assert_eq!(node(&h, "AbilityButton").get("Size"), Some(&Value::UDim2(UDim2::from_offset(180, 96))));
    h.get_by_label_contains("última versión válida");
}

#[test]
fn file_menu_has_settings_and_advanced_options() {
    let (mut h, _d) = window();
    h.get_by_label("Archivo").click();
    h.run_steps(2);
    h.get_by_label("Configuración…").click();
    h.run_steps(3);
    assert!(h.state().show_settings);
    h.get_by_label("Escala de la interfaz");
    h.get_by_label("Abrir el último proyecto al iniciar").click();
    h.run_steps(2);
    assert!(!h.state().settings.reopen_last);
    h.get_by_label("Cerrar").click();
    h.run_steps(2);
    assert!(!h.state().show_settings);

    h.get_by_label("Archivo").click();
    h.run_steps(2);
    h.get_by_label("Opciones avanzadas").click();
    h.run_steps(2);
    h.get_by_label("Comprobar el documento").click();
    h.run_steps(2);
    assert!(h.state().toasts.iter().any(|t| t.text.contains("está bien")), "{:?}", h.state().toasts.iter().map(|t| &t.text).collect::<Vec<_>>());
}

#[test]
fn right_click_has_advanced_options() {
    let (mut h, _d) = window();
    let bar = node(&h, "HealthBar");
    h.state_mut().selected = Some(bar.id.clone());
    h.run_steps(2);
    let row = h.get_by_label("HealthBar Frame").rect().center();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: row, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    h.run_steps(2);
    h.get_by_label("Opciones avanzadas").click();
    h.run_steps(2);
    h.get_by_label("Copiar como Luau");
    h.get_by_label("Ver en el código");
    h.get_by_label("Quitar todas las propiedades").click();
    h.run_steps(2);
    assert!(node(&h, "HealthBar").properties.is_empty());
    h.state_mut().undo();
    assert_eq!(node(&h, "HealthBar").properties, bar.properties);
}

#[test]
fn the_logo_is_in_the_menu_bar_and_on_the_welcome_screen() {
    let (mut h, _d) = window();
    assert!(h.query_by_label("Logo de Creativity").is_some(), "menu bar");
    h.state_mut().open = None;
    h.run_steps(2);
    assert_eq!(h.query_all_by_label("Logo de Creativity").count(), 2, "menu bar and welcome screen");
}

/// Minimal Studio for the whole HUD journey: pairs over HTTP, applies batches
/// like the plugin, and reports its managed objects.
struct StudioPlace {
    state: creativity_sync::Snapshot,
    revision: u64,
    token: String,
    port: u16,
}

impl StudioPlace {
    fn post(&self, path: &str, body: serde_json::Value) -> serde_json::Value {
        ureq::post(&format!("http://127.0.0.1:{}{path}", self.port)).set("X-Creativity-Token", &self.token).send_json(body).unwrap().into_json().unwrap_or_default()
    }

    fn connect(&mut self, h: &Harness<'_, App>) {
        let b = h.state().open.as_ref().unwrap().bridge.clone().unwrap();
        self.port = b.port;
        self.token.clear();
        let pair = serde_json::json!({"code": b.pairing_code(), "protocol_versions": [1], "studio_session_id": "s", "place_name": "Lugar de prueba", "place_id": 4242, "revision": self.revision, "snapshot": self.state.to_nodes(), "duplicates": []});
        self.token = self.post("/v1/pair", pair)["token"].as_str().unwrap().to_string();
        self.report("conexión");
    }

    fn report(&self, reason: &str) {
        self.post("/v1/report", serde_json::json!({"reason": reason, "revision": self.revision, "snapshot": self.state.to_nodes(), "duplicates": [], "play_mode": false}));
    }

    /// Wait for the next batch, apply it and acknowledge it. Returns its operations.
    fn receive(&mut self, h: &mut Harness<'_, App>) -> Vec<creativity_sync::protocol::Op> {
        self.receive_ack(h, true)
    }

    /// `ack: false` applies the batch but the confirmation never arrives.
    fn receive_ack(&mut self, h: &mut Harness<'_, App>, ack: bool) -> Vec<creativity_sync::protocol::Op> {
        for _ in 0..60 {
            h.run_steps(1);
            let r = self.post("/v1/poll", serde_json::json!({}));
            if r["kind"] == "batch" {
                let batch: creativity_sync::protocol::Batch = serde_json::from_value(r["batch"].clone()).unwrap();
                assert_eq!(batch.base_revision, self.revision, "the batch builds on what Studio has");
                self.state = creativity_sync::apply_ops(&self.state, &batch.operations).unwrap();
                self.revision = batch.target_revision;
                if ack {
                    self.post("/v1/ack", serde_json::json!({"batch_id": batch.batch_id, "ok": true, "applied_revision": self.revision, "errors": []}));
                }
                return batch.operations;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        Vec::new()
    }

    fn count(&self, name: &str) -> usize {
        self.state.nodes.values().filter(|n| n.name == name).count()
    }
}

/// The first journey of the audit (T01 without real Studio): HUD template,
/// inspector edit, Luau edit, save, reopen, two sends with a manual change in
/// Studio in between. Every object exists once and the manual change stays.
#[test]
fn hud_journey_inspector_luau_save_reopen_and_two_sends() {
    use creativity_commands::Command;
    let (mut h, d) = window();
    let dir = d.0.clone();

    // Inspector: the health text.
    let label = node(&h, "HealthLabel").id;
    set_text(&mut h, &label, "80 / 100");
    // Luau: the ability button's width.
    h.state_mut().show.left = true;
    h.run_steps(2);
    h.get_by_label("Interfaz").click();
    h.run_steps(3);
    let text = h.state().code.text.replace("UDim2.fromOffset(96, 96)", "UDim2.fromOffset(120, 96)");
    h.state_mut().code.typed(text);
    h.state_mut().code.edited = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));
    h.run_steps(3);
    assert_eq!(node(&h, "AbilityButton").get("Size"), Some(&Value::UDim2(UDim2::from_offset(120, 96))));

    // Save and reopen: both edits come back.
    h.state_mut().save();
    h.state_mut().open_project(&dir);
    h.run_steps(4);
    assert_eq!(text_of(&h, &label), "80 / 100");
    assert_eq!(node(&h, "AbilityButton").get("Size"), Some(&Value::UDim2(UDim2::from_offset(120, 96))));
    let objects = count(&h);

    // First send to an empty place.
    let mut studio = StudioPlace { state: Default::default(), revision: 0, token: String::new(), port: 0 };
    studio.connect(&h);
    h.run_steps(2);
    h.state_mut().send(creativity_sync::Policy::Merge);
    let first = studio.receive(&mut h);
    assert!(!first.is_empty(), "the first send creates the HUD");
    assert_eq!(studio.state.nodes.len(), objects, "one Studio object per node");

    // By hand in Studio: the button's transparency, which Creativity never touched.
    let ability = node(&h, "AbilityButton").id;
    studio.state.nodes.get_mut(&ability).unwrap().properties.insert("BackgroundTransparency".into(), Value::Number(0.5));
    studio.report("cambio");

    // Close and reopen Creativity, then edit one property and send again.
    h.state_mut().save();
    h.state_mut().open_project(&dir);
    h.run_steps(4);
    studio.connect(&h);
    h.run_steps(2);
    h.state_mut().exec(Command::SetProperty { id: label.clone(), property: "Text".into(), value: Some(Value::String("60 / 100".into())) });
    h.run_steps(2);
    h.state_mut().send(creativity_sync::Policy::Merge);
    let second = studio.receive(&mut h);
    assert!(
        second.iter().all(|op| !matches!(op, creativity_sync::protocol::Op::Create { .. } | creativity_sync::protocol::Op::Delete { .. })),
        "the second send neither recreates nor deletes: {second:?}"
    );
    assert_eq!(studio.state.nodes.len(), objects);
    for name in ["HealthLabel", "AbilityButton"] {
        assert_eq!(studio.count(name), 1, "{name} appears once");
    }
    assert_eq!(studio.state.value(&label, "Text"), Some(Value::String("60 / 100".into())));
    assert_eq!(studio.state.value(&ability, "BackgroundTransparency"), Some(Value::Number(0.5)), "the manual change stays");
}

/// F20: Studio applies a batch, the confirmation is lost and Creativity is
/// restarted. Sending again must not create anything twice.
#[test]
fn a_batch_applied_without_confirmation_is_not_duplicated_after_a_restart() {
    let (mut h, d) = window();
    let dir = d.0.clone();
    let objects = count(&h);
    let mut studio = StudioPlace { state: Default::default(), revision: 0, token: String::new(), port: 0 };
    studio.connect(&h);
    h.run_steps(2);
    h.state_mut().send(creativity_sync::Policy::Merge);
    assert!(!studio.receive_ack(&mut h, false).is_empty());

    h.state_mut().open_project(&dir);
    h.run_steps(4);
    studio.connect(&h);
    h.run_steps(2);
    let label = node(&h, "HealthLabel").id;
    set_text(&mut h, &label, "10 / 100");
    h.run_steps(2);
    h.state_mut().send(creativity_sync::Policy::Merge);
    let again = studio.receive(&mut h);
    assert!(again.iter().all(|op| !matches!(op, creativity_sync::protocol::Op::Create { .. })), "{again:?}");
    assert_eq!(studio.state.nodes.len(), objects);
    assert_eq!(studio.count("HealthLabel"), 1);
    assert_eq!(studio.state.value(&label, "Text"), Some(Value::String("10 / 100".into())));
}

/// F01: "Guardar una copia" saves, copies and continues in the copy; the
/// original keeps what it had.
#[test]
fn save_a_copy_continues_in_the_copy_and_keeps_the_original() {
    let (mut h, d) = window();
    let label = node(&h, "HealthLabel").id;
    set_text(&mut h, &label, "Copia 1");
    let dest = d.0.with_file_name(format!("{} copia con tildes ñ", NodeId::new()));
    h.state_mut().save_copy_to(&dest);
    h.run_steps(2);
    assert_eq!(h.state().open.as_ref().unwrap().s.project.root, dest);
    assert_eq!(text_of(&h, &label), "Copia 1");
    set_text(&mut h, &label, "Solo en la copia");
    h.state_mut().save();
    h.state_mut().open_project(&d.0);
    h.run_steps(2);
    assert_eq!(text_of(&h, &label), "Copia 1", "the original is untouched");
    h.state_mut().open = None;
    let _ = std::fs::remove_dir_all(&dest);
}

/// F02: when the document cannot be written, the edits stay (journaled and
/// unsaved), the error is said once, and saving works again afterwards.
#[test]
fn a_document_that_cannot_be_written_keeps_the_edits_and_warns_once() {
    let (mut h, d) = window();
    let doc_path = {
        let o = h.state().open.as_ref().unwrap();
        let r = &o.s.project.manifest.documents[0];
        o.s.project.resolve(&r.path).unwrap()
    };
    #[allow(clippy::permissions_set_readonly_false)]
    let set_ro = |ro: bool| {
        let mut p = std::fs::metadata(&doc_path).unwrap().permissions();
        p.set_readonly(ro);
        std::fs::set_permissions(&doc_path, p).unwrap();
    };
    set_ro(true);
    let label = node(&h, "HealthLabel").id;
    set_text(&mut h, &label, "sin permiso");
    h.state_mut().open.as_mut().unwrap().last_change = std::time::Instant::now() - std::time::Duration::from_secs(2);
    h.state_mut().toasts.clear();
    for _ in 0..30 {
        h.run_steps(1);
    }
    let errors = h.state().toasts.iter().filter(|t| t.error).count();
    assert!(h.state().open.as_ref().unwrap().s.dirty(), "the edit is still pending");
    assert_eq!(errors, 1, "one warning, not one per frame: {:?}", h.state().toasts.iter().map(|t| &t.text).collect::<Vec<_>>());
    assert!(h.state().toasts.iter().any(|t| t.text.contains("Guardar una copia") && !t.text.contains("io error")));
    set_ro(false);
    h.state_mut().save();
    assert!(!h.state().open.as_ref().unwrap().s.dirty());
    h.state_mut().open_project(&d.0);
    assert_eq!(text_of(&h, &label), "sin permiso");
}

/// F02: with the document read-only, "Guardar una copia" still keeps the
/// unsaved edit, in a copy that can be written.
#[test]
fn a_copy_rescues_edits_that_could_not_be_saved() {
    let (mut h, d) = window();
    let doc_path = {
        let o = h.state().open.as_ref().unwrap();
        o.s.project.resolve(&o.s.project.manifest.documents[0].path).unwrap()
    };
    let mut p = std::fs::metadata(&doc_path).unwrap().permissions();
    p.set_readonly(true);
    std::fs::set_permissions(&doc_path, p.clone()).unwrap();
    let label = node(&h, "HealthLabel").id;
    set_text(&mut h, &label, "rescatado");
    let dest = d.0.with_file_name(format!("{} rescate", NodeId::new()));
    h.state_mut().save_copy_to(&dest);
    h.run_steps(2);
    assert_eq!(h.state().open.as_ref().unwrap().s.project.root, dest);
    assert_eq!(text_of(&h, &label), "rescatado");
    set_text(&mut h, &label, "y se puede seguir guardando");
    h.state_mut().save();
    assert!(!h.state().open.as_ref().unwrap().s.dirty());
    h.state_mut().open = None;
    #[allow(clippy::permissions_set_readonly_false)]
    p.set_readonly(false);
    std::fs::set_permissions(&doc_path, p).unwrap();
    let _ = std::fs::remove_dir_all(&dest);
}

/// F10 from the library: moving an image updates the interface through its
/// history (undoable), and a file moved by hand is found by its content.
#[test]
fn a_library_image_moves_with_its_uses_and_a_hand_move_is_repaired() {
    let (mut h, d) = window();
    let project = h.state().open.as_ref().unwrap().s.project.clone();
    let cat = creativity_assets::Catalog::open(&project).unwrap();
    let (a, _) = cat.import_bytes(&project, "icono", &creativity_assets::png::ability_icon_png()).unwrap();
    let id = h.state().doc().unwrap().nodes.values().find(|n| n.class.starts_with("Image")).map(|n| n.id.clone()).expect("the HUD has an image");
    let mut meta = h.state().doc().unwrap().get(&id).unwrap().meta.clone();
    meta.local_image = Some(a.rel_path.clone());
    h.state_mut().exec(creativity_commands::Command::SetMeta { id: id.clone(), meta });
    h.state_mut().show_left(crate::app::LeftTab::Library);
    h.state_mut().library = None;
    h.run_steps(3);
    assert_eq!(h.state().asset_uses(&a.rel_path), 1);

    h.get_by_label("Mover o renombrar").click();
    h.run_steps(2);
    let to = "assets/hud/iconos/vida.png";
    h.state_mut().library_move.as_mut().unwrap().1 = to.into();
    h.get_by_label("Mover aquí").click();
    h.run_steps(3);
    let image = |h: &Harness<'_, App>| h.state().doc().unwrap().get(&id).unwrap().meta.local_image.clone();
    assert_eq!(image(&h).as_deref(), Some(to));
    assert!(d.0.join(to).is_file() && !d.0.join(&a.rel_path).exists());
    assert!(!h.state().open.as_ref().unwrap().s.dirty(), "saved right after the move");
    let on_disk = project.first_document().unwrap();
    assert_eq!(on_disk.get(&id).unwrap().meta.local_image.as_deref(), Some(to));
    h.state_mut().undo();
    assert_eq!(image(&h), Some(a.rel_path.clone()), "the move is one undoable step in the document");
    h.state_mut().redo();
    assert_eq!(image(&h).as_deref(), Some(to));

    let by_hand = "assets/movido-a-mano.png";
    std::fs::rename(d.0.join(to), d.0.join(by_hand)).unwrap();
    h.get_by_label("Reparar referencias rotas").click();
    h.run_steps(3);
    assert_eq!(image(&h).as_deref(), Some(by_hand), "found by its content");
    assert!(cat.by_path(by_hand).unwrap().is_some());
}

/// F07: several objects selected with Ctrl+click in the Explorer show their
/// shared properties, mark the ones that differ, and one edit sets them all
/// in a single undo step.
#[test]
fn several_selected_objects_show_mixed_values_and_change_together() {
    let (mut h, _d) = window();
    let (bar, fill) = (node(&h, "HealthBar").id, node(&h, "Fill").id);
    h.get_by_label("HealthBar Frame").click();
    h.run_steps(2);
    h.get_by_label("Fill Frame").click_modifiers(Modifiers::COMMAND);
    h.run_steps(3);
    assert_eq!(h.state().selection(), vec![bar.clone(), fill.clone()]);
    assert!(h.query_by_label_contains("2 objetos seleccionados (Frame)").is_some());
    // Size differs between the bar and its fill; BorderSizePixel is the same.
    assert!(h.query_by_label("Size (valores distintos)").is_some());
    assert!(h.query_by_label("BorderSizePixel").is_some());
    assert!(h.query_by_label("BorderSizePixel (valores distintos)").is_none());

    let red = Value::Color3(creativity_core::Color3 { r: 1.0, g: 0.0, b: 0.0 });
    let ids = h.state().selection();
    h.state_mut().exec(crate::inspector::set_on_all(&ids, "BackgroundColor3", Some(red.clone())));
    h.run_steps(2);
    for id in [&bar, &fill] {
        assert_eq!(h.state().doc().unwrap().get(id).unwrap().get("BackgroundColor3"), Some(&red));
    }
    assert!(h.query_by_label("BackgroundColor3 (valores distintos)").is_none());
    h.state_mut().undo();
    h.run_steps(2);
    assert_ne!(h.state().doc().unwrap().get(&bar).unwrap().get("BackgroundColor3"), h.state().doc().unwrap().get(&fill).unwrap().get("BackgroundColor3"), "one undo puts both back");

    // Ctrl+click again takes it out; a plain click leaves one object.
    h.get_by_label("Fill Frame").click_modifiers(Modifiers::COMMAND);
    h.run_steps(2);
    assert_eq!(h.state().selection(), vec![bar.clone()]);
    h.get_by_label("Fill Frame").click_modifiers(Modifiers::COMMAND);
    h.run_steps(2);
    h.get_by_label("HealthLabel TextLabel").click();
    h.run_steps(2);
    assert_eq!(h.state().selection().len(), 1);
}

/// F24 from the File menu: the interface goes to a Rojo project, a text
/// changed there comes back as one undoable step, and nothing is duplicated.
#[test]
fn a_rojo_project_is_written_and_its_changes_come_back_once() {
    let (mut h, d) = window();
    h.get_by_label("Archivo").click();
    h.run_steps(2);
    assert!(h.query_by_label("Exportar a proyecto Rojo…").is_some());
    assert!(h.query_by_label("Importar cambios de un proyecto Rojo…").is_some());
    h.key_press(egui::Key::Escape);
    h.run_steps(2);

    let rojo = d.0.with_extension("rojo");
    h.state_mut().rojo_export_to(&rojo);
    let file = rojo.join("src/StarterGui/CreativityHUD.rbxmx");
    let xml = std::fs::read_to_string(&file).unwrap();
    assert!(rojo.join("default.project.json").is_file() && xml.contains("80 / 100"));
    std::fs::write(&file, xml.replace("80 / 100", "95 / 100")).unwrap();

    let label = node(&h, "HealthLabel").id;
    let before = count(&h);
    h.state_mut().rojo_import_from(&rojo);
    h.run_steps(2);
    assert_eq!(text_of(&h, &label), "95 / 100");
    assert_eq!(count(&h), before, "same ids: nothing is duplicated");
    assert!(h.state().log.back().is_some_and(|(m, err)| m.contains("0 objetos nuevos y 1 cambiados") && !err), "{:?}", h.state().log.back());
    h.state_mut().undo();
    assert_eq!(text_of(&h, &label), "80 / 100", "the import is one undo step");
    std::fs::remove_dir_all(&rojo).ok();
}

/// Smart guides, a selection rectangle, moving several objects and aligning
/// them from the keyboard, all on the interface canvas.
#[test]
fn the_canvas_snaps_selects_by_rectangle_moves_and_aligns_several() {
    let (mut h, _d) = window();
    let (bar, btn) = (node(&h, "HealthBar").id, node(&h, "AbilityButton").id);
    let y = |h: &Harness<'_, App>, id: &NodeId| h.state().view().unwrap().placed()[id].rect;
    // The button's bottom lines up with the bar's (1056). Dragged 3 px off, it snaps back and shows the guide.
    h.state_mut().selected = Some(btn.clone());
    h.run_steps(2);
    let from = on_screen(&h, 1848.0, 1000.0);
    let s = h.state().view_scale;
    h.event(Event::PointerMoved(from));
    h.run_steps(2);
    button(&mut h, from, true);
    for to in [from + Vec2::new(0.0, -60.0), from + Vec2::new(0.0, -3.0 * s)] {
        h.event(Event::PointerMoved(to));
        h.run_steps(1);
    }
    assert!(h.state().guides.iter().any(|g| g.y0 == g.y1 && (g.y0 - 1056.0).abs() < 0.5), "{:?}", h.state().guides);
    button(&mut h, from + Vec2::new(0.0, -3.0 * s), false);
    h.run_steps(2);
    assert_eq!((y(&h, &btn).y + y(&h, &btn).h).round(), 1056.0, "snapped back onto the bar's bottom");
    assert!(h.state().guides.is_empty(), "guides go when the gesture ends");

    // A rectangle over the bottom of the screen catches both, and not what is inside them.
    let a = on_screen(&h, 8.0, 900.0);
    drag(&mut h, a, Vec2::new(1905.0, 175.0) * s);
    let mut sel = h.state().selection();
    sel.sort();
    let mut both = vec![bar.clone(), btn.clone()];
    both.sort();
    assert_eq!(sel, both);

    // Dragging one of them moves both, in one undo step.
    let (b0, n0) = (y(&h, &bar).y, y(&h, &btn).y);
    let a = on_screen(&h, 100.0, 1040.0);
    drag(&mut h, a, Vec2::new(0.0, -100.0) * s);
    assert_eq!(((b0 - y(&h, &bar).y).round(), (n0 - y(&h, &btn).y).round()), (100.0, 100.0));
    assert_eq!(h.state().selection().len(), 2, "the selection stays");

    // Alt+W lines up their tops; undo takes it back.
    if let Some(f) = h.ctx.memory(|m| m.focused()) {
        h.ctx.memory_mut(|m| m.surrender_focus(f));
    }
    h.key_press_modifiers(Modifiers::ALT, egui::Key::W);
    h.run_steps(2);
    assert_eq!(y(&h, &bar).y, y(&h, &btn).y);
    h.state_mut().undo();
    h.run_steps(2);
    assert_ne!(y(&h, &bar).y, y(&h, &btn).y);
}

fn doc(h: &Harness<'_, App>) -> creativity_document::Document {
    h.state().open.as_ref().unwrap().s.doc.clone()
}

/// Shift+A puts the selection in an auto layout row; the pink gap between
/// the objects is dragged to change the spacing, and both steps undo.
#[test]
fn shift_a_makes_an_auto_layout_whose_gap_is_dragged_on_the_canvas() {
    let (mut h, _d) = window();
    let (bar, btn) = (node(&h, "HealthBar").id, node(&h, "AbilityButton").id);
    let gui = node(&h, "CreativityHUD").id;
    h.state_mut().set_selection(vec![bar.clone(), btn.clone()]);
    h.run_steps(2);
    if let Some(f) = h.ctx.memory(|m| m.focused()) {
        h.ctx.memory_mut(|m| m.surrender_focus(f));
    }
    h.key_press_modifiers(Modifiers::SHIFT, egui::Key::A);
    h.run_steps(3);
    let frame = h.state().selected.clone().unwrap();
    let d = doc(&h);
    assert_eq!(d.nodes[&frame].parent, Some(gui.clone()));
    assert_eq!((d.nodes[&bar].parent.as_ref(), d.nodes[&btn].parent.as_ref()), (Some(&frame), Some(&frame)));
    let gap = creativity_ui_editor::autolayout::gap_of(&d, &frame).unwrap();
    assert_eq!(gap, 1800 - 344, "the gap they had");

    // The gap band lies between the bar (ends at 344) and the button: drag it 400 px left.
    let s = h.state().view_scale;
    let from = on_screen(&h, 344.0 + gap as f32 / 2.0, 1020.0);
    drag(&mut h, from, Vec2::new(-400.0, 0.0) * s);
    let now = creativity_ui_editor::autolayout::gap_of(&doc(&h), &frame).unwrap();
    assert!((now - (gap - 400)).abs() <= 1, "{now}");
    assert_eq!(doc(&h).nodes[&bar].parent, Some(frame.clone()), "dragging the gap moves nothing else");

    h.state_mut().undo();
    assert_eq!(creativity_ui_editor::autolayout::gap_of(&doc(&h), &frame), Some(gap));
    h.state_mut().undo();
    let d = doc(&h);
    assert!(!d.contains(&frame) && d.nodes[&bar].parent == Some(gui));
}

/// Every device side by side: a click on another one edits there, with the
/// object under the pointer selected.
#[test]
fn all_devices_show_side_by_side_and_a_click_edits_on_that_one() {
    let (mut h, _d) = window();
    h.get_by_label("Todas las pantallas").click();
    h.run_steps(3);
    assert!(h.state().all_devices);
    // The row: PC 1920, PC 1366, tablet 1024, landscape phone 844, then the portrait phone (390 × 844), 120 apart.
    let s = h.state().view_scale;
    let x = 1920.0 + 1366.0 + 1024.0 + 844.0 + 4.0 * 120.0;
    // On the portrait phone the ability button sits at x 270..366, y 724..820; its icon covers the middle.
    let at = h.state().screen_rect.min + Vec2::new(x + 282.0, 812.0) * s;
    h.event(Event::PointerMoved(at));
    h.run_steps(1);
    button(&mut h, at, true);
    button(&mut h, at, false);
    h.run_steps(3);
    assert_eq!(egui_preset_name(&h), "Teléfono vertical 390×844");
    assert_eq!(h.state().selected, Some(node(&h, "AbilityButton").id));
}

fn egui_preset_name(h: &Harness<'_, App>) -> &'static str {
    crate::app::PRESETS[h.state().preset].0
}

/// The selection exports alone: PNG at twice its size, SVG, a vector PDF and
/// a vector EPS, which imports back as editable layers.
#[test]
fn the_selection_exports_to_png_svg_pdf_and_eps() {
    let (mut h, d) = window();
    let btn = node(&h, "AbilityButton").id;
    h.state_mut().set_selection(vec![btn]);
    h.run_steps(2);
    let base = d.0.with_extension("export");
    std::fs::create_dir_all(&base).unwrap();
    for ext in ["png", "svg", "pdf", "eps"] {
        h.state_mut().export_selection_to(&base.join(format!("boton.{ext}")));
    }
    let png = image::open(base.join("boton.png")).unwrap().to_rgba8();
    assert_eq!(png.dimensions(), (192, 192), "96 × 96 at twice the size");
    assert!(png.get_pixel(2, 2).0[3] < 100, "the round button leaves its corners clear");
    assert!(png.get_pixel(96, 170).0[3] > 200, "and fills its middle");
    let svg = std::fs::read_to_string(base.join("boton.svg")).unwrap();
    assert!(svg.contains("<svg") && svg.contains("viewBox"));
    let pdf = std::fs::read(base.join("boton.pdf")).unwrap();
    assert!(pdf.starts_with(b"%PDF-1.4") && pdf.ends_with(b"%%EOF\n"));
    assert!(h.state().toasts.last().is_some_and(|t| !t.error), "the last export went well");
    let eps = std::fs::read(base.join("boton.eps")).unwrap();
    assert!(eps.starts_with(b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 96 96\n"));
    // Back in as a new graphic of editable paths.
    let graphics = h.state().graphics.len();
    h.state_mut().import_vector_file(&base.join("boton.eps"));
    h.run_steps(2);
    assert_eq!(h.state().graphics.len(), graphics + 1, "{:?}", h.state().toasts.last().map(|t| &t.text));
    let g = h.state().graphics.last().unwrap();
    assert!(g.s.doc.nodes.values().filter(|n| n.class == "Path").count() >= 1);
    assert!(g.s.doc.nodes.values().any(|n| n.class == "Artboard" && n.name == "boton"));
    std::fs::remove_dir_all(&base).ok();
}

/// An interaction made in the inspector plays in the presentation and
/// exports as a LocalScript.
#[test]
fn a_button_opens_a_shop_in_the_presentation_and_exports_to_luau() {
    use creativity_commands::Command;
    use creativity_core::UDim;
    use creativity_document::{Action, Node};
    let (mut h, d) = window();
    let gui = h.state().open.as_ref().unwrap().s.doc.roots[0].clone();
    let shop = Node::new("Frame", "Tienda").prop("Visible", Value::Bool(false)).prop("Size", Value::UDim2(UDim2 { x: UDim { scale: 0.5, offset: 0 }, y: UDim { scale: 0.5, offset: 0 } }));
    let shop_id = shop.id.clone();
    h.state_mut().exec(Command::CreateNode { node: shop, parent: Some(gui), index: None });
    let btn = node(&h, "AbilityButton").id;
    h.state_mut().set_selection(vec![btn.clone()]);
    h.run_steps(2);
    h.get_by_label("Añadir interacción").click();
    h.run_steps(2);
    let list = doc(&h).design.interactions.clone();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].action, Action::Navigate { to: shop_id.clone() }, "the hidden screen is the first guess");
    // Open it on top instead.
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Qué").click();
    h.run_steps(2);
    h.get_by_label("Abrir encima").click();
    h.run_steps(2);
    assert_eq!(doc(&h).design.interactions[0].action, Action::OpenOverlay { to: shop_id.clone() });

    h.get_by_label("Presentar").click();
    h.run_steps(2);
    assert!(h.state().player.is_some(), "presenting");
    let at = on_screen(&h, 1848.0, 1008.0);
    h.event(Event::PointerMoved(at));
    h.run_steps(1);
    button(&mut h, at, true);
    button(&mut h, at, false);
    h.run_steps(40);
    let p = h.state().player.clone().unwrap();
    assert_eq!(p.overlays(), vec![shop_id.clone()], "the click on the ability button opened the shop");
    assert!(!p.animating(), "and the fade finished");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(h.state().player.is_none(), "Escape goes back to editing");

    let file = d.0.with_extension("lua");
    h.state_mut().export_prototype_to(&file);
    let src = std::fs::read_to_string(&file).unwrap();
    assert!(src.contains("TweenService") && src.contains("\"Tienda\"") && src.contains("actions.OpenOverlay"));
    std::fs::remove_file(file).ok();
}

/// «Calcar» in the Gráfico ribbon turns the chosen picture into coloured
/// shapes over it; «Desplazar» grows a copy of the shape.
#[test]
fn a_picture_is_traced_and_a_shape_offset_from_the_ribbon() {
    let (mut h, _d) = window();
    graphic(&mut h, "blank");
    let root = h.state().open.as_ref().unwrap().s.project.root.clone();
    std::fs::create_dir_all(root.join("assets")).unwrap();
    let pic = image::RgbaImage::from_fn(48, 48, |x, y| if (x as i32 - 24).pow(2) + (y as i32 - 24).pow(2) < 150 { image::Rgba([230, 40, 40, 255]) } else { image::Rgba([30, 30, 200, 255]) });
    pic.save(root.join("assets/diana.png")).unwrap();
    h.state_mut().g_image("assets/diana.png");
    h.run_steps(2);
    let img = h.state().g().unwrap().sel[0].clone();
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "Gráfico").click();
    h.run_steps(2);
    h.get_by_label("Calcar").click();
    h.run_steps(2);
    h.get_by_label("Blanco y negro").click();
    h.run_steps(3);
    let g = h.state().g().unwrap();
    let group = g.sel[0].clone();
    let d = &g.s.doc;
    assert_eq!(d.nodes[&group].class, "Group", "{:?}", h.state().toasts.last().map(|t| &t.text));
    assert_eq!(d.nodes[&group].children.len(), 2);
    let parent = d.nodes[&img].parent.clone();
    let kids = d.children_of(parent.as_ref());
    assert_eq!(kids.iter().position(|k| *k == group), kids.iter().position(|k| *k == img).map(|i| i + 1), "just above the picture");
    // The red disc is the second shape, and it grows.
    let disc = d.nodes[&group].children[1].clone();
    h.state_mut().g_mut().unwrap().sel = vec![disc.clone()];
    h.run_steps(2);
    let before = creativity_graphics::schema::vec2(&h.state().g().unwrap().s.doc.nodes[&disc], "Size").x;
    h.get_by_label("Desplazar").click();
    h.run_steps(2);
    h.get_by_label("Hacia fuera 4").click();
    h.run_steps(2);
    let g = h.state().g().unwrap();
    let grown = &g.s.doc.nodes[&g.sel[0]];
    assert!(grown.name.ends_with("desplazado"));
    assert!(creativity_graphics::schema::vec2(grown, "Size").x > before + 1.0);
    // Its outline drawn with the leaves brush: a group of leaves over it.
    let grown_id = g.sel[0].clone();
    h.get_by_label("Pinceles").click();
    h.run_steps(2);
    h.get_by_label("Hojas").click();
    h.run_steps(2);
    let g = h.state().g().unwrap();
    let leaves = &g.s.doc.nodes[&g.sel[0]];
    assert_eq!(leaves.class, "Group", "{:?}", h.state().toasts.last().map(|t| &t.text));
    assert!(leaves.name.ends_with("· Hojas"));
    assert!(leaves.children.len() >= 10, "{} pieces", leaves.children.len());
    assert_ne!(g.sel[0], grown_id);
}

/// A dull photo is developed from the inspector: automatic levels from its
/// histogram, then everything taken back in one click.
#[test]
fn a_photo_gets_automatic_levels_and_its_development_reset() {
    let (mut h, _d) = window();
    graphic(&mut h, "blank");
    let root = h.state().open.as_ref().unwrap().s.project.root.clone();
    std::fs::create_dir_all(root.join("assets")).unwrap();
    let pic = image::RgbaImage::from_fn(64, 64, |x, _| {
        let v = 80 + (x as u8);
        image::Rgba([v, v, v, 255])
    });
    pic.save(root.join("assets/gris.png")).unwrap();
    h.state_mut().g_image("assets/gris.png");
    h.run_steps(3);
    let img = h.state().g().unwrap().sel[0].clone();
    h.get_by_label("Niveles automáticos").click_accesskit();
    h.run_steps(2);
    let n = &h.state().g().unwrap().s.doc.nodes[&img];
    let (lo, hi) = (creativity_graphics::schema::num(n, "LevelBlack"), creativity_graphics::schema::num(n, "LevelWhite"));
    assert!((lo * 255.0 - 80.0).abs() < 2.0 && (hi * 255.0 - 143.0).abs() < 2.0, "{lo} {hi} {:?}", h.state().toasts.last().map(|t| &t.text));
    h.state_mut().g_exec(creativity_graphics::ops::set(&img, "Exposure", creativity_core::Value::Number(1.0)));
    h.run_steps(2);
    // A .cube LUT from outside the project is copied in and applied.
    let dir = root.with_extension("luts");
    std::fs::create_dir_all(&dir).unwrap();
    let outside = dir.join("negativo.cube");
    let mut cube = String::from("TITLE \"Negativo\"
LUT_3D_SIZE 2
");
    for b in 0..2 {
        for g in 0..2 {
            for r in 0..2 {
                cube.push_str(&format!("{} {} {}
", 1 - r, 1 - g, 1 - b));
            }
        }
    }
    std::fs::write(&outside, cube).unwrap();
    h.state_mut().g_load_lut(&outside);
    h.run_steps(2);
    let lut = creativity_graphics::schema::get(&h.state().g().unwrap().s.doc.nodes[&img], "Lut");
    assert!(lut.starts_with("assets/luts/negativo-") && root.join(&lut).exists(), "{lut:?} {:?}", h.state().toasts.last().map(|t| &t.text));
    std::fs::remove_dir_all(&dir).ok();
    h.get_by_label("Quitar LUT").click_accesskit();
    h.run_steps(2);
    assert!(creativity_graphics::schema::get(&h.state().g().unwrap().s.doc.nodes[&img], "Lut").is_empty());
    h.state_mut().g_undo(false);
    h.run_steps(2);
    h.get_by_label("Restablecer revelado").click_accesskit();
    h.run_steps(2);
    let n = &h.state().g().unwrap().s.doc.nodes[&img];
    assert!(creativity_graphics::schema::DEVELOP.iter().all(|k| n.get(k).is_none()), "{:?}", n.properties.keys().collect::<Vec<_>>());
    // One undo brings the whole development back.
    h.state_mut().g_undo(false);
    h.run_steps(2);
    let n = &h.state().g().unwrap().s.doc.nodes[&img];
    assert!(n.get("Exposure").is_some() && n.get("LevelBlack").is_some() && n.get("Lut").is_some());
}

/// Typing into a property left at its default: the first key gives the layer
/// its own value and shows the reset button, and the field keeps the keyboard.
#[test]
fn a_field_keeps_the_keyboard_when_its_reset_button_appears() {
    let (mut h, _d) = window();
    graphic(&mut h, "blank");
    h.state_mut().g_insert("Rectangle");
    h.run_steps(3);
    let id = layer(&h).id;
    let raw = |h: &Harness<'_, App>| h.state().g().unwrap().s.doc.nodes[&id].get("CornerRadius").cloned();
    assert_eq!(raw(&h), None, "the radius starts at its default");
    let label = h.get_by_label("CornerRadius").rect();
    let field = Pos2::new(label.right() + 26.0 + 20.0, label.center().y);
    h.event(Event::PointerMoved(field));
    h.run_steps(1);
    button(&mut h, field, true);
    button(&mut h, field, false);
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, egui::Key::A);
    for c in ["1", "2", "5"] {
        h.event(Event::Text(c.into()));
        h.run_steps(2);
    }
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(raw(&h), Some(creativity_core::Value::Number(125.0)));
}
