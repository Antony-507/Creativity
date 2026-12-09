use creativity_animation::clip::Marker;
use creativity_animation::Clip;
use creativity_core::NodeId;
use creativity_particles::{Emitter, Vec3};
use creativity_proposals::*;

fn clip() -> Clip {
    let mk = |n: &str, f: f64| Marker { id: NodeId::from_raw(n), name: n.into(), frame: f, value: String::new() };
    Clip {
        id: NodeId::from_raw("c"), name: "Golpe".into(), scene: String::new(), rig: NodeId::from_raw("r"),
        fingerprint: "fp".into(), fps: 30.0, length: 2.0, looped: false, priority: "Action".into(), controlled: false,
        tolerance: (0.01, 0.01), tracks: vec![], markers: vec![mk("Impacto", 15.0), mk("Paso \"izq\"", 30.0)],
        layers: vec![], constraints: vec![], refs: vec![], actors: vec![], cues: vec![],
    }
}
fn rig() -> RigSockets {
    RigSockets { fingerprint: "fp".into(), bones: vec!["RightHand".into(), "LeftFoot".into()], attachments: vec![] }
        .with_attachment("PuñoFX", "RightHand")
}
fn req(marker: &str, socket: &str, name: &str, n: u32) -> BurstRequest {
    BurstRequest { marker: marker.into(), socket: socket.into(), emitter_name: name.into(), count: n,
        emitter: Emitter::point(Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0), 10.0) }
}

fn manifest() -> MarkerFxManifest {
    let (c, r) = (clip(), rig());
    let mut m = MarkerFxManifest::new(&c, &r);
    m.place(&c, &r, &req("Impacto", "PuñoFX", "Chispas", 20)).unwrap();
    m.place(&c, &r, &req("Impacto", "RightHand", "Polvo", 5)).unwrap();
    m.place(&c, &r, &req("Paso \"izq\"", "LeftFoot", "Polvo", 8)).unwrap();
    m
}

#[test]
fn places_and_validates() {
    let m = manifest();
    assert_eq!(m.bindings.len(), 3);
    assert!((m.bindings[0].time - 0.5).abs() < 1e-9);
    assert_eq!(m.bindings[0].attachment, "PuñoFX");
    assert_eq!(m.bindings[1].attachment, "RightHandFX");
    let (c, r) = (clip(), rig());
    let mut m = MarkerFxManifest::new(&c, &r);
    assert!(matches!(m.place(&c, &r, &req("Nada", "RightHand", "x", 1)), Err(ProposalError::NotFound(_))));
    assert!(matches!(m.place(&c, &r, &req("Impacto", "Cola", "x", 1)), Err(ProposalError::NotFound(_))));
    assert!(m.place(&c, &r, &req("Impacto", "RightHand", "x", 0)).is_err());
    let mut other = rig(); other.fingerprint = "otro".into();
    assert!(m.place(&c, &other, &req("Impacto", "RightHand", "x", 1)).is_err());
}

#[test]
fn manifest_json_roundtrip() {
    let m = manifest();
    let j = m.to_json();
    assert!(j.contains("\"version\": 1") && j.contains("\"count\": 20"));
    assert_eq!(MarkerFxManifest::from_json(&j).unwrap(), m);
    assert!(MarkerFxManifest::from_json(&j.replace("\"version\": 1", "\"version\": 99")).is_err());
    assert!(m.report().iter().any(|l| l.contains("semilla") || l.contains("Attachment")));
}

