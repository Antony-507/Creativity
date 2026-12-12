//! Scene editor driven headlessly through the whole window.

use crate::app::{App, LeftTab};
use crate::scanvas::{handles, Eye, Handle};
use crate::scene::{Space, Tool};
use crate::ui_tests::{button, drag, graphic, node, window};
use creativity_commands::Command;
use creativity_core::{Color3, NodeId, Value, Vector3};
use creativity_document::{Document, Node};
use creativity_graphics::schema;
use creativity_scene::scene::{self, Ctx, Meshes};
use creativity_scene::{ops, studio};
use egui::{Key, Pos2, Vec2};
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;

type H = Harness<'static, App>;

fn sp(h: &H) -> &Space {
    h.state().sp().expect("a scene is shown")
}

fn named(h: &H, name: &str) -> Node {
    sp(h).s.doc.find_by_name(name).unwrap_or_else(|| panic!("{name} exists")).clone()
}

fn eye(h: &H) -> Eye {
    Eye::new(sp(h).camera(), sp(h).area)
}

fn middle(h: &H, id: &NodeId) -> Pos2 {
    eye(h).at(scene::world(&sp(h).s.doc, id).p).unwrap()
}

fn click(h: &mut H, at: Pos2) {
    h.event(egui::Event::PointerMoved(at));
    h.run_steps(1);
    button(h, at, true);
    button(h, at, false);
    h.run_steps(2);
}

#[test]
fn inserted_parts_stand_on_the_floor_and_undo_removes_them() {
    let (mut h, _d) = window();
    h.state_mut().new_scene("Escena");
    h.state_mut().left_tab = LeftTab::Toolbox;
    h.run_steps(3);
    h.get_by_label("Insertar Block").click();
    h.run_steps(3);
    let id = named(&h, "Bloque").id;
    assert_eq!(sp(&h).sel, std::slice::from_ref(&id));
    let (lo, _) = scene::bounds(&sp(&h).s.doc, &[id], creativity_scene::xf::Xf::ID).unwrap();
    assert!(lo.y.abs() < 1e-4);
    h.state_mut().undo();
    assert!(sp(&h).s.doc.roots.is_empty());
    h.state_mut().redo();
    assert_eq!(sp(&h).s.doc.roots.len(), 1);
}

#[test]
fn handles_move_turn_and_stretch_with_one_undo_step_each() {
    let (mut h, _d, id) = insert_block();
    let at = |h: &H| scene::world(&sp(h).s.doc, &id);
    let start = at(&h);
    for (tool, handle) in [(Tool::Move, Handle::Move(0)), (Tool::Rotate, Handle::Rotate(1)), (Tool::Scale, Handle::Face(1, 1.0))] {
        h.state_mut().sp_mut().unwrap().tool = tool;
        h.run_steps(2);
        let hs = handles(sp(&h), &eye(&h));
        let line = &hs.iter().find(|x| x.0 == handle).unwrap().1;
        // The end of the line; on rings, a point away from the others.
        let from = if tool == Tool::Rotate { line[line.len() / 6] } else { *line.last().unwrap() };
        let by = match tool {
            Tool::Rotate => Vec2::new(60.0, 20.0),
            Tool::Scale => Vec2::new(0.0, -40.0),
            _ => (*line.last().unwrap() - line[0]) * 0.8,
        };
        let before = sp(&h).s.doc.clone();
        drag(&mut h, from, by);
        let n = named(&h, "Bloque");
        match tool {
            Tool::Move => {
                let d = at(&h).p - start.p;
                assert!(d.x > 0.4 && d.y.abs() < 1e-3 && d.z.abs() < 1e-3, "{d}");
                assert!((d.x / 0.5 - (d.x / 0.5).round()).abs() < 1e-3, "snapped: {}", d.x);
            }
            Tool::Rotate => {
                let a = at(&h).q.angle_between(start.q).to_degrees();
                assert!(a > 10.0 && (a / 15.0 - (a / 15.0).round()).abs() < 1e-2, "{a}");
            }
            _ => {
                assert!(schema::vec3(&n, "Size").y > 4.2);
                // The bottom stays on the floor.
                let (lo, _) = scene::bounds(&sp(&h).s.doc, std::slice::from_ref(&id), creativity_scene::xf::Xf::ID).unwrap();
                assert!(lo.y.abs() < 1e-3, "{}", lo.y);
            }
        }
        h.state_mut().undo();
        assert_eq!(sp(&h).s.doc.nodes, before.nodes, "{tool:?} is one step");
        h.state_mut().redo();
    }
}

