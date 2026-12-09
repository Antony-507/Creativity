use super::*;
use creativity_core::{Color3, ProjectId, UDim2};
use creativity_document::Node;

/// Minimal in-memory Studio: applies batches like the plugin does, keeps the
/// last ACK per batch id (idempotent retries) and a revision counter.
struct FakeStudio {
    state: Snapshot,
    revision: Revision,
    history: Vec<Snapshot>,
    acks: BTreeMap<BatchId, Ack>,
}

impl FakeStudio {
    fn new() -> Self {
        Self { state: Snapshot::default(), revision: 0, history: vec![], acks: BTreeMap::new() }
    }
    fn receive(&mut self, b: &Batch) -> Ack {
        if let Some(a) = self.acks.get(&b.batch_id) {
            return a.clone();
        }
        let ack = if b.base_revision != self.revision {
            Ack { batch_id: b.batch_id.clone(), ok: false, applied_revision: self.revision, errors: vec![], code: Some("stale_base".into()), snapshot: Some(self.state.to_nodes()) }
        } else {
            match apply_ops(&self.state, &b.operations) {
                Ok(next) => {
                    self.history.push(self.state.clone());
                    self.state = next;
                    self.revision = b.target_revision;
                    Ack { batch_id: b.batch_id.clone(), ok: true, applied_revision: self.revision, errors: vec![], code: None, snapshot: None }
                }
                Err(e) => Ack { batch_id: b.batch_id.clone(), ok: false, applied_revision: self.revision, errors: vec![e], code: Some("apply_failed".into()), snapshot: None },
            }
        };
        self.acks.insert(b.batch_id.clone(), ack.clone());
        ack
    }
    /// Ctrl+Z in Studio on the last batch.
    fn undo(&mut self) -> StudioReport {
        self.state = self.history.pop().unwrap();
        self.revision -= 1; // the revision attribute is reverted with the content
        StudioReport { reason: "undo".into(), revision: self.revision, snapshot: self.state.to_nodes(), duplicates: vec![], play_mode: false }
    }
    fn count(&self, name: &str) -> usize {
        self.state.nodes.values().filter(|n| n.name == name).count()
    }
}

fn hud() -> (Document, NodeId, NodeId) {
    let mut d = Document::new_ui(ProjectId::new(), "HUD");
    let g = Node::new("ScreenGui", "HUD");
    let gid = g.id.clone();
    d.insert(g, None, None).unwrap();
    let l = Node::new("TextLabel", "Health").prop("Text", Value::String("100 / 100".into())).prop("Size", Value::UDim2(UDim2::from_offset(200, 30)));
    let lid = l.id.clone();
    d.insert(l, Some(gid.clone()), None).unwrap();
    (d, gid, lid)
}

fn send(sync: &mut SessionSync, studio: &mut FakeStudio, doc: &Document) -> bool {
    let plan = sync.begin(doc, Policy::Merge, &BTreeMap::new()).unwrap();
    assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
    match sync.poll(300) {
        PollResponse::Batch { batch } => {
            let ack = studio.receive(&batch);
            sync.ack(ack)
        }
        _ => false,
    }
}

fn session(doc: &Document) -> SessionSync {
    SessionSync::new(SessionId::new(), doc.project_id.clone(), 0, Snapshot::default(), None)
}

#[test]
fn create_then_three_updates_without_duplicates() {
    let (mut d, _g, lid) = hud();
    let mut studio = FakeStudio::new();
    let mut s = session(&d);
    assert!(send(&mut s, &mut studio, &d));
    for i in 0..3 {
        d.set_property(&lid, "Text", Some(Value::String(format!("{i} / 100")))).unwrap();
        assert!(send(&mut s, &mut studio, &d));
        assert_eq!(studio.count("Health"), 1);
    }
    assert_eq!(studio.state.nodes[&lid].properties["Text"], Value::String("2 / 100".into()));
    assert_eq!(s.revision(), 4);
    // Nothing changed: no batch.
    assert!(s.plan(&d, Policy::Merge, &BTreeMap::new()).batch.is_none());
}

#[test]
fn retried_batch_is_applied_once() {
    let (d, ..) = hud();
    let mut studio = FakeStudio::new();
    let mut s = session(&d);
    s.begin(&d, Policy::Merge, &BTreeMap::new()).unwrap();
    let PollResponse::Batch { batch } = s.poll(300) else { panic!() };
    let _lost_ack = studio.receive(&batch); // ACK lost on the way back
    let PollResponse::Batch { batch: again } = s.poll(300) else { panic!() };
    assert_eq!(again.batch_id, batch.batch_id);
    let ack = studio.receive(&again);
    assert!(s.ack(ack.clone()));
    assert!(!s.ack(ack), "duplicate ACK ignored");
    assert_eq!(studio.count("Health"), 1);
}

