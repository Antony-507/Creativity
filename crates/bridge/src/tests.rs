use super::*;
use creativity_core::{UDim2, Value};
use creativity_document::Node;
use creativity_sync::apply_ops;

fn start() -> (Bridge, Document) {
    let mut d = Document::new_ui(ProjectId::new(), "HUD");
    let g = Node::new("ScreenGui", "HUD");
    let gid = g.id.clone();
    d.insert(g, None, None).unwrap();
    d.insert(Node::new("TextLabel", "Health").prop("Text", Value::String("100".into())).prop("Size", Value::UDim2(UDim2::from_offset(200, 30))), Some(gid), None).unwrap();
    let b = Bridge::start(BridgeConfig { port: 0, project_id: d.project_id.clone(), project_name: "Test".into(), journal_dir: None }).unwrap();
    (b, d)
}

fn url(b: &Bridge, p: &str) -> String {
    format!("http://127.0.0.1:{}{p}", b.port)
}

/// A scripted plugin speaking real HTTP to the bridge.
struct Plugin {
    token: String,
    state: Snapshot,
    revision: u64,
}

impl Plugin {
    fn pair_with(b: &Bridge, code: &str, state: Snapshot, revision: u64) -> Self {
        let req = PairRequest { code: code.into(), protocol_versions: vec![1], studio_session_id: "studio-2".into(), place_name: "Place1".into(), place_id: 0, revision: 0, snapshot: vec![], duplicates: vec![], max_batch_ops: None, capabilities: vec!["animation".into(), "images".into()] };
        let resp: PairResponse = ureq::post(&url(b, "/v1/pair")).send_json(serde_json::to_value(&req).unwrap()).unwrap().into_json().unwrap();
        let p = Self { token: resp.token, state, revision };
        p.report(b, "conexión");
        p
    }
    fn pair(b: &Bridge, code: &str) -> Result<Self, u16> {
        let req = PairRequest {
            code: code.into(),
            protocol_versions: vec![1],
            studio_session_id: "studio-1".into(),
            place_name: "Place1".into(),
            place_id: 0,
            revision: 0,
            snapshot: vec![],
            duplicates: vec![],
            max_batch_ops: None,
            capabilities: vec![],
        };
        match ureq::post(&url(b, "/v1/pair")).send_json(serde_json::to_value(&req).unwrap()) {
            Ok(r) => {
                let resp: PairResponse = r.into_json().unwrap();
                let p = Self { token: resp.token, state: Snapshot::default(), revision: 0 };
                p.report(b, "conexión");
                Ok(p)
            }
            Err(ureq::Error::Status(c, _)) => Err(c),
            Err(e) => panic!("{e}"),
        }
    }
    fn report(&self, b: &Bridge, reason: &str) {
        let rep = StudioReport { reason: reason.into(), revision: self.revision, snapshot: self.state.to_nodes(), duplicates: vec![], play_mode: false };
        ureq::post(&url(b, "/v1/report")).set("X-Creativity-Token", &self.token).send_json(serde_json::to_value(&rep).unwrap()).unwrap();
    }
    fn tick(&mut self, b: &Bridge) -> bool {
        let r: PollResponse = ureq::post(&url(b, "/v1/poll")).set("X-Creativity-Token", &self.token).call().unwrap().into_json().unwrap();
        let PollResponse::Batch { batch } = r else {
            return false;
        };
        let next = apply_ops(&self.state, &batch.operations).unwrap();
        self.state = next;
        self.revision = batch.target_revision;
        let ack = Ack { batch_id: batch.batch_id, ok: true, applied_revision: self.revision, errors: vec![], code: None, snapshot: None };
        ureq::post(&url(b, "/v1/ack")).set("X-Creativity-Token", &self.token).send_json(serde_json::to_value(&ack).unwrap()).unwrap();
        true
    }
}

#[test]
fn pair_send_ack_over_http() {
    let (b, mut d) = start();
    assert_eq!(Plugin::pair(&b, "not-the-code").err(), Some(403));
    let code = b.pairing_code();
    let mut p = Plugin::pair(&b, &code).unwrap();
    assert_ne!(b.pairing_code(), code, "code is single-use");
    assert!(b.target().is_some());

    b.send(&d, Policy::Merge, &BTreeMap::new()).unwrap();
    assert!(p.tick(&b));
    assert!(matches!(b.wait_idle(Duration::from_secs(2)), Some(Status::Confirmed { revision: 1 })));
    assert_eq!(p.state.nodes.len(), 2);

    let lid = d.find_by_name("Health").unwrap().id.clone();
    d.set_property(&lid, "Text", Some(Value::String("80".into()))).unwrap();
    let plan = b.send(&d, Policy::Merge, &BTreeMap::new()).unwrap();
    assert_eq!(plan.batch.unwrap().operations.len(), 1);
    assert!(p.tick(&b));
    assert!(!p.tick(&b), "nothing more to apply");
    assert_eq!(p.state.nodes.len(), 2);

    // Studio restarts: re-pair from a new plugin that already holds the
    // nodes. The baseline report prevents duplicates.
    let held = p.state.clone();
    let rev = p.revision;
    let code = b.pairing_code();
    let mut p2 = Plugin::pair_with(&b, &code, held, rev);
    d.set_property(&lid, "Text", Some(Value::String("60".into()))).unwrap();
    let plan = b.send(&d, Policy::Merge, &BTreeMap::new()).unwrap();
    assert_eq!(plan.batch.unwrap().operations.len(), 1, "only the changed property, no re-creation");
    assert!(p2.tick(&b));
    assert_eq!(p2.state.nodes.len(), 2);
}

