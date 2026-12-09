//! Phase 8 acceptance (plan §16): «Pruebas de carga, recuperación y
//! migraciones de versiones reales».
//!
//! - `fixtures/esquema-1`: a project as the first schema wrote it. It opens,
//!   is migrated, keeps a copy of every original file and is saved in the
//!   current schema (manifest included).
//! - `fixtures/esquema-5`: the current format, frozen with one document of
//!   each kind, so future versions must keep opening it.
//! - A save cut off halfway is recovered from the journal.
//! - A large project opens in less than the plan's 3 s.
//!
//! Regenerate the fixtures (only when the format changes on purpose):
//! `cargo test -p creativity-session --test phase8 -- --ignored write_fixtures`

use creativity_commands::Command;
use creativity_core::{NodeId, ProjectId, UDim2, Value};
use creativity_document::{Document, DocumentKind, Node, Project, CURRENT_SCHEMA};
use creativity_session::EditSession;
use std::path::{Path, PathBuf};

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let t = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &t);
        } else {
            std::fs::copy(e.path(), t).unwrap();
        }
    }
}

fn temp(name: &str) -> Dir {
    Dir(std::env::temp_dir().join(format!("creativity-f8-{name}-{}", uuid::Uuid::new_v4())))
}

fn manifest_schema(dir: &Path) -> u64 {
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("creativity.json")).unwrap()).unwrap();
    v["schema_version"].as_u64().unwrap()
}

#[test]
fn a_project_from_the_first_schema_is_migrated_and_kept() {
    let d = temp("v1");
    copy_dir(&fixtures().join("esquema-1"), &d.0);
    assert_eq!(manifest_schema(&d.0), 1);
    let original_doc = std::fs::read_dir(d.0.join("documents")).unwrap().next().unwrap().unwrap().path();
    let original = std::fs::read(&original_doc).unwrap();

    let (mut s, rec) = EditSession::open(&d.0).unwrap();
    assert!(rec.is_none());
    assert_eq!(s.doc.schema_version, CURRENT_SCHEMA);
    assert!(s.doc.find_by_name("HealthLabel").is_some(), "content survives the migration");
    let names: Vec<String> = s.doc.nodes.values().map(|n| n.name.clone()).collect();
    assert!(original_doc.with_extension("v1.bak").exists(), "copy of the original document");
    assert_eq!(std::fs::read(original_doc.with_extension("v1.bak")).unwrap(), original);

    // Edit and save: document and manifest move to the current schema.
    let gui = s.doc.roots[0].clone();
    s.execute(Command::CreateNode { node: Node::new("TextLabel", "Nuevo"), parent: Some(gui), index: None }, None, "test").unwrap();
    s.save().unwrap();
    assert_eq!(manifest_schema(&d.0), CURRENT_SCHEMA as u64);
    assert!(d.0.join("creativity.v1.bak").exists(), "copy of the original manifest");
    drop(s);

    let p = Project::open(&d.0).unwrap();
    assert!(!p.manifest_outdated());
    let again = p.first_document().unwrap();
    assert_eq!(again.schema_version, CURRENT_SCHEMA);
    assert!(names.iter().all(|n| again.find_by_name(n).is_some()));
    assert!(again.find_by_name("Nuevo").is_some());
}

#[test]
fn the_current_format_keeps_opening() {
    let d = temp("v5");
    copy_dir(&fixtures().join("esquema-5"), &d.0);
    let p = Project::open(&d.0).unwrap();
    assert!(!p.manifest_outdated());
    let mut kinds = Vec::new();
    for r in p.manifest.documents.clone() {
        let doc = p.load_document(&r.document_id).unwrap_or_else(|e| panic!("{}: {e}", r.name));
        doc.check_integrity().unwrap();
        assert_eq!(doc.kind, r.kind);
        assert!(!doc.nodes.is_empty(), "{} has content", r.name);
        kinds.push(r.kind);
    }
    for k in [DocumentKind::Ui, DocumentKind::Graphic, DocumentKind::Scene, DocumentKind::Animation, DocumentKind::Video] {
        assert!(kinds.contains(&k), "{k:?} missing from the fixture");
    }
    let baks = std::fs::read_dir(d.0.join("documents")).unwrap().filter(|e| e.as_ref().unwrap().path().extension().is_some_and(|x| x == "bak")).count();
    assert_eq!(baks, 0, "the current format needs no migration");
}

