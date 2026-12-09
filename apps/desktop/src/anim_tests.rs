//! Animation editor driven headlessly through the whole window.

use crate::acanvas;
use crate::anim::{self, Anim};
use crate::app::{App, LeftTab};
use crate::atime::{self, Geo};
use crate::scanvas::Handle;
use crate::scene::Tool;
use crate::ui_tests::{button, drag, window, Dir};
use creativity_animation::clip::{Clip, Kind, Track};
use creativity_animation::{export, ops};
use creativity_commands::Command;
use creativity_core::{NodeId, Value};
use creativity_graphics::schema;
use creativity_scene::xf::Xf;
use egui::{Event, Key, Pos2, Vec2};
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;

type H = Harness<'static, App>;

fn an(h: &H) -> &Anim {
    h.state().an().expect("an animation is shown")
}

fn clip(h: &H) -> Clip {
    Clip::read(&an(h).s.doc).unwrap()
}

fn start() -> (H, Dir) {
    let (mut h, d) = window();
    h.state_mut().new_anim_template("R15");
    h.run_steps(4);
    (h, d)
}

fn joint(h: &H, part: &str) -> NodeId {
    let b = anim::bound(&h.state().scenes, &h.state().anims, &an(h).s.doc).unwrap();
    let id = b.rig.joints.iter().find(|j| b.part_name(j) == part).unwrap().id.clone();
    id
}

fn pick(h: &mut H, part: &str) -> NodeId {
    let j = joint(h, part);
    h.state_mut().an_mut().unwrap().who = vec![(Kind::Joint, j.clone())];
    h.run_steps(2);
    j
}

fn track<'c>(c: &'c Clip, part: &str) -> &'c Track {
    c.tracks.iter().find(|t| t.name == part).unwrap_or_else(|| panic!("{part} has a track"))
}

fn geo(h: &H) -> Geo {
    Geo::new(an(h).time_area, an(h))
}

fn at(h: &mut H, frame: f64) {
    h.state_mut().an_mut().unwrap().frame = frame;
    h.run_steps(2);
}

fn click(h: &mut H, p: Pos2) {
    h.event(Event::PointerMoved(p));
    h.run_steps(1);
    button(h, p, true);
    button(h, p, false);
    h.run_steps(2);
}

/// A key of `part` turned around its own X.
fn turn(h: &mut H, part: &str, frame: f64, deg: f32) {
    let j = pick(h, part);
    at(h, frame);
    let x: Xf = creativity_scene::xf::from_euler([0.0; 3], [deg, 0.0, 0.0]).into();
    assert!(h.state_mut().a_set(&(Kind::Joint, j), x, None));
    h.run_steps(2);
}