fn insert_block() -> (H, impl Drop, NodeId) {
    let (mut h, d) = window();
    h.state_mut().new_scene("Escena");
    h.run_steps(2);
    h.state_mut().insert("Block");
    h.state_mut().fit();
    h.run_steps(4);
    let id = named(&h, "Bloque").id;
    (h, d, id)
}

#[test]
fn clicks_select_models_and_double_clicks_go_inside() {
    let (mut h, _d, id) = insert_block();
    h.state_mut().s_group();
    let model = sp(&h).sel[0].clone();
    assert_eq!(sp(&h).s.doc.nodes[&model].class, "Model");
    h.state_mut().sp_mut().unwrap().sel.clear();
    h.run_steps(2);
    let at = middle(&h, &id);
    click(&mut h, at);
    assert_eq!(sp(&h).sel, std::slice::from_ref(&model));
    // Test frames last a quarter of a second.
    h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 1.5);
    click(&mut h, at);
    h.run_steps(8);
    h.state_mut().sp_mut().unwrap().sel.clear();
    click(&mut h, at);
    click(&mut h, at);
    assert_eq!(sp(&h).sel, [id], "the second click of a pair goes to the part");
    h.run_steps(12);
    let corner = sp(&h).area.left_bottom() + Vec2::new(20.0, -40.0);
    click(&mut h, corner);
    assert!(sp(&h).sel.is_empty());
    // Locked parts cannot be picked.
    let mut meta = sp(&h).s.doc.nodes[&model].meta.clone();
    meta.locked = true;
    h.state_mut().s_exec(Command::SetMeta { id: model, meta });
    h.run_steps(2);
    click(&mut h, at);
    assert!(sp(&h).sel.is_empty());
    // A frame around it does not either; unlocked it does.
    h.state_mut().undo();
    let a = sp(&h).area.left_top() + Vec2::new(6.0, 6.0);
    let by = sp(&h).area.size() - Vec2::splat(70.0);
    drag(&mut h, a, by);
    assert_eq!(sp(&h).sel.len(), 1);
}

#[test]
fn every_scene_panel_renders_and_the_camera_moves() {
    let (mut h, _d, id) = insert_block();
    let before = sp(&h).orbit;
    let c = sp(&h).area.center();
    h.event(egui::Event::PointerMoved(c));
    h.event(egui::Event::PointerButton { pos: c, button: egui::PointerButton::Secondary, pressed: true, modifiers: Default::default() });
    for i in 1..6 {
        h.event(egui::Event::PointerMoved(c + Vec2::new(i as f32 * 12.0, 8.0)));
        h.run_steps(1);
    }
    h.event(egui::Event::PointerButton { pos: c, button: egui::PointerButton::Secondary, pressed: false, modifiers: Default::default() });
    h.run_steps(2);
    assert_ne!(sp(&h).orbit, before);
    h.state_mut().sp_mut().unwrap().sel = vec![id.clone()];
    for what in ["Socket:Suelo", "Render"] {
        h.state_mut().insert(what);
        h.state_mut().sp_mut().unwrap().sel = vec![id.clone()];
    }
    h.state_mut().s_duplicate();
    let both = sp(&h).s.doc.roots.iter().filter(|r| sp(&h).s.doc.nodes[*r].class == "Part").cloned().collect();
    h.state_mut().sp_mut().unwrap().sel = both;
    h.state_mut().insert("Motor6D");
    h.state_mut().s_group();
    h.run_steps(2);
    let all = sp(&h).s.doc.walk();
    for n in all {
        h.state_mut().sp_mut().unwrap().sel = vec![n];
        h.run_steps(1);
    }
    for t in [LeftTab::Toolbox, LeftTab::Library, LeftTab::Design, LeftTab::Graphics, LeftTab::Scenes, LeftTab::Studio] {
        h.state_mut().left_tab = t;
        h.run_steps(2);
    }
    for tab in ["Inicio", "Interfaz", "Diseño", "Gráfico", "Escena 3D", "Ver", "Studio"] {
        h.get_by_role_and_label(egui::accesskit::Role::Tab, tab).click();
        h.run_steps(2);
    }
    for m in [creativity_scene::render::Mode::Wire, creativity_scene::render::Mode::Uv, creativity_scene::render::Mode::Normals] {
        h.state_mut().sp_mut().unwrap().mode = m;
        h.run_steps(1);
    }
    let cam = sp(&h).s.doc.nodes.values().find(|n| n.class == "Render").unwrap().id.clone();
    h.state_mut().sp_mut().unwrap().through = Some(cam);
    h.run_steps(2);
    for k in [Key::Escape, Key::F, Key::ArrowUp, Key::PageUp] {
        h.key_press(k);
        h.run_steps(1);
    }
    assert!(sp(&h).through.is_none());
}

