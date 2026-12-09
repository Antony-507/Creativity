//! Phase 3 acceptance (plan §5): change an icon and update its references,
//! with a trace. Linked outputs (§6.3) are invalidated only when they look
//! different, by token too, and atlases move without breaking anyone.

use creativity_assets::Catalog;
use creativity_commands::Command;
use creativity_core::{Color3, NodeId, SessionId, Value, Vector2};
use creativity_document::{AssetLink, Document, Node, Project};
use creativity_graphics::{derive, ops, presets, render, schema};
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

/// A project whose UI has these images, and one graphic from a preset.
fn project(images: &[&str], preset: &str, edit: impl FnOnce(&mut Document)) -> (Dir, EditSession, EditSession, Vec<NodeId>) {
    let dir = Dir(std::env::temp_dir().join(format!("creativity-f3-{}", uuid::Uuid::new_v4())));
    let mut p = Project::create(&dir.0, "Juego").unwrap();
    let mut doc = Document::new_ui(p.manifest.project_id.clone(), "HUD");
    let gui = Node::new("ScreenGui", "Gui");
    let gid = gui.id.clone();
    doc.insert(gui, None, None).unwrap();
    let mut ids = Vec::new();
    for name in images {
        let n = Node::new("ImageLabel", name);
        ids.push(n.id.clone());
        doc.insert(n, Some(gid.clone()), None).unwrap();
    }
    p.add_document(&doc).unwrap();
    let (mut ui, _) = EditSession::open(&dir.0).unwrap();
    let mut g = presets::build(preset, ui.doc.project_id.clone()).unwrap();
    edit(&mut g);
    ui.project.add_document(&g).unwrap();
    let (g, _) = ui.open_document(&g.document_id).unwrap();
    (dir, ui, g, ids)
}

fn exec(s: &mut EditSession, c: Command) {
    s.execute(c, None, "test").unwrap();
    s.doc.check_integrity().unwrap();
}

fn set(id: &NodeId, p: &str, v: Value) -> Command {
    ops::set(id, p, v)
}

fn content(id: u64) -> Value {
    Value::Content(format!("rbxassetid://{id}"))
}

fn token(doc: &Document, c: Color3) -> Command {
    creativity_ui_editor::ops::set_token(doc, "color/oro", Value::Color3(c)).unwrap()
}

/// Build the recipe and show it in the image.
fn place(ui: &mut EditSession, g: &Document, recipe: &NodeId, node: &NodeId, images: &render::Images) {
    let d = derive::build(g, &ui.doc.design, &ui.project, images, Some(std::slice::from_ref(recipe)), &mut |_, _| Ok(())).unwrap().remove(0);
    let cat = Catalog::open(&ui.project).unwrap();
    cat.register(&ui.project, &d.rel_path).unwrap();
    let c = derive::assign(&ui.doc.nodes[node], g, &d, Some(&cat), &mut Vec::new());
    exec(ui, Command::Group { label: "Colocar".into(), commands: c });
}

fn update(ui: &mut EditSession, g: &Document, images: &render::Images) -> derive::Update {
    let (u, _) = derive::update(&ui.doc, g, &ui.project, images).unwrap();
    if let Some(c) = &u.command {
        exec(ui, c.clone());
        derive::log(&ui.project, &u.trace).unwrap();
    }
    u
}

fn file(ui: &EditSession, n: &NodeId) -> String {
    let rel = ui.doc.nodes[n].meta.local_image.clone().unwrap();
    assert!(ui.project.resolve(&rel).unwrap().exists(), "{rel}");
    rel
}

fn publish(p: &Project, rel: &str, id: u64) {
    let cat = Catalog::open(p).unwrap();
    let hash = cat.by_path(rel).unwrap().unwrap().sha256;
    cat.put_link(&AssetLink { source_hash: hash, asset_type: "Decal".into(), owner: "user:1".into(), asset_id: id, local_path: rel.into(), uploaded_at_unix: 0 }).unwrap();
}

