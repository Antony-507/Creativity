//! Gate of phase 5B: the bake stays within tolerance, markers stay where they
//! are, and rigs that do not match are found.

use creativity_animation::clip::Rule;
use creativity_animation::{export, mix, ops, retarget, template, Bound, Clip, Kind};
use creativity_commands::Command;
use creativity_core::{NodeId, ProjectId};
use creativity_document::{Document, Project};
use creativity_scene::ops as sops;
use creativity_scene::xf::{EulerRot, Quat, Vec3, Xf};
use std::collections::BTreeSet;

fn run(d: &mut Document, c: Command) {
    creativity_animation::clip::accept(d, &c).unwrap();
    c.apply(d).unwrap();
}

fn add_rig(s: &mut Document, kind: &str, name: &str, x: f32) -> NodeId {
    let (m, c) = template::rig(kind).unwrap();
    c.apply(s).unwrap();
    s.get_mut(&m).unwrap().name = name.into();
    for c in sops::translate(s, std::slice::from_ref(&m), Vec3::X * x) {
        c.apply(s).unwrap();
    }
    m
}

fn joint(b: &Bound, part: &str) -> NodeId {
    b.rig.joints.iter().find(|j| b.part_name(j) == part).unwrap_or_else(|| panic!("{part}")).id.clone()
}

/// A clip with a key of some joints every few frames, at its own rate.
fn clip(s: &Document, m: &NodeId, name: &str, fps: f64, seconds: f64, parts: &[&str]) -> Document {
    let mut d = ops::new_clip(s, m, name, fps, seconds).unwrap();
    let b = Bound::new(&d, s).unwrap();
    let ids: Vec<(NodeId, String)> = parts.iter().map(|p| (joint(&b, p), p.to_string())).collect();
    let mut f = 0.0;
    let mut k = 0;
    while f <= b.clip.length {
        let pose: Vec<_> = ids
            .iter()
            .enumerate()
            .map(|(i, (j, n))| {
                let a = ((i * 37 + k * 53) % 70) as f32 - 35.0;
                (j.clone(), n.clone(), Xf::new(Vec3::ZERO, Quat::from_euler(EulerRot::YXZ, 0.0, a.to_radians(), a.to_radians() / 3.0)))
            })
            .collect();
        let c = ops::set_pose(&d, "pose", f, &pose).unwrap();
        run(&mut d, c);
        f += (fps / 4.0).round();
        k += 1;
    }
    let keys: Vec<NodeId> = d.nodes.values().filter(|n| n.class == "Key").map(|n| n.id.clone()).collect();
    let c = ops::set_ease(&d, &keys, "Cubic", "InOut");
    run(&mut d, c);
    d
}

const BODY: [&str; 8] = ["UpperTorso", "Head", "RightUpperArm", "RightLowerArm", "LeftUpperArm", "LeftUpperLeg", "RightUpperLeg", "LeftLowerLeg"];

