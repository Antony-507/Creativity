use creativity_particles::{Emitter, Force, Graph, NodeKind, SimConfig, TriMesh, Vec3};
use creativity_proposals::*;
use creativity_relations::{Body, Joint, JointKind, Limits, Socket};
use creativity_texturing::{Map, Mask, Surface};

fn plane_with_uvs() -> (TriMesh, Vec<[f32; 2]>) {
    let m = TriMesh::plane(2.0, 8);
    let (lo, hi) = m.positions.iter().fold((Vec3::new(9e9, 0.0, 9e9), Vec3::new(-9e9, 0.0, -9e9)), |(l, h), p| (l.min(*p), h.max(*p)));
    let uvs = m.positions.iter().map(|p| [(p.x - lo.x) / (hi.x - lo.x), (p.z - lo.z) / (hi.z - lo.z)]).collect();
    (m, uvs)
}

#[test]
fn c01_mask_feeds_emitter_and_budgeted_points() {
    let (mesh, uvs) = plane_with_uvs();
    // "Rust on joints": only the right half (u > 0.5) is painted.
    let mut map = Map::new(16, 16, 0.0f32);
    for y in 0..16 { for x in 9..16 { map.set(x, y, 1.0); } }
    let w = face_weights_from_map(&mesh, &uvs, &map).unwrap();
    assert!(w.contains(&0.0) && w.contains(&1.0));
    let e = mask_emitter(&mesh, w.clone(), 100.0, 7).unwrap();
    let mut cfg = SimConfig::new(3, 0.05);
    cfg.emitters.push(e.clone());
    let mut sim = creativity_particles::Simulation::new(cfg);
    sim.run(4);
    assert!(!sim.state.particles.is_empty());
    assert!(sim.state.particles.iter().all(|p| w[mesh_face_of(&mesh, Vec3::new(p.position.x, 0.0, p.position.z))] > 0.0));

    let pts = studio_points(&e, 12, 1).unwrap();
    assert_eq!(pts.len(), 12);
    assert!(pts.iter().all(|p| w[p.face] > 0.0));
    assert_eq!(pts, studio_points(&e, 12, 1).unwrap());
    let total: f32 = pts.iter().map(|p| p.rate).sum();
    assert!((total - e.expected_count(1.0)).abs() < 1e-2);
    // Procedural mask path too.
    assert!(face_weights_from_mask(&mesh, &Mask::Constant(0.4)).iter().all(|&v| (v - 0.4).abs() < 1e-6));
    serde_json::to_string(&pts).unwrap();
}

fn mesh_face_of(mesh: &TriMesh, p: Vec3) -> usize {
    (0..mesh.indices.len()).min_by(|&a, &b| {
        let c = |f| { let (x, y, z) = mesh.tri(f); ((x + y + z) * (1.0 / 3.0) - p).length() };
        c(a).partial_cmp(&c(b)).unwrap()
    }).unwrap()
}

fn door(pivot_x: f32, axis: [f32; 3], limits: (f32, f32)) -> DoorRig {
    let sock = |n: &str, x| Socket { name: n.into(), position: [x, 0.0, 0.0], normal: [0.0, 0.0, 1.0], accepts: vec![] };
    DoorRig {
        frame: Body { id: "marco".into(), position: [0.0; 3], anchored: true, sockets: vec![sock("bisagra", pivot_x)], group: None },
        door: Body { id: "puerta".into(), position: [0.0; 3], anchored: false, sockets: vec![sock("bisagra", 0.0)], group: None },
        hinge: Joint {
            id: "j".into(), kind: JointKind::Hinge, a: ("marco".into(), "bisagra".into()), b: ("puerta".into(), "bisagra".into()),
            axis, limits: Some(Limits { min: limits.0, max: limits.1 }), stiffness: None, damping: None, length: None, collide: true, animated: false,
        },
        width: 1.0, height: 2.0, contact_gap: 0.05,
    }
}

#[test]
fn c02_hinge_contacts_become_editable_wear_layer() {
    let a = simulate_hinge(&door(0.0, [0.0, 1.0, 0.0], (0.0, 100.0)), 3, 40).unwrap();
    assert!(!a.is_empty());
    let map_a = accumulate(&a, 32);
    let mut wear = WearLayer::from_contacts("desgaste", "j", map_a.clone(), Surface::default());
    assert!(map_a.data.iter().cloned().fold(0.0, f32::max) > 0.99);
    wear.paint(0, 0, 1.0);
    assert_eq!(wear.mask_map.get(0, 0), 1.0);
    wear.levels(0.2, 0.8);
    let layer = wear.to_recipe_layer();
    assert!(matches!(&layer.mask, Some(Mask::Map { data, .. }) if data.iter().any(|&v| v > 0.0) && data.len() == wear.mask_map.data.len()));
    let mut r = creativity_texturing::Recipe::new("puerta");
    r.push(layer);
    // A different hinge (horizontal axis, other limits) gives another wear pattern.
    let b = simulate_hinge(&door(0.0, [1.0, 0.0, 0.0], (0.0, 30.0)), 3, 40).unwrap();
    assert_ne!(accumulate(&b, 32), map_a);
    let mut bad = door(0.0, [0.0, 1.0, 0.0], (0.0, 90.0));
    bad.hinge.kind = JointKind::Ball;
    assert!(simulate_hinge(&bad, 1, 10).is_err());
    serde_json::from_str::<WearLayer>(&serde_json::to_string(&wear).unwrap()).unwrap();
}

