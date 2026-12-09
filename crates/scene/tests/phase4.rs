//! Phase 4 acceptance. §6.4: a vector emblem gets volume, is rendered to an
//! icon and placed on a UI card; a colour change reaches all of it. §8.5: a
//! prop of several pieces is imported, corrected, given a mobile variant, sent
//! and reimported without losing what was added to it.

use creativity_assets::Catalog;
use creativity_commands::Command;
use creativity_core::{Color3, NodeId, SessionId, Value, Vector2, Vector3};
use creativity_document::{AssetLink, Document, Node, Project};
use creativity_graphics::render::Images;
use creativity_graphics::{derive, schema};
use creativity_scene::contract::{self, Level};
use creativity_scene::glb::{self, Item, Material};
use creativity_scene::scene::{profile_named, stats, world, Ctx, Meshes};
use creativity_scene::xf::{Vec3, Xf};
use creativity_scene::{build, import, link, ops, rig, shape, studio};
use creativity_session::EditSession;
use creativity_sync::protocol::*;
use creativity_sync::*;
use std::collections::BTreeMap;

struct Dir(std::path::PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct W {
    _dir: Dir,
    ui: EditSession,
    scene: EditSession,
    images: Images,
    meshes: Meshes,
}

impl W {
    fn new() -> Self {
        let dir = Dir(std::env::temp_dir().join(format!("creativity-f4-{}", uuid::Uuid::new_v4())));
        let mut p = Project::create(&dir.0, "Juego").unwrap();
        let mut ui = Document::new_ui(p.manifest.project_id.clone(), "HUD");
        let gui = Node::new("ScreenGui", "Gui");
        let g = gui.id.clone();
        ui.insert(gui, None, None).unwrap();
        ui.insert(Node::new("ImageLabel", "Carta"), Some(g), None).unwrap();
        p.add_document(&ui).unwrap();
        let scene = Document::new_scene(p.manifest.project_id.clone(), "Props");
        p.add_document(&scene).unwrap();
        drop(p);
        let (ui, _) = EditSession::open(&dir.0).unwrap();
        let (scene, _) = ui.open_document(&scene.document_id).unwrap();
        W { _dir: dir, ui, scene, images: Images::default(), meshes: Meshes::default() }
    }
    fn ctx(&self) -> Ctx<'_> {
        Ctx { project: Some(&self.ui.project), images: &self.images, meshes: &self.meshes }
    }
    fn cat(&self) -> Catalog {
        Catalog::open(&self.ui.project).unwrap()
    }
    fn exec(&mut self, c: Command) {
        self.scene.execute(c, None, "test").unwrap();
        self.scene.doc.check_integrity().unwrap();
    }
    fn by(&self, name: &str) -> NodeId {
        self.scene.doc.find_by_name(name).unwrap_or_else(|| panic!("{name}")).id.clone()
    }
    fn combined(&self) -> (Document, studio::Report) {
        studio::gather(&self.ui.doc, &[&self.scene.doc], &self.ctx()).unwrap()
    }
}

/// Studio, as far as the protocol can tell.
struct Studio {
    sync: SessionSync,
    state: Snapshot,
}

impl Studio {
    fn new(d: &Document) -> Self {
        Studio { sync: SessionSync::new(SessionId::new(), d.project_id.clone(), 0, Snapshot::default(), None), state: Snapshot::default() }
    }
    fn send(&mut self, d: &Document) -> Vec<Op> {
        let plan = self.sync.begin(d, Policy::Merge, &BTreeMap::new()).unwrap();
        assert!(plan.conflicts.is_empty());
        if plan.batch.is_none() {
            return Vec::new();
        }
        let PollResponse::Batch { batch } = self.sync.poll(300) else { panic!() };
        self.state = apply_ops(&self.state, &batch.operations).unwrap();
        assert!(self.sync.ack(Ack { batch_id: batch.batch_id.clone(), ok: true, applied_revision: batch.target_revision, errors: vec![], code: None, snapshot: None }));
        batch.operations
    }
}