/// A lamp of two pieces, as a file.
fn lamp(dir: &std::path::Path, height: f32) -> std::path::PathBuf {
    let mut d = Document::new_scene(creativity_core::ProjectId::new(), "x");
    let part = |name: &str, y: f32, s: Vector3| Node::new("Part", name).prop("CFrame", ops::cf(creativity_scene::xf::Xf::at([0.0, y, 0.0].into()))).prop("Size", Value::Vector3(s));
    d.insert(part("Poste", 2.0, Vector3 { x: 0.5, y: height, z: 0.5 }), None, None).unwrap();
    d.insert(part("Caja", 5.0, Vector3 { x: 2.0, y: 2.0, z: 2.0 }).prop("Shape", Value::enum_item("PartType", "Ball")), None, None).unwrap();
    let path = dir.join("farol.glb");
    let (images, meshes) = (Default::default(), Meshes::default());
    studio::export(&d, &Ctx { project: None, images: &images, meshes: &meshes }, &d.roots, &path).unwrap();
    path
}

fn import(h: &mut H, path: &std::path::Path, root: Option<NodeId>) {
    h.state_mut().start_import(path.to_path_buf(), root);
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.run_steps(1);
        let i = h.state().sinputs.importing.as_ref().unwrap();
        if i.ready.is_some() || i.error.is_some() {
            break;
        }
    }
    h.run_steps(2);
}

fn root(h: &H) -> std::path::PathBuf {
    h.state().open.as_ref().unwrap().s.project.root.clone()
}

#[test]
fn a_model_is_imported_updated_and_given_a_mobile_variant_from_the_window() {
    let (mut h, _d) = window();
    let file = lamp(&root(&h), 4.0);
    import(&mut h, &file, None);
    h.get_by_label("Importar modelo");
    assert!(h.state().scenes.is_empty(), "nothing changes before confirming");
    h.state_mut().finish_import();
    h.run_steps(3);
    let model = sp(&h).sel[0].clone();
    let doc = &sp(&h).s.doc;
    assert_eq!((doc.name.as_str(), scene::parts(doc, &model).len()), ("farol", 2));
    let post = named(&h, "Poste").id;
    // An own change survives a newer file.
    h.state_mut().s_exec(ops::set(&post, "Color", Value::Color3(Color3::rgb8(200, 40, 40))));
    h.state_mut().sp_mut().unwrap().sel = vec![model.clone()];
    h.state_mut().s_variant("Movil");
    let mobile = sp(&h).sel[0].clone();
    let before = scene::bounds(&sp(&h).s.doc, std::slice::from_ref(&mobile), creativity_scene::xf::Xf::ID).unwrap();
    lamp(&root(&h), 8.0);
    import(&mut h, &file, Some(model.clone()));
    h.get_by_label("Actualizar modelo");
    h.get_all_by_label("Actualizar").last().unwrap().click();
    h.run_steps(4);
    assert!(h.state().sinputs.importing.is_none());
    let n = named(&h, "Poste");
    assert_eq!(schema::color(&n, "Color"), Color3::rgb8(200, 40, 40));
    assert!((schema::vec3(&n, "Size").y - 8.0).abs() < 1e-3);
    let after = scene::bounds(&sp(&h).s.doc, std::slice::from_ref(&mobile), creativity_scene::xf::Xf::ID).unwrap();
    assert!(after.1.y - after.0.y > before.1.y - before.0.y + 1.0, "the variant follows its source");
    // Measured side by side, in the window.
    h.state_mut().sinputs.compare = Some(mobile.clone());
    h.run_steps(2);
    h.get_by_label("Comparar variantes");
    let tris = |id: &NodeId| h.state().with_ctx(|c| scene::stats(&sp(&h).s.doc, c, id, scene::profile(&sp(&h).s.doc, id)).triangles);
    assert!(tris(&mobile) < tris(&model));
    // Nothing of it is published yet, and the window says so.
    let rep = h.state_mut().report();
    assert!(!rep.meshes.is_empty());
    h.state_mut().show_scenes_panel();
    h.run_steps(3);
    h.state_mut().save_mesh_bundle();
    let bundle = root(&h).join("exports/farol-mallas.glb");
    let names: Vec<String> = creativity_scene::import::read(&bundle).unwrap().nodes.iter().map(|n| n.name.clone()).collect();
    assert!(rep.meshes.iter().all(|m| names.contains(&m.tag)), "{names:?}");
    // A file that is not a model changes nothing.
    let bad = root(&h).join("malo.glb");
    std::fs::write(&bad, b"no").unwrap();
    import(&mut h, &bad, None);
    assert!(h.state().sinputs.importing.as_ref().unwrap().error.is_some());
    h.run_steps(2);
}