#[test]
fn layers_ik_and_borrowed_clips_bake_within_tolerance_with_their_markers() {
    let mut s = Document::new_scene(ProjectId::new(), "Escena");
    let m = add_rig(&mut s, "R15", "Heroe", 0.0);
    // Two sources at other frame rates, each with its cue.
    let mut walk = clip(&s, &m, "Andar", 24.0, 1.0, &BODY);
    let c = ops::add_marker(&walk, 6.0, "Paso", "").unwrap().1;
    run(&mut walk, c);
    let mut hit = clip(&s, &m, "Golpe", 60.0, 1.0, &BODY[2..5]);
    let c = ops::add_marker(&hit, 33.0, "Golpe", "fuerte").unwrap().1;
    run(&mut hit, c);
    let mut d = ops::new_clip(&s, &m, "Mezcla", 30.0, 3.0).unwrap();
    let lib = [&walk, &hit];
    let b = Bound::strict(&d, &s, &lib).unwrap();
    let (a, c) = mix::add_ref(&d, &b, None, &walk, 0.0).unwrap();
    run(&mut d, c);
    let c = ops::set(&a, "Repeat", creativity_core::Value::Number(2.0));
    run(&mut d, c);
    let b = Bound::strict(&d, &s, &lib).unwrap();
    let (z, c) = mix::add_ref(&d, &b, None, &hit, 60.0).unwrap();
    run(&mut d, c);
    let b = Bound::strict(&d, &s, &lib).unwrap();
    let c = mix::crossfade(&b, &z, 9.0).unwrap();
    run(&mut d, c);
    // A layer over it, a held foot and a hand with a limit.
    let (layer, c) = mix::add_layer(&d, "Respirar", true).unwrap();
    run(&mut d, c);
    for (f, deg) in [(0.0, 0.0), (45.0, 12.0), (90.0, 0.0)] {
        let b = Bound::strict(&d, &s, &lib).unwrap();
        let j = joint(&b, "UpperTorso");
        let x = b.keyed(f).get(&j).copied().unwrap_or(Xf::ID) * Xf::new(Vec3::ZERO, Quat::from_rotation_x(f32::to_radians(deg)));
        let c = mix::set_layered(&d, &b, Some(&layer), "capa", f, &[(j, "UpperTorso".into(), x)]).unwrap();
        run(&mut d, c);
    }
    let b = Bound::strict(&d, &s, &lib).unwrap();
    let c = mix::lock(&d, &b, &joint(&b, "LeftFoot"), 20.0, 40.0, 4.0).unwrap();
    run(&mut d, c);
    let b = Bound::strict(&d, &s, &lib).unwrap();
    let c = mix::add_constraint(&d, &b, Rule::Limit, &joint(&b, "RightUpperArm"), 0.0, None).unwrap().1;
    run(&mut d, c);

    let b = Bound::strict(&d, &s, &lib).unwrap();
    let k = export::bake(&d, &b).unwrap();
    assert!(k.out_of_tolerance().is_empty(), "{:?}", k.out_of_tolerance());
    assert!(k.errors.len() == 15 && k.errors.iter().any(|e| e.degrees > 0.0), "measured by joint");
    // At instants that are no keyframe of anything.
    for i in 0..97 {
        let t = b.clip.seconds() * i as f64 / 97.0;
        let diff = export::differences(&export::expected(&b, t * b.clip.fps), &export::places(&b, &export::sample(&k.sequence, t)));
        assert!(diff.iter().all(export::JointError::ok), "{t}: {:?}", diff.iter().filter(|e| !e.ok()).collect::<Vec<_>>());
    }
    let marks = |k: &export::Baked| -> Vec<(String, f64)> { k.sequence.frames.iter().flat_map(|f| f.markers.iter().map(move |m| (m.name.clone(), (f.time * 1e4).round() / 1e4))).collect() };
    // 6/24 s, the same a second later, and 33/60 s after where the hit starts.
    assert_eq!(marks(&k), [("Paso".into(), 0.25), ("Paso".into(), 1.25), ("Golpe".into(), 2.25)]);
    // A source that is edited keeps its cues where they are in it.
    let g = Clip::read(&hit).unwrap().markers[0].id.clone();
    let c = ops::shift(&hit, &[g], 6.0).unwrap();
    run(&mut hit, c);
    let lib = [&walk, &hit];
    let b = Bound::strict(&d, &s, &lib).unwrap();
    assert!((marks(&export::bake(&d, &b).unwrap())[2].1 - 2.35).abs() < 1e-6);
    // Turned into plain keys, it is the same motion.
    let c = mix::flatten(&d, &b).unwrap();
    let mut flat = d.clone();
    run(&mut flat, c);
    let f = Bound::new(&flat, &s).unwrap();
    assert!(f.clip.plain());
    for i in 0..31 {
        let diff = export::differences(&export::expected(&b, i as f64 * 2.9), &export::expected(&f, i as f64 * 2.9));
        assert!(diff.iter().all(|e| e.within((0.011, 0.55))), "{diff:?}");
    }
    assert_eq!(marks(&export::bake(&flat, &f).unwrap()).len(), 3);
}