#[test]
fn rejects_browser_origin_and_missing_token() {
    let (b, _) = start();
    let r = ureq::get(&url(&b, "/v1/info")).set("Origin", "https://evil.example").call();
    assert!(matches!(r, Err(ureq::Error::Status(403, _))));
    let r = ureq::post(&url(&b, "/v1/poll")).call();
    assert!(matches!(r, Err(ureq::Error::Status(401, _))));
    assert!(ureq::get(&url(&b, "/v1/info")).call().is_ok());
}

#[test]
fn wrong_codes_rotate_pairing_code() {
    let (b, _) = start();
    let code = b.pairing_code();
    for _ in 0..MAX_BAD_CODES {
        let _ = Plugin::pair(&b, "000000x");
    }
    assert_ne!(b.pairing_code(), code);
}

#[test]
fn dropping_the_bridge_frees_its_port() {
    let (b, d) = start();
    let port = b.port;
    // A live plugin connection must not keep the port busy either.
    let code = b.pairing_code();
    let _plugin = Plugin::pair(&b, &code).unwrap();
    drop(b.clone());
    assert!(ureq::get(&url(&b, "/v1/info")).call().is_ok(), "a surviving handle keeps serving");
    drop(b);
    let b2 = Bridge::start(BridgeConfig { port, project_id: d.project_id, project_name: "Otro".into(), journal_dir: None }).expect("port released");
    assert!(ureq::get(&url(&b2, "/v1/info")).call().is_ok());
}

#[test]
fn animation_jobs_repeat_until_answered_and_only_the_last_pose_stays() {
    let (b, _) = start();
    let rig = RigSpec { model: "R".into(), root: "A".into(), fingerprint: "f".into(), joints: vec![] };
    let pose = |x: f32| AnimationOp::Pose { transforms: BTreeMap::from([("B".to_string(), creativity_core::CFrame { x, ..Default::default() })]) };
    assert!(b.animate(rig.clone(), AnimationOp::Clear).is_err(), "nobody is paired");
    let old = Plugin::pair(&b, &b.pairing_code()).unwrap();
    assert!(b.animate(rig.clone(), AnimationOp::Clear).unwrap_err().contains("plugin"));
    let p = Plugin::pair_with(&b, &b.pairing_code(), Snapshot::default(), 0);
    let poll = || match ureq::post(&url(&b, "/v1/poll")).set("X-Creativity-Token", &p.token).call().unwrap().into_json().unwrap() {
        PollResponse::Animation { job } => Some(job),
        _ => None,
    };
    let answer = |id: u64, token: &str| {
        let r = AnimationResult { id, ok: true, ..Default::default() };
        ureq::post(&url(&b, "/v1/animation")).set("X-Creativity-Token", token).send_json(serde_json::to_value(&r).unwrap()).unwrap();
    };
    b.animate(rig.clone(), pose(1.0)).unwrap();
    let first = poll().unwrap();
    assert_eq!(poll(), Some(first.clone()), "the answer got lost: asked again");
    let last = b.animate(rig.clone(), pose(2.0)).unwrap();
    answer(first.id, &p.token);
    assert!(b.take_results().is_empty(), "a superseded pose says nothing");
    let job = poll().unwrap();
    assert_eq!((job.id, job.op), (last, pose(2.0)));
    answer(last, &old.token);
    assert!(poll().is_some(), "another session cannot answer for this one");
    answer(last, &p.token);
    answer(last, &p.token);
    assert_eq!(b.take_results().len(), 1);
    assert!(poll().is_none());
    let rep = RigReport { model: "Heroe".into(), parts: vec![], joints: vec![] };
    ureq::post(&url(&b, "/v1/rig")).set("X-Creativity-Token", &p.token).send_json(serde_json::to_value(&rep).unwrap()).unwrap();
    assert_eq!(b.take_rigs(), [rep]);
    assert!(b.take_rigs().is_empty());
}