#[test]
fn changing_an_icon_updates_its_references_with_a_trace() {
    let images = render::Images::default();
    let mut board = None;
    let (dir, mut ui, mut g, ids) = project(&["Habilidad", "Bloqueada", "Moneda"], "icon", |d| {
        let (b, c) = ops::artboard(d, "Moneda", 128.0, 128.0);
        c.apply(d).unwrap();
        let (_, c) = ops::create(d, Some(&b), Node::new("Ellipse", "Cara"), vello_cpu::kurbo::Rect::new(8.0, 8.0, 120.0, 120.0)).unwrap();
        c.apply(d).unwrap();
        board = Some(b);
    });
    let board = board.unwrap();
    let [normal, locked, coin] = &ids[..] else { unreachable!() };
    let out = |d: &Document, name: &str| d.nodes.values().find(|n| n.class == "Output" && n.name == name).unwrap().id.clone();
    let (o_normal, o_locked, o_coin) = (out(&g.doc, "Normal"), out(&g.doc, "Bloqueado"), out(&g.doc, "128"));
    for (o, n) in [(&o_normal, normal), (&o_locked, locked), (&o_coin, coin)] {
        place(&mut ui, &g.doc, o, n, &images);
    }
    let first = file(&ui, normal);
    assert_ne!(first, file(&ui, locked));
    assert!(update(&mut ui, &g.doc, &images).command.is_none(), "nothing changed yet");

    // It is published and Studio has it.
    publish(&ui.project, &first, 111);
    exec(&mut ui, set(normal, "Image", content(111)));
    let mut sync = SessionSync::new(SessionId::new(), ui.doc.project_id.clone(), 0, Snapshot::default(), None);
    let mut studio = Snapshot::default();
    let mut send = |d: &Document| {
        sync.begin(d, Policy::Merge, &BTreeMap::new()).unwrap();
        let PollResponse::Batch { batch } = sync.poll(300) else {
            return Vec::new();
        };
        studio = apply_ops(&studio, &batch.operations).unwrap();
        assert!(sync.ack(Ack { batch_id: batch.batch_id.clone(), ok: true, applied_revision: batch.target_revision, errors: vec![], code: None, snapshot: None }));
        batch.operations
    };
    assert!(!send(&ui.doc).is_empty());

    // Change the icon: only what shows it is updated, in one undoable step.
    let bolt = g.doc.find_by_name("Rayo").unwrap().id.clone();
    exec(&mut g, set(&bolt, "Color", Value::Color3(Color3::rgb8(220, 30, 30))));
    let (before, coin_file) = (ui.doc.nodes.clone(), file(&ui, coin));
    let u = update(&mut ui, &g.doc, &images);
    let mut touched: Vec<&str> = u.trace.iter().map(|t| t.node_name.as_str()).collect();
    touched.sort();
    assert_eq!(touched, ["Bloqueada", "Habilidad"]);
    assert_eq!(file(&ui, coin), coin_file);
    let second = file(&ui, normal);
    assert_ne!(first, second);

    // Traceable: from, to, which revision, which published image stays.
    let t = u.trace.iter().find(|t| t.node == normal.to_string()).unwrap();
    assert_eq!((t.from.as_deref(), t.to.as_str(), t.graphic_revision), (Some(first.as_str()), second.as_str(), g.doc.revision));
    assert_eq!(t.keeps_image.as_deref(), Some("rbxassetid://111"));
    assert_eq!(derive::read_log(&ui.project), u.trace);
    let cat = Catalog::open(&ui.project).unwrap();
    assert!(derive::outdated_upload(&cat, &ui.doc.nodes[normal]));
    // Studio keeps the old picture until there is a published one to show.
    assert!(send(&ui.doc).is_empty());
    publish(&ui.project, &second, 222);
    exec(&mut ui, set(normal, "Image", content(222)));
    assert!(!derive::outdated_upload(&cat, &ui.doc.nodes[normal]));
    assert_eq!(send(&ui.doc).len(), 1);

    // Undo brings back the earlier file, which is still there.
    ui.undo("test").unwrap();
    ui.undo("test").unwrap();
    assert_eq!(ui.doc.nodes, before);
    assert_eq!(file(&ui, normal), first);
    ui.redo("test").unwrap();
    ui.redo("test").unwrap();
    // Undoing the icon makes the next update go back, to the published image.
    g.undo("test").unwrap();
    update(&mut ui, &g.doc, &images);
    assert_eq!(file(&ui, normal), first);
    assert_eq!(ui.doc.nodes[normal].get("Image"), Some(&content(111)));

    // A project token drives a color: changing the theme invalidates only
    // what uses it.
    let c = token(&ui.doc, Color3::rgb8(255, 200, 0));
    exec(&mut ui, c);
    let face = g.doc.find_by_name("Cara").unwrap().id.clone();
    let c = ops::bind(&g.doc, &ui.doc.design, &face, "Color", Some("color/oro")).unwrap();
    exec(&mut g, c);
    update(&mut ui, &g.doc, &images);
    let gold = file(&ui, coin);
    assert_ne!(gold, coin_file);
    let hash = |ui: &EditSession, g: &EditSession, o: &NodeId| derive::planned(&g.doc, &ui.doc.design, &ui.project, &images, o).unwrap().hash;
    let h = (hash(&ui, &g, &o_coin), hash(&ui, &g, &o_normal));
    let c = token(&ui.doc, Color3::rgb8(0, 200, 255));
    exec(&mut ui, c);
    assert_ne!(hash(&ui, &g, &o_coin), h.0);
    assert_eq!(hash(&ui, &g, &o_normal), h.1);
    assert_eq!(update(&mut ui, &g.doc, &images).trace.len(), 1);
    ui.undo("test").unwrap();
    ui.undo("test").unwrap();
    assert_eq!(file(&ui, coin), gold);

    // Moving an artboard is not a change.
    exec(&mut g, set(&board, "Position", Value::Vector2(Vector2 { x: 900.0, y: 5.0 })));
    assert!(update(&mut ui, &g.doc, &images).command.is_none());

    // A deleted output leaves its image alone and says so.
    exec(&mut g, Command::DeleteNode { id: o_coin });
    let u = update(&mut ui, &g.doc, &images);
    assert!(u.command.is_none() && u.orphans == [coin.clone()]);
    assert_eq!(file(&ui, coin), gold);

    // Batch export; cancelling stops it; everything survives a restart.
    let (exports, n) = derive::export_all(&g.doc, &ui.doc.design, &ui.project, &images, &mut |_, _| Ok(())).unwrap();
    assert_eq!(n, 3);
    assert!(exports.join("manifest.json").exists() && exports.join("Icono-Encima.png").exists());
    assert!(derive::export_all(&g.doc, &ui.doc.design, &ui.project, &images, &mut |_, _| { Err("cancelado".into()) }).is_err());
    g.save().unwrap();
    ui.save().unwrap();
    let id = g.doc.document_id.clone();
    drop((ui, g));
    let (ui, _) = EditSession::open(&dir.0).unwrap();
    let (g, r) = ui.open_document(&id).unwrap();
    assert!(r.is_none() && schema::check(&g.doc).is_empty());
    assert_eq!(ui.doc.nodes[coin].meta.graphic.as_ref().unwrap().document, id);
}

