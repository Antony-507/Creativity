//! Video editor driven headlessly through the whole window.

use crate::app::{App, LeftTab};
use crate::ui_tests::{button, drag, window, Dir};
use crate::video::{After, Out, Vid};
use crate::vtime::{self, Geo};
use creativity_core::NodeId;
use creativity_jobs::JobState;
use creativity_timeline::ops::Edge;
use creativity_timeline::seq::{Cut, Prop, Sequence, What};
use creativity_timeline::{export, time, Item, Rate, Ticks};
use egui::{Event, Key, Modifiers, Pos2, Rect, Vec2};
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type H = Harness<'static, App>;
const R30: Rate = Rate::new(30, 1);
const SEC: Ticks = time::PER_SECOND;

fn vid(h: &H) -> &Vid {
    h.state().vd().expect("a video is shown")
}

fn seq(h: &H) -> Sequence {
    Sequence::read(&vid(h).s.doc).unwrap()
}

fn items(h: &H, w: What) -> Vec<Item> {
    let mut v: Vec<Item> = seq(h).items().map(|(_, i)| i.clone()).filter(|i| i.what == w).collect();
    v.sort_by_key(|i| i.start);
    v
}

fn root(h: &H) -> PathBuf {
    h.state().open.as_ref().unwrap().s.project.root.clone()
}

/// Run the window until something happens.
fn until(h: &mut H, what: &str, mut f: impl FnMut(&mut H) -> bool) {
    let from = Instant::now();
    while !f(h) {
        assert!(from.elapsed() < Duration::from_secs(60), "{what}: {:?}", h.state().log.iter().map(|l| &l.0).collect::<Vec<_>>());
        std::thread::sleep(Duration::from_millis(10));
        h.run_steps(1);
    }
    h.run_steps(2);
}

fn idle(h: &mut H) {
    until(h, "jobs finish", |h| h.state().job_kinds.is_empty());
}

fn at(h: &mut H, s: f64) {
    h.state_mut().v_seek(time::ticks(s));
    h.run_steps(2);
}

fn rect(h: &H, id: &NodeId) -> Rect {
    vtime::rect_of(&Geo::new(vid(h).time_area, vid(h)), &seq(h), id).expect("it is in the timeline")
}

fn click(h: &mut H, p: Pos2) {
    h.event(Event::PointerMoved(p));
    h.run_steps(1);
    button(h, p, true);
    button(h, p, false);
    h.run_steps(2);
}

fn press(h: &mut H, k: Key, m: Modifiers) {
    h.key_press_modifiers(m, k);
    h.run_steps(2);
}

fn undo(h: &mut H) {
    h.state_mut().undo();
    h.run_steps(2);
}

/// Two seconds that go from red to blue, with a tone.
fn clip(dir: &Path) -> PathBuf {
    let p = dir.join("clip.mp4");
    let v = "color=red:s=320x180:r=30:d=1[a];color=blue:s=320x180:r=30:d=1[b];[a][b]concat=n=2:v=1[v]";
    let o = std::process::Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-nostdin",
            "-loglevel",
            "error",
            "-y",
            "-filter_complex",
            v,
            "-f",
            "lavfi",
            "-i",
            "sine=440:r=48000:d=2",
            "-map",
            "[v]",
            "-map",
            "0:a",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-t",
            "2",
        ])
        .arg(&p)
        .output()
        .expect("ffmpeg");
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    p
}

/// A sequence with the clip at the start, as importing makes it.
fn start() -> (H, Dir, PathBuf) {
    let (mut h, d) = window();
    let src = root(&h).join("fuera");
    std::fs::create_dir_all(&src).unwrap();
    let file = clip(&src);
    h.state_mut().v_import(vec![file.clone()], After::Sequence);
    idle(&mut h);
    h.run_steps(2);
    (h, d, file)
}