#[test]
fn problems_show_their_faces_and_offer_a_fix_that_can_be_undone() {
    let (mut h, _d) = window();
    let file = lamp(&root(&h), 4.0);
    import(&mut h, &file, None);
    h.state_mut().finish_import();
    let model = sp(&h).sel[0].clone();
    h.state_mut().s_exec(ops::set(&model, "MaxTriangles", Value::Number(40.0)));
    h.state_mut().show_scenes_panel();
    h.run_steps(3);
    let images = h.state().images.clone();
    let meshes = h.state().meshes.clone();
    let project = creativity_document::Project { root: root(&h), manifest: sp(&h).s.project.manifest.clone() };
    let ctx = Ctx { project: Some(&project), images: &images, meshes: &meshes };
    let all = h.state_mut().sp_mut().unwrap().findings(&ctx).to_vec();
    let f = all.iter().find(|f| f.rule == "triángulos").or(all.first()).expect("the budget is exceeded").clone();
    h.get_by_label(&f.message);
    let rev = sp(&h).s.doc.clone();
    if let Some((label, _)) = &f.fix {
        h.get_all_by_label(label).next().unwrap().click();
        h.run_steps(3);
        assert_ne!(sp(&h).s.doc.nodes, rev.nodes);
        h.state_mut().undo();
        assert_eq!(sp(&h).s.doc.nodes, rev.nodes);
    }
    h.state_mut().sp_mut().unwrap().marked = [(named(&h, "Poste").id, vec![0, 1])].into();
    h.run_steps(2);
    assert!(sp(&h).cache.is_some());
}

