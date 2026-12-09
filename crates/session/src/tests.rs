use super::*;
use creativity_core::Value;
use creativity_document::Node;

fn project() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("crt-ses-{}", uuid::Uuid::new_v4()));
    let mut p = Project::create(&dir, "T").unwrap();
    let mut d = Document::new_ui(p.manifest.project_id.clone(), "HUD");
    d.insert(Node::new("ScreenGui", "G").with_id("g"), None, None).unwrap();
    p.add_document(&d).unwrap();
    dir
}

fn label(text: &str) -> Command {
    Command::CreateNode { node: Node::new("TextLabel", text).prop("Text", Value::String(text.into())), parent: Some(creativity_core::NodeId::from_raw("g")), index: None }
}

#[test]
fn interrupted_edits_are_recovered() {
    let dir = project();
    {
        let (mut s, rec) = EditSession::open(&dir).unwrap();
        assert!(rec.is_none());
        s.execute(label("a"), None, "test").unwrap();
        s.save().unwrap();
        s.execute(label("b"), None, "test").unwrap();
        s.execute(label("c"), None, "test").unwrap();
        s.undo("test").unwrap(); // removes c
        s.redo("test").unwrap(); // c again
        s.undo("test").unwrap(); // c gone
                                 // Simulated crash: drop without saving.
    }
    let (mut s, rec) = EditSession::open(&dir).unwrap();
    let rec = rec.expect("journal found");
    assert_eq!(rec.entries, 5);
    assert_eq!(s.doc.nodes.len(), 2, "saved state only: G + a");
    assert!(s.execute(label("x"), None, "test").is_err(), "edits blocked until recovery is resolved");
    assert_eq!(s.recover().unwrap(), 5);
    assert_eq!(s.doc.nodes.len(), 3, "G + a + b");
    assert!(s.doc.find_by_name("b").is_some());
    assert!(s.doc.find_by_name("c").is_none());
    s.save().unwrap();
    drop(s);
    let (s, rec) = EditSession::open(&dir).unwrap();
    assert!(rec.is_none());
    assert_eq!(s.doc.nodes.len(), 3);
    fs::remove_dir_all(dir).ok();
}

#[test]
fn torn_last_line_is_ignored_and_discard_keeps_a_copy() {
    let dir = project();
    let jp;
    {
        let (mut s, _) = EditSession::open(&dir).unwrap();
        s.execute(label("a"), None, "test").unwrap();
        jp = s.journal_file().to_path_buf();
    }
    // Crash mid-write of a second entry.
    let mut f = OpenOptions::new().append(true).open(&jp).unwrap();
    write!(f, "{{\"kind\":\"applied\",\"seq\":2,\"orig").unwrap();
    drop(f);
    let (mut s, rec) = EditSession::open(&dir).unwrap();
    assert_eq!(rec.unwrap().entries, 1);
    s.discard_recovery();
    assert!(jp.with_extension("discarded.jsonl").exists());
    s.execute(label("z"), None, "test").unwrap();
    fs::remove_dir_all(dir).ok();
}

#[test]
fn second_writer_is_refused_and_read_only_cannot_mutate() {
    let dir = project();
    let (_s, _) = EditSession::open(&dir).unwrap();
    assert!(matches!(EditSession::open(&dir), Err(LockError::Busy(_))));
    let mut ro = EditSession::open_read_only(&dir).unwrap();
    assert!(ro.execute(label("a"), None, "mcp").is_err());
    drop(_s);
    assert!(EditSession::open(&dir).is_ok(), "lock released on drop");
    fs::remove_dir_all(dir).ok();
}

#[test]
fn stale_journal_is_set_aside() {
    let dir = project();
    {
        let (mut s, _) = EditSession::open(&dir).unwrap();
        s.execute(label("a"), None, "test").unwrap();
    }
    // Someone saved a newer revision directly.
    let p = Project::open(&dir).unwrap();
    let mut d = p.first_document().unwrap();
    d.revision = 42;
    p.save_document(&d).unwrap();
    let (_s, rec) = EditSession::open(&dir).unwrap();
    assert!(rec.is_none());
    fs::remove_dir_all(dir).ok();
}

#[test]
fn graphics_share_the_lock_and_keep_their_own_journal() {
    let dir = project();
    let id = {
        let (mut ui, _) = EditSession::open(&dir).unwrap();
        let d = Document::new_graphic(ui.project.manifest.project_id.clone(), "Icono");
        let id = d.document_id.clone();
        ui.project.add_document(&d).unwrap();
        let (mut g, rec) = ui.open_document(&id).unwrap();
        assert!(rec.is_none() && !g.read_only());
        g.execute(Command::CreateNode { node: Node::new("Artboard", "Mesa"), parent: None, index: None }, None, "test").unwrap();
        ui.execute(label("a"), None, "test").unwrap();
        ui.save().unwrap();
        // The graphic still holds the lock.
        drop(ui);
        assert!(matches!(EditSession::open(&dir), Err(LockError::Busy(_))));
        id
    };
    let (ui, rec) = EditSession::open(&dir).unwrap();
    assert!(rec.is_none(), "the interface was saved");
    let (mut g, rec) = ui.open_document(&id).unwrap();
    assert_eq!(rec.unwrap().entries, 1);
    g.recover().unwrap();
    assert!(g.doc.find_by_name("Mesa").is_some());
    let ro = EditSession::open_read_only(&dir).unwrap();
    assert!(ro.open_document(&id).unwrap().0.read_only());
    fs::remove_dir_all(dir).ok();
}