/// Mean colour of the monitor once it has drawn what is at the playhead.
fn picture(h: &mut H) -> [u8; 3] {
    until(h, "the monitor draws", |h| {
        let v = vid(h);
        let (id, t) = (v.id().clone(), v.t);
        let p = h.state().vinputs.preview.as_ref();
        p.is_some_and(|p| !p.busy() && p.shown.as_ref().is_some_and(|s| s.0 .0 == id && s.0 .3 == t))
    });
    h.state().vinputs.preview.as_ref().unwrap().mean
}

#[test]
fn a_file_makes_a_sequence_like_itself_and_the_monitor_shows_it() {
    let (mut h, _d, _) = start();
    assert!(h.state().left_tab == LeftTab::Videos);
    let s = seq(&h);
    assert_eq!((s.width, s.height, s.rate, s.length()), (320, 180, R30, 2 * SEC));
    let (v, a) = (items(&h, What::Video), items(&h, What::Audio));
    assert_eq!((v.len(), a.len()), (1, 1));
    assert!(!v[0].link.is_empty() && v[0].link == a[0].link, "picture and sound go together");
    at(&mut h, 0.5);
    let red = picture(&mut h);
    at(&mut h, 1.5);
    let blue = picture(&mut h);
    assert!(red[0] > 200 && red[2] < 60 && blue[2] > 200 && blue[0] < 60, "{red:?} {blue:?}");
    // Its sound is drawn too.
    until(&mut h, "the wave is ready", |h| h.state().vinputs.waves.get(&a[0].hash).is_some());
    // From its panel, the file can be used again at the end.
    at(&mut h, 2.0);
    h.get_by_label_contains("Añadir clip").click();
    h.run_steps(2);
    idle(&mut h);
    assert_eq!(items(&h, What::Video).iter().map(|i| i.start).collect::<Vec<_>>(), [0, 2 * SEC]);
    undo(&mut h);
    assert_eq!(items(&h, What::Video).len(), 1, "adding is one step");
}

#[test]
fn the_timeline_moves_trims_fades_and_splits_with_one_undo_step_each() {
    let (mut h, _d, _) = start();
    let (v, a) = (items(&h, What::Video).remove(0), items(&h, What::Audio).remove(0));
    let g = Geo::new(vid(&h).time_area, vid(&h));
    let px = g.x(SEC) - g.x(0);
    let rev = vid(&h).s.doc.revision;
    // Dragged by its middle, with its sound.
    let c = rect(&h, &v.id).center();
    drag(&mut h, c, Vec2::new(px, 0.0));
    let moved = items(&h, What::Video).remove(0);
    assert_eq!(moved.start, R30.snap(moved.start), "on a frame");
    assert!((time::seconds(moved.start) - 1.0).abs() < 0.07, "{}", time::seconds(moved.start));
    assert_eq!(items(&h, What::Audio)[0].start, moved.start);
    undo(&mut h);
    assert_eq!((items(&h, What::Video)[0].start, vid(&h).s.doc.revision > rev), (0, true));
    // The end is pulled in, and sticks to the playhead.
    at(&mut h, 1.0);
    let r = rect(&h, &v.id);
    drag(&mut h, Pos2::new(r.right() - 2.0, r.center().y), Vec2::new(-px + 5.0, 0.0));
    assert_eq!(items(&h, What::Video)[0].duration, SEC, "to the playhead exactly");
    assert_eq!(items(&h, What::Audio)[0].duration, SEC);
    undo(&mut h);
    assert_eq!(items(&h, What::Video)[0].duration, 2 * SEC);
    // A fade from its handle.
    let r = rect(&h, &a.id);
    click(&mut h, r.center());
    drag(&mut h, vtime::fade_at(&g, r, &a, Edge::Start), Vec2::new(px / 2.0, 0.0));
    let f = items(&h, What::Audio)[0].fade_in;
    assert!((time::seconds(f) - 0.5).abs() < 0.1, "{}", time::seconds(f));
    undo(&mut h);
    assert_eq!(items(&h, What::Audio)[0].fade_in, 0);
    // Split at the playhead, and the rest deleted without its gap.
    press(&mut h, Key::Escape, Modifiers::NONE);
    press(&mut h, Key::S, Modifiers::NONE);
    let parts = items(&h, What::Video);
    assert_eq!(parts.iter().map(|i| (i.start, i.duration)).collect::<Vec<_>>(), [(0, SEC), (SEC, SEC)]);
    let c = rect(&h, &parts[0].id).center();
    click(&mut h, c);
    press(&mut h, Key::Delete, Modifiers::SHIFT);
    let left = items(&h, What::Video);
    assert_eq!((left.len(), left[0].start, left[0].offset), (1, 0, SEC));
    assert_eq!(items(&h, What::Audio).len(), 1, "its sound went with it");
    undo(&mut h);
    undo(&mut h);
    let back = items(&h, What::Video);
    assert_eq!((back.len(), back[0].duration, back[0].offset), (1, 2 * SEC, 0));
}