#[test]
fn an_emblem_gets_volume_an_icon_and_a_place_on_a_card() {
    let mut w = W::new();
    let mut g = Document::new_graphic(w.ui.doc.project_id.clone(), "Emblema");
    let board = Node::new("Artboard", "Mesa").prop("Size", Value::Vector2(Vector2 { x: 256.0, y: 256.0 }));
    let b = board.id.clone();
    g.insert(board, None, None).unwrap();
    let shape_at = |class: &str, name: &str, x: f32, s: f32, c: Color3| {
        Node::new(class, name).prop("Position", Value::Vector2(Vector2 { x, y: x })).prop("Size", Value::Vector2(Vector2 { x: s, y: s })).prop("Color", Value::Color3(c))
    };
    g.insert(shape_at("Ellipse", "Escudo", 0.0, 256.0, Color3::rgb8(30, 60, 200)), Some(b.clone()), None).unwrap();
    g.insert(shape_at("Polygon", "Estrella", 64.0, 128.0, Color3::rgb8(240, 200, 30)).prop("Sides", Value::Number(5.0)).prop("Inner", Value::Number(0.5)), Some(b.clone()), None).unwrap();
    w.ui.project.add_document(&g).unwrap();
    let (mut g, _) = w.ui.open_document(&g.document_id).unwrap();
    let layers: Vec<NodeId> = g.doc.nodes[&b].children.clone();

    let (root, c) = link::extrude(&w.scene.doc, &g.doc, &w.ui.doc.design, &layers, &w.ui.project, &w.meshes, Node::new("MeshPart", "x").prop("Bevel", Value::Number(0.1)), Xf::ID).unwrap();
    w.exec(c);
    let (shield, star) = (w.by("Escudo"), w.by("Estrella"));
    assert_eq!(w.scene.doc.nodes[&root].class, "Model");
    let size = |w: &W, id: &NodeId| schema::vec3(&w.scene.doc.nodes[id], "Size");
    assert!((size(&w, &shield).x - 4.0).abs() < 0.02, "256 px at 64 px per stud");
    assert!(world(&w.scene.doc, &star).p.z > world(&w.scene.doc, &shield).p.z, "the top layer is in front");
    assert!(contract::check(&w.scene.doc, &w.ctx(), &root).is_empty(), "{:?}", contract::check(&w.scene.doc, &w.ctx(), &root));
    // The artist moves it and gives it a material: that is theirs.
    w.exec(ops::set(&star, "Material", Value::enum_item("Material", "Metal")));
    w.exec(Command::Group { label: "Mover".into(), commands: ops::translate(&w.scene.doc, std::slice::from_ref(&root), Vec3::new(5.0, 2.0, 0.0)) });

    // An icon of it, on the card.
    let cam = Node::new("Render", "Icono").prop("Target", Value::Ref(root.clone())).prop("Width", Value::Number(96.0)).prop("Height", Value::Number(96.0));
    let cam_id = cam.id.clone();
    w.exec(Command::CreateNode { node: cam, parent: None, index: None });
    let d = link::build_render(&w.scene.doc, &w.ctx(), &cam_id).unwrap();
    w.cat().register(&w.ui.project, &d.rel_path).unwrap();
    let card = w.ui.doc.find_by_name("Carta").unwrap().id.clone();
    let place = derive::assign(&w.ui.doc.nodes[&card], &w.scene.doc, &d, Some(&w.cat()), &mut Vec::new());
    w.ui.execute(Command::Group { label: "Colocar".into(), commands: place }, None, "test").unwrap();
    let icon = |w: &W| image::open(w.ui.project.resolve(w.ui.doc.nodes[&card].meta.local_image.as_ref().unwrap()).unwrap()).unwrap().to_rgba8();
    let before = icon(&w);
    let mid = before.get_pixel(48, 48).0;
    assert!(mid[0] > 100 && mid[2] < mid[0] && mid[3] == 255, "gold star: {mid:?}");
    assert_eq!(before.get_pixel(1, 1)[3], 0);
    assert!(link::outdated(&w.scene.doc, &g.doc, &w.ui.doc.design).is_empty());
    assert!(link::outdated_images(&w.ui.doc, &w.scene.doc, &w.ctx()).is_empty());

    // Change the vector: the volume and the card follow, nothing is rebuilt.
    let red = Value::Color3(Color3::rgb8(220, 20, 20));
    g.execute(ops::set(&layers[1], "Color", red.clone()), None, "test").unwrap();
    g.execute(ops::set(&layers[0], "Size", Value::Vector2(Vector2 { x: 320.0, y: 256.0 })), None, "test").unwrap();
    assert_eq!(link::outdated(&w.scene.doc, &g.doc, &w.ui.doc.design).len(), 2);
    let r = link::reextrude(&w.scene.doc, &g.doc, &w.ui.doc.design, &w.ui.project, &w.meshes).unwrap();
    assert!(r.problems.is_empty() && r.changed.len() == 2);
    w.exec(r.command.unwrap());
    assert_eq!(w.scene.doc.nodes[&star].get("Color"), Some(&red));
    assert!((size(&w, &shield).x - 5.0).abs() < 0.02);
    assert_eq!(schema::get(&w.scene.doc.nodes[&star], "Material"), "Metal");
    assert_eq!(world(&w.scene.doc, &root).p, Vec3::new(5.0, 2.0, 0.0));
    let (u, _) = link::update_images(&w.ui.doc, &w.scene.doc, &w.ctx()).unwrap();
    assert_eq!(u.trace.len(), 1);
    w.ui.execute(u.command.unwrap(), None, "test").unwrap();
    let px = icon(&w).get_pixel(48, 48).0;
    assert!(px[0] > px[1] * 2, "red star: {px:?}");
    // Nothing left to do, and one undo takes each step back.
    assert!(link::reextrude(&w.scene.doc, &g.doc, &w.ui.doc.design, &w.ui.project, &w.meshes).unwrap().command.is_none());
    assert!(link::update_images(&w.ui.doc, &w.scene.doc, &w.ctx()).unwrap().0.command.is_none());
    w.ui.undo("test").unwrap();
    assert!(icon(&w) == before);

    // A layer that disappears leaves the volume as it was, and says so.
    g.execute(Command::DeleteNode { id: layers[1].clone() }, None, "test").unwrap();
    let r = link::reextrude(&w.scene.doc, &g.doc, &w.ui.doc.design, &w.ui.project, &w.meshes).unwrap();
    assert!(r.command.is_none() && r.problems.len() == 1);
}

