//! Codecs, as an external process (plan §10.2): FFmpeg reads and writes media;
//! nothing of it is linked or shipped. Files with a variable frame rate are
//! converted to a constant one once, so a source time is always one frame.

use crate::time::{self, Rate, Ticks, RATES};
use creativity_assets::sha256_hex;
use creativity_document::Project;
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};

pub const VIDEO: &[&str] = &["mp4", "mov", "mkv", "webm", "avi", "m4v"];
pub const AUDIO: &[&str] = &["wav", "mp3", "ogg", "flac", "m4a", "aac", "opus"];
pub const IMAGE: &[&str] = &["png", "jpg", "jpeg"];

/// Largest media file, in bytes.
const MAX_FILE: u64 = 8 << 30;
/// Derived media kept by hash, inside the project.
const DERIVED: &str = "assets/derived/media";

type R<T> = Result<T, String>;

pub fn ext(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase()
}

pub fn supported(p: &Path) -> bool {
    let e = ext(p);
    [VIDEO, AUDIO, IMAGE].iter().any(|l| l.contains(&e.as_str()))
}

// ---- the external program ---------------------------------------------------

/// Folder with `ffmpeg` and `ffprobe`, or nothing to use the PATH.
fn folder() -> &'static Option<PathBuf> {
    static F: OnceLock<Option<PathBuf>> = OnceLock::new();
    F.get_or_init(|| {
        let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
        let mut places: Vec<PathBuf> = std::env::var_os("CREATIVITY_FFMPEG").map(PathBuf::from).into_iter().collect();
        if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
            places.push(d.join("ffmpeg"));
            places.push(d);
        }
        if let Some(l) = std::env::var_os("LOCALAPPDATA") {
            // A PATH changed after this session started does not show here.
            places.push(Path::new(&l).join("Microsoft/WinGet/Links"));
        }
        places.into_iter().find(|p| p.join(exe).is_file())
    })
}

fn tool(name: &str) -> Command {
    let mut c = match folder() {
        Some(f) => Command::new(f.join(name)),
        None => Command::new(name),
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // no console window
    }
    c.stdin(Stdio::null());
    c
}

fn missing(e: std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::NotFound {
        "falta FFmpeg: instálalo (winget install Gyan.FFmpeg) o indica su carpeta en CREATIVITY_FFMPEG".into()
    } else {
        format!("no se pudo iniciar FFmpeg: {e}")
    }
}

/// Version of FFmpeg, or why it cannot be used.
pub fn version() -> R<String> {
    let o = tool("ffmpeg").args(["-hide_banner", "-version"]).output().map_err(missing)?;
    let t = String::from_utf8_lossy(&o.stdout);
    Ok(t.lines().next().unwrap_or("").split_whitespace().nth(2).unwrap_or("?").to_string())
}