fn drag_with(h: &mut H, m: Modifiers, from: Pos2, by: Vec2) {
    h.event(Event::ModifiersChanged(m));
    drag(h, from, by);
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(1);
}

/// Alt+Mayús slips an item or rolls a cut, with its sound; the menu does it
/// frame by frame.
#[test]
fn slip_and_roll_keep_the_cut_or_the_place() {
    let (mut h, _d, _) = start();
    at(&mut h, 1.0);
    press(&mut h, Key::S, Modifiers::NONE);
    let parts = items(&h, What::Video);
    let g = Geo::new(vid(&h).time_area, vid(&h));
    let px = g.x(SEC) - g.x(0);
    let alt_shift = Modifiers { alt: true, shift: true, ..Modifiers::NONE };
    // Dragged right, the second part shows earlier material, in place.
    let c = rect(&h, &parts[1].id).center();
    drag_with(&mut h, alt_shift, c, Vec2::new(px * 0.3, 0.0));
    let slipped = items(&h, What::Video)[1].clone();
    assert_eq!(slipped.start, SEC, "it does not move");
    assert!((time::seconds(slipped.offset) - 0.7).abs() < 0.07, "{}", time::seconds(slipped.offset));
    assert_eq!(items(&h, What::Audio)[1].offset, slipped.offset, "its sound slips with it");
    undo(&mut h);
    assert_eq!(items(&h, What::Video)[1].offset, SEC);
    // Its cut, pulled left: one shrinks as much as the other grows.
    let r = rect(&h, &parts[0].id);
    drag_with(&mut h, alt_shift, Pos2::new(r.right() - 2.0, r.center().y), Vec2::new(-px * 0.3, 0.0));
    let v = items(&h, What::Video);
    assert_eq!(v[0].end(), v[1].start);
    assert!((time::seconds(v[1].start) - 0.7).abs() < 0.07, "{}", time::seconds(v[1].start));
    assert_eq!((v[1].offset, v[1].end()), (v[1].start, 2 * SEC), "the picture stays where it was");
    assert_eq!(items(&h, What::Audio)[1].start, v[1].start);
    undo(&mut h);
    // One frame from the menu's fine adjustment.
    let c = rect(&h, &parts[1].id).center();
    click(&mut h, c);
    h.state_mut().v_fine(vtime::Fine::Slip, -1);
    h.run_steps(2);
    assert_eq!(items(&h, What::Video)[1].offset, SEC - R30.at(1));
    assert!(vid(&h).s.doc.nodes.contains_key(&parts[1].id));
}