#[test]
fn a_rig_is_posed_with_its_handles_and_each_drag_is_one_undo_step() {
    let (mut h, _d) = start();
    assert_eq!(h.state().scenes.len(), 1, "the rig needed a scene");
    assert!(h.state().left_tab == LeftTab::Anims);
    // From the tree, with its name.
    h.state_mut().explorer_filter = "upperarm".into();
    h.run_steps(2);
    h.get_by_label("RightUpperArm Unión").click();
    h.run_steps(2);
    let j = joint(&h, "RightUpperArm");
    assert_eq!(an(&h).active(), Some(&(Kind::Joint, j.clone())));
    for (tool, handle) in [(Tool::Rotate, Handle::Rotate(0)), (Tool::Move, Handle::Move(1))] {
        h.state_mut().an_mut().unwrap().tool = tool;
        h.run_steps(2);
        let hs = {
            let b = anim::bound(&h.state().scenes, &h.state().anims, &an(&h).s.doc).unwrap();
            acanvas::handles(an(&h), &b, &acanvas::eye(an(&h), Some(&b)))
        };
        let line = &hs.iter().find(|x| x.0 == handle).unwrap().1;
        let from = if tool == Tool::Rotate { line[line.len() / 6] } else { *line.last().unwrap() };
        let before = clip(&h).transforms(0.0).get(&j).copied();
        drag(&mut h, from, Vec2::new(50.0, 40.0));
        let after = clip(&h).transforms(0.0)[&j];
        assert_ne!(Some(after), before, "{tool:?}");
        if tool == Tool::Rotate {
            let (axis, _) = after.q.to_axis_angle();
            assert!(axis.x.abs() > 0.99 && after.p.length() < 1e-4, "only around its X: {axis}");
        } else {
            let along = after.p.normalize().dot(after.q * creativity_scene::xf::Vec3::Y).abs();
            assert!(after.p.length() > 0.1 && along > 0.999, "only along its Y, as it is turned: {}", after.p);
        }
        h.state_mut().undo();
        assert_eq!(clip(&h).transforms(0.0).get(&j).copied(), before);
        h.state_mut().redo();
        assert_eq!(clip(&h).transforms(0.0)[&j], after);
        h.run_steps(2);
    }
    // Clicking the head in the picture picks its joint.
    let c = {
        let b = anim::bound(&h.state().scenes, &h.state().anims, &an(&h).s.doc).unwrap();
        let part = &b.rig.joints.iter().find(|x| b.part_name(x) == "Head").unwrap().part1.clone();
        acanvas::eye(an(&h), Some(&b)).at(b.pose(0.0)[part].p).unwrap()
    };
    click(&mut h, c);
    assert_eq!(an(&h).who, [(Kind::Joint, joint(&h, "Head"))]);
}

#[test]
fn the_ruler_scrubs_and_the_pose_is_between_the_keys() {
    let (mut h, _d) = start();
    turn(&mut h, "Head", 0.0, 0.0);
    turn(&mut h, "Head", 20.0, 40.0);
    let g = geo(&h);
    click(&mut h, Pos2::new(g.x(10.0), g.area.top() + 12.0));
    assert_eq!(an(&h).frame, 10.0);
    let x = clip(&h).transforms(10.0)[&joint(&h, "Head")];
    assert!((x.q.to_axis_angle().1.to_degrees() - 20.0).abs() < 0.1);
    h.key_press(Key::Period);
    h.run_steps(2);
    assert_eq!(an(&h).frame, 20.0);
    h.key_press(Key::ArrowLeft);
    h.run_steps(2);
    assert_eq!(an(&h).frame, 19.0);
    h.key_press(Key::Home);
    h.run_steps(2);
    // Playing advances, and without a loop stops at the end.
    h.key_press(Key::Space);
    h.run_steps(5);
    assert!(an(&h).playing && an(&h).frame > 0.0);
    at(&mut h, 59.9);
    h.run_steps(40);
    assert!(!an(&h).playing && an(&h).frame == 60.0, "{}", an(&h).frame);
}