#[test]
fn c03_intent_transfers_with_score_and_acceptance() {
    let intent = EffectIntent::wrist("chispas", Some("right"), [1.0, 0.0, 0.0], 5.0);
    let s = |n: &str, nx| Socket { name: n.into(), position: [0.0; 3], normal: [nx, 0.0, 0.0], accepts: vec![] };
    let rig = Rig { name: "gigante".into(), height: 10.0, bodies: vec![
        Body { id: "RightHand".into(), position: [0.0; 3], anchored: false, sockets: vec![s("RightWristRigAttachment", 1.0)], group: None },
        Body { id: "LeftHand".into(), position: [0.0; 3], anchored: false, sockets: vec![s("LeftWristRigAttachment", -1.0)], group: None },
        Body { id: "Head".into(), position: [0.0; 3], anchored: false, sockets: vec![s("HatAttachment", 0.0)], group: None },
    ]};
    let mut p = suggest_transfer(&intent, &rig);
    assert_eq!(p.suggestions.len(), 2);
    assert_eq!(p.suggestions[0].socket, "RightWristRigAttachment");
    assert!(p.suggestions[0].score > p.suggestions[1].score);
    assert!((p.suggestions[0].scale - 2.0).abs() < 1e-6);
    assert_eq!(p.binding(), Err(ProposalError::NotAccepted));
    p.accept(0).unwrap();
    assert_eq!(p.binding().unwrap().body, "RightHand");
    serde_json::to_string(&p).unwrap();
}

fn graph(seed: u64, rate: f32, grav: f32) -> Graph {
    let mut g = Graph::new(seed, 0.05);
    g.add("emit", NodeKind::Emit(Emitter::point(Vec3::new(0.0, 1.0, 0.0), Vec3::Y, rate)))
        .add("grav", NodeKind::Force(Force::Gravity(Vec3::new(0.0, grav, 0.0))))
        .add("int", NodeKind::Integrate)
        .add("out", NodeKind::Output);
    g.connect("emit", "particles", "int", "particles").unwrap();
    g.connect("grav", "field", "int", "field").unwrap();
    g.connect("int", "particles", "out", "particles").unwrap();
    g
}

#[test]
fn c05_compare_same_clock_and_studio_slot() {
    let local = graph(5, 40.0, -9.8);
    let same = compare(&local, &graph(99, 40.0, -9.8), 10).unwrap();
    assert_eq!(same.frames.len(), 10);
    assert_eq!(same.max_count_diff(), 0, "same seed is forced on both sides");
    assert!(same.mean_centroid_distance() < 1e-5);
    let mut approx = compare(&local, &graph(5, 20.0, -4.0), 10).unwrap();
    assert!(approx.max_count_diff() > 0 && approx.mean_centroid_distance() > 0.0);
    let capture: Vec<FrameStats> = approx.frames.iter().map(|f| f.local.clone()).collect();
    approx.attach_studio_capture(&capture).unwrap();
    assert!(approx.studio.as_ref().unwrap().iter().all(|d| d.count_diff == 0));
    assert!(approx.attach_studio_capture(&capture[..3]).is_err());
    serde_json::to_string(&approx).unwrap();
}