#[test]
fn a_vector_gets_volume_and_its_picture_reaches_the_interface() {
    let (mut h, _d) = window();
    graphic(&mut h, "emblem");
    let g = h.state().g().unwrap();
    let layer = g.s.doc.walk().into_iter().find(|l| creativity_scene::link::can_extrude(&g.s.doc, l)).unwrap();
    let (gid, color) = (g.id().clone(), Color3::rgb8(10, 200, 90));
    h.state_mut().g_mut().unwrap().sel = vec![layer.clone()];
    h.run_steps(2);
    h.state_mut().extrude_selection(None);
    h.run_steps(3);
    let part = sp(&h).sel[0].clone();
    assert_eq!(sp(&h).s.doc.nodes[&part].class, "MeshPart");
    let (lo, _) = scene::bounds(&sp(&h).s.doc, std::slice::from_ref(&part), creativity_scene::xf::Xf::ID).unwrap();
    assert!(lo.y.abs() < 1e-3, "stands on the floor");
    h.state_mut().insert("Render");
    h.run_steps(2);
    let cam = sp(&h).sel[0].clone();
    let sid = sp(&h).id().clone();
    h.state_mut().insert_render(&sid, &cam);
    h.run_steps(2);
    let img = h.state().selected.clone().expect("an image of the interface");
    let file = |h: &H| h.state().doc().unwrap().nodes[&img].meta.local_image.clone().unwrap();
    let first = file(&h);
    assert!(root(&h).join(&first).exists());
    // Change the vector: volume, then picture, each undoable.
    h.state_mut().show_graphic(Some(gid));
    h.state_mut().g_exec(ops::set(&layer, "Color", Value::Color3(color)));
    h.state_mut().left_tab = LeftTab::Graphics;
    h.run_steps(3);
    h.get_by_label("Actualizar volúmenes y usos").click();
    h.run_steps(3);
    assert_ne!(file(&h), first);
    h.state_mut().show_graphic(Some(sid));
    assert_eq!(schema::color(&sp(&h).s.doc.nodes[&part], "Color"), color);
    h.state_mut().undo();
    assert_ne!(schema::color(&sp(&h).s.doc.nodes[&part], "Color"), color);
    h.state_mut().redo();
    h.state_mut().show_graphic(None);
    h.state_mut().undo();
    assert_eq!(file(&h), first);
}

#[test]
fn scenes_travel_with_the_interface_and_take_changes_from_studio() {
    let (mut h, _d, id) = insert_block();
    h.state_mut().s_group();
    let model = sp(&h).sel[0].clone();
    let (doc, rep) = h.state().gather().unwrap();
    assert!(rep.complete());
    assert!(doc.contains(&id) && doc.contains(&node(&h, "HealthBar").id));
    // Moved in Studio: world place there, relative place here.
    let to = creativity_scene::xf::Xf::at([9.0, 7.0, -3.0].into());
    let bar = node(&h, "HealthBar").id;
    h.state_mut().adopt(vec![(id.clone(), "CFrame".into(), Some(Value::CFrame(to.into()))), (bar, "Visible".into(), Some(Value::Bool(false)))]);
    let w = scene::world(&sp(&h).s.doc, &id);
    assert!(w.p.distance(to.p) < 1e-3);
    assert_eq!(node(&h, "HealthBar").get("Visible"), Some(&Value::Bool(false)));
    assert_eq!(h.state().name_of(&model), "Modelo");
    // Live sync notices changes of the scene.
    let m = h.state().marks();
    h.state_mut().undo();
    assert_ne!(h.state().marks(), m);
}

#[test]
fn scenes_are_saved_and_recovered_with_the_project() {
    let (mut h, _d, id) = insert_block();
    h.state_mut().save();
    h.state_mut().s_exec(Command::Rename { id: id.clone(), name: "Peana".into() });
    let dir = root(&h);
    assert!(h.state().dirty());
    // A crash: the window goes away without saving.
    h.state_mut().scenes.clear();
    h.state_mut().open = None;
    h.state_mut().open_project(&dir);
    h.run_steps(3);
    assert!(h.state().scenes[0].recovery.is_some());
    h.get_by_label("Recuperar").click();
    h.run_steps(3);
    let sc = h.state().scenes[0].id().clone();
    h.state_mut().show_graphic(Some(sc));
    assert_eq!(named(&h, "Peana").id, id);
    h.state_mut().save();
    assert!(!h.state().dirty());
}

/// The «Render» view traces the scene in the background with the viewport's
/// camera, fills in pass after pass and starts again when the camera moves.
#[test]
fn the_rendered_view_fills_in_and_starts_again_when_the_camera_moves() {
    let (mut h, _d, _) = insert_block();
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "Escena 3D").click();
    h.run_steps(2);
    let mode = |h: &mut H, choice: &str| {
        h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Modo de vista").click();
        h.run_steps(2);
        h.get_by_label(choice).click();
        h.run_steps(2);
    };
    mode(&mut h, "Render");
    assert!(sp(&h).rendered);
    let wait = |h: &mut H, at_least: u32| {
        let start = std::time::Instant::now();
        while sp(h).live.as_ref().is_none_or(|l| l.samples < at_least || l.texture.is_none()) {
            assert!(start.elapsed() < std::time::Duration::from_secs(60), "the rendered view fills in");
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };
    wait(&mut h, 4);
    // Moving the camera starts the samples again.
    h.state_mut().sp_mut().unwrap().orbit.yaw += 0.5;
    h.run_steps(1);
    assert!(sp(&h).live.as_ref().unwrap().samples < crate::rview::SAMPLES);
    wait(&mut h, 2);
    assert!(sp(&h).live.as_ref().unwrap().texture.is_some());
    // Back to the shaded view: the trace stops and goes away.
    mode(&mut h, "Sombreado");
    assert!(!sp(&h).rendered && sp(&h).live.is_none());
}

