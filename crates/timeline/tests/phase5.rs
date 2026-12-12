//! Gate of phase 5 (plan §16): a test piece exported with correct sync and
//! cancellation. Everything runs the real FFmpeg and reads back the real file.

use creativity_commands::Command;
use creativity_core::{NodeId, ProjectId, Value};
use creativity_document::{Document, Node, Project};
use creativity_jobs::{JobState, Jobs};
use creativity_timeline::audio::{self, Mixer};
use creativity_timeline::export::{self, preset};
use creativity_timeline::ops::{self, Edge, New};
use creativity_timeline::seq::{self, Sequence};
use creativity_timeline::time::{self, Rate, PER_SECOND};
use creativity_timeline::{deliver, flow, media, otio, Prop, Stage, What};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const R30: Rate = Rate::new(30, 1);

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn dir() -> Dir {
    let d = std::env::temp_dir().join(format!("crt-video-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&d).unwrap();
    Dir(d)
}

fn project(d: &Dir) -> Project {
    Project::create(&d.0.join("p"), "Vídeo").unwrap()
}

/// FFmpeg as the tests use it: to make fixtures and to read results back.
fn ff(args: &[&str]) -> Vec<u8> {
    let o = std::process::Command::new("ffmpeg").args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y"]).args(args).output().expect("ffmpeg");
    assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
    o.stdout
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

/// Mean brightness of each frame of a file, and how many there are.
fn luma(p: &Path) -> Vec<u8> {
    ff(&["-i", s(p), "-vf", "scale=1:1:flags=area,format=gray", "-f", "rawvideo", "-"])
}

fn mono(p: &Path) -> Vec<f32> {
    ff(&["-i", s(p), "-map", "0:a:0", "-ac", "1", "-ar", "48000", "-f", "s16le", "-"]).as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect()
}

/// Seconds where a sound starts after silence.
fn onsets(x: &[f32]) -> Vec<f64> {
    let (mut out, mut quiet) = (Vec::new(), 48_000);
    for (i, v) in x.iter().enumerate() {
        if v.abs() > 0.12 {
            if quiet > 4800 {
                out.push(i as f64 / 48_000.0);
            }
            quiet = 0;
        } else {
            quiet += 1;
        }
    }
    out
}

/// A video that flashes white and beeps on every second.
fn clapper(p: &Path, rate: &str, seconds: u32, more: &[&str]) {
    let v = format!("color=black:s=320x180:r={rate}:d={seconds},drawbox=c=white:t=fill:enable='lt(mod(t+0.0005\\,1)\\,0.12)'");
    let a = format!("aevalsrc='0.6*sin(2*PI*1000*t)*lt(mod(t\\,1)\\,0.1)':s=48000:d={seconds}");
    let mut args = vec!["-f", "lavfi", "-i", &v, "-f", "lavfi", "-i", &a];
    args.extend(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"]);
    args.extend(more);
    args.push(s(p));
    ff(&args);
}

fn run(d: &mut Document, c: Command) {
    seq::accept(d, &c).unwrap_or_else(|e| panic!("{e}: {c:?}"));
    let before = d.clone();
    let back = c.apply(d).unwrap();
    let mut undone = d.clone();
    back.apply(&mut undone).unwrap();
    assert_eq!(undone.nodes, before.nodes, "undo is exact");
    d.check_integrity().unwrap();
}

fn doc(p: &Project, w: u32, h: u32, r: Rate) -> Document {
    seq::new(ProjectId::from_raw(p.manifest.project_id.as_str()), "Pieza", w, h, r)
}

fn bring(p: &Project, src: &Path) -> media::Media {
    media::bring(p, src, &mut || Ok(())).unwrap()
}

fn put(p: &Project, d: &mut Document, src: &Path, at: f64) -> Vec<NodeId> {
    let m = bring(p, src);
    let r = Sequence::read(d).unwrap().rate;
    let (ids, c) = ops::add(d, &flow::parts(&m, r), None, time::ticks(at), false).unwrap();
    run(d, c);
    ids
}

fn item(d: &Document, id: &NodeId) -> creativity_timeline::Item {
    Sequence::read(d).unwrap().item(id).unwrap().1.clone()
}

fn go(_: f32, _: &str) -> Result<(), String> {
    Ok(())
}

fn rising(v: &[u8]) -> Vec<usize> {
    (0..v.len()).filter(|i| v[*i] > 128 && (*i == 0 || v[i - 1] <= 128)).collect()
}

/// Every flash has its beep in the exported file.
fn in_sync(file: &Path, fps: f64, want: &[f64]) {
    let flashes: Vec<f64> = rising(&luma(file)).into_iter().map(|f| f as f64 / fps).collect();
    let beeps = onsets(&mono(file));
    assert_eq!((flashes.len(), beeps.len()), (want.len(), want.len()), "{flashes:?} {beeps:?}");
    for ((f, b), w) in flashes.iter().zip(&beeps).zip(want) {
        assert!((f - w).abs() <= 1.01 / fps && (b - w).abs() < 0.012, "flash {f} beep {b} want {w}");
    }
}

#[test]
fn thirty_seconds_of_images_text_and_sound_export_in_sync() {
    let dir = dir();
    let p = project(&dir);
    let mut d = doc(&p, 320, 180, R30);
    // Ten images of three seconds, black and white in turn, a title on each.
    for k in 0..10u32 {
        let f = dir.0.join(format!("i{k}.png"));
        image::RgbaImage::from_pixel(32, 18, if k % 2 == 1 { image::Rgba([255; 4]) } else { image::Rgba([0, 0, 0, 255]) }).save(&f).unwrap();
        let m = bring(&p, &f);
        let mut parts = flow::parts(&m, R30);
        parts[0].duration = 3 * PER_SECOND;
        let lane = Sequence::read(&d).unwrap().lanes[0].id.clone();
        let (_, c) = ops::add(&d, &parts, Some(&lane), k as i64 * 3 * PER_SECOND, false).unwrap();
        run(&mut d, c);
        let (_, c) = ops::add(&d, &[New::text(&format!("Parte {k}"), 1.0)], None, (k as i64 * 3 + 1) * PER_SECOND, false).unwrap();
        run(&mut d, c);
    }
    // A beep where each white image starts.
    let wav = dir.0.join("s.wav");
    ff(&["-f", "lavfi", "-i", "aevalsrc='0.6*sin(2*PI*800*t)*lt(mod(t+3\\,6)\\,0.1)':s=44100:d=30", s(&wav)]);
    let music = put(&p, &mut d, &wav, 0.0);
    let sq = Sequence::read(&d).unwrap();
    assert_eq!((sq.length(), sq.frames(), sq.samples()), (30 * PER_SECOND, 900, 1_440_000));
    let stage = Stage::open(&p);
    let done = export::run(&stage, &d, preset("mp4").unwrap(), &mut go).unwrap();
    assert_eq!((done.frames, done.width, done.height, done.warnings.len()), (900, 320, 180, 0));
    assert_eq!(luma(&done.path).len(), 900, "not one frame more or less");
    // AAC pads its last packet; the rest is exactly as long.
    let n = mono(&done.path).len() as i64;
    assert!((n - 1_440_000).abs() <= 2048, "{n}");
    in_sync(&done.path, 30.0, &[3.0, 9.0, 15.0, 21.0, 27.0]);
    // The title is drawn and only while it lasts.
    let at = |t: f64| stage.frame(&sq, &d, time::ticks(t), 320, 1).unwrap().pixels().filter(|p| p.0[0] > 100).count();
    assert!(at(0.5) == 0 && at(1.5) > 200 && at(2.0) == 0, "{} {} {}", at(0.5), at(1.5), at(2.0));
    // Nothing temporary is left.
    let left: Vec<_> = std::fs::read_dir(p.root.join("exports")).unwrap().map(|f| f.unwrap().file_name()).collect();
    assert_eq!(left, ["Pieza.mp4"]);

    // Changing how long one lasts moves everything after it, sound included.
    let first = Sequence::read(&d).unwrap().lanes[0].items[0].id.clone();
    let c = ops::split(&d, &music, 3 * PER_SECOND).unwrap();
    run(&mut d, c);
    let c = ops::trim(&d, &first, Edge::End, 2 * PER_SECOND, true);
    assert!(c.unwrap_err().contains("chocaría"), "the first three seconds of sound are in the way");
    let start = Sequence::read(&d).unwrap().lanes.iter().find(|l| l.audio).unwrap().items[0].id.clone();
    let c = ops::trim(&d, &start, Edge::End, 2 * PER_SECOND, false).unwrap();
    run(&mut d, c);
    let title = Sequence::read(&d).unwrap().items().find(|(_, i)| i.name == "Parte 0").unwrap().1.id.clone();
    let c = ops::trim(&d, &title, Edge::End, time::ticks(1.5), false).unwrap();
    run(&mut d, c);
    let c = ops::trim(&d, &first, Edge::End, 2 * PER_SECOND, true).unwrap();
    run(&mut d, c);
    let done = export::run(&stage, &d, preset("mp4").unwrap(), &mut go).unwrap();
    assert_eq!(done.frames, 870);
    in_sync(&done.path, 30.0, &[2.0, 8.0, 14.0, 20.0, 26.0]);
}

#[test]
fn videos_of_any_rate_stay_in_sync_without_drift() {
    let dir = dir();
    let p = project(&dir);
    let cases = [("24", "24fps.mp4", 12u32), ("30000/1001", "ntsc.mp4", 12), ("60", "60fps.mp4", 12), ("25", "25.mkv", 12)];
    for (rate, name, secs) in cases {
        let f = dir.0.join(name);
        clapper(&f, rate, secs, &[]);
        let m = bring(&p, &f);
        assert!(!m.info.variable, "{name}: {:?}", m.info);
        assert!((m.info.rate.unwrap().fps() - Rate::parse(rate).unwrap().fps()).abs() < 1e-9, "{name}: {:?}", m.info);
        let mut d = doc(&p, 320, 180, R30);
        d.name = name.into();
        let ids = put(&p, &mut d, &f, 1.0);
        assert_eq!(ids.len(), 2, "picture and sound");
        let stage = Stage::open(&p);
        let done = export::run(&stage, &d, preset("mp4").unwrap(), &mut go).unwrap();
        let want: Vec<f64> = (1..=secs).map(f64::from).collect();
        in_sync(&done.path, 30.0, &want[..done.seconds as usize - 1]);
    }
    // Frames that last different times: ten seconds at 30, then every other one.
    let (a, b) = (dir.0.join("a.mp4"), dir.0.join("vfr.mp4"));
    clapper(&a, "30", 20, &[]);
    ff(&["-i", s(&a), "-vf", "select='lt(n,300)+not(mod(n\\,3))'", "-fps_mode", "vfr", "-c:v", "libx264", "-c:a", "copy", s(&b)]);
    let m = bring(&p, &b);
    assert!(m.info.variable, "{:?}", m.info);
    let mut d = doc(&p, 320, 180, R30);
    d.name = "vfr".into();
    put(&p, &mut d, &b, 0.0);
    let done = export::run(&Stage::open(&p), &d, preset("mp4").unwrap(), &mut go).unwrap();
    let flashes = rising(&luma(&done.path));
    let beeps = onsets(&mono(&done.path));
    assert!(flashes.len() >= 19 && beeps.len() >= 19, "{flashes:?} {beeps:?}");
    for (f, b) in flashes.iter().zip(&beeps) {
        assert!((*f as f64 / 30.0 - b).abs() < 0.11, "a frame may last a tenth there: {f} {b}");
    }
    let last = (flashes[flashes.len() - 1] as f64 / 30.0 - beeps[flashes.len() - 1]).abs();
    assert!(last < 0.11, "no drift at the end");
}

#[test]
fn cuts_trims_and_speed_show_the_right_frame_of_the_source() {
    let dir = dir();
    let p = project(&dir);
    // Every frame has its own gray: 0, 2, 4… for a hundred frames.
    let f = dir.0.join("ramp.mp4");
    ff(&["-f", "lavfi", "-i", "color=black:s=64x64:r=25:d=4,geq=lum='16+N*2':cb=128:cr=128", "-c:v", "libx264", "-qp", "0", "-pix_fmt", "yuv420p", s(&f)]);
    let mut d = doc(&p, 64, 64, Rate::new(25, 1));
    let id = put(&p, &mut d, &f, 0.0).remove(0);
    let stage = Stage::open(&p);
    let shown = |d: &Document, frame: i64| -> i64 {
        let sq = Sequence::read(d).unwrap();
        let i = stage.frame(&sq, d, sq.rate.at(frame), 64, 1).unwrap();
        // Back to the luma it was made with.
        ((i.get_pixel(32, 32).0[0] as f64 * 219.0 / 255.0) / 2.0).round() as i64
    };
    // Any order, forwards and backwards.
    for f in [0, 1, 2, 50, 51, 10, 99, 3, 98, 0] {
        assert_eq!(shown(&d, f), f, "frame {f}");
    }
    // Cut at 40 and take the first part out: what follows does not move.
    let r = Rate::new(25, 1);
    let c = ops::split(&d, &[], r.at(40)).unwrap();
    run(&mut d, c);
    assert_eq!((39..42).map(|f| shown(&d, f)).collect::<Vec<_>>(), [39, 40, 41], "a cut changes nothing");
    // Slip, roll and slide, on a copy: what the edit keeps still shows the
    // same frame of the source.
    {
        let mut e = d.clone();
        let right = Sequence::read(&e).unwrap().lanes[0].items[1].id.clone();
        let c = ops::slip(&e, &right, -r.at(5)).unwrap();
        run(&mut e, c);
        assert_eq!((item(&e, &right).start, shown(&e, 40), shown(&e, 99)), (r.at(40), 35, 94), "slipped five frames back");
        let c = ops::slip(&e, &right, r.at(999)).unwrap();
        run(&mut e, c);
        assert_eq!(shown(&e, 40), 40, "only as far as the file goes");
        assert!(ops::slip(&e, &right, r.at(1)).unwrap_err().contains("no queda más original"));
        let c = ops::roll(&e, &id, r.at(5)).unwrap();
        run(&mut e, c);
        assert_eq!((item(&e, &id).end(), item(&e, &right).start), (r.at(45), r.at(45)));
        assert_eq!((40..47).map(|f| shown(&e, f)).collect::<Vec<_>>(), [40, 41, 42, 43, 44, 45, 46], "the cut moved, the picture did not");
        // Three in a row: the middle one slides, the others make room.
        let c = ops::split(&e, &[], r.at(70)).unwrap();
        run(&mut e, c);
        let length = Sequence::read(&e).unwrap().length();
        let c = ops::slide(&e, &right, r.at(5)).unwrap();
        run(&mut e, c);
        assert_eq!(item(&e, &right).start, r.at(50));
        assert_eq!([shown(&e, 49), shown(&e, 50), shown(&e, 74), shown(&e, 75)], [49, 45, 69, 75], "slid with its frames");
        assert_eq!(Sequence::read(&e).unwrap().length(), length, "the lane keeps its length");
    }
    let c = ops::trim(&d, &id, Edge::Start, r.at(10), true).unwrap();
    run(&mut d, c);
    assert_eq!([shown(&d, 0), shown(&d, 29), shown(&d, 30)], [10, 39, 40]);
    let right = Sequence::read(&d).unwrap().lanes[0].items[1].id.clone();
    // Twice as fast, half as long, and it can be undone exactly.
    let c = ops::set_speed(&d, &right, 2.0, true).unwrap();
    run(&mut d, c);
    assert_eq!((item(&d, &right).duration, shown(&d, 30), shown(&d, 31), shown(&d, 59)), (r.at(30), 40, 42, 98));
    let c = ops::set_speed(&d, &right, 0.5, true).unwrap();
    run(&mut d, c);
    assert_eq!((item(&d, &right).duration, shown(&d, 31), shown(&d, 32)), (r.at(120), 40, 41));
    // It cannot be stretched past the file.
    assert!(ops::trim(&d, &right, Edge::End, r.at(999), true).unwrap_err().contains("no queda original"));
    let c = ops::set_speed(&d, &right, 1.0, true).unwrap();
    run(&mut d, c);
    let c = ops::delete(&d, &[id], true).unwrap();
    run(&mut d, c);
    assert_eq!([shown(&d, 0), shown(&d, 59)], [40, 99]);
    // Another rate of the sequence shows the same times.
    let before = Sequence::read(&d).unwrap().length();
    let (off, c) = ops::set_rate(&d, Rate::new(50, 1)).unwrap();
    run(&mut d, c);
    assert_eq!((off, Sequence::read(&d).unwrap().length()), (0, before));
    assert_eq!([shown(&d, 0), shown(&d, 1), shown(&d, 2), shown(&d, 3)], [40, 40, 41, 41]);
    // The light copy shows the same frames.
    let m = bring(&p, &f);
    media::proxy(&p, &m, || Ok(())).unwrap();
    let mut light = Stage::open(&p);
    light.proxies = true;
    let sq = Sequence::read(&d).unwrap();
    for f in [0, 37, 100] {
        let a = light.frame(&sq, &d, sq.rate.at(f), 64, 1).unwrap().get_pixel(32, 32).0[0] as i32;
        let b = stage.frame(&sq, &d, sq.rate.at(f), 64, 1).unwrap().get_pixel(32, 32).0[0] as i32;
        assert!((a - b).abs() <= 4, "{f}: {a} {b}");
    }
}

#[test]
fn a_frame_rate_change_moves_no_marker_and_retiming_moves_the_ones_that_follow() {
    let dir = dir();
    let p = project(&dir);
    let f = dir.0.join("c.mp4");
    clapper(&f, "30", 10, &[]);
    let mut d = doc(&p, 320, 180, R30);
    let ids = put(&p, &mut d, &f, 2.0);
    let hit = time::ticks(5.0 + 1.0 / 30.0);
    let (m, c) = ops::add_marker(&d, hit, "Golpe", true, "fuerte", Some(&ids[0])).unwrap();
    run(&mut d, c);
    let (free, c) = ops::add_marker(&d, time::ticks(13.1), "Final", true, "", None).unwrap();
    run(&mut d, c);
    let at = |d: &Document, m: &NodeId| Sequence::read(d).unwrap().markers.iter().find(|x| &x.id == m).unwrap().time;
    let (off, c) = ops::set_rate(&d, Rate::new(24, 1)).unwrap();
    run(&mut d, c);
    assert_eq!((at(&d, &m), off), (hit, 2), "both are told to be between frames");
    let c = ops::snap_all(&d);
    assert!(c.is_err(), "cuts are on whole frames, and markers of the game never move");
    let (_, c) = ops::set_rate(&d, R30).unwrap();
    run(&mut d, c);
    // Twice as fast: the hit is half as far from the start, and the rest follows.
    let end = item(&d, &ids[0]).end();
    let c = ops::set_speed(&d, &ids[0], 2.0, true).unwrap();
    run(&mut d, c);
    assert_eq!(at(&d, &m), 2 * PER_SECOND + (hit - 2 * PER_SECOND) / 2);
    assert_eq!(at(&d, &free), time::ticks(13.1) - (end - item(&d, &ids[0]).end()));
    assert_eq!(item(&d, &ids[0]).end(), item(&d, &ids[1]).end(), "picture and sound together");
    // It goes wherever its item goes.
    let was = at(&d, &m);
    let c = ops::shift(&d, &ids[..1], PER_SECOND, 0).unwrap();
    run(&mut d, c);
    assert_eq!((at(&d, &m), item(&d, &ids[1]).start), (was + PER_SECOND, 3 * PER_SECOND));
}

#[test]
fn cancelling_leaves_nothing_and_keeps_what_was_there() {
    let dir = dir();
    let p = project(&dir);
    let f = dir.0.join("c.mp4");
    clapper(&f, "30", 20, &[]);
    let mut d = doc(&p, 640, 360, R30);
    put(&p, &mut d, &f, 0.0);
    let out = p.root.join("exports").join("Pieza.mp4");
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    std::fs::write(&out, b"antes").unwrap();
    let jobs = Jobs::new(1);
    let spawn = |d: Document, p: Project| {
        jobs.spawn("Exportar", move |ctx| {
            let stage = Stage::open(&p);
            export::run(&stage, &d, preset("mp4").unwrap(), &mut |f, m| ctx.progress(f, m)).map(|x| x.path.display().to_string())
        })
    };
    let id = spawn(d.clone(), p.clone());
    let queued = spawn(d.clone(), p.clone());
    // In the middle of it, not before it starts.
    for _ in 0..3000 {
        if matches!(jobs.get(id).unwrap().state, JobState::Running { progress, .. } if progress > 0.1) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(matches!(jobs.get(id).unwrap().state, JobState::Running { progress, .. } if progress > 0.1 && progress < 1.0), "{:?}", jobs.get(id));
    jobs.cancel(queued);
    jobs.cancel(id);
    assert_eq!(jobs.wait(id, Duration::from_secs(20)), Some(JobState::Cancelled));
    assert_eq!(jobs.wait(queued, Duration::from_secs(20)), Some(JobState::Cancelled));
    assert_eq!(std::fs::read(&out).unwrap(), b"antes");
    let left: Vec<_> = std::fs::read_dir(out.parent().unwrap()).unwrap().map(|f| f.unwrap().file_name()).collect();
    assert_eq!(left, ["Pieza.mp4"], "no half-made file, which a running FFmpeg would hold");
    // And it can be exported afterwards.
    let id = spawn(d.clone(), p.clone());
    assert!(matches!(jobs.wait(id, Duration::from_secs(120)), Some(JobState::Done { .. })), "{:?}", jobs.get(id));
    in_sync(&out, 30.0, &(0..20).map(f64::from).collect::<Vec<_>>());
    // FFmpeg failing is told, not hidden: here its file is gone.
    std::fs::remove_file(p.root.join("assets/originals/c.mp4")).unwrap();
    let e = export::run(&Stage::open(&p), &d, preset("mp4").unwrap(), &mut go).unwrap_err();
    assert!(e.contains("falta el archivo"), "{e}");
    assert!(out.exists());
}

#[test]
fn the_mix_is_exact_to_the_sample() {
    let dir = dir();
    let p = project(&dir);
    let wav = dir.0.join("c.wav");
    ff(&["-f", "lavfi", "-i", "aevalsrc=0.5:s=48000:d=4", s(&wav)]);
    let mut d = doc(&p, 64, 64, R30);
    let a = put(&p, &mut d, &wav, 1.0).remove(0);
    let half = |d: &Document, from: i64, n: usize| {
        let mut m = Mixer::new(&p, &Sequence::read(d).unwrap(), || Ok(())).unwrap();
        let mut b = vec![0f32; n * 2];
        m.mix(from, &mut b);
        (b, m)
    };
    let (b, _) = half(&d, 47_990, 20);
    let first = b.chunks(2).position(|c| c[0] != 0.0);
    assert_eq!(first, Some(10), "starts at sample 48000 and not one before");
    let near = |a: f32, b: f64| (a as f64 - b).abs() < 0.002;
    assert!(near(b[38], 0.5), "{}", b[38]);
    // The same in blocks of any size.
    let (whole, _) = half(&d, 40_000, 20_000);
    let mut m = Mixer::new(&p, &Sequence::read(&d).unwrap(), || Ok(())).unwrap();
    let mut parts = Vec::new();
    for k in 0..200 {
        let mut b = vec![0f32; 200];
        m.mix(40_000 + k * 100, &mut b);
        parts.extend(b);
    }
    assert_eq!(whole, parts);
    // Volume, fades and keys.
    let c = Command::Group { label: "x".into(), commands: vec![ops::set(&a, "Volume", Value::Number(-6.0206)), ops::set(&a, "FadeIn", Value::Number(PER_SECOND as f64))] };
    run(&mut d, c);
    assert!(near(half(&d, 96_000, 1).0[0], 0.25));
    assert!(near(half(&d, 72_000, 1).0[0], 0.25 * std::f64::consts::FRAC_PI_4.sin()), "half of an equal power fade");
    for (t, v) in [(3.0, 0.0), (4.0, -60.0)] {
        let (_, c) = ops::set_key(&d, &a, Prop::Volume, time::ticks(t), [v, 0.0]).unwrap();
        run(&mut d, c);
    }
    assert!(near(half(&d, 48_000 * 3, 1).0[0], 0.5) && near(half(&d, 48_000 * 4 + 64, 1).0[0], 0.0));
    let mid = half(&d, 48_000 * 7 / 2, 1).0[0];
    assert!(near(mid, 0.5 * audio::gain(-30.0)), "{mid}");
    // Too loud is cut and counted.
    let c = Command::Group { label: "x".into(), commands: vec![ops::set(&a, "Volume", Value::Number(0.0))] };
    run(&mut d, c);
    let root = Sequence::read(&d).unwrap().id;
    run(&mut d, ops::set(&root, "Volume", Value::Number(12.0)));
    let (b, m) = half(&d, 48_000 * 5 / 2, 10);
    assert!(b.iter().all(|v| *v == 1.0) && m.clipped == 20 && m.peak > 1.9);
    // A lane alone, or silent.
    let lane = Sequence::read(&d).unwrap().item(&a).unwrap().0.id.clone();
    run(&mut d, ops::set(&lane, "Muted", Value::Bool(true)));
    assert_eq!(half(&d, 48_000 * 5 / 2, 4).0, vec![0.0; 8]);
    let p2 = audio::peaks(&p, &item(&d, &a), 48_000, || Ok(())).unwrap();
    assert!(p2.len() == 400 && p2.iter().all(|v| near(*v, 0.5)));
}

#[test]
fn layers_keys_and_transitions_are_drawn_where_they_are() {
    let dir = dir();
    let p = project(&dir);
    let solid = |name: &str, c: [u8; 4]| {
        let f = dir.0.join(name);
        image::RgbaImage::from_pixel(40, 40, image::Rgba(c)).save(&f).unwrap();
        f
    };
    let (red, blue) = (solid("red.png", [255, 0, 0, 255]), solid("blue.png", [0, 0, 255, 255]));
    let mut d = doc(&p, 160, 80, R30);
    let a = put(&p, &mut d, &red, 0.0).remove(0);
    let b = put(&p, &mut d, &blue, 5.0).remove(0);
    let stage = Stage::open(&p);
    let px = |d: &Document, t: f64, x: u32, y: u32| stage.frame(&Sequence::read(d).unwrap(), d, time::ticks(t), 160, 1).unwrap().get_pixel(x, y).0;
    let is = |p: [u8; 4], q: [u8; 3]| (0..3).all(|i| p[i].abs_diff(q[i]) <= 3);
    assert_eq!(item(&d, &a).end(), item(&d, &b).start, "on the same lane, one after the other");
    // Contained: 80×80 in the middle.
    assert!(is(px(&d, 1.0, 80, 40), [255, 0, 0]) && is(px(&d, 1.0, 20, 40), [0; 3]));
    for fit in ["Cover", "Stretch"] {
        run(&mut d, ops::set(&a, "Fit", Value::enum_item("VidFit", fit)));
        assert!(is(px(&d, 1.0, 5, 5), [255, 0, 0]), "{fit}");
    }
    run(&mut d, ops::set(&b, "Fit", Value::enum_item("VidFit", "Stretch")));
    // A dissolve goes on showing what was there.
    let c = ops::transition(&d, &b, Edge::Start, "Dissolve", PER_SECOND).unwrap();
    run(&mut d, c);
    let mid = px(&d, 5.5, 80, 40);
    assert!(is(px(&d, 4.99, 80, 40), [255, 0, 0]) && is(mid, [128, 0, 128]) && is(px(&d, 6.0, 80, 40), [0, 0, 255]), "{mid:?}");
    for (kind, t, left, right) in [
        ("WipeLeft", 5.5, [255, 0, 0], [0, 0, 255]),
        ("WipeRight", 5.5, [0, 0, 255], [255, 0, 0]),
        ("SlideLeft", 5.5, [255, 0, 0], [0, 0, 255]),
        ("FadeBlack", 5.5, [0; 3], [0; 3]),
        ("FadeWhite", 5.5, [255; 3], [255; 3]),
        ("FadeBlack", 5.25, [128, 0, 0], [128, 0, 0]),
        ("FadeBlack", 5.75, [0, 0, 128], [0, 0, 128]),
    ] {
        let c = ops::transition(&d, &b, Edge::Start, kind, PER_SECOND).unwrap();
        run(&mut d, c);
        let (l, r) = (px(&d, t, 30, 40), px(&d, t, 130, 40));
        assert!(is(l, left) && is(r, right), "{kind} {t}: {l:?} {r:?}");
    }
    // Top and bottom, middle and edge: vertical wipes and pushes, the split
    // and the zoom.
    let (top, bottom, middle, edge) = ((80, 15), (80, 65), (80, 40), (4, 4));
    for (kind, here, there, want_here, want_there) in [
        ("WipeUp", top, bottom, [255, 0, 0], [0, 0, 255]),
        ("WipeDown", top, bottom, [0, 0, 255], [255, 0, 0]),
        ("SlideUp", top, bottom, [255, 0, 0], [0, 0, 255]),
        ("SlideDown", top, bottom, [0, 0, 255], [255, 0, 0]),
        ("Split", middle, edge, [0, 0, 255], [255, 0, 0]),
        ("Zoom", middle, edge, [128, 0, 128], [255, 0, 0]),
    ] {
        let c = ops::transition(&d, &b, Edge::Start, kind, PER_SECOND).unwrap();
        run(&mut d, c);
        let (h, t) = (px(&d, 5.5, here.0, here.1), px(&d, 5.5, there.0, there.1));
        assert!(is(h, want_here) && is(t, want_there), "{kind}: {h:?} {t:?}");
        assert!(is(px(&d, 6.0, edge.0, edge.1), [0, 0, 255]), "{kind} ends on what comes in");
    }
    // Alone at the end, it goes to what is under it.
    let c = ops::transition(&d, &b, Edge::End, "Dissolve", PER_SECOND).unwrap();
    run(&mut d, c);
    assert!(is(px(&d, 9.5, 80, 40), [0, 0, 128]));
    // A key on each end moves it, and a cut keeps the movement.
    let c = ops::set_key(&d, &a, Prop::Position, 0, [0.5, 0.5]).unwrap().1;
    run(&mut d, c);
    let c = ops::set_key(&d, &a, Prop::Position, 4 * PER_SECOND, [1.0, 0.5]).unwrap().1;
    run(&mut d, c);
    assert!(is(px(&d, 2.0, 30, 40), [0; 3]) && is(px(&d, 2.0, 60, 40), [255, 0, 0]));
    let before: Vec<_> = [0.5, 1.9, 2.1, 3.0, 4.5].iter().map(|t| item(&d, &a).value(Prop::Position, time::ticks(*t))).collect();
    let c = ops::split(&d, std::slice::from_ref(&a), 2 * PER_SECOND).unwrap();
    run(&mut d, c);
    let right = Sequence::read(&d).unwrap().lanes[0].items[1].id.clone();
    let after: Vec<_> = [0.5, 1.9, 2.1, 3.0, 4.5].iter().map(|t| item(&d, if *t < 2.0 { &a } else { &right }).value(Prop::Position, time::ticks(*t))).collect();
    assert_eq!(before, after);
    // Half see-through over the other lane.
    let lane = Sequence::read(&d).unwrap().lanes[1].id.clone();
    let m = bring(&p, &blue);
    let (top, c) = ops::add(&d, &flow::parts(&m, R30), Some(&lane), 0, false).unwrap();
    run(&mut d, c);
    let c = ops::set_value(&d, &top[0], Prop::Opacity, 0, [0.5, 0.0]).unwrap();
    run(&mut d, c);
    let x = px(&d, 0.0, 80, 40);
    assert!(is(x, [128, 0, 128]), "{x:?}");
    let c = ops::set_value(&d, &top[0], Prop::Scale, 0, [0.5, 0.5]).unwrap();
    run(&mut d, c);
    assert!(is(px(&d, 0.0, 50, 40), [255, 0, 0]) && is(px(&d, 0.0, 80, 22), [128, 0, 128]) && is(px(&d, 0.0, 80, 18), [255, 0, 0]));
    // An expression changes what shows, over the keyed value; one that does
    // not read leaves the keyed value.
    let expr = |d: &mut Document, e: &str| run(d, ops::set(&top[0], "ExprOpacity", Value::String(e.into())));
    expr(&mut d, "linear(time, 0, 2, 0, value * 2)");
    assert!(is(px(&d, 0.0, 80, 40), [255, 0, 0]) && is(px(&d, 1.0, 80, 40), [128, 0, 128]) && is(px(&d, 2.0, 80, 40), [0, 0, 255]));
    assert!((item(&d, &top[0]).keyed(Prop::Opacity, 0)[0] - 0.5).abs() < 1e-9, "the keys stay as they were");
    expr(&mut d, "value *");
    assert!(is(px(&d, 1.0, 80, 40), [128, 0, 128]));
    let n = d.nodes[&top[0]].clone();
    assert!(item(&d, &top[0]).expr_error(&n, Prop::Opacity, 0).is_some_and(|e| e.contains("incompleta")));
    expr(&mut d, "");
    // Color.
    run(&mut d, ops::set(&right, "Hue", Value::Number(120.0)));
    let h = px(&d, 3.9, 120, 40);
    assert!(h[0] < 80 && h[1] > 60, "{h:?}");
}

#[test]
fn graphics_scenes_and_animations_of_the_project_play_at_their_own_time() {
    use creativity_animation::{clip::Kind, ops as anim, template};
    let dir = dir();
    let mut p = project(&dir);
    let pid = || ProjectId::from_raw("x");
    let mut g = Document::new_graphic(pid(), "Logo");
    let board = Node::new("Artboard", "Mesa")
        .prop("Size", Value::Vector2(creativity_core::Vector2 { x: 100.0, y: 50.0 }))
        .prop("Background", Value::Color3(creativity_core::Color3::rgb8(0, 255, 0)))
        .prop("BackgroundTransparency", Value::Number(0.0));
    g.insert(board, None, None).unwrap();
    p.add_document(&g).unwrap();
    let mut scene = Document::new_scene(pid(), "Escena");
    let (rig, c) = template::rig("R15").unwrap();
    c.apply(&mut scene).unwrap();
    p.add_document(&scene).unwrap();
    let mut clip = anim::new_clip(&scene, &rig, "Saludo", 24.0, 2.0).unwrap();
    for (f, z) in [(0.0, -8.0), (48.0, -16.0)] {
        let x = creativity_scene::xf::Xf::look(creativity_scene::xf::Vec3::new(0.0, 4.0, z), creativity_scene::xf::Vec3::new(0.0, 3.0, 0.0));
        anim::set_key(&clip, Kind::Camera, &NodeId::from_raw(""), "Cámara", f, x, Some(50.0)).unwrap().apply(&mut clip).unwrap();
    }
    p.add_document(&clip).unwrap();
    let stage = Stage::open(&p);
    let mut d = doc(&p, 320, 180, R30);
    let list: Vec<flow::Edit> = serde_json::from_value(serde_json::json!([
        { "do": "document", "name": "Logo", "at": 0, "seconds": 2 },
        { "do": "document", "name": "Saludo", "at": 2 },
        { "do": "document", "name": "Escena", "at": 4, "seconds": 1 },
        { "do": "text", "text": "Hola", "at": 0, "seconds": 1 },
        { "do": "set", "item": "Hola", "property": "Color", "value": [255, 0, 0] },
        { "do": "key", "item": "Hola", "property": "Opacity", "at": 0, "value": [0], "ease": "Cubic", "direction": "Out" },
        { "do": "key", "item": "Hola", "property": "Opacity", "at": 0.5, "value": [1] },
        { "do": "marker", "name": "Golpe", "at": 2.5, "game": true, "follow": "Saludo" },
        { "do": "transition", "item": "Logo", "edge": "end", "kind": "Dissolve" }
    ]))
    .unwrap();
    let c = flow::edits(&d, &p, &stage, &list).unwrap();
    run(&mut d, c);
    let sq = Sequence::read(&d).unwrap();
    let at = |t: f64| stage.frame(&sq, &d, time::ticks(t), 320, 1).unwrap();
    assert_eq!(at(1.2).get_pixel(160, 20).0, [0, 255, 0, 255], "the graphic fills what its shape allows");
    let drawn = |i: &image::RgbaImage| i.pixels().filter(|p| p.0[..3].iter().any(|c| *c > 20)).count();
    let (near, far) = (drawn(&at(2.0)), drawn(&at(3.9)));
    assert!(near > far * 2 && far > 50, "the camera of the clip goes away: {near} {far}");
    assert!(drawn(&at(4.5)) > 200, "the scene, whole");
    // Twice as fast: the same instant of the clip in half the time.
    let id = sq.items().find(|(_, i)| i.what == What::Anim).unwrap().1.id.clone();
    let half = at(3.0);
    let c = ops::set_speed(&d, &id, 2.0, false).unwrap();
    run(&mut d, c);
    let sq2 = Sequence::read(&d).unwrap();
    assert_eq!(stage.frame(&sq2, &d, time::ticks(2.5), 320, 1).unwrap(), half);
    assert_eq!(sq2.markers[0].time, time::ticks(2.25), "the hit of the animation is still on its pose");
    let i = flow::inspect(&d, Some(&stage)).unwrap();
    assert_eq!((i["problems"].as_array().unwrap().len(), i["fps"][0].as_i64()), (0, Some(30)));
    for bad in [
        serde_json::json!([{ "do": "text", "text": "x", "seconds": -1 }]),
        serde_json::json!([{ "do": "set", "item": "Hola", "property": "Color", "value": [900, 0, 0] }]),
        serde_json::json!([{ "do": "document", "name": "Nada" }]),
        serde_json::json!([{ "do": "media", "file": "../fuera.mp4" }]),
        serde_json::json!([{ "do": "rate", "fps": "0" }]),
        serde_json::json!([]),
    ] {
        let l: Vec<flow::Edit> = serde_json::from_value(bad.clone()).unwrap();
        assert!(flow::edits(&d, &p, &stage, &l).is_err(), "{bad}");
    }
    assert!(serde_json::from_value::<flow::Edit>(serde_json::json!({ "do": "snap", "x": 1 })).is_err());
    // What is gone is told before exporting.
    let empty = Stage::new(&p, [], Default::default(), Arc::default());
    let e = export::run(&empty, &d, preset("mp4").unwrap(), &mut go).unwrap_err();
    assert!(e.contains("ya no está"), "{e}");
}

#[test]
fn nothing_overlaps_and_bad_commands_are_refused() {
    let dir = dir();
    let p = project(&dir);
    let f = dir.0.join("c.mp4");
    clapper(&f, "30", 6, &[]);
    let mut d = doc(&p, 320, 180, R30);
    let v = put(&p, &mut d, &f, 0.0);
    let lane = Sequence::read(&d).unwrap().lanes[0].id.clone();
    // Put over the middle: cuts a hole, in its lane only.
    let (t, c) = ops::add(&d, &[New::text("Encima", 1.0)], Some(&lane), 2 * PER_SECOND, false).unwrap();
    run(&mut d, c);
    let names = |d: &Document| Sequence::read(d).unwrap().lanes[0].items.iter().map(|i| (i.name.clone(), time::seconds(i.start), time::seconds(i.end()))).collect::<Vec<_>>();
    assert_eq!(names(&d), [("c".into(), 0.0, 2.0), ("Encima".into(), 2.0, 3.0), ("c".into(), 3.0, 6.0)]);
    assert_eq!(item(&d, &v[1]).duration, 6 * PER_SECOND);
    let c = ops::delete(&d, &t, false).unwrap();
    run(&mut d, c);
    // Inserted: everything makes room, sound too.
    let (_, c) = ops::add(&d, &[New::text("Dentro", 2.0)], Some(&lane), PER_SECOND, true).unwrap();
    run(&mut d, c);
    let sq = Sequence::read(&d).unwrap();
    assert_eq!(names(&d)[1..3], [("Dentro".into(), 1.0, 3.0), ("c".into(), 3.0, 4.0)]);
    assert_eq!(sq.lanes[2].items.iter().map(|i| time::seconds(i.start)).collect::<Vec<_>>(), [0.0, 3.0]);
    // A locked lane is not touched.
    run(&mut d, ops::set(&lane, "Locked", Value::Bool(true)));
    let one = sq.lanes[0].items[0].id.clone();
    assert!(ops::trim(&d, &one, Edge::End, PER_SECOND / 2, false).unwrap_err().contains("bloqueada"));
    assert!(ops::add(&d, &[New::text("x", 1.0)], Some(&lane), 0, false).is_err());
    run(&mut d, ops::set(&lane, "Locked", Value::Bool(false)));
    for (p, v) in [
        ("Start", Value::Number(0.5)),
        ("Start", Value::Number(-1.0)),
        ("Duration", Value::Number(90.0 * PER_SECOND as f64)),
        ("Start", Value::Number(1.5 * PER_SECOND as f64)),
        ("Start", Value::String("x".into())),
        ("Speed", Value::Number(f64::NAN)),
    ] {
        assert!(seq::accept(&d, &ops::set(&one, p, v.clone())).is_err(), "{p} {v:?}");
    }
    // Copy and paste keep picture and sound tied to each other, not to the first.
    let copied = ops::copy(&d, std::slice::from_ref(&one)).unwrap();
    let (new, c) = ops::paste(&d, &copied, 20 * PER_SECOND).unwrap();
    run(&mut d, c);
    assert!(new.len() == 2 && item(&d, &new[0]).link == item(&d, &new[1]).link && item(&d, &new[0]).link != item(&d, &one).link);
    // Files are checked before they are used.
    let junk = dir.0.join("x.mp4");
    std::fs::write(&junk, b"no es un video").unwrap();
    assert!(media::bring(&p, &junk, &mut || Ok(())).is_err());
    assert!(media::bring(&p, &dir.0.join("no.mp4"), &mut || Ok(())).is_err());
    let exe = dir.0.join("x.exe");
    std::fs::write(&exe, b"MZ").unwrap();
    assert!(media::bring(&p, &exe, &mut || Ok(())).unwrap_err().contains("no es un formato"));
    // Another file with the same name does not replace the first.
    std::fs::create_dir_all(dir.0.join("otra")).unwrap();
    let other = dir.0.join("otra/c.mp4");
    clapper(&other, "30", 2, &[]);
    assert_ne!(bring(&p, &other).file, bring(&p, &f).file);
    assert_eq!(bring(&p, &f).file, "assets/originals/c.mp4");
}

#[test]
fn everything_for_roblox_and_other_editors_is_written() {
    let dir = dir();
    let p = project(&dir);
    let f = dir.0.join("c.mp4");
    clapper(&f, "30", 4, &[]);
    let mut d = doc(&p, 320, 180, R30);
    let ids = put(&p, &mut d, &f, 0.0);
    for (n, t, game) in [("Golpe", 1.0, true), ("Corte", 1.5, false), ("Fin", 3.5, true)] {
        let (_, c) = ops::add_marker(&d, time::ticks(t), n, game, "a\"b", None).unwrap();
        run(&mut d, c);
    }
    let (_, c) = ops::add(&d, &[New::text("Título", 1.0)], None, 0, false).unwrap();
    run(&mut d, c);
    let stage = Stage::open(&p);
    // Every format, read back.
    for (id, name) in [("mp4-720", "Pieza-720.mp4"), ("roblox", "Pieza-roblox.mp4"), ("mov", "Pieza.mov"), ("gif", "Pieza.gif"), ("wav", "Pieza.wav"), ("png", "Pieza-fotogramas")] {
        let done = export::run(&stage, &d, preset(id).unwrap(), &mut go).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert_eq!(done.path.file_name().unwrap().to_str(), Some(name));
        if id == "png" {
            assert_eq!(std::fs::read_dir(&done.path).unwrap().count(), 120);
        } else {
            let i = media::probe(&done.path).unwrap();
            assert!((time::seconds(i.duration) - 4.0).abs() < 0.07, "{id}: {i:?}");
        }
    }
    // Two minutes over what Roblox takes.
    let mut long = d.clone();
    let (_, c) = ops::add(&long, &[New::text("largo", 420.0)], None, 0, false).unwrap();
    run(&mut long, c);
    assert!(export::run(&stage, &long, preset("roblox").unwrap(), &mut go).unwrap_err().contains("5 minutos"));
    let c = ops::record_published(&d, " 123456 ").unwrap();
    run(&mut d, c);
    assert!(ops::record_published(&d, "abc").is_err());
    let files = deliver::video_frame(&stage, &d).unwrap();
    let xml = std::fs::read_to_string(&files[1]).unwrap();
    assert!(xml.contains("rbxassetid://123456") && xml.contains("VideoFrame"));
    player_fires_markers(&std::fs::read_to_string(&files[0]).unwrap());
    let o = deliver::FlipOptions { fps: 10, height: 90, page: 1024, budget: 16 };
    let flip = deliver::flipbook(&stage, &d, &o, &mut go).unwrap();
    assert_eq!((flip.frames, flip.cell, flip.pages.len()), (40, (160, 90), 1));
    // Frame 10 is the flash of second 1, and 15 is dark.
    let page = image::open(&flip.pages[0]).unwrap().to_rgba8();
    let meta: serde_json::Value = serde_json::from_slice(&std::fs::read(&flip.files[0]).unwrap()).unwrap();
    let px = |k: usize| page.get_pixel(meta["offsets"][k][0].as_u64().unwrap() as u32 + 5, meta["offsets"][k][1].as_u64().unwrap() as u32 + 5).0[0];
    assert!(px(10) > 200 && px(15) < 40 && px(20) > 200, "{} {} {}", px(10), px(15), px(20));
    flip_plays(&std::fs::read_to_string(&flip.files[1]).unwrap());
    let e = deliver::flipbook(&stage, &d, &deliver::FlipOptions { fps: 30, height: 500, page: 4096, budget: 16 }, &mut go).unwrap_err();
    assert!(e.contains("presupuesto"), "{e}");
    // OTIO says what it loses.
    let c = ops::set_speed(&d, &ids[0], 2.0, true).unwrap();
    run(&mut d, c);
    let (b, lost) = otio::export(&Sequence::read(&d).unwrap(), &p).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&b).unwrap();
    let clip = &v["tracks"]["children"][0]["children"][0];
    assert_eq!((clip["OTIO_SCHEMA"].as_str(), clip["effects"][0]["time_scalar"].as_f64(), clip["source_range"]["duration"]["value"].as_f64()), (Some("Clip.2"), Some(2.0), Some(60.0)));
    assert!(lost.iter().any(|l| l.contains("Título")), "{lost:?}");
}

const FAKE: &str = r#"
local beat, ended = {}, {}
local function signal(list)
	return { Connect = function(_, f)
		table.insert(list, f)
		return { Disconnect = function()
			local i = table.find(list, f)
			if i then table.remove(list, i) end
		end }
	end }
end
clock = 0
game = { GetService = function() return { Heartbeat = signal(beat) } end }
task = { spawn = function(f, ...) f(...) end }
os = { clock = function() return clock end }
Vector2 = { new = function(x, y) return { X = x, Y = y } end }
frame = { TimePosition = 0, Looped = false, plays = 0, Ended = signal(ended), Play = function(s) s.plays += 1 end, Pause = function() end }
label = {}
function tick(t) frame.TimePosition = t; clock = t; for _, f in table.clone(beat) do f() end end
function finish() for _, f in table.clone(ended) do f() end end
function listeners() return #beat end
"#;

fn luau(module: &str, test: &str) {
    let lua = mlua::Lua::new();
    lua.load(FAKE).exec().unwrap();
    let m: mlua::Table = lua.load(module).eval().unwrap();
    lua.globals().set("M", m).unwrap();
    lua.load(test).exec().unwrap_or_else(|e| panic!("{e}"));
}

fn player_fires_markers(src: &str) {
    luau(
        src,
        r#"
        local got = {}
        local h = M.play(frame, function(n, v) table.insert(got, n .. v) end, true)
        assert(frame.Video == "rbxassetid://123456" and frame.plays == 1)
        tick(0.5) assert(#got == 0)
        tick(1.02) assert(#got == 1 and got[1] == 'Golpea"b', got[1])
        tick(1.2) assert(#got == 1)
        -- A slow frame skips none, and the next turn fires them again.
        tick(3.9) assert(#got == 2)
        tick(0.1) tick(1.1) assert(#got == 3 and got[3] == got[1])
        h.stop() assert(listeners() == 0)
        got = {}
        M.play(frame, function(n) table.insert(got, n) end)
        tick(3.2) finish()
        assert(#got == 2 and listeners() == 0, "the last one is fired even if the video ends first")
    "#,
    );
}

fn flip_plays(src: &str) {
    luau(
        src,
        r#"
        for i = 1, #M.Pages do M.Pages[i] = "p" .. i end
        local ended = 0
        M.play(label, false, function() ended += 1 end)
        assert(label.Image == "p1" and label.ImageRectSize.X == 160 and M.Frames == 40)
        tick(1.05) assert(label.ImageRectOffset == M.Offsets[11])
        tick(3.95) assert(label.ImageRectOffset == M.Offsets[40] and ended == 0)
        tick(4.1) assert(ended == 1 and listeners() == 0)
        clock = 10
        local h = M.play(label, true)
        tick(14.25) assert(label.ImageRectOffset == M.Offsets[3])
        h.stop() assert(listeners() == 0)
    "#,
    );
}