#[test]
fn keys_are_moved_selected_copied_and_mirrored_in_the_dope_sheet() {
    let (mut h, _d) = start();
    turn(&mut h, "RightUpperArm", 0.0, 30.0);
    turn(&mut h, "RightUpperArm", 10.0, -45.0);
    let g = geo(&h);
    let row = g.y(2);
    drag(&mut h, Pos2::new(g.x(10.0), row), Vec2::new(g.x(16.0) - g.x(10.0), 0.0));
    let c = clip(&h);
    assert_eq!(track(&c, "RightUpperArm").keys.iter().map(|k| k.frame).collect::<Vec<_>>(), [0.0, 16.0]);
    h.state_mut().undo();
    assert_eq!(clip(&h).key_frames(), [0.0, 10.0]);
    h.run_steps(2);
    // A box around both, copied and pasted on the other side.
    drag(&mut h, Pos2::new(g.x(-1.5), row - 8.0), Vec2::new(g.x(14.0) - g.x(-1.5), 16.0));
    assert_eq!(an(&h).sel.len(), 2);
    h.event(Event::Copy);
    h.run_steps(2);
    at(&mut h, 30.0);
    h.state_mut().a_paste(None, true);
    h.run_steps(2);
    let c = clip(&h);
    let left = track(&c, "LeftUpperArm");
    assert_eq!(left.keys.iter().map(|k| k.frame).collect::<Vec<_>>(), [30.0, 40.0]);
    // Mirroring a turn around X leaves it the same.
    let angle = |x: Xf| creativity_animation::clip::euler_near(x, [0.0; 3])[0];
    assert!((angle(left.keys[1].x) + 45.0).abs() < 0.1, "{}", angle(left.keys[1].x));
    // What was pasted is selected: stretching it doubles the gap.
    h.state_mut().a_edit(|d, a| ops::stretch(d, &a.sel, 30.0, 2.0, true));
    assert_eq!(track(&clip(&h), "LeftUpperArm").keys[1].frame, 50.0);
    h.state_mut().delete_selected();
    assert!(clip(&h).tracks.iter().all(|t| t.name != "LeftUpperArm"), "an empty track goes away");
    // Dragging past the end stops there.
    h.run_steps(2);
    let g = geo(&h);
    drag(&mut h, Pos2::new(g.x(10.0), g.y(2)), Vec2::new(g.x(80.0) - g.x(10.0), 0.0));
    assert_eq!(clip(&h).key_frames(), [0.0, 60.0]);
}

#[test]
fn curves_edit_one_channel_and_the_tangents() {
    let (mut h, _d) = start();
    turn(&mut h, "Head", 0.0, 0.0);
    turn(&mut h, "Head", 30.0, 40.0);
    h.state_mut().an_mut().unwrap().curves = true;
    h.run_steps(3);
    let keys: Vec<NodeId> = track(&clip(&h), "Head").keys.iter().map(|k| k.id.clone()).collect();
    let spot = |h: &H, key: usize| {
        let c = clip(h);
        let g = geo(h);
        let (cv, _) = atime::curves(track(&c, "Head"), &g, an(h).channels, None);
        cv.spot(&g, &keys[key], 3)
    };
    // Giro Y and Z lie on top at zero: leave X alone.
    h.state_mut().an_mut().unwrap().channels = [false, false, false, true, false, false];
    h.run_steps(2);
    let p = spot(&h, 1);
    drag(&mut h, p, Vec2::new(0.0, 60.0));
    let e = creativity_animation::clip::euler_near(track(&clip(&h), "Head").keys[1].x, [0.0; 3]);
    assert!(e[0] < 30.0 && e[0] > -40.0 && e[1].abs() < 0.01 && e[2].abs() < 0.01, "{e:?}");
    h.state_mut().undo();
    assert!((creativity_animation::clip::euler_near(track(&clip(&h), "Head").keys[1].x, [0.0; 3])[0] - 40.0).abs() < 0.01, "one step");
    let id = keys[0].clone();
    h.state_mut().a_edit(|d, _| Ok(ops::set_ease(d, std::slice::from_ref(&id), "Bezier", "InOut")));
    h.state_mut().an_mut().unwrap().sel = vec![id];
    h.run_steps(3);
    let (a, b) = (spot(&h, 0), spot(&h, 1));
    let knob = a + (b - a) * Vec2::new(0.33, 0.0);
    drag(&mut h, knob, (b - a) * Vec2::new(0.2, 0.5));
    let k = track(&clip(&h), "Head").keys[0].handles;
    assert!((k[0] - 0.53).abs() < 0.03 && (k[1] - 0.5).abs() < 0.05, "{k:?}");
}