#[test]
fn c06_provenance_lists_exact_regeneration() {
    let mut p = Provenance::default();
    p.add("rev7", ResourceKind::Revision).add("rig", ResourceKind::Rig).add("mascara_oxido", ResourceKind::Mask)
        .add("capa_oxido", ResourceKind::Layer).add("mapa_albedo", ResourceKind::Map).add("emisor_polvo", ResourceKind::Emitter)
        .add("studio_polvo", ResourceKind::StudioAsset).add("studio_textura", ResourceKind::StudioAsset);
    p.derive("mascara_oxido", "rev7").unwrap();
    p.derive("capa_oxido", "mascara_oxido").unwrap();
    p.derive("mapa_albedo", "capa_oxido").unwrap();
    p.derive("emisor_polvo", "mascara_oxido").unwrap();
    p.derive("emisor_polvo", "rig").unwrap();
    p.derive("studio_polvo", "emisor_polvo").unwrap();
    p.derive("studio_textura", "mapa_albedo").unwrap();
    let o = p.origins("studio_polvo");
    assert_eq!(o[&ResourceKind::Mask], vec!["mascara_oxido"]);
    assert_eq!(o[&ResourceKind::Rig], vec!["rig"]);
    assert_eq!(o[&ResourceKind::Revision], vec!["rev7"]);
    // Retouching the dust emitter regenerates only its Studio asset.
    assert_eq!(p.regenerate("emisor_polvo").unwrap(), vec!["studio_polvo"]);
    assert_eq!(p.regenerate("rig").unwrap(), vec!["emisor_polvo", "studio_polvo"]);
    assert_eq!(p.regenerate("mascara_oxido").unwrap(), vec!["emisor_polvo", "mapa_albedo", "studio_polvo", "studio_textura"]);
    assert!(p.derive("rev7", "studio_polvo").is_err());
    p.apply_change("emisor_polvo").unwrap();
    assert_eq!(p.resources["studio_polvo"].revision, 2);
    assert_eq!(p.resources["studio_textura"].revision, 1);
    serde_json::to_string(&p).unwrap();
}

#[test]
fn c07_picks_cheapest_variant_keeping_trait() {
    let mut cfg = SimConfig::new(11, 0.05);
    for i in 0..4 {
        let mut e = Emitter::point(Vec3::new(i as f32 * 2.0, 0.0, 0.0), Vec3::Y, 200.0);
        e.life = 1.0;
        cfg.emitters.push(e);
    }
    cfg.emit_until_step = Some(4);
    let spec = EffectSpec { config: cfg, atlas_size: 512, steps: 40 };
    let flash = reduce_cost(&spec, &default_reductions(&spec), PriorityTrait::FlashDuration, 0.1);
    assert_ne!(flash.chosen, "original");
    let chosen = flash.variants.iter().find(|v| v.name == flash.chosen).unwrap();
    assert!(chosen.kept && chosen.cost < flash.baseline.cost);
    assert!(flash.variants.iter().filter(|v| v.kept).all(|v| v.cost >= chosen.cost));
    // Silhouette: halving emitters shrinks the cloud width, so that variant must be rejected.
    let sil = reduce_cost(&spec, &default_reductions(&spec), PriorityTrait::Silhouette, 0.1);
    assert!(sil.variants.iter().filter(|v| v.name.ends_with("_e2")).all(|v| !v.kept));
    assert!(!sil.chosen.ends_with("_e2"));
    serde_json::to_string(&sil).unwrap();
}

#[test]
fn c08_registry_and_mcp_seed_trials() {
    let mut reg = OperatorRegistry::default();
    reg.register(OperatorSpec {
        id: "plugin.rafaga".into(), plugin: "chispas".into(), description: "añade una ráfaga".into(),
        params: vec![
            ParamSpec { name: "rate".into(), ty: ParamType::Float, default: None },
            ParamSpec { name: "spread".into(), ty: ParamType::Float, default: Some(ParamValue::Float(0.5)) },
        ],
    }, |p, cfg| {
        let mut e = Emitter::point(Vec3::ZERO, Vec3::Y, p["rate"].as_f64().unwrap() as f32);
        e.spread = p["spread"].as_f64().unwrap() as f32;
        e.speed = 3.0;
        cfg.emitters.push(e);
    }).unwrap();
    assert_eq!(reg.specs().len(), 1);
    let mut params = Params::new();
    params.insert("rate".into(), ParamValue::Text("mucho".into()));
    assert!(reg.validate("plugin.rafaga", &params).is_err());
    params.insert("rate".into(), ParamValue::Int(80));
    let req = SeedTrialRequest { operator: "plugin.rafaga".into(), params, base: SimConfig::new(0, 0.05), seeds: vec![1, 2, 3], steps: 10, thumbnail_size: 8 };
    let out = handle_mcp(&reg, &serde_json::to_string(&req).unwrap()).unwrap();
    let resp: SeedTrialResponse = serde_json::from_str(&out).unwrap();
    assert_eq!(resp.trials.len(), 3);
    assert!(resp.trials.iter().all(|t| t.preview.pixels.len() == 64 && t.preview.pixels.contains(&255) && t.cost > 0));
    assert!(req.seeds.contains(&resp.change.seed));
    assert_eq!(resp.change.params["spread"], ParamValue::Float(0.5));
    let mut cfg = SimConfig::new(0, 0.05);
    reg.apply(&resp.change, &mut cfg).unwrap();
    assert_eq!(cfg.emitters.len(), 1);
    assert_eq!(cfg.seed, resp.change.seed);
    assert!(handle_mcp(&reg, "{}").unwrap_err().contains("petición no válida"));
}