#[test]
fn a_save_cut_off_halfway_is_recovered() {
    let d = temp("corte");
    let mut p = Project::create(&d.0, "Corte").unwrap();
    p.add_document(&creativity_roblox::hud_template(p.manifest.project_id.clone())).unwrap();
    let doc_path = d.0.join(&p.manifest.documents[0].path);
    let saved = std::fs::read(&doc_path).unwrap();
    {
        let (mut s, _) = EditSession::open(&d.0).unwrap();
        let gui = s.doc.roots[0].clone();
        for i in 0..3 {
            s.execute(Command::CreateNode { node: Node::new("TextLabel", &format!("Texto {i}")), parent: Some(gui.clone()), index: None }, None, "test").unwrap();
        }
        // The process dies while writing: a half temporary file next to the
        // document and a torn last line in the journal.
        let tmp = doc_path.with_extension("json.creativity-tmp");
        std::fs::write(&tmp, &saved[..saved.len() / 2]).unwrap();
        let mut j = std::fs::OpenOptions::new().append(true).open(s.journal_file()).unwrap();
        std::io::Write::write_all(&mut j, b"{\"kind\":\"applied\",\"seq\":99,\"orig").unwrap();
        drop(s); // closing without saving, like a killed process
    }
    assert_eq!(std::fs::read(&doc_path).unwrap(), saved, "the document on disk is the last complete save");
    let (mut s, rec) = EditSession::open(&d.0).unwrap();
    assert_eq!(rec.expect("journal found").entries, 3, "the torn line is ignored");
    s.recover().unwrap();
    assert!((0..3).all(|i| s.doc.find_by_name(&format!("Texto {i}")).is_some()));
    s.save().unwrap();
    assert!(Project::open(&d.0).unwrap().first_document().unwrap().find_by_name("Texto 2").is_some());
}

#[test]
fn a_large_project_opens_in_time() {
    let d = temp("carga");
    let mut p = Project::create(&d.0, "Grande").unwrap();
    let mut doc = Document::new_ui(p.manifest.project_id.clone(), "HUD grande");
    let gui = Node::new("ScreenGui", "Gui");
    let g = gui.id.clone();
    doc.insert(gui, None, None).unwrap();
    // About 13 000 nodes: 1 300 panels with a label, a button and decorations each.
    for i in 0..1300 {
        let f = Node::new("Frame", &format!("Panel {i}")).prop("Position", Value::UDim2(UDim2::from_offset(i % 40 * 30, i / 40 * 30)));
        let fid = f.id.clone();
        doc.insert(f, Some(g.clone()), None).unwrap();
        for (k, class) in ["TextLabel", "TextButton", "ImageLabel", "UICorner", "UIStroke", "UIPadding", "Frame", "TextLabel", "UIListLayout"].iter().enumerate() {
            let mut n = Node::new(class, &format!("{class} {i}.{k}"));
            if class.starts_with("Text") {
                n = n.prop("Text", Value::String(format!("Elemento {i}.{k}")));
            }
            doc.insert(n, Some(fid.clone()), None).unwrap();
        }
    }
    assert!(doc.nodes.len() >= 13_000, "{}", doc.nodes.len());
    p.add_document(&doc).unwrap();
    drop(p);
    let t = std::time::Instant::now();
    let (s, _) = EditSession::open(&d.0).unwrap();
    let took = t.elapsed();
    assert_eq!(s.doc.nodes.len(), doc.nodes.len());
    eprintln!("{} nodos abiertos en {:?}", s.doc.nodes.len(), took);
    assert!(took.as_secs_f32() < 3.0, "abrir tardó {took:?}");
}