#[test]
fn poses_markers_and_properties_stay_in_the_clip() {
    let (mut h, d) = start();
    turn(&mut h, "Head", 0.0, 25.0);
    h.state_mut().ainputs.pose = "Mirada".into();
    h.run_steps(2);
    h.get_by_label("Guardar pose").click();
    h.run_steps(2);
    at(&mut h, 12.0);
    h.get_by_label("Aplicar").click();
    h.run_steps(2);
    assert_eq!(track(&clip(&h), "Head").keys.len(), 2);
    h.state_mut().ainputs.marker = "Paso".into();
    h.run_steps(2);
    h.get_by_label("Añadir aquí").click();
    h.run_steps(2);
    assert_eq!((clip(&h).markers[0].name.as_str(), clip(&h).markers[0].frame), ("Paso", 12.0));
    // A marker dragged along its row.
    let g = geo(&h);
    drag(&mut h, Pos2::new(g.x(12.0), g.y(0)), Vec2::new(g.x(20.0) - g.x(12.0), 0.0));
    assert_eq!(clip(&h).markers[0].frame, 20.0);
    // What would leave keys outside is refused and explained.
    assert!(!h.state_mut().a_edit(|d, _| ops::set_length(d, 15.0)));
    assert!(h.state().toasts.last().unwrap().error);
    h.state_mut().a_edit(|d, _| ops::set_fps(d, 60.0).map(|r| r.1));
    assert_eq!((clip(&h).length, clip(&h).seconds(), clip(&h).markers[0].frame), (120.0, 2.0, 40.0));
    let id = clip(&h).markers[0].id.clone();
    assert!(!h.state_mut().a_exec_coalesced(Command::SetProperty { id, property: "Frame".into(), value: Some(Value::Number(500.0)) }, None), "outside the clip");
    // Every panel draws, with the clip, a key and nothing selected.
    for t in [LeftTab::Toolbox, LeftTab::Library, LeftTab::Scenes, LeftTab::Anims] {
        h.state_mut().left_tab = t;
        h.run_steps(2);
    }
    let a = h.state_mut().an_mut().unwrap();
    (a.ghosts, a.trails) = (true, true);
    h.run_steps(2);
    let k = track(&clip(&h), "Head").keys[0].id.clone();
    h.state_mut().an_mut().unwrap().sel = vec![k];
    h.run_steps(2);
    h.state_mut().an_mut().unwrap().who.clear();
    h.state_mut().an_mut().unwrap().sel.clear();
    h.run_steps(2);
    // It is all there when the project opens again.
    let before = clip(&h);
    h.state_mut().save();
    let dir = h.state().open.as_ref().unwrap().s.project.root.clone();
    h.state_mut().open_project(&dir);
    h.run_steps(3);
    assert_eq!(h.state().anims.len(), 1);
    assert_eq!(Clip::read(&h.state().anims[0].s.doc).unwrap(), before);
    drop(d);
}

#[test]
fn a_changed_rig_stops_exporting_until_it_is_accepted() {
    let (mut h, _d) = start();
    turn(&mut h, "Head", 10.0, 25.0);
    h.state_mut().a_export();
    let root = h.state().open.as_ref().unwrap().s.project.root.clone();
    let file = root.join("exports").join("Animación.animacion.rbxmx");
    assert!(file.exists(), "{:?}", h.state().toasts.last().map(|t| t.text.clone()));
    let (scene, motor) = (h.state().scenes[0].id().clone(), joint(&h, "Head"));
    let c0 = schema::cframe(&h.state().scenes[0].s.doc.nodes[&motor], "C0");
    let c = creativity_scene::ops::set(&motor, "C0", Value::CFrame(creativity_core::CFrame { y: c0.y + 0.2, ..c0 }));
    assert!(h.state_mut().s_exec_on(&scene, c, None));
    h.state_mut().an_mut().unwrap().baked = None;
    h.state_mut().a_export();
    assert!(an(&h).baked.is_none() && h.state().toasts.last().unwrap().error);
    h.run_steps(2);
    h.get_by_label("Aceptar el rig como está ahora").click();
    h.run_steps(2);
    h.state_mut().a_export();
    assert!(an(&h).baked.is_some());
    // The id of what was published is kept with its version.
    h.state_mut().ainputs.published = "rbxassetid://123".into();
    h.run_steps(2);
    h.get_by_label("Registrar").scroll_to_me();
    h.run_steps(6);
    h.get_by_label("Registrar").click();
    h.run_steps(2);
    let id = |h: &H| anim::text(&an(h).s.doc.nodes[&clip(h).id], "PublishedId");
    assert_eq!(id(&h), "123");
    h.get_by_label("Quitar AnimationId").scroll_to_me();
    h.run_steps(6);
    h.get_by_label("Quitar AnimationId").click();
    h.run_steps(2);
    assert_eq!(id(&h), "");
    // Without its scene the clip is still there to be looked at and relinked.
    h.state_mut().remove_graphic(&scene);
    h.run_steps(3);
    assert!(anim::bound(&h.state().scenes, &h.state().anims, &an(&h).s.doc).is_err());
}