/// «Por nodos» opens the material editor; applying bakes the maps into the
/// project and gives each mesh of the chosen model a SurfaceAppearance, which
/// the path tracer reads; one undo takes it back.
#[test]
fn a_node_material_is_baked_onto_the_meshes_of_a_model() {
    let (mut h, _d) = window();
    let file = lamp(&root(&h), 4.0);
    import(&mut h, &file, None);
    h.state_mut().finish_import();
    h.run_steps(3);
    let model = sp(&h).sel[0].clone();
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "Escena 3D").click();
    h.run_steps(2);
    h.get_by_label("Por nodos").click();
    h.run_steps(3);
    assert!(h.state().matnodes.is_some(), "the editor opens with the brick template");
    h.state_mut().matnodes.as_mut().unwrap().size = 64;
    h.state_mut().sp_mut().unwrap().sel = vec![model.clone()];
    h.run_steps(2);
    h.get_by_label("Aplicar a la selección").click();
    h.run_steps(3);
    let d = &sp(&h).s.doc;
    let meshes = crate::matnodes::targets(d, std::slice::from_ref(&model));
    assert_eq!(meshes.len(), 2);
    for m in &meshes {
        let s = scene::surface(d, &d.nodes[m]).expect("each mesh got its material");
        for p in ["ColorFile", "RoughnessFile", "MetalnessFile", "NormalFile"] {
            let rel = schema::get(s, p);
            assert!(rel.starts_with("assets/materials/Ladrillo-"), "{p}: {rel}");
            assert!(root(&h).join(&rel).exists(), "{rel} is in the project");
        }
    }
    let textures = h.state().with_ctx(|c| creativity_native::render::scene_from_creativity(&sp(&h).s.doc, c, &[]).scene.textures.len());
    assert_eq!(textures, 8, "the path tracer sees four maps on each mesh");
    // Applying again changes the same SurfaceAppearance.
    h.state_mut().matnodes.as_mut().unwrap().graph.bump = 1.0;
    h.get_by_label("Aplicar a la selección").click();
    h.run_steps(2);
    let count = sp(&h).s.doc.nodes.values().filter(|n| n.class == "SurfaceAppearance").count();
    assert_eq!(count, 2);
    h.state_mut().s_undo(false);
    h.state_mut().s_undo(false);
    let count = sp(&h).s.doc.nodes.values().filter(|n| n.class == "SurfaceAppearance").count();
    assert_eq!(count, 0, "two undos take both applications back");
    // Without meshes chosen it says why.
    h.state_mut().sp_mut().unwrap().sel.clear();
    assert!(h.state_mut().apply_node_material(&creativity_texturing::graph::Graph::brick("x"), 32).is_none());
}

#[test]
fn the_volume_button_opens_its_menu_and_extrudes() {
    let (mut h, _d) = window();
    graphic(&mut h, "emblem");
    let g = h.state().g().unwrap();
    let layer = g.s.doc.walk().into_iter().find(|l| creativity_scene::link::can_extrude(&g.s.doc, l)).unwrap();
    h.state_mut().g_mut().unwrap().sel = vec![layer];
    h.state_mut().tab = crate::ribbon::Tab::Graphic;
    h.run_steps(3);
    h.get_by_label("A 3D").click();
    h.run_steps(3);
    h.get_by_label("Nueva escena").click();
    h.run_steps(3);
    assert_eq!(sp(&h).s.doc.nodes[&sp(&h).sel[0]].class, "MeshPart");
}
