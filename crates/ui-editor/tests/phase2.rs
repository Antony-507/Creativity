//! Phase 2 acceptance (plan §5): import a test screen, change a variant and
//! update it three times without duplicates, three resolutions and two
//! languages, keep a local edit on reimport, undo the last batch in Studio.

use creativity_commands::{expand, Command, History};
use creativity_core::{NodeId, ProjectId, SessionId, Value};
use creativity_document::{Document, Node};
use creativity_sync::protocol::*;
use creativity_sync::*;
use creativity_ui_editor::{figma, ops, rehearsal};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

struct Studio {
    state: Snapshot,
    revision: u64,
}

impl Studio {
    fn send(&mut self, s: &mut SessionSync, d: &Document) -> usize {
        let plan = s.begin(d, Policy::Merge, &BTreeMap::new()).unwrap();
        assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
        let PollResponse::Batch { batch } = s.poll(300) else {
            return 0;
        };
        self.state = apply_ops(&self.state, &batch.operations).unwrap();
        self.revision = batch.target_revision;
        assert!(s.ack(Ack { batch_id: batch.batch_id.clone(), ok: true, applied_revision: self.revision, errors: vec![], code: None, snapshot: None }));
        batch.operations.len()
    }
    fn texts(&self, name: &str) -> Vec<String> {
        self.state.nodes.values().filter(|n| n.name == name).map(|n| n.properties["Text"].as_str().unwrap().to_string()).collect()
    }
}

fn screen(size: i32) -> Vec<u8> {
    json!({ "nodes": [{ "id": "1:1", "type": "FRAME", "name": "HUD", "absoluteBoundingBox": { "x": 0, "y": 0, "width": 1280, "height": 720 }, "children": [
        { "id": "1:2", "type": "COMPONENT", "name": "Aviso", "absoluteBoundingBox": { "x": 20, "y": 20, "width": 320, "height": 60 },
          "fills": [{ "type": "SOLID", "color": { "r": 0.1, "g": 0.1, "b": 0.1, "a": 1 } }], "children": [
            { "id": "1:3", "type": "TEXT", "name": "Mensaje", "characters": "Listo", "absoluteBoundingBox": { "x": 30, "y": 30, "width": 300, "height": 40 },
              "fills": [{ "type": "SOLID", "color": { "r": 1, "g": 1, "b": 1, "a": 1 } }], "style": { "fontSize": size, "fontWeight": 700 } }] }] }] })
    .to_string()
    .into_bytes()
}

#[test]
fn phase_two_acceptance() {
    let mut d = Document::new_ui(ProjectId::new(), "t");
    let gui = Node::new("ScreenGui", "Gui");
    let gid = gui.id.clone();
    d.insert(gui, None, None).unwrap();
    let mut h = History::new();
    let mut run = |d: &mut Document, c: Command| {
        let c = expand(d, c).unwrap();
        h.execute(d, c).unwrap();
        d.check_integrity().unwrap();
    };
    let import = |d: &Document, size: i32| figma::merge(d, &figma::parse(&screen(size)).unwrap(), &gid, &BTreeSet::new()).unwrap();
    let set = |id: &NodeId, v: &str| Command::SetProperty { id: id.clone(), property: "Text".into(), value: Some(Value::String(v.into())) };

    let c = import(&d, 20).command.unwrap();
    run(&mut d, c);
    let mut studio = Studio { state: Snapshot::default(), revision: 0 };
    let mut sync = SessionSync::new(SessionId::new(), d.project_id.clone(), 0, Snapshot::default(), None);
    assert!(studio.send(&mut sync, &d) > 0);

    // A variant used by two instances, updated three times.
    let main = d.find_by_name("Aviso").unwrap().id.clone();
    let label = d.find_by_name("Mensaje").unwrap().id.clone();
    let mut inst = Vec::new();
    for _ in 0..2 {
        let (id, c) = ops::instantiate(&d, &main, Some(gid.clone())).unwrap();
        run(&mut d, c);
        inst.push(id);
    }
    let first = ops::counterpart(&d, &inst[0], &label).unwrap();
    run(&mut d, set(&first, "v0"));
    let c = ops::save_variant(&d, &inst[0], "Alerta").unwrap();
    run(&mut d, c);
    let c = ops::apply_variant(&d, &inst[1], Some("Alerta")).unwrap();
    run(&mut d, c);
    studio.send(&mut sync, &d);
    let total = studio.state.nodes.len();
    for i in 1..=3 {
        run(&mut d, set(&first, &format!("v{i}")));
        let c = ops::save_variant(&d, &inst[0], "Alerta").unwrap();
        run(&mut d, c);
        assert_eq!(studio.send(&mut sync, &d), 2, "only the two changed texts travel");
        let mut t = studio.texts("Mensaje");
        t.sort();
        assert_eq!(t, ["Listo".to_string(), format!("v{i}"), format!("v{i}")]);
        assert_eq!(studio.state.nodes.len(), total);
    }

    // Local edit survives a reimport that changes something else.
    run(&mut d, set(&label, "Mío"));
    let m = import(&d, 24);
    assert!(m.conflicts.is_empty() && m.created == 0);
    run(&mut d, m.command.unwrap());
    assert_eq!(d.get(&label).unwrap().get("Text"), Some(&Value::String("Mío".into())));
    let before = studio.state.clone();
    studio.send(&mut sync, &d);
    assert_eq!(studio.state.nodes.len(), total);

    // Five screens and two languages.
    assert!(rehearsal::SCREENS.len() >= 3);
    let found = rehearsal::rehearse(&d);
    assert!(found.is_empty(), "{found:#?}");

    // Ctrl+Z in Studio: a divergence, never resent on its own.
    studio.state = before;
    studio.revision -= 1;
    sync.studio_report(StudioReport { reason: "undo".into(), revision: studio.revision, snapshot: studio.state.to_nodes(), duplicates: vec![], play_mode: false });
    assert!(matches!(sync.status, Status::Diverged { .. }));
    assert!(sync.plan(&d, Policy::Merge, &BTreeMap::new()).batch.is_none());

    // And everything undoes here.
    while h.undo(&mut d).unwrap().is_some() {}
    assert_eq!(d.nodes.len(), 1);
}