fn part_at(h: &H, part: &str, frame: f64) -> creativity_scene::xf::Vec3 {
    let b = anim::bound(&h.state().scenes, &h.state().anims, &an(h).s.doc).unwrap();
    let j = b.rig.joints.iter().find(|j| b.part_name(j) == part).unwrap();
    b.pose(frame)[&j.part1].p
}

#[test]
fn layers_goals_and_locks_are_edited_and_become_keys() {
    let (mut h, _d) = start();
    turn(&mut h, "Head", 0.0, 10.0);
    turn(&mut h, "Head", 30.0, 10.0);
    // The keys of a layer are what is missing to get there.
    h.get_by_label("Capa").click();
    h.run_steps(3);
    assert!(an(&h).layer.is_some());
    let j = joint(&h, "Head");
    assert_eq!(an(&h).active(), Some(&(Kind::Joint, j.clone())), "what was picked stays");
    turn(&mut h, "Head", 0.0, 35.0);
    let c = clip(&h);
    let deg = |x: Xf| creativity_animation::clip::euler_near(x, [0.0; 3])[0];
    assert!((deg(track(&c, "Head").at(0.0).unwrap().0) - 10.0).abs() < 0.01 && (deg(c.layers[0].tracks[0].keys[0].x) - 25.0).abs() < 0.05);
    assert!((deg(c.transforms(0.0)[&j]) - 35.0).abs() < 0.05);
    // Its row is under the clip's own, and picks the layer.
    h.state_mut().an_mut().unwrap().layer = None;
    h.run_steps(2);
    let g = geo(&h);
    click(&mut h, Pos2::new(g.x(0.0), g.y(3)));
    assert_eq!(an(&h).layer, Some(clip(&h).layers[0].id.clone()));
    // A goal starts where the hand is and pulls it.
    pick(&mut h, "RightHand");
    at(&mut h, 0.0);
    let before = part_at(&h, "RightHand", 0.0);
    h.get_by_label("IK").click();
    h.run_steps(3);
    let goal = an(&h).active().unwrap().clone();
    assert!(goal.0 == Kind::Goal && an(&h).sel == [goal.1.clone()]);
    assert!(part_at(&h, "RightHand", 0.0).distance(before) < 1e-3);
    h.state_mut().an_mut().unwrap().tool = Tool::Move;
    h.run_steps(2);
    let line = {
        let b = anim::bound(&h.state().scenes, &h.state().anims, &an(&h).s.doc).unwrap();
        let hs = acanvas::handles(an(&h), &b, &acanvas::eye(an(&h), Some(&b)));
        hs.into_iter().find(|x| x.0 == Handle::Move(1)).unwrap().1
    };
    drag(&mut h, *line.last().unwrap(), Vec2::new(0.0, -40.0));
    let now = part_at(&h, "RightHand", 0.0);
    assert!(now.y > before.y + 0.1 && (now.x - before.x).abs() < 0.05, "{before} {now}");
    // A foot that stays.
    pick(&mut h, "LeftFoot");
    at(&mut h, 10.0);
    h.get_by_label("Bloquear").click();
    h.run_steps(3);
    assert_eq!(clip(&h).constraints.len(), 2, "{:?}", h.state().toasts.last().map(|t| t.text.clone()));
    h.get_by_label("Diagnosticar").click();
    h.run_steps(3);
    assert!(an(&h).found.is_some());
    // All of it as keys, with the same result.
    let (hand, head) = (part_at(&h, "RightHand", 15.0), part_at(&h, "Head", 15.0));
    h.state_mut().a_flatten();
    h.run_steps(3);
    let c = clip(&h);
    assert!(c.plain() && c.layers.is_empty() && an(&h).layer.is_none() && an(&h).who.iter().all(|w| w.0 != Kind::Goal));
    assert!(part_at(&h, "RightHand", 15.0).distance(hand) < 0.02 && part_at(&h, "Head", 15.0).distance(head) < 0.02);
    h.state_mut().undo();
    assert_eq!(clip(&h).constraints.len(), 2);
    h.run_steps(2);
}