#[test]
fn escape_and_refused_drags_change_nothing() {
    let (mut h, _d, _) = start();
    let v = items(&h, What::Video).remove(0);
    let rev = vid(&h).s.doc.revision;
    let c = rect(&h, &v.id).center();
    h.event(Event::PointerMoved(c));
    h.run_steps(2);
    button(&mut h, c, true);
    h.event(Event::PointerMoved(c + Vec2::new(120.0, 0.0)));
    h.run_steps(2);
    assert!(vid(&h).ghost.is_some(), "the change is shown while it is dragged");
    assert_eq!(vid(&h).s.doc.revision, rev, "and not made yet");
    press(&mut h, Key::Escape, Modifiers::NONE);
    button(&mut h, c + Vec2::new(120.0, 0.0), false);
    h.run_steps(2);
    assert_eq!((vid(&h).s.doc.revision, items(&h, What::Video)[0].start), (rev, 0));
    // Beyond the sound that the file has.
    let r = rect(&h, &v.id);
    drag(&mut h, Pos2::new(r.right() - 2.0, r.center().y), Vec2::new(200.0, 0.0));
    assert_eq!(items(&h, What::Video)[0].duration, 2 * SEC);
    // A locked lane stays as it is.
    let lane = seq(&h).item(&v.id).unwrap().0.name.clone();
    h.get_by_label(&format!("Bloquear {lane}")).click();
    h.run_steps(2);
    drag(&mut h, c, Vec2::new(90.0, 0.0));
    assert_eq!(items(&h, What::Video)[0].start, 0);
}

#[test]
fn playing_follows_the_clock_and_stops_at_the_end() {
    let (mut h, _d, _) = start();
    at(&mut h, 0.0);
    press(&mut h, Key::Space, Modifiers::NONE);
    assert!(vid(&h).playing);
    until(&mut h, "it starts", |h| h.state().vinputs.player.as_ref().is_some_and(|p| p.1.at().is_some()));
    // In ten instants, the playhead is where the clock says, on a frame.
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(60));
        let before = h.state().vinputs.player.as_ref().unwrap().1.at().unwrap();
        h.run_steps(1);
        let (t, after) = (vid(&h).t, h.state().vinputs.player.as_ref().unwrap().1.at().unwrap());
        assert!(t >= R30.at(R30.frame(before)) && t <= after, "{t} between {before} and {after}");
        assert_eq!(t, R30.snap(t));
    }
    // Editing while it plays does not stop it.
    h.state_mut().v_marker();
    h.run_steps(2);
    assert!(vid(&h).playing);
    until(&mut h, "it ends", |h| !vid(h).playing);
    assert_eq!(vid(&h).t, R30.at(59), "on the last frame");
    // Again from the start, and leaving the video stops it.
    press(&mut h, Key::Space, Modifiers::NONE);
    assert!(vid(&h).playing && vid(&h).t < SEC);
    let id = vid(&h).id().clone();
    h.state_mut().show_graphic(None);
    h.run_steps(2);
    let v = h.state().videos.iter().find(|v| v.id() == &id).unwrap();
    assert!(!v.playing && h.state().vinputs.player.is_none());
}