/// Two rigs, a camera with a cut, a light and an effect.
struct Film {
    s: Document,
    d: Document,
    greet: Document,
    walk: Document,
    other: NodeId,
}

fn film() -> Film {
    let mut s = Document::new_scene(ProjectId::new(), "Escena");
    let hero = add_rig(&mut s, "R15", "Heroe", 0.0);
    let other = add_rig(&mut s, "R6", "Villano", 8.0);
    let mut greet = clip(&s, &other, "Saludo", 30.0, 1.0, &["Right Arm", "Head"]);
    let c = ops::add_marker(&greet, 15.0, "Hola", "").unwrap().1;
    run(&mut greet, c);
    let walk = clip(&s, &hero, "Andar", 30.0, 1.0, &BODY);
    let mut d = ops::new_clip(&s, &hero, "Encuentro", 30.0, 2.0).unwrap();
    let lib = [&greet, &walk];
    let b = Bound::strict(&d, &s, &lib).unwrap();
    let c = mix::add_ref(&d, &b, None, &walk, 0.0).unwrap().1;
    run(&mut d, c);
    let b = Bound::strict(&d, &s, &lib).unwrap();
    let (actor, c) = mix::add_actor(&d, &b, &other).unwrap();
    run(&mut d, c);
    let b = Bound::strict(&d, &s, &lib).unwrap();
    let c = mix::add_ref(&d, &b, Some(&actor), &greet, 20.0).unwrap().1;
    run(&mut d, c);
    for (f, z) in [(0.0, 0.0), (60.0, -4.0)] {
        let b = Bound::strict(&d, &s, &lib).unwrap();
        let c = mix::set_path(&d, &b, &actor, f, Xf::at(Vec3::Z * z)).unwrap();
        run(&mut d, c);
    }
    for (f, x) in [(0.0, 5.0), (30.0, 50.0), (60.0, 60.0)] {
        let c = ops::set_key(&d, Kind::Camera, &NodeId::from_raw(""), "Cámara", f, Xf::at(Vec3::X * x), Some(50.0)).unwrap();
        run(&mut d, c);
    }
    // The first shot stays still until the cut.
    let first = Clip::read(&d).unwrap().track(Kind::Camera, &NodeId::from_raw("")).unwrap().keys[0].id.clone();
    let c = ops::set_ease(&d, &[first], "Constant", "Out");
    run(&mut d, c);
    for (f, kind, target, v) in [(15.0, "Vfx", "Workspace.Polvo", 12.0), (30.0, "Light", "Foco\"] = evil()", 2.0), (60.0, "Sound", "Golpe", 1.0)] {
        let c = mix::add_cue(&d, f, kind, target, v).unwrap().1;
        run(&mut d, c);
    }
    Film { s, d, greet, walk, other }
}