fn lamp(dir: &std::path::Path, head: f32, extra: bool) -> std::path::PathBuf {
    let png = creativity_graphics::render::png(&image::RgbaImage::from_fn(1024, 1024, |x, _| image::Rgba([(x / 4) as u8, 120, 40, 255]))).unwrap();
    let wood = Material { name: "Madera".into(), color: [1.0; 4], roughness: 0.7, color_map: Some(png), ..Material::default() };
    let glass = Material { name: "Cristal".into(), color: [0.9, 0.9, 0.5, 1.0], roughness: 0.1, ..Material::default() };
    let (pole, ball) = (shape::primitive("Cylinder"), shape::primitive("Ball"));
    let mut items = vec![
        Item { name: "Poste".into(), mesh: &pole, scale: Vec3::new(4.0, 0.5, 0.5), at: Xf::new(Vec3::Y * 2.0, creativity_scene::xf::Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)), material: Some(wood.clone()) },
        Item { name: "Cabeza".into(), mesh: &ball, scale: Vec3::splat(head), at: Xf::at(Vec3::Y * 4.0), material: Some(glass) },
    ];
    if extra {
        items.push(Item { name: "Gancho".into(), mesh: &ball, scale: Vec3::splat(0.3), at: Xf::at(Vec3::new(0.5, 3.0, 0.0)), material: Some(wood) });
    }
    let p = dir.join("farol.glb");
    std::fs::write(&p, glb::write(&items)).unwrap();
    p
}

fn publish(w: &W, rel: &str, kind: &str, id: u64) {
    let hash = creativity_assets::sha256_hex(&std::fs::read(w.ui.project.resolve(rel).unwrap()).unwrap());
    w.cat().put_link(&AssetLink { source_hash: hash, asset_type: kind.into(), owner: "user:1".into(), asset_id: id, local_path: rel.into(), uploaded_at_unix: 1 }).unwrap();
}