/// Writes `fixtures/esquema-1` and `fixtures/esquema-5`. Run on purpose only.
#[test]
#[ignore]
fn write_fixtures() {
    let root = fixtures();
    let _ = std::fs::remove_dir_all(&root);
    let fixed = |s: &str| NodeId::from_raw(s);

    // Current schema, one document of each kind, with fixed ids.
    let v5 = root.join("esquema-5");
    let mut p = Project::create(&v5, "Formato actual").unwrap();
    p.manifest.project_id = ProjectId::from_raw("prj-fixture5");
    p.manifest.created_with = "creativity 0.1.0".into();
    let pid = p.manifest.project_id.clone();
    let mut ui = creativity_roblox::hud_template(pid.clone());
    ui.document_id = creativity_core::DocumentId::from_raw("doc-ui");
    let mut g = Document::new_graphic(pid.clone(), "Icono");
    g.document_id = creativity_core::DocumentId::from_raw("doc-grafico");
    g.insert(Node::new("Artboard", "Mesa").with_id("n-mesa").prop("Size", Value::Vector2(creativity_core::Vector2 { x: 64.0, y: 64.0 })), None, None).unwrap();
    g.insert(Node::new("Ellipse", "Circulo").with_id("n-circulo"), Some(fixed("n-mesa")), None).unwrap();
    g.insert(Node::new("Output", "64").with_id("n-salida").prop("Width", Value::Number(64.0)), Some(fixed("n-mesa")), None).unwrap();
    let mut sc = Document::new_scene(pid.clone(), "Escena");
    sc.document_id = creativity_core::DocumentId::from_raw("doc-escena");
    sc.insert(Node::new("Model", "Cofre").with_id("n-cofre"), None, None).unwrap();
    sc.insert(Node::new("Part", "Caja").with_id("n-caja"), Some(fixed("n-cofre")), None).unwrap();
    let mut an = Document::new_animation(pid.clone(), "Saludo");
    an.document_id = creativity_core::DocumentId::from_raw("doc-animacion");
    an.insert(Node::new("Clip", "Saludo").with_id("n-clip"), None, None).unwrap();
    let mut vi = Document::new_video(pid.clone(), "Intro");
    vi.document_id = creativity_core::DocumentId::from_raw("doc-video");
    vi.insert(Node::new("Sequence", "Intro").with_id("n-secuencia"), None, None).unwrap();
    for d in [&ui, &g, &sc, &an, &vi] {
        p.add_document(d).unwrap();
    }

    // First schema: the HUD as that version saved it (no design, no kinds
    // other than UI, schema_version 1 in the manifest and the document).
    let v1 = root.join("esquema-1");
    let mut p = Project::create(&v1, "Proyecto antiguo").unwrap();
    p.manifest.project_id = ProjectId::from_raw("prj-fixture1");
    let mut old = creativity_roblox::hud_template(p.manifest.project_id.clone());
    old.document_id = creativity_core::DocumentId::from_raw("doc-hud-v1");
    p.add_document(&old).unwrap();
    let doc_path = v1.join("documents/doc-hud-v1.json");
    let mut raw: serde_json::Value = serde_json::from_slice(&std::fs::read(&doc_path).unwrap()).unwrap();
    raw["schema_version"] = 1.into();
    raw.as_object_mut().unwrap().remove("design");
    std::fs::write(&doc_path, serde_json::to_vec_pretty(&raw).unwrap()).unwrap();
    let mut man: serde_json::Value = serde_json::from_slice(&std::fs::read(v1.join("creativity.json")).unwrap()).unwrap();
    man["schema_version"] = 1.into();
    man["created_with"] = "creativity 0.0.1".into();
    for d in man["documents"].as_array_mut().unwrap() {
        d.as_object_mut().unwrap().remove("kind");
    }
    std::fs::write(v1.join("creativity.json"), serde_json::to_vec_pretty(&man).unwrap()).unwrap();
    // Empty folders are not kept by every copy tool.
    for d in [&v1, &v5] {
        for sub in ["assets/originals", "assets/derived", "journal"] {
            std::fs::write(d.join(sub).join(".keep"), b"").unwrap();
        }
    }
}