pub fn has_encoder(name: &str) -> bool {
    static E: OnceLock<String> = OnceLock::new();
    let list = E.get_or_init(|| tool("ffmpeg").args(["-hide_banner", "-encoders"]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default());
    list.lines().any(|l| l.split_whitespace().nth(1) == Some(name))
}

/// What FFmpeg says when it fails, without its noise.
fn reason(err: &[u8]) -> String {
    let t = String::from_utf8_lossy(err);
    let lines: Vec<&str> = t.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    lines.iter().rev().take(2).rev().copied().collect::<Vec<_>>().join(" · ")
}

/// A running FFmpeg that never outlives whoever started it.
pub struct Running {
    pub child: Child,
    err: Option<std::thread::JoinHandle<Vec<u8>>>,
}

impl Running {
    pub fn start(args: &[String], input: bool, output: bool) -> R<Self> {
        let mut c = tool("ffmpeg");
        c.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y"]).args(args);
        c.stdin(if input { Stdio::piped() } else { Stdio::null() }).stdout(if output { Stdio::piped() } else { Stdio::null() }).stderr(Stdio::piped());
        let mut child = c.spawn().map_err(missing)?;
        let mut e = child.stderr.take().expect("piped");
        // Drained all the time: a full pipe would stop it.
        let err = std::thread::spawn(move || {
            let mut b = Vec::new();
            let mut part = [0; 4096];
            while let Ok(n @ 1..) = e.read(&mut part) {
                b.extend_from_slice(&part[..n]);
                if b.len() > 64 << 10 {
                    b.drain(..32 << 10);
                }
            }
            b
        });
        Ok(Self { child, err: Some(err) })
    }

    /// Wait for it, checking `go` to give up.
    pub fn finish(mut self, mut go: impl FnMut() -> R<()>) -> R<()> {
        self.child.stdin = None;
        loop {
            match self.child.try_wait().map_err(|e| e.to_string())? {
                Some(s) if s.success() => return Ok(()),
                Some(_) => return Err(format!("FFmpeg falló: {}", self.why())),
                None => {
                    go()?;
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            }
        }
    }

    pub fn why(&mut self) -> String {
        let _ = self.child.kill();
        let _ = self.child.wait();
        reason(&self.err.take().and_then(|e| e.join().ok()).unwrap_or_default())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub(crate) fn run(args: &[String], go: impl FnMut() -> R<()>) -> R<()> {
    Running::start(args, false, false)?.finish(go)
}

pub(crate) fn strs(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

fn path_arg(p: &Path) -> String {
    // A name that starts with "-" or looks like a protocol is still a file.
    let s = p.to_string_lossy();
    format!("file:{}", s.strip_prefix(r"\\?\").unwrap_or(&s))
}

pub(crate) fn file_arg(p: &Path) -> String {
    path_arg(p)
}

// ---- what is in a file --------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Info {
    pub duration: Ticks,
    /// Picture size as shown, turned if the file says so.
    pub size: Option<(u32, u32)>,
    pub rate: Option<Rate>,
    /// Frames do not last the same.
    pub variable: bool,
    pub audio: bool,
    pub channels: u32,
    pub codecs: Vec<String>,
}

fn ratio(s: &str) -> Option<Rate> {
    let (a, b) = s.split_once('/')?;
    let r = Rate::new(a.parse().ok()?, b.parse().ok()?);
    (r.num > 0 && r.den > 0).then_some(r)
}

/// The usual rate closest to an average, if there is one close.
fn usual(r: Rate) -> Rate {
    let best = RATES.iter().min_by(|a, b| (a.0.fps() - r.fps()).abs().total_cmp(&(b.0.fps() - r.fps()).abs())).expect("rates").0;
    if (best.fps() - r.fps()).abs() / r.fps() < 0.0007 {
        best
    } else {
        r
    }
}

pub fn probe(p: &Path) -> R<Info> {
    let o = tool("ffprobe").args(["-v", "error", "-of", "json", "-show_streams", "-show_format"]).arg(path_arg(p)).output().map_err(missing)?;
    if !o.status.success() {
        return Err(format!("no es un vídeo ni un audio que FFmpeg entienda: {}", reason(&o.stderr)));
    }
    let v: Value = serde_json::from_slice(&o.stdout).map_err(|e| e.to_string())?;
    let streams = v["streams"].as_array().cloned().unwrap_or_default();
    let kind = |k: &str| streams.iter().find(|s| s["codec_type"] == k && s["disposition"]["attached_pic"] != 1);
    let f = |s: &Value| s.as_str().and_then(|s| s.parse::<f64>().ok()).filter(|x| x.is_finite() && *x > 0.0);
    let video = kind("video").filter(|_| !AUDIO.contains(&ext(p).as_str()));
    let audio = kind("audio");
    if video.is_none() && audio.is_none() {
        return Err("el archivo no tiene imagen ni sonido".into());
    }
    let mut info = Info {
        duration: 0,
        size: None,
        rate: None,
        variable: false,
        audio: audio.is_some(),
        channels: audio.and_then(|a| a["channels"].as_u64()).unwrap_or(0) as u32,
        codecs: [video, audio].into_iter().flatten().filter_map(|s| s["codec_name"].as_str().map(String::from)).collect(),
    };
    let mut duration = f(&v["format"]["duration"]).or_else(|| video.or(audio).and_then(|s| f(&s["duration"])));
    if let Some(s) = video {
        let (w, h) = (s["width"].as_u64().unwrap_or(0) as f64, s["height"].as_u64().unwrap_or(0) as f64);
        if w < 1.0 || h < 1.0 {
            return Err("el vídeo no dice su tamaño".into());
        }
        let sar = s["sample_aspect_ratio"].as_str().and_then(|a| ratio(&a.replace(':', "/"))).map_or(1.0, Rate::fps);
        let turn = s["side_data_list"].as_array().and_then(|l| l.iter().find_map(|d| d["rotation"].as_f64())).unwrap_or(0.0);
        let (w, h) = ((w * sar).round() as u32, h as u32);
        info.size = Some(if (turn.abs() as i64 / 90) % 2 == 1 { (h, w) } else { (w, h) });
        let (spread, frames) = spacing(p);
        info.variable = spread;
        let avg = s["avg_frame_rate"].as_str().and_then(ratio);
        let base = s["r_frame_rate"].as_str().and_then(ratio);
        let r = if info.variable { avg } else { base.filter(|r| r.valid()).or(avg) }.filter(|r| r.valid()).map_or(Rate::new(30, 1), usual);
        info.rate = Some(if r.den > 100_000 { Rate::new((r.fps() * 1000.0).round() as i64, 1000) } else { r });
        // The picture ends where its last frame does, not where the sound does.
        if let Some(d) = f(&s["duration"]).or(frames.map(|n| n as f64 / r.fps())) {
            duration = Some(d);
        }
    }
    let d = duration.ok_or("el archivo no dice cuánto dura")?;
    info.duration = time::ticks(d).min(time::MAX);
    if info.duration <= 0 {
        return Err("el archivo no dura nada".into());
    }
    Ok(info)
}

/// Whether the frames of a video last different times, and how many there are.
fn spacing(p: &Path) -> (bool, Option<usize>) {
    let o = tool("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", "packet=pts_time", "-of", "csv=p=0"]).arg(path_arg(p)).output();
    let Ok(o) = o else { return (false, None) };
    let mut t: Vec<f64> = String::from_utf8_lossy(&o.stdout).lines().filter_map(|l| l.trim().trim_end_matches(',').parse().ok()).collect();
    if t.len() < 3 {
        return (false, (!t.is_empty()).then_some(t.len()));
    }
    t.sort_by(f64::total_cmp);
    let mut d: Vec<f64> = t.windows(2).map(|w| w[1] - w[0]).collect();
    d.sort_by(f64::total_cmp);
    let mid = d[d.len() / 2];
    // Some containers round to the millisecond.
    ((d[d.len() - 1] - mid).max(mid - d[0]) > (mid * 0.25).max(0.0021), Some(t.len()))
}

/// A file of the project ready to be used.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Media {
    /// Inside the project.
    pub file: String,
    pub hash: String,
    pub name: String,
    pub info: Info,
    pub image: bool,
}

fn hash_file(p: &Path, go: &mut dyn FnMut() -> R<()>) -> R<String> {
    // ponytail: hashes a digest per megabyte, so no new streaming hash is needed.
    let mut f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    let (mut b, mut all) = (vec![0; 1 << 20], String::new());
    loop {
        let mut n = 0;
        while n < b.len() {
            match f.read(&mut b[n..]).map_err(|e| e.to_string())? {
                0 => break,
                k => n += k,
            }
        }
        if n == 0 {
            return Ok(sha256_hex(all.as_bytes()));
        }
        all += &sha256_hex(&b[..n]);
        go()?;
    }
}

/// Copy a file into the project, unless it is there already, and read it.
pub fn bring(project: &Project, src: &Path, go: &mut dyn FnMut() -> R<()>) -> R<Media> {
    let name = src.file_name().and_then(|n| n.to_str()).ok_or("el archivo no tiene un nombre válido")?.to_string();
    let stem = src.file_stem().and_then(|n| n.to_str()).unwrap_or(&name).to_string();
    if !supported(src) {
        return Err(format!("«{name}» no es un formato admitido"));
    }
    let size = std::fs::metadata(src).map_err(|e| format!("{name}: {e}"))?.len();
    if size > MAX_FILE {
        return Err(format!("«{name}» pasa de 8 GB"));
    }
    let image = IMAGE.contains(&ext(src).as_str());
    let info = if image {
        let (w, h) = image::ImageReader::open(src).ok().and_then(|r| r.with_guessed_format().ok()).and_then(|r| r.into_dimensions().ok()).ok_or_else(|| format!("«{name}» no es una imagen válida"))?;
        Info { duration: 5 * time::PER_SECOND, size: Some((w, h)), rate: None, variable: false, audio: false, channels: 0, codecs: vec![] }
    } else {
        probe(src).map_err(|e| format!("«{name}»: {e}"))?
    };
    let hash = hash_file(src, go)?;
    let mut rel = format!("assets/originals/{name}");
    let same = |rel: &str, go: &mut dyn FnMut() -> R<()>| -> R<bool> {
        let p = project.resolve(rel).map_err(|e| e.to_string())?;
        Ok(std::fs::metadata(&p).is_ok_and(|m| m.len() == size) && hash_file(&p, go)? == hash)
    };
    let mut k = 1;
    while project.root.join(&rel).exists() && !same(&rel, go)? {
        k += 1;
        rel = format!("assets/originals/{stem}-{k}.{}", ext(src));
    }
    let to = project.resolve(&rel).map_err(|e| e.to_string())?;
    if !to.exists() {
        std::fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
        let part = to.with_extension("creativity-tmp");
        let copied = std::fs::copy(src, &part).and_then(|_| std::fs::rename(&part, &to));
        if let Err(e) = copied {
            let _ = std::fs::remove_file(&part);
            return Err(format!("no se pudo copiar «{name}»: {e}"));
        }
    }
    Ok(Media { file: rel, hash, name: stem, info, image })
}

// ---- derived files ------------------------------------------------------------

fn derived(project: &Project, hash: &str, what: &str) -> PathBuf {
    let h: String = hash.chars().filter(char::is_ascii_hexdigit).take(16).collect();
    project.root.join(DERIVED).join(format!("{h}-{what}"))
}

/// Write a derived file through a temporary one, so a half-made one is never used.
fn make(out: &Path, go: impl FnMut() -> R<()>, args: impl FnOnce(&Path) -> Vec<String>) -> R<()> {
    std::fs::create_dir_all(out.parent().unwrap()).map_err(|e| e.to_string())?;
    let name = out.file_name().and_then(|n| n.to_str()).unwrap_or("x");
    let part = out.with_file_name(format!("tmp-{}-{name}", std::process::id()));
    let r = run(&args(&part), go).and_then(|_| std::fs::rename(&part, out).map_err(|e| e.to_string()));
    if r.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    r
}

/// The same video at a constant rate, for files that do not have one.
pub fn constant(project: &Project, m: &Media, go: impl FnMut() -> R<()>) -> R<PathBuf> {
    let src = project.resolve(&m.file).map_err(|e| e.to_string())?;
    let (Some(r), true) = (m.info.rate, m.info.variable) else {
        return Ok(src);
    };
    let out = derived(project, &m.hash, "constante.mov");
    if !out.exists() {
        make(&out, go, |part| {
            let mut a = strs(&["-i", &path_arg(&src), "-map", "0:v:0", "-vf", &format!("fps={}/{}:start_time=0", r.num, r.den)]);
            a.extend(strs(&["-c:v", "libx264", "-preset", "veryfast", "-crf", "12", "-g", "15", "-pix_fmt", "yuv420p", "-an", "-f", "mov", &path_arg(part)]));
            a
        })?;
    }
    Ok(out)
}

pub const PROXY_HEIGHT: u32 = 540;

pub fn proxy_path(project: &Project, hash: &str) -> PathBuf {
    derived(project, hash, "proxy.mov")
}

/// A small copy where every frame stands alone, to edit with.
pub fn proxy(project: &Project, m: &Media, go: impl FnMut() -> R<()>) -> R<PathBuf> {
    let (Some(r), Some((_, h))) = (m.info.rate, m.info.size) else {
        return Err("solo los vídeos tienen copia ligera".into());
    };
    let src = project.resolve(&m.file).map_err(|e| e.to_string())?;
    let out = proxy_path(project, &m.hash);
    if !out.exists() {
        make(&out, go, |part| {
            let mut a = strs(&["-i", &path_arg(&src), "-map", "0:v:0", "-vf", &format!("fps={}/{}:start_time=0,scale=-2:{}", r.num, r.den, (h.min(PROXY_HEIGHT) / 2 * 2).max(2))]);
            a.extend(strs(&["-c:v", "mjpeg", "-q:v", "4", "-pix_fmt", "yuvj420p", "-an", "-f", "mov", &path_arg(part)]));
            a
        })?;
    }
    Ok(out)
}

/// The sound as 16-bit stereo at a rate, from the start of the picture.
pub fn pcm(project: &Project, hash: &str, file: &str, rate: u32, go: impl FnMut() -> R<()>) -> R<PathBuf> {
    let out = derived(project, hash, &format!("{rate}.s16"));
    if !out.exists() {
        let src = project.resolve(file).map_err(|e| e.to_string())?;
        if !src.is_file() {
            return Err(format!("falta {file}"));
        }
        // FFmpeg lowers mono by 3 dB when it makes it stereo.
        let both = if probe(&src)?.channels == 1 { "pan=stereo|c0=c0|c1=c0," } else { "" };
        make(&out, go, |part| {
            let mut a = strs(&["-i", &path_arg(&src), "-map", "0:a:0", "-vn"]);
            a.extend(strs(&["-af", &format!("{both}aresample={rate}:async=1:first_pts=0"), "-ac", "2", "-f", "s16le", &path_arg(part)]));
            a
        })?;
    }
    Ok(out)
}

// ---- frames ---------------------------------------------------------------------

struct Reader {
    path: PathBuf,
    size: (u32, u32),
    /// Frame the next read gives.
    next: i64,
    run: Running,
    out: BufReader<ChildStdout>,
    last: Option<Arc<RgbaImage>>,
}

/// Frames read past before seeking again.
const AHEAD: i64 = 48;
const READERS: usize = 6;
const CACHE: usize = 256 << 20;

impl Reader {
    fn open(path: &Path, rate: Rate, size: (u32, u32), frame: i64) -> R<Self> {
        // Two frames early: what sits exactly on a seek point may be skipped.
        let from = (frame - 2).max(0);
        let ss = time::seconds(rate.at(from));
        let mut a = Vec::new();
        if from > 0 {
            a.extend(strs(&["-ss", &format!("{ss:.6}")]));
        }
        a.extend(strs(&["-i", &path_arg(path), "-map", "0:v:0", "-vf", &format!("fps={}/{}:start_time=0,scale={}:{}:flags=bicubic,format=rgba", rate.num, rate.den, size.0, size.1)]));
        a.extend(strs(&["-f", "rawvideo", "-"]));
        let mut run = Running::start(&a, false, true)?;
        let out = BufReader::with_capacity(1 << 20, run.child.stdout.take().expect("piped"));
        Ok(Self { path: path.into(), size, next: from, run, out, last: None })
    }

    fn read(&mut self) -> R<Option<Arc<RgbaImage>>> {
        let (w, h) = self.size;
        let mut b = vec![0u8; w as usize * h as usize * 4];
        match self.out.read_exact(&mut b) {
            Ok(()) => {
                self.next += 1;
                let i = Arc::new(RgbaImage::from_raw(w, h, b).expect("size"));
                self.last = Some(i.clone());
                Ok(Some(i))
            }
            Err(_) => Ok(None),
        }
    }
}

type Key = (PathBuf, (u32, u32), i64);

/// Frames by key, in order of arrival, and their bytes.
type Kept = (HashMap<Key, Arc<RgbaImage>>, VecDeque<Key>, usize);

/// Frames of video files, read ahead in order and kept for a while.
#[derive(Default)]
pub struct Frames {
    readers: Mutex<VecDeque<Reader>>,
    cache: Mutex<Kept>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Frames {
    fn keep(&self, k: Key, i: &Arc<RgbaImage>) {
        let mut c = lock(&self.cache);
        let n = i.as_raw().len();
        if c.0.insert(k.clone(), i.clone()).is_none() {
            c.1.push_back(k);
            c.2 += n;
        }
        while c.2 > CACHE && c.1.len() > 1 {
            let old = c.1.pop_front().unwrap();
            if let Some(i) = c.0.remove(&old) {
                c.2 -= i.as_raw().len();
            }
        }
    }

    /// Frame of a file; past its end, the last one.
    pub fn get(&self, path: &Path, rate: Rate, size: (u32, u32), frame: i64) -> R<Arc<RgbaImage>> {
        let (size, frame) = ((size.0.clamp(1, 4096), size.1.clamp(1, 4096)), frame.max(0));
        let key = |f: i64| (path.to_path_buf(), size, f);
        if let Some(i) = lock(&self.cache).0.get(&key(frame)) {
            return Ok(i.clone());
        }
        let mut readers = lock(&self.readers);
        let near = readers.iter().position(|r| r.path == path && r.size == size && frame >= r.next && frame < r.next + AHEAD);
        let mut r = match near {
            Some(i) => readers.remove(i).unwrap(),
            None => {
                while readers.len() >= READERS {
                    readers.pop_front();
                }
                Reader::open(path, rate, size, frame)?
            }
        };
        let mut got = None;
        while r.next <= frame {
            match r.read()? {
                Some(i) => {
                    self.keep(key(r.next - 1), &i);
                    got = Some(i);
                }
                None => break,
            }
        }
        match got.or_else(|| r.last.clone()) {
            Some(i) => {
                self.keep(key(frame), &i);
                readers.push_back(r);
                Ok(i)
            }
            // Asked past the end without having read anything: look for it.
            None if frame > 0 => {
                drop(r);
                drop(readers);
                let mut back = 8;
                while back <= 512 {
                    let from = (frame - back).max(0);
                    let mut r = Reader::open(path, rate, size, from)?;
                    while r.next <= frame && r.read()?.is_some() {}
                    if let Some(i) = r.last {
                        self.keep(key(frame), &i);
                        return Ok(i);
                    }
                    if from == 0 {
                        return Err(format!("no se pudo leer {}: {}", path.display(), r.run.why()));
                    }
                    back *= 4;
                }
                Err(format!("{} es más corto de lo que decía", path.display()))
            }
            None => Err(format!("no se pudo leer {}: {}", path.display(), r.run.why())),
        }
    }

    /// Stop every process, for when a project closes.
    pub fn close(&self) {
        lock(&self.readers).clear();
    }
}

// ---- writing ----------------------------------------------------------------------

/// 16-bit stereo WAV.
pub fn wav_header(rate: u32, frames: u64) -> [u8; 44] {
    let bytes = (frames * 4).min(u32::MAX as u64 - 36) as u32;
    let mut h = [0; 44];
    let mut w = &mut h[..];
    let mut put = |b: &[u8]| w.write_all(b).expect("fits");
    put(b"RIFF");
    put(&(36 + bytes).to_le_bytes());
    put(b"WAVEfmt ");
    put(&16u32.to_le_bytes());
    put(&1u16.to_le_bytes());
    put(&2u16.to_le_bytes());
    put(&rate.to_le_bytes());
    put(&(rate * 4).to_le_bytes());
    put(&4u16.to_le_bytes());
    put(&16u16.to_le_bytes());
    put(b"data");
    put(&bytes.to_le_bytes());
    h
}