#[test]
fn atlas_consumers_follow_their_picture() {
    let images = render::Images::default();
    let (_dir, mut ui, mut g, labels) = project(&["a", "b", "c", "d"], "atlas", |_| {});
    let atlas = derive::atlases(&g.doc)[0].id.clone();
    let items = g.doc.nodes[&atlas].children.clone();
    for (i, l) in items.iter().zip(&labels) {
        place(&mut ui, &g.doc, i, l, &images);
    }
    let shown = |ui: &EditSession, l: &NodeId| {
        let n = &ui.doc.nodes[l];
        let img = image::open(ui.project.resolve(n.meta.local_image.as_ref().unwrap()).unwrap()).unwrap().to_rgba8();
        let (Some(Value::Vector2(o)), Some(Value::Vector2(s))) = (n.get("ImageRectOffset"), n.get("ImageRectSize")) else { panic!() };
        image::imageops::crop_imm(&img, o.x as u32, o.y as u32, s.x as u32, s.y as u32).to_image()
    };
    let rects = |ui: &EditSession| labels.iter().map(|l| ui.doc.nodes[l].get("ImageRectOffset").cloned()).collect::<Vec<_>>();
    let before: Vec<_> = labels.iter().map(|l| shown(&ui, l)).collect();
    assert!(before[0] != before[1]);

    // Reordered: the rects move, the pictures do not.
    let old = rects(&ui);
    exec(&mut g, Command::Reparent { id: items[3].clone(), parent: Some(atlas.clone()), index: Some(0) });
    assert_eq!(update(&mut ui, &g.doc, &images).trace.len(), 4);
    assert_ne!(old, rects(&ui));
    for (i, l) in labels.iter().enumerate() {
        assert_eq!(shown(&ui, l), before[i], "{i}");
    }

    // Once published, rect and image only ever change together.
    publish(&ui.project, &file(&ui, &labels[0]), 500);
    for l in &labels {
        exec(&mut ui, set(l, "Image", content(500)));
    }
    exec(&mut g, Command::Reparent { id: items[0].clone(), parent: Some(atlas), index: Some(0) });
    let u = update(&mut ui, &g.doc, &images);
    assert!(u.command.is_none() && u.waiting.len() == 4, "waits for the new sheet");
    publish(&ui.project, &u.waiting[0].1, 501);
    let u = update(&mut ui, &g.doc, &images);
    assert_eq!((u.trace.len(), u.waiting.len()), (4, 0));
    for (i, l) in labels.iter().enumerate() {
        assert_eq!(shown(&ui, l), before[i], "{i}");
        assert_eq!(ui.doc.nodes[l].get("Image"), Some(&content(501)));
    }
}