#[test]
fn luau_controller() {
    let l = manifest().luau();
    assert_eq!(l.matches("GetMarkerReachedSignal(").count(), 2, "one connection per marker");
    assert!(l.contains("GetMarkerReachedSignal(\"Impacto\")"));
    assert!(l.contains("GetMarkerReachedSignal(\"Paso \\\"izq\\\"\")"));
    assert!(l.contains("fx:Emit(b.count)") && l.contains(":Disconnect()") && l.contains("IsA(\"Attachment\")"));
    assert!(l.contains("emitter = \"Chispas\", count = 20") && l.contains("attachment = \"PuñoFX\""));
    assert_eq!(lua_str("a\\b\n\"c\""), r#""a\\b\n\"c\"""#);
}

#[test]
fn luau_create_missing() {
    let m = manifest();
    assert_eq!(m.luau(), m.luau_with(&LuauOptions::default()));
    assert!(!m.luau().contains("Instance.new"));
    let l = m.luau_with(&LuauOptions { create_missing: true });
    assert_eq!(l.matches("Instance.new(\"Attachment\")").count(), 1);
    assert_eq!(l.matches("Instance.new(\"ParticleEmitter\")").count(), 1);
    assert!(l.contains("local att = part:FindFirstChild(attachment)"));
    assert!(l.contains("if not fx then"));
    // 3 bindings but Polvo on two bones -> 3 unique specs, one SETUP each.
    assert_eq!(l.matches("SETUP[").count(), 3 + 1);
    assert!(l.contains("fx.Rate = 0"));
    assert!(l.contains("fx.Lifetime = NumberRange.new(5, 5)"));
    assert!(l.contains("fx.Speed = NumberRange.new(1, 1)"));
    assert!(l.contains("fx.Size = NumberSequence.new({NumberSequenceKeypoint.new(0, 0.1), NumberSequenceKeypoint.new(1, 0.1)})"));
    assert!(l.contains("fx.Color = ColorSequence.new({ColorSequenceKeypoint.new(0, Color3.new(1, 1, 1)), ColorSequenceKeypoint.new(1, Color3.new(1, 1, 1))})"));
    assert!(l.contains("fx.EmissionDirection = Enum.NormalId.Top"));
    assert!(l.contains("GetMarkerReachedSignal(\"Paso \\\"izq\\\"\")"));
    assert_eq!(l.matches('(').count(), l.matches(')').count());
    assert_eq!(l.matches('{').count(), l.matches('}').count());
}

#[test]
fn translates_emitter() {
    let mut e = Emitter::point(Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, -1.0), 10.0);
    e.spread = 0.5; e.speed = 4.0; e.life = 0.75; e.color = [2.0, 0.5, 0.0, 0.5]; e.seed = 3;
    let p = ParticleProps::from_emitter(&e, Some("rbxassetid://1\"x"));
    assert_eq!(p.rate, 0.0);
    assert_eq!(p.spread_angle, (90.0, 90.0));
    assert_eq!(p.emission_direction, "Front");
    assert_eq!(p.light_emission, 1.0);
    assert_eq!(p.color[0].1, [1.0, 0.5, 0.0]);
    assert_eq!(p.transparency[0].1, 0.5);
    assert!(p.approximations.iter().any(|a| a.contains("SpreadAngle")));
    assert!(p.approximations.iter().any(|a| a.contains("semilla")));
    let l = p.luau_assignments("fx");
    assert!(l.contains("fx.Texture = \"rbxassetid://1\\\"x\""));
    assert!(l.contains("fx.Lifetime = NumberRange.new(0.75, 0.75)"));
    assert!(l.contains("fx.LightEmission = 1"));
}

#[test]
fn rbxmx_model() {
    let x = manifest().rbxmx();
    assert!(x.starts_with("<roblox"));
    assert_eq!(x.matches("class=\"Attachment\"").count(), 3);
    assert_eq!(x.matches("class=\"ParticleEmitter\"").count(), 3);
    assert_eq!(x.matches("class=\"Folder\"").count(), 2);
    assert!(x.contains("<NumberRange name=\"Lifetime\">5 5 </NumberRange>"));
    assert!(x.contains("<ColorSequence name=\"Color\">0 1 1 1 0 1 1 1 1 0 </ColorSequence>"));
    assert!(x.contains("<string name=\"Name\">PuñoFX</string>"));
    assert_eq!(x.matches("<Item ").count(), x.matches("</Item>").count());
}

#[test]
fn merges_bursts() {
    let (c, r) = (clip(), rig());
    let m1 = MarkerFxManifest::merge_burst(None, &c, &r, &req("Impacto", "RightHand", "Chispas", 5)).unwrap();
    let j = m1.to_json();
    let m2 = MarkerFxManifest::merge_burst(Some(&j), &c, &r, &req("Paso \"izq\"", "LeftFoot", "Polvo", 3)).unwrap();
    assert_eq!(m2.bindings.len(), 2);
    let m3 = MarkerFxManifest::merge_burst(Some(&m2.to_json()), &c, &r, &req("Impacto", "LeftFoot", "Chispas", 9)).unwrap();
    assert_eq!(m3.bindings.len(), 2);
    assert_eq!(m3.bindings[0].count, 9);
    assert_eq!(m3.bindings[0].bone, "LeftFoot");
    let mut other = clip(); other.name = "Otro".into();
    assert!(MarkerFxManifest::merge_burst(Some(&j), &other, &r, &req("Impacto", "RightHand", "X", 1)).is_err());
    let mut m4 = m2.clone();
    assert!(m4.upsert(&c, &r, &req("Impacto", "Nada", "Chispas", 1)).is_err());
    assert_eq!(m4, m2);
}
