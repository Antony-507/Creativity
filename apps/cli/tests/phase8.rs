//! Phase 8 acceptance: «pruebas de carga, recuperación y migraciones de
//! versiones reales».
//! - `fixtures/real-v1`: a project written by an early build (manifest and UI
//!   document at schema 1, scene at schema 4), copied as it was found.
//! - `fixtures/v5`: every kind of document written by the current build, kept
//!   so later builds must keep opening it.

use creativity_commands::Command;
use creativity_core::{UDim2, Value};
use creativity_document::{Document, Node, Project, CURRENT_SCHEMA};
use creativity_session::EditSession;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let t = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy(&e.path(), &t);
        } else {
            std::fs::copy(e.path(), t).unwrap();
        }
    }
}

fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("crt-f8-{name}-{}", uuid::Uuid::new_v4()));
    copy(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name), &dir);
    dir
}

fn cli(args: &[&str]) -> bool {
    std::process::Command::new(env!("CARGO_BIN_EXE_creativity-cli")).args(args).output().unwrap().status.success()
}

fn schema_of(path: &Path) -> u64 {
    serde_json::from_slice::<serde_json::Value>(&std::fs::read(path).unwrap()).unwrap()["schema_version"].as_u64().unwrap()
}

#[test]
fn a_project_from_an_early_build_opens_migrates_and_keeps_a_backup() {
    let dir = fixture("real-v1");
    let ui = dir.join("documents/doc-4b4e73d29eb3411c9abb23d9bb5bd63d.json");
    let scene = dir.join("documents/doc-0b86b26f78544073a39d176c379692e0.json");
    let (old_ui, old_scene) = (std::fs::read(&ui).unwrap(), std::fs::read(&scene).unwrap());

    let (mut s, rec) = EditSession::open(&dir).unwrap();
    assert!(rec.is_none());
    assert_eq!(s.doc.schema_version, CURRENT_SCHEMA);
    let hud = s.doc.find_by_name("CreativityHUD").unwrap().clone();
    assert_eq!(hud.get("ResetOnSpawn"), Some(&Value::Bool(false)), "values survive the migration");
    assert_eq!(std::fs::read(ui.with_extension("v1.bak")).unwrap(), old_ui, "the original is kept byte for byte");
    let (sc, _) = s.open_document(&creativity_core::DocumentId::from_raw("doc-0b86b26f78544073a39d176c379692e0")).unwrap();
    assert_eq!(sc.doc.kind, creativity_document::DocumentKind::Scene);
    assert_eq!(std::fs::read(scene.with_extension("v4.bak")).unwrap(), old_scene);

    // Edited and saved by this build: nothing it wrote is left at the old version,
    // so an older build refuses it instead of dropping what it does not know.
    s.execute(Command::CreateNode { node: Node::new("Frame", "Nuevo"), parent: Some(hud.id.clone()), index: None }, None, "test").unwrap();
    s.save().unwrap();
    drop((s, sc));
    assert_eq!(schema_of(&ui), CURRENT_SCHEMA as u64);
    assert_eq!(schema_of(&dir.join("creativity.json")), CURRENT_SCHEMA as u64, "the manifest lists a scene, which schema 1 does not know");
    assert_eq!(schema_of(&dir.join("creativity.v1.bak")), 1);
    let d = dir.display().to_string();
    assert!(cli(&["inspect", &d]) && cli(&["export", &d, "--out", &dir.join("x.rbxmx").display().to_string()]));
    assert!(cli(&["scene", "list", &d]));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_current_format_is_frozen_and_opens_unchanged() {
    let dir = fixture("v5");
    let p = Project::open(&dir).unwrap();
    let kinds: std::collections::BTreeSet<String> = p.manifest.documents.iter().map(|r| format!("{:?}", r.kind)).collect();
    assert_eq!(kinds.len(), 5, "ui, graphic, scene, animation, video: {kinds:?}");
    for r in &p.manifest.documents {
        let d = p.load_document(&r.document_id).unwrap();
        assert_eq!(d.schema_version, CURRENT_SCHEMA);
        d.check_integrity().unwrap();
    }
    let baks = std::fs::read_dir(dir.join("documents")).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().ends_with(".bak")).count();
    assert_eq!(baks, 0, "the current format needs no migration");
    let d = dir.display().to_string();
    for args in [&["inspect", &d][..], &["graphic", "list", &d], &["scene", "list", &d], &["anim", "list", &d], &["video", "list", &d]] {
        assert!(cli(args), "{args:?}");
    }
    assert!(cli(&["scene", "update", &d, "--check"]), "derived files of v5 are still up to date");
    std::fs::remove_dir_all(dir).ok();
}

fn new_project() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("crt-f8-{}", uuid::Uuid::new_v4()));
    assert!(cli(&["new", &dir.display().to_string()]));
    dir
}