/// C004: two Studio windows at once; a batch only reaches the chosen one.
#[test]
fn two_sessions_are_told_apart_and_only_the_target_is_changed() {
    let (b, mut d) = start();
    assert!(b.send(&d, Policy::Merge, &BTreeMap::new()).is_err(), "nothing goes to whoever comes first");
    let mut one = Plugin::pair(&b, &b.pairing_code()).unwrap();
    let first = b.target().unwrap();
    let mut two = Plugin::pair_with(&b, &b.pairing_code(), Snapshot::default(), 0);
    let second = b.target().unwrap();
    assert!(first != second && b.sessions().len() == 2);
    b.set_target(Some(first.clone()));
    b.send(&d, Policy::Merge, &BTreeMap::new()).unwrap();
    assert!(!two.tick(&b), "the other window gets nothing");
    assert!(one.tick(&b));
    assert_eq!((one.state.nodes.len(), two.state.nodes.len()), (2, 0));
    // Each one keeps its own revision.
    b.set_target(Some(second.clone()));
    let l = d.find_by_name("Health").unwrap().id.clone();
    d.set_property(&l, "Text", Some(Value::String("7".into()))).unwrap();
    b.send(&d, Policy::Merge, &BTreeMap::new()).unwrap();
    assert!(!one.tick(&b) && two.tick(&b));
    let text = |p: &Plugin| p.state.nodes.values().find(|n| n.name == "Health").unwrap().properties["Text"].as_str().unwrap().to_string();
    assert_eq!((text(&one).as_str(), text(&two).as_str()), ("100", "7"));
    // The target says goodbye: nothing is sent elsewhere, and nothing breaks.
    ureq::post(&url(&b, "/v1/disconnect")).set("X-Creativity-Token", &two.token).send_json(serde_json::json!({})).unwrap();
    assert!(b.plan(&d, Policy::Merge, &BTreeMap::new()).is_err());
    assert!(b.send(&d, Policy::Merge, &BTreeMap::new()).is_err());
    assert!(!one.tick(&b));
}

/// §14: up to 100 properties confirmed in under a second, p95 of 20.
#[test]
fn a_hundred_properties_are_confirmed_fast() {
    let (b, mut d) = start();
    let gid = d.roots[0].clone();
    let ids: Vec<_> = (0..100)
        .map(|i| {
            let n = Node::new("TextLabel", &format!("L{i}"));
            let id = n.id.clone();
            d.insert(n, Some(gid.clone()), None).unwrap();
            id
        })
        .collect();
    let mut p = Plugin::pair(&b, &b.pairing_code()).unwrap();
    b.send(&d, Policy::Merge, &BTreeMap::new()).unwrap();
    p.tick(&b);
    let mut took: Vec<f64> = (0..20)
        .map(|k| {
            for i in &ids {
                d.set_property(i, "Text", Some(Value::String(format!("{k}")))).unwrap();
            }
            let t = Instant::now();
            let n = b.send(&d, Policy::Merge, &BTreeMap::new()).unwrap().batch.unwrap().operations.len();
            assert!(n == 100 && p.tick(&b));
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    took.sort_by(f64::total_cmp);
    println!("100 propiedades por HTTP: p50 {:.1} ms, p95 {:.1} ms (sin contar Studio ni los 300 ms de sondeo)", took[10], took[18]);
    assert!(took[18] < 500.0, "{took:?}");
}

#[test]
fn images_are_served_once_and_their_ids_come_back() {
    let (b, _) = start();
    let job = |h: &str| ImageJob { hash: h.into(), name: "Tex".into(), width: 1, height: 1, rgba: "AAAAAA==".into() };
    assert!(b.upload_images(vec![job("a")]).is_err(), "nobody is paired");
    let _old = Plugin::pair(&b, &b.pairing_code()).unwrap();
    assert!(b.upload_images(vec![job("a")]).unwrap_err().contains("complemento"), "an old plugin cannot");
    let p = Plugin::pair_with(&b, &b.pairing_code(), Snapshot::default(), 0);
    b.upload_images(vec![job("a"), job("a"), job("b")]).unwrap();
    let poll = || match ureq::post(&url(&b, "/v1/poll")).set("X-Creativity-Token", &p.token).call().unwrap().into_json().unwrap() {
        PollResponse::UploadImage { image } => Some(image.hash),
        _ => None,
    };
    assert_eq!((poll(), poll(), poll()), (Some("a".into()), Some("b".into()), None), "once each, no repeats");
    for r in [ImageReport { hash: "a".into(), asset_id: 77, error: None }, ImageReport { hash: "b".into(), asset_id: 0, error: Some("sin permiso".into()) }] {
        ureq::post(&url(&b, "/v1/image")).set("X-Creativity-Token", &p.token).send_json(serde_json::to_value(&r).unwrap()).unwrap();
    }
    let got = b.take_images();
    assert_eq!(got.iter().map(|r| (r.hash.as_str(), r.asset_id)).collect::<Vec<_>>(), [("a", 77), ("b", 0)]);
    assert!(b.take_images().is_empty());
    assert!(b.log().iter().any(|l| l.contains("rbxassetid://77")) && b.log().iter().any(|l| l.contains("sin permiso")));
}