#[test]
fn a_scene_of_several_rigs_is_played_baked_and_packed() {
    let f = film();
    let b = Bound::strict(&f.d, &f.s, &[&f.greet, &f.walk]).unwrap();
    // The actor moves by its clip and by its path.
    let arm = b.scene.subtree(&f.other).into_iter().find(|i| f.s.nodes[i].name == "Right Arm").unwrap();
    let (p0, p1) = (b.pose(0.0)[&arm], b.pose(60.0)[&arm]);
    assert!((p1.p.z - p0.p.z + 4.0).abs() < 1.5, "{p0:?} {p1:?}");
    let shown = b.scene_at(60.0);
    assert!(creativity_scene::scene::world(&shown, &arm).p.abs_diff_eq(p1.p, 1e-3));
    let all = export::bake_all(&f.d, &b).unwrap();
    assert_eq!(all.iter().map(|k| k.rig.model.as_str()).collect::<Vec<_>>(), ["Heroe", "Villano"]);
    assert!(all.iter().all(|k| k.out_of_tolerance().is_empty()));
    assert!(all[0].sequence.clip != all[1].sequence.clip, "each one replaces only itself");
    let hola: Vec<f64> = all[1].sequence.frames.iter().filter(|f| !f.markers.is_empty()).map(|f| f.time).collect();
    assert!(hola.len() == 1 && (hola[0] - 35.0 / 30.0).abs() < 1e-6, "{hola:?}");

    let dir = std::env::temp_dir().join(format!("crt-5b-{}", uuid::Uuid::new_v4()));
    let p = Project::create(&dir, "P").unwrap();
    let (_, files) = export::save(&p, &f.d, &b).unwrap();
    let names: BTreeSet<String> = files.iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(names.len(), 4, "{names:?}");
    let pack = std::fs::read(files.iter().find(|f| f.to_string_lossy().contains("cinematica")).unwrap()).unwrap();
    let dom = rbx_xml::from_reader_default(&pack[..]).unwrap();
    let folder = dom.get_by_ref(dom.root().children()[0]).unwrap();
    let classes: Vec<String> = folder.children().iter().map(|c| dom.get_by_ref(*c).unwrap().class.to_string()).collect();
    assert_eq!(classes, ["KeyframeSequence", "KeyframeSequence", "ModuleScript"]);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_rig_that_changed_or_is_another_is_found_wherever_it_is_used() {
    let f = film();
    let lib = [&f.greet, &f.walk];
    let why = |d: &Document, s: &Document| Bound::strict(d, s, &lib).err().unwrap_or_default();
    assert_eq!(why(&f.d, &f.s), "");
    // Another bind pose of the actor, and of the hero.
    for (part, who) in [("Right Arm", "Villano"), ("RightHand", "Heroe")] {
        let mut s = f.s.clone();
        let m = s.roots.iter().find(|r| s.nodes[*r].name == who).unwrap().clone();
        let r = creativity_scene::rig::read(&s, &m).unwrap();
        let j = r.joints.iter().find(|j| s.nodes[&j.part1].name == part).unwrap();
        s.set_property(&j.id.clone(), "C0", Some(sops::cf(Xf::at(Vec3::ONE)))).unwrap();
        let e = why(&f.d, &s);
        assert!(e.contains("cambió") || e.contains("versión"), "{who}: {e}");
    }
    // A joint less.
    let mut s = f.s.clone();
    let r = creativity_scene::rig::read(&s, &f.other).unwrap();
    s.remove(&r.joints[0].id).unwrap();
    assert!(!why(&f.d, &s).is_empty());
    // A clip of one rig on the other, and a source that is gone.
    let b = Bound::strict(&f.d, &f.s, &lib).unwrap();
    assert!(mix::add_ref(&f.d, &b, None, &f.greet, 0.0).unwrap_err().contains("otro rig"));
    assert!(mix::add_actor(&f.d, &b, &f.other).unwrap_err().contains("ya tiene un papel"));
    assert!(Bound::strict(&f.d, &f.s, &[&f.walk]).err().unwrap().contains("ya no está"));
    // Adapting says what is missing instead of guessing.
    let w = Bound::new(&f.walk, &f.s).unwrap();
    let (e, map) = retarget::retarget(&f.walk, &w, &f.s, &f.other, "Andar R6", &[]).unwrap();
    assert!(map.lost.contains(&"RightLowerArm".to_string()), "{map:?}");
    let b6 = Bound::new(&e, &f.s).unwrap();
    assert!(export::bake(&e, &b6).unwrap().out_of_tolerance().is_empty());
    // Now it can be used on the actor.
    let a = b.clip.actors[0].id.clone();
    assert!(mix::add_ref(&f.d, &b, Some(&a), &e, 0.0).is_ok());
}