#[test]
fn a_scene_of_two_rigs_uses_clips_and_adapts_them() {
    let (mut h, _d) = start();
    turn(&mut h, "RightUpperArm", 0.0, 0.0);
    turn(&mut h, "RightUpperArm", 20.0, 80.0);
    let wave = an(&h).id().clone();
    let scene = h.state().scenes[0].id().clone();
    let (r6, c) = creativity_animation::template::rig("R6").unwrap();
    assert!(h.state_mut().s_exec_on(&scene, c, None));
    // The same wave on the other rig.
    h.state_mut().a_retarget(&scene, &r6);
    h.run_steps(3);
    assert_eq!(h.state().anims.len(), 2, "{:?}", h.state().toasts.last().map(|t| t.text.clone()));
    let wave6 = an(&h).id().clone();
    assert!(clip(&h).rig == r6 && clip(&h).tracks.iter().any(|t| t.name == "Right Arm" && t.keys.len() > 1));
    // A change of the original is brought here, and a pair chosen by hand.
    h.state_mut().show_graphic(Some(wave.clone()));
    h.run_steps(2);
    turn(&mut h, "RightUpperArm", 20.0, 40.0);
    h.state_mut().show_graphic(Some(wave6.clone()));
    h.run_steps(2);
    let before = part_at(&h, "Right Arm", 20.0);
    h.get_by_label("Actualizar").click();
    h.run_steps(2);
    assert!(part_at(&h, "Right Arm", 20.0).distance(before) > 0.2);
    h.state_mut().a_refresh(Some(("Head".into(), String::new())));
    assert!(
        clip(&h).tracks.iter().any(|t| t.name == "Right Arm") && clip(&h).tracks.iter().all(|t| t.name != "Head"),
        "{:?} {:?}",
        h.state().toasts.last().map(|t| t.text.clone()),
        clip(&h).tracks.iter().map(|t| (t.name.clone(), t.keys.len())).collect::<Vec<_>>()
    );
    h.state_mut().undo();
    // A third clip where both play.
    let model = h.state().scenes[0].s.doc.roots.iter().find(|r| **r != r6).unwrap().clone();
    h.state_mut().new_anim(&scene, &model);
    h.run_steps(2);
    h.state_mut().a_use(&wave, None);
    h.state_mut().a_actor(&r6);
    let actor = clip(&h).actors[0].id.clone();
    assert!(
        !{
            h.state_mut().a_use(&wave, Some(&actor));
            clip(&h).actors.iter().any(|a| !a.refs.is_empty())
        },
        "a clip of another rig is refused"
    );
    assert!(h.state().toasts.last().unwrap().error);
    h.state_mut().a_use(&wave6, Some(&actor));
    h.state_mut().an_mut().unwrap().who = vec![(Kind::Model, r6.clone())];
    h.run_steps(2);
    let x: Xf = creativity_core::CFrame { x: 4.0, ..Default::default() }.into();
    assert!(h.state_mut().a_set(&(Kind::Model, r6.clone()), x, None));
    h.state_mut().ainputs.cue = ("Vfx".into(), "Polvo".into());
    h.state_mut().a_cue();
    h.run_steps(3);
    let c = clip(&h);
    assert_eq!((c.refs.len(), c.actors[0].refs.len(), c.cues.len()), (1, 1, 1));
    assert!(part_at(&h, "RightUpperArm", 20.0).is_finite());
    // The bar of a used clip is dragged in the timeline.
    let g = geo(&h);
    drag(&mut h, Pos2::new(g.x(10.0), g.y(2)), Vec2::new(g.x(15.0) - g.x(10.0), 0.0));
    assert_eq!(clip(&h).refs[0].start, 5.0, "{:?}", h.state().toasts.last().map(|t| t.text.clone()));
    h.state_mut().a_export();
    let root = h.state().open.as_ref().unwrap().s.project.root.join("exports");
    let files: Vec<String> = std::fs::read_dir(root).unwrap().map(|f| f.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert!(files.iter().filter(|f| f.ends_with(".animacion.rbxmx")).count() == 2 && files.iter().any(|f| f.ends_with(".cinematica.rbxmx")), "{files:?}");
    assert_eq!(an(&h).baked.as_ref().unwrap().1.len(), 2);
    h.run_steps(2);
    // Taking a used clip out of the project is said, not hidden.
    h.state_mut().remove_graphic(&wave);
    h.run_steps(3);
    h.state_mut().an_mut().unwrap().baked = None;
    h.state_mut().a_export();
    assert!(an(&h).baked.is_none() && h.state().toasts.last().unwrap().error);
}

#[test]
fn studio_previews_compares_and_receives_the_clip() {
    let (mut h, _d) = start();
    turn(&mut h, "RightUpperArm", 0.0, 0.0);
    turn(&mut h, "RightUpperArm", 30.0, 110.0);
    turn(&mut h, "Head", 45.0, -20.0);
    let b = h.state().open.as_ref().unwrap().bridge.clone().unwrap();
    let post = |path: &str, token: &str, body: serde_json::Value| -> serde_json::Value {
        ureq::post(&format!("http://127.0.0.1:{}{path}", b.port)).set("X-Creativity-Token", token).send_json(body).unwrap().into_json().unwrap_or_default()
    };
    let pair = serde_json::json!({"code": b.pairing_code(), "protocol_versions": [1], "studio_session_id": "s", "place_name": "Place", "place_id": 0, "revision": 0, "snapshot": [], "duplicates": [], "capabilities": ["animation"]});
    let token = post("/v1/pair", "", pair)["token"].as_str().unwrap().to_string();
    post("/v1/report", &token, serde_json::json!({"reason": "conexión", "revision": 0, "snapshot": [], "duplicates": [], "play_mode": false}));
    let job = || -> creativity_sync::protocol::AnimationJob {
        let r = post("/v1/poll", &token, serde_json::json!({}));
        serde_json::from_value(r["job"].clone()).unwrap_or_else(|_| panic!("a job: {r}"))
    };
    use creativity_sync::protocol::{AnimationOp, AnimationResult, AnimationSample};
    let answer = |r: AnimationResult| post("/v1/animation", &token, serde_json::to_value(r).unwrap());
    h.state_mut().a_live(true);
    h.run_steps(2);
    let j = job();
    assert!(matches!(&j.op, AnimationOp::Pose { transforms } if transforms.contains_key("Head")));
    answer(AnimationResult { id: j.id, ok: true, ..Default::default() });
    // Comparing stops the preview: it clears the clone.
    h.state_mut().a_compare();
    let j = loop {
        let j = job();
        if matches!(j.op, AnimationOp::Compare { .. }) {
            break j;
        }
        answer(AnimationResult { id: j.id, ok: true, ..Default::default() });
    };
    let AnimationOp::Compare { sequence, times } = &j.op else { unreachable!() };
    assert_eq!(times.len(), 10);
    // Studio plays the sequence as it is.
    let samples: Vec<AnimationSample> = times.iter().map(|t| AnimationSample { time: *t, transforms: export::sample(sequence, *t).into_iter().map(|(k, x)| (k, x.into())).collect() }).collect();
    let good = AnimationResult { id: j.id, ok: true, message: String::new(), samples, length: sequence.length, looped: sequence.looped, priority: sequence.priority.clone(), markers: vec![] };
    answer(good);
    h.run_steps(2);
    let (_, c) = an(&h).compared.as_ref().expect("compared");
    assert!(c.ok(), "{:?}", c.problems);
    assert!(c.instants.len() == 10 && an(&h).jobs.is_empty());
    h.state_mut().a_install();
    let j = job();
    assert!(matches!(&j.op, AnimationOp::Install { sequence } if sequence.frames.len() >= 3));
    answer(AnimationResult { id: j.id, ok: false, message: "el rig no está en el lugar".into(), ..Default::default() });
    h.run_steps(2);
    assert!(h.state().toasts.last().unwrap().text.contains("el rig no está en el lugar"));
    // A rig from Studio arrives and becomes a clip.
    let parts = |n: &str, x: f32| serde_json::json!({"name": n, "size": {"x": 1.0, "y": 1.0, "z": 1.0}, "cframe": creativity_core::CFrame { x, ..Default::default() }, "color": creativity_core::Color3::rgb8(9, 9, 9)});
    let m = serde_json::json!({"name": "Codo", "part0": "Base", "part1": "Brazo", "c0": creativity_core::CFrame { x: 0.5, ..Default::default() }, "c1": creativity_core::CFrame { x: -0.5, ..Default::default() }});
    post("/v1/rig", &token, serde_json::json!({"model": "Robot", "parts": [parts("Base", 0.0), parts("Brazo", 1.0)], "joints": [m]}));
    h.run_steps(3);
    h.get_by_label("Importar").click();
    h.run_steps(3);
    assert_eq!(h.state().anims.len(), 2, "{:?}", h.state().toasts.last().map(|t| t.text.clone()));
    joint(&h, "Brazo");
}

/// «Renderizar» poses the rig at every frame and traces each one; with a
/// .png name the frames land as numbered pictures.
#[test]
fn an_animation_renders_frame_by_frame_as_a_job() {
    let (mut h, _d) = start();
    turn(&mut h, "LeftUpperArm", 0.0, 0.0);
    turn(&mut h, "LeftUpperArm", 4.0, 90.0);
    let length = clip(&h).length;
    {
        let fx = &mut h.state_mut().fx;
        fx.rsize = [24, 18];
        fx.samples = 1;
        fx.bounces = 0;
    }
    let m = h.state().movie().unwrap();
    assert_eq!(m.frames.len(), length.round() as usize + 1);
    assert_ne!(m.frames[0].doc.nodes, m.frames[4].doc.nodes, "the arm is posed differently");
    let dir = std::env::temp_dir().join(format!("creativity-anim-movie-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let job = h.state_mut().render_movie_to(dir.join("brazo.png")).unwrap();
    let state = h.state().jobs.wait(job, std::time::Duration::from_secs(120));
    assert!(matches!(state, Some(creativity_jobs::JobState::Done { .. })), "{state:?}");
    let pictures = std::fs::read_dir(&dir).unwrap().count();
    assert_eq!(pictures, m.frames.len());
    let _ = std::fs::remove_dir_all(dir);
}