#[test]
fn recovery_survives_a_crash_mid_write() {
    let dir = new_project();
    let (mut s, _) = EditSession::open(&dir).unwrap();
    let label = s.doc.nodes.values().find(|n| n.class == "TextLabel").unwrap().id.clone();
    let id = s.doc.document_id.clone();
    for i in 0..2000 {
        s.execute(Command::SetProperty { id: label.clone(), property: "Text".into(), value: Some(Value::String(format!("{i}"))) }, None, "test").unwrap();
    }
    drop(s); // killed: never saved
             // Power cut in the middle of the next line, and in the middle of a save.
    let journal = dir.join(format!("journal/edits-{id}.jsonl"));
    let mut j = std::fs::OpenOptions::new().append(true).open(&journal).unwrap();
    std::io::Write::write_all(&mut j, br#"{"Applied":{"seq":2001,"origin":"te"#).unwrap();
    drop(j);
    std::fs::write(dir.join(format!("documents/{id}.json.creativity-tmp")), b"{ cortado").unwrap();

    let t = Instant::now();
    let (mut s, rec) = EditSession::open(&dir).unwrap();
    assert_eq!(rec.unwrap().entries, 2000, "every complete line, not the torn one");
    assert_eq!(s.recover().unwrap(), 2000);
    let took = t.elapsed();
    println!("recuperar 2.000 cambios: {took:?}");
    assert!(took < Duration::from_secs(3), "{took:?}");
    assert_eq!(s.doc.nodes[&label].get("Text"), Some(&Value::String("1999".into())));
    s.save().unwrap();
    drop(s);
    let (s, rec) = EditSession::open(&dir).unwrap();
    assert!(rec.is_none(), "after saving there is nothing left to recover");
    assert_eq!(s.doc.nodes[&label].get("Text"), Some(&Value::String("1999".into())));
    std::fs::remove_dir_all(dir).ok();
}

fn timed<T>(what: &str, budget: Duration, f: impl FnOnce() -> T) -> T {
    let t = Instant::now();
    let r = f();
    let took = t.elapsed();
    println!("{what}: {took:?} (límite {budget:?})");
    assert!(took < budget, "{what}: {took:?} > {budget:?}");
    r
}

#[test]
fn a_large_project_stays_within_budget() {
    let dir = std::env::temp_dir().join(format!("crt-f8-big-{}", uuid::Uuid::new_v4()));
    let mut p = Project::create(&dir, "Grande").unwrap();
    let mut ui = Document::new_ui(p.manifest.project_id.clone(), "HUD");
    let gui = Node::new("ScreenGui", "Gui");
    let g = gui.id.clone();
    ui.insert(gui, None, None).unwrap();
    let mut parent = g.clone();
    for i in 0..10_000 {
        let n = Node::new(if i % 4 == 0 { "Frame" } else { "TextLabel" }, &format!("N{i}")).prop("Size", Value::UDim2(UDim2::from_offset(40, 20)));
        let id = n.id.clone();
        ui.insert(n, Some(parent.clone()), None).unwrap();
        // Groups of 50 inside frames, so the tree has depth.
        if i % 50 == 0 {
            parent = if i % 200 == 0 { g.clone() } else { id };
        }
    }
    p.add_document(&ui).unwrap();
    let mut scene = Document::new_scene(p.manifest.project_id.clone(), "Mundo");
    for i in 0..2_000 {
        scene.insert(Node::new("Part", &format!("P{i}")), None, None).unwrap();
    }
    p.add_document(&scene).unwrap();
    for k in 0..20 {
        let mut gr = Document::new_graphic(p.manifest.project_id.clone(), &format!("G{k}"));
        let b = Node::new("Artboard", "A");
        let bid = b.id.clone();
        gr.insert(b, None, None).unwrap();
        for i in 0..50 {
            gr.insert(Node::new("Rectangle", &format!("R{i}")), Some(bid.clone()), None).unwrap();
        }
        p.add_document(&gr).unwrap();
    }
    drop(p);

    let all = timed("abrir el proyecto y leer sus 22 documentos", Duration::from_secs(3), || {
        let p = Project::open(&dir).unwrap();
        p.manifest.documents.iter().map(|r| p.load_document(&r.document_id).unwrap()).collect::<Vec<_>>()
    });
    assert_eq!(all.iter().map(|d| d.nodes.len()).sum::<usize>(), 10_001 + 2_000 + 20 * 51);
    let (mut s, _) = timed("sesión de edición con 10.001 nodos", Duration::from_secs(3), || EditSession::open(&dir).unwrap());
    let labels: Vec<_> = s.doc.nodes.values().filter(|n| n.class == "TextLabel").map(|n| n.id.clone()).take(1_000).collect();
    timed("1.000 comandos con journal", Duration::from_secs(5), || {
        for (i, id) in labels.iter().enumerate() {
            s.execute(Command::SetProperty { id: id.clone(), property: "Text".into(), value: Some(Value::String(format!("t{i}"))) }, None, "test").unwrap();
        }
    });
    timed("guardar", Duration::from_secs(2), || s.save().unwrap());
    timed("informe de fidelidad", Duration::from_secs(3), || creativity_roblox::fidelity_report(&s.doc));
    let (xml, _) = timed("exportar .rbxmx", Duration::from_secs(5), || creativity_roblox::export_rbxmx(&s.doc).unwrap());
    assert!(xml.len() > 1_000_000);
    // The history keeps the last 500 steps.
    timed("deshacer 500 pasos", Duration::from_secs(3), || {
        for _ in 0..500 {
            assert!(s.undo("test").unwrap().is_some());
        }
    });
    assert!(s.doc.nodes[&labels[999]].get("Text").is_none() && s.doc.nodes[&labels[0]].get("Text").is_some());
    drop(s);
    std::fs::remove_dir_all(dir).ok();
}