#[test]
fn studio_undo_is_divergence_not_resent() {
    let (mut d, _g, lid) = hud();
    let mut studio = FakeStudio::new();
    let mut s = session(&d);
    send(&mut s, &mut studio, &d);
    d.set_property(&lid, "Text", Some(Value::String("50 / 100".into()))).unwrap();
    send(&mut s, &mut studio, &d);
    s.studio_report(studio.undo());
    assert!(matches!(s.status, Status::Diverged { .. }));
    let plan = s.plan(&d, Policy::Merge, &BTreeMap::new());
    assert!(plan.batch.is_none(), "undone change must not be re-sent automatically");
    assert_eq!(plan.divergences.len(), 1);
    // Explicit user choice re-applies Creativity's state.
    s.begin(&d, Policy::ForceCreativity, &BTreeMap::new()).unwrap();
    let PollResponse::Batch { batch } = s.poll(300) else { panic!() };
    // The batch is based on the revision Studio reported after its undo.
    assert!(s.ack(studio.receive(&batch)));
    assert_eq!(studio.state.nodes[&lid].properties["Text"], Value::String("50 / 100".into()));
}

#[test]
fn concurrent_edit_is_a_conflict() {
    let (mut d, _g, lid) = hud();
    let mut studio = FakeStudio::new();
    let mut s = session(&d);
    send(&mut s, &mut studio, &d);
    // Studio user edits the text by hand; Creativity edits it too.
    let mut snap = studio.state.clone();
    snap.nodes.get_mut(&lid).unwrap().properties.insert("Text".into(), Value::String("studio".into()));
    s.studio_report(StudioReport { reason: "manual".into(), revision: 1, snapshot: snap.to_nodes(), duplicates: vec![], play_mode: false });
    d.set_property(&lid, "Text", Some(Value::String("creativity".into()))).unwrap();
    let plan = s.plan(&d, Policy::Merge, &BTreeMap::new());
    assert_eq!(plan.conflicts.len(), 1);
    assert!(plan.batch.is_none());
    let mut res = BTreeMap::new();
    res.insert((lid.clone(), "Text".to_string()), Resolution::KeepStudio);
    let plan = s.plan(&d, Policy::Merge, &res);
    assert!(plan.conflicts.is_empty());
    assert_eq!(plan.adopt.len(), 1);
    assert!(plan.batch.is_none(), "Studio already has the chosen value");
}

#[test]
fn reconnect_rebases_on_studio_snapshot_without_duplicates() {
    let (mut d, ..) = hud();
    let mut studio = FakeStudio::new();
    let mut s = session(&d);
    send(&mut s, &mut studio, &d);
    let saved = s.state().clone();
    // Disconnect; edit offline; reconnect with the persisted state.
    let lbl = Node::new("TextButton", "Ability").prop("Text", Value::String("Q".into()));
    let gid = d.roots[0].clone();
    d.insert(lbl, Some(gid), None).unwrap();
    let mut s2 = SessionSync::new(SessionId::new(), d.project_id.clone(), studio.revision, studio.state.clone(), Some(saved));
    assert!(send(&mut s2, &mut studio, &d));
    assert_eq!(studio.count("Health"), 1);
    assert_eq!(studio.count("Ability"), 1);
    // Without persisted state: the snapshot is the base; still no duplicates.
    let mut s3 = SessionSync::new(SessionId::new(), d.project_id.clone(), studio.revision, studio.state.clone(), None);
    assert!(s3.plan(&d, Policy::Merge, &BTreeMap::new()).batch.is_none());
    d.set_property(&d.find_by_name("Ability").unwrap().id.clone(), "TextColor3", Some(Value::Color3(Color3::rgb8(255, 255, 0)))).unwrap();
    assert!(send(&mut s3, &mut studio, &d));
    assert_eq!(studio.count("Ability"), 1);
}

#[test]
fn stale_base_rebases_and_failed_batch_keeps_revision() {
    let (d, ..) = hud();
    let mut studio = FakeStudio::new();
    studio.revision = 7; // Studio moved on (another Creativity instance, etc.)
    let mut s = session(&d);
    assert!(!send(&mut s, &mut studio, &d));
    assert!(send(&mut s, &mut studio, &d));
    assert_eq!(s.revision(), 8);
    assert_eq!(studio.count("Health"), 1);
}

#[test]
fn delete_and_reparent_order() {
    let (mut d, gid, lid) = hud();
    let f = Node::new("Frame", "Bar");
    let fid = f.id.clone();
    d.insert(f, Some(gid.clone()), None).unwrap();
    let mut studio = FakeStudio::new();
    let mut s = session(&d);
    send(&mut s, &mut studio, &d);
    // Move the label into the frame, then delete the frame's old sibling.
    d.reparent(&lid, Some(fid.clone()), None).unwrap();
    assert!(send(&mut s, &mut studio, &d));
    assert_eq!(studio.state.nodes[&lid].parent_id, Some(fid.clone()));
    d.remove(&fid).unwrap();
    assert!(send(&mut s, &mut studio, &d));
    assert_eq!(studio.state.nodes.len(), 1);
}

#[test]
fn batch_json_matches_plan_contract() {
    let b = Batch {
        protocol_version: 1,
        project_id: ProjectId::from_raw("project-example"),
        session_id: SessionId::from_raw("studio-session-example"),
        batch_id: BatchId::from_raw("batch-unique-example"),
        base_revision: 12,
        target_revision: 13,
        operations: vec![Op::SetProperty { node_id: NodeId::from_raw("health-label-example"), property: "Text".into(), value: Some(Value::String("100 / 100".into())) }],
    };
    let v = serde_json::to_value(&b).unwrap();
    assert_eq!(v["operations"][0]["op"], "set_property");
    assert_eq!(v["operations"][0]["value"]["type"], "string");
    assert_eq!(v["base_revision"], 12);
}