#[test]
fn titles_keys_transitions_and_color_are_edited_and_drawn() {
    let (mut h, _d, _) = start();
    at(&mut h, 0.0);
    h.state_mut().v_title();
    h.run_steps(2);
    let t = items(&h, What::Text).remove(0);
    assert_eq!(vid(&h).sel, std::slice::from_ref(&t.id));
    // Moved in the monitor.
    let view = vid(&h).view_area;
    let was = t.value(Prop::Position, 0);
    drag(&mut h, view.center(), Vec2::new(0.0, view.height() * 0.25));
    let now = items(&h, What::Text)[0].value(Prop::Position, 0);
    assert!((now[1] - was[1] - 0.25).abs() < 0.03 && (now[0] - was[0]).abs() < 0.01, "{was:?} {now:?}");
    // Two keys of opacity from its properties.
    h.get_by_label("Clave de Opacidad").click();
    h.run_steps(2);
    at(&mut h, 1.0);
    h.state_mut().v_edit(|d, _| creativity_timeline::ops::set_value(d, &t.id, Prop::Opacity, SEC, [0.0; 2]));
    h.run_steps(2);
    let i = items(&h, What::Text).remove(0);
    assert_eq!(i.keys[&Prop::Opacity].len(), 2);
    assert!((i.value(Prop::Opacity, SEC / 2)[0] - 0.5).abs() < 0.02);
    // Its keys can be taken in the timeline.
    let r = rect(&h, &i.id);
    let g = Geo::new(vid(&h).time_area, vid(&h));
    let px = g.x(SEC) - g.x(0);
    drag(&mut h, vtime::key_at(&g, r, SEC), Vec2::new(px / 2.0, 0.0));
    let k = items(&h, What::Text)[0].keys[&Prop::Opacity].iter().map(|k| k.time).max().unwrap();
    assert!((time::seconds(k) - 1.5).abs() < 0.05, "{}", time::seconds(k));
    // A transition of the video, drawn: half black a quarter of the way.
    let v = items(&h, What::Video).remove(0);
    h.state_mut().vd_mut().unwrap().sel = vec![v.id.clone()];
    h.state_mut().v_edit(|d, _| creativity_timeline::ops::transition(d, &v.id, Edge::Start, "FadeBlack", SEC));
    h.state_mut().v_exec(creativity_timeline::ops::set(&t.id, "Enabled", creativity_core::Value::Bool(false)));
    at(&mut h, 0.5);
    assert_eq!(items(&h, What::Video)[0].tin.0, Cut::FadeBlack);
    let half = picture(&mut h);
    at(&mut h, 0.96);
    let full = picture(&mut h);
    assert!(half[0] + 60 < full[0] && full[0] > 190, "{half:?} {full:?}");
    // Without colour, through the same row as any other property.
    h.state_mut().v_exec(creativity_timeline::ops::set(&v.id, "Saturation", creativity_core::Value::Number(-100.0)));
    h.run_steps(2);
    let gray = picture(&mut h);
    assert!(gray[0].abs_diff(gray[2]) < 12, "{gray:?}");
}

#[test]
fn markers_and_rates_keep_their_time() {
    let (mut h, _d, _) = start();
    at(&mut h, 0.7);
    (h.state_mut().vinputs.marker, h.state_mut().vinputs.game) = ("Golpe".into(), true);
    press(&mut h, Key::M, Modifiers::NONE);
    let m = seq(&h).markers[0].clone();
    assert_eq!((m.name.as_str(), m.game, m.time), ("Golpe", true, time::ticks(0.7)));
    // In the timeline, it can be dragged.
    let g = Geo::new(vid(&h).time_area, vid(&h));
    let px = g.x(SEC) - g.x(0);
    drag(&mut h, Pos2::new(g.x(m.time), g.marker_y()), Vec2::new(px * 0.5, 0.0));
    let t = seq(&h).markers[0].time;
    assert!((time::seconds(t) - 1.2).abs() < 0.05);
    undo(&mut h);
    h.state_mut().v_rate(Rate::new(24, 1));
    h.run_steps(2);
    assert_eq!((seq(&h).rate, seq(&h).markers[0].time), (Rate::new(24, 1), time::ticks(0.7)), "the marker stays in its time");
}