#[test]
fn a_prop_is_imported_corrected_sent_and_reimported() {
    let mut w = W::new();
    let file = lamp(&w._dir.0, 1.0, false);
    let prep = |w: &W| build::prepare(&w.ui.project, &w.cat(), &w.meshes, &import::read(&file).unwrap(), "Farol", 1.0).unwrap();
    let (root, c) = build::place(&prep(&w), "farol.glb", 1.0, None);
    w.exec(c);
    let (pole, head) = (w.by("Poste"), w.by("Cabeza"));
    assert!((schema::vec3(&w.scene.doc.nodes[&head], "Size").y - 1.0).abs() < 1e-3);
    assert!(contract::check(&w.scene.doc, &w.ctx(), &root).iter().all(|f| f.level != Level::Error), "{:?}", contract::check(&w.scene.doc, &w.ctx(), &root));

    // Correct the material, add a socket and a joint, set a contract.
    w.exec(ops::set(&head, "Material", Value::enum_item("Material", "Neon")));
    let (grip, c) = ops::socket(&w.scene.doc, &pole, "Mano").unwrap();
    w.exec(c);
    let (joint, c) = ops::joint(&w.scene.doc, "Motor6D", &pole, &head).unwrap();
    w.exec(c);
    let name = w.scene.doc.nodes[&grip].name.clone();
    w.exec(ops::set(&root, "Sockets", Value::String(name)));
    w.exec(ops::set(&root, "MaxSize", Value::Vector3(Vector3::new(0.0, 6.0, 0.0))));
    let r = rig::read(&w.scene.doc, &root).unwrap();
    assert!(rig::off_rest(&w.scene.doc, &r).is_empty());

    // A mobile variant costs less and follows the main.
    let (mobile, c) = ops::variant(&w.scene.doc, &root, "Movil").unwrap();
    w.exec(c);
    let cost = |w: &W, id: &NodeId, p: &str| stats(&w.scene.doc, &w.ctx(), id, profile_named(p));
    let (full, small) = (cost(&w, &root, "Alta"), cost(&w, &mobile, "Movil"));
    assert!(small.triangles * 2 < full.triangles && small.memory() < full.memory() && small.max_side == 512, "{full:?} {small:?}");
    w.exec(ops::set(&pole, "Color", Value::Color3(Color3::rgb8(9, 9, 9))));
    let copy = w.scene.doc.subtree(&mobile).into_iter().find(|i| w.scene.doc.nodes[i].name == "Poste").unwrap();
    assert_eq!(w.scene.doc.nodes[&copy].get("Color"), Some(&Value::Color3(Color3::rgb8(9, 9, 9))));

    // Nothing is published yet: the parts are held and listed, the UI goes.
    let mut st = Studio::new(&w.ui.doc);
    let (d, rep) = w.combined();
    assert_eq!((rep.meshes.len(), rep.textures.len()), (4, 6), "{rep:?}");
    assert!(!rep.complete());
    st.send(&d);
    assert!(st.state.nodes.values().all(|n| n.class != "MeshPart"));
    // The fallback: one file with the missing meshes, named by content.
    let bundle = studio::mesh_bundle(&w.scene.doc, &w.ctx(), &rep.meshes).unwrap();
    let back = w._dir.0.join("b.glb");
    std::fs::write(&back, bundle).unwrap();
    let names: Vec<String> = import::read(&back).unwrap().nodes.iter().map(|n| n.name.clone()).collect();
    assert_eq!(names.len(), 4);
    let reported: Vec<(String, u64)> = names.iter().enumerate().map(|(i, n)| (n.clone(), 900 + i as u64)).collect();
    assert_eq!(studio::link_meshes(&w.cat(), &rep.meshes, &reported, "studio").unwrap(), 4);

    let (_, rep) = w.combined();
    assert!(rep.meshes.is_empty() && rep.textures.len() == 6, "full and mobile textures: {rep:?}");
    for (i, t) in rep.textures.iter().enumerate() {
        publish(&w, &t.rel, "Image", 500 + i as u64);
    }
    let (d, rep) = w.combined();
    assert!(rep.complete(), "{rep:?}");
    st.send(&d);
    let at = |st: &Studio, id: &NodeId| st.state.nodes[id].clone();
    let h = at(&st, &head);
    assert!(h.properties["MeshId"].as_str().unwrap().starts_with("rbxassetid://9"));
    assert_eq!(h.properties["Material"], Value::enum_item("Material", "Neon"));
    assert_eq!(h.properties["Anchored"], Value::Bool(true), "defaults are written out");
    assert!(Xf::from(h.properties["CFrame"].as_cframe().unwrap()).p.abs_diff_eq(world(&w.scene.doc, &head).p, 1e-4));
    let j = at(&st, &joint);
    assert_eq!((j.properties["Part0"].as_ref_id(), j.properties["Part1"].as_ref_id()), (Some(&pole), Some(&head)));
    let mj = w.scene.doc.subtree(&mobile).into_iter().find(|i| w.scene.doc.nodes[i].class == "Motor6D").unwrap();
    assert_eq!(at(&st, &mj).properties["Part0"].as_ref_id(), Some(&copy), "the variant's joint holds its own parts");
    assert_eq!(st.state.nodes.values().filter(|n| n.class == "SurfaceAppearance" && n.properties.contains_key("ColorMap")).count(), 2);
    assert!(st.send(&w.combined().0).is_empty(), "nothing new to send");

    // Moving the model is a handful of exact values, and Studio's own moves
    // come back as local transforms.
    let moved = ops::translate(&w.scene.doc, std::slice::from_ref(&root), Vec3::X * 10.0);
    w.exec(Command::Group { label: "Mover".into(), commands: moved });
    let sent = st.send(&w.combined().0);
    assert!(sent.iter().all(|o| matches!(o, Op::SetProperty { property, .. } if property == "CFrame" || property == "WorldPivot")), "{sent:?}");
    let studio_at = Xf::at(Vec3::new(1.0, 7.0, 3.0));
    let c = studio::adopt(&w.scene.doc, &head, "CFrame", Some(&ops::cf(studio_at))).unwrap();
    w.exec(c);
    assert!(world(&w.scene.doc, &head).p.abs_diff_eq(studio_at.p, 1e-4));
    w.scene.undo("test").unwrap();

    // A bigger head breaks the contract: known before it is applied.
    lamp(&w._dir.0, 6.0, true);
    let r = build::reimport(&w.scene.doc, &root, &prep(&w), "farol.glb").unwrap();
    let c = r.command.unwrap();
    let e = contract::new_errors(&w.scene.doc, &w.ctx(), &root, &c).unwrap();
    assert!(e.iter().any(|f| f.rule == "tamaño"), "{e:?}");
    // A compatible one keeps the socket, the joint and the material.
    lamp(&w._dir.0, 1.2, true);
    let r = build::reimport(&w.scene.doc, &root, &prep(&w), "farol.glb").unwrap();
    assert_eq!(r.added, ["Gancho", "Madera"]);
    let c = r.command.unwrap();
    assert!(contract::new_errors(&w.scene.doc, &w.ctx(), &root, &c).unwrap().is_empty());
    w.exec(c);
    let doc = &w.scene.doc;
    assert!((schema::vec3(&doc.nodes[&head], "Size").y - 1.2).abs() < 1e-3 && schema::get(&doc.nodes[&head], "Material") == "Neon");
    assert!(doc.contains(&grip) && rig::read(doc, &root).unwrap().joints.len() == 1);
    assert_eq!(doc.subtree(&mobile).iter().filter(|i| doc.nodes[*i].name == "Gancho").count(), 1, "the variant gets the new piece");
    let (_, rep) = w.combined();
    assert!(!rep.meshes.is_empty(), "the new geometry is not in Studio yet");

    // Files for elsewhere.
    for ext in ["glb", "obj"] {
        let p = w._dir.0.join(format!("sale.{ext}"));
        let files = studio::export(&w.scene.doc, &w.ctx(), std::slice::from_ref(&root), &p).unwrap();
        assert!(files.iter().all(|f| f.exists()) && files.len() == if ext == "glb" { 1 } else { 3 }, "{files:?}");
        assert_eq!(import::read(&p).unwrap().nodes.iter().filter(|n| !n.pieces.is_empty()).count(), 3);
    }
    assert!(studio::export(&w.scene.doc, &w.ctx(), std::slice::from_ref(&grip), &w._dir.0.join("x.glb")).is_err(), "never an empty success");
    let (xml, warnings, _) = studio::rbxmx(&w.scene.doc, &w.ctx(), Some(&w.cat())).unwrap();
    assert!(!warnings.is_empty() && String::from_utf8(xml).unwrap().contains("Motor6D"));
}