#[test]
fn exports_run_apart_show_progress_and_can_be_cancelled() {
    let (mut h, _d, _) = start();
    // A minute and a half: time enough to cancel it.
    h.state_mut().v_title();
    let t = items(&h, What::Text).remove(0);
    h.state_mut().v_edit(|d, _| creativity_timeline::ops::trim(d, &t.id, Edge::End, 90 * SEC, false));
    h.run_steps(2);
    let p = &export::PRESETS[0];
    let out = || std::fs::read_dir(root(&h).join("exports")).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>()).unwrap_or_default();
    assert!(out().is_empty());
    h.state_mut().v_export(Out::File(p));
    let id = h.state().job_kinds[0].0;
    until(&mut h, "it makes progress", |h| matches!(h.state().jobs.get(id).map(|j| j.state), Some(JobState::Running { progress, .. }) if progress > 0.02));
    // The window goes on meanwhile, and the sequence can be edited.
    let mut slow = Duration::ZERO;
    for k in 0..10 {
        let from = Instant::now();
        h.state_mut().v_seek(k * SEC);
        h.run_steps(1);
        slow = slow.max(from.elapsed());
    }
    assert!(slow < Duration::from_millis(1500), "a frame took {slow:?}");
    h.state_mut().v_marker();
    h.run_steps(2);
    h.get_all_by_label("Cancelar").next().unwrap().click();
    h.run_steps(2);
    idle(&mut h);
    assert!(matches!(h.state().jobs.get(id).map(|j| j.state), Some(JobState::Cancelled)));
    let left = || std::fs::read_dir(root(&h).join("exports")).map(|d| d.flatten().count()).unwrap_or(0);
    assert_eq!(left(), 0, "nothing half done");
    // Short, it ends, and says where it is.
    h.state_mut().v_edit(|d, _| creativity_timeline::ops::delete(d, std::slice::from_ref(&t.id), false));
    h.run_steps(2);
    h.state_mut().v_export(Out::File(p));
    idle(&mut h);
    assert!(h.state().log.iter().any(|l| l.0.starts_with("Listo: ") && l.0.contains(".mp4")), "{:?}", h.state().log);
    for o in [Out::Otio, Out::VideoFrame, Out::Flipbook(h.state().vinputs.flip), Out::Proxies] {
        h.state_mut().v_export(o);
        idle(&mut h);
    }
    let bad: Vec<_> = h.state().log.iter().filter(|l| l.0.starts_with("No se pudo exportar")).collect();
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
fn videos_are_saved_recovered_renamed_and_removed_with_the_project() {
    let (mut h, _d, _) = start();
    let id = vid(&h).id().clone();
    h.state_mut().v_marker();
    assert!(h.state().dirty());
    h.state_mut().save();
    h.run_steps(2);
    assert!(!h.state().dirty());
    h.state_mut().v_title();
    // As after a crash.
    let dir = root(&h);
    let (mut h2, _d2) = window();
    drop(h);
    h2.state_mut().open_project(&dir);
    h2.run_steps(4);
    assert!(h2.state().videos[0].recovery.is_some());
    h2.state_mut().resolve_recovery(true);
    h2.state_mut().show_graphic(Some(id.clone()));
    h2.run_steps(4);
    assert_eq!((items(&h2, What::Text).len(), seq(&h2).markers.len()), (1, 1));
    h2.state_mut().rename_graphic(&id, "Tráiler");
    assert_eq!(vid(&h2).s.doc.name, "Tráiler");
    h2.state_mut().remove_graphic(&id);
    h2.run_steps(4);
    assert!(h2.state().videos.is_empty() && h2.state().vd().is_none());
}

#[test]
fn every_panel_renders_with_a_video_open() {
    let (mut h, _d, _) = start();
    h.state_mut().v_title();
    h.state_mut().v_marker();
    h.state_mut().v_edit(|d, _| {
        let s = Sequence::read(d)?;
        let i = s.items().find(|(_, i)| i.what == What::Text).unwrap().1;
        creativity_timeline::ops::set_key(d, &i.id, Prop::Scale, i.start, [1.0; 2]).map(|r| r.1)
    });
    h.run_steps(2);
    let all: Vec<NodeId> = vid(&h).s.doc.nodes.keys().cloned().collect();
    for id in all {
        h.state_mut().vd_mut().unwrap().sel = vec![id];
        h.run_steps(2);
    }
    for tab in [LeftTab::Toolbox, LeftTab::Library, LeftTab::Design, LeftTab::Graphics, LeftTab::Scenes, LeftTab::Anims, LeftTab::Videos, LeftTab::Studio] {
        h.state_mut().left_tab = tab;
        h.run_steps(2);
    }
    h.get_by_label_contains("Marcador Marcador").click();
    h.run_steps(2);
    assert!(h.state().toasts.iter().all(|t| !t.error), "nothing failed");
}
