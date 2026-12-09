//! Render and write a sequence. Nothing appears in `exports/` until it is
//! complete: cancelling leaves what was there before.

use crate::audio::{self, Mixer};
use crate::media::{self, file_arg, strs, Running};
use crate::seq::{check, Sequence};
use crate::stage::Stage;
use crate::time::{self, Rate, Ticks};
use creativity_document::Document;
use creativity_graphics::derive::clean;
use image::RgbaImage;
use serde::Serialize;
use std::io::Write;
use std::path::{Path, PathBuf};

type R<T> = Result<T, String>;
/// Told how far it is; an error from it stops everything.
pub type Go<'a> = &'a mut dyn FnMut(f32, &str) -> R<()>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Mp4,
    /// Transparency kept, for other editors.
    Mov,
    Gif,
    /// A folder of PNG images.
    Frames,
    Wav,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub format: Format,
    /// Largest width and height; the shape is kept.
    pub max: (u32, u32),
    /// Fewer frames per second, if not zero.
    pub fps: u32,
    /// Constant rate factor for H.264.
    pub crf: u32,
}

/// Limits of a video in Roblox (create.roblox.com/docs/ui/video-frames, read
/// 2026-12-03). Each upload costs 2,000 Robux and needs a verified account.
pub const ROBLOX_SECONDS: i64 = 300;
pub const ROBLOX_MAX: (u32, u32) = (4096, 2160);
pub const ROBLOX_BYTES: u64 = 3_750_000_000;

pub const PRESETS: &[Preset] = &[
    Preset { id: "mp4", label: "MP4 a tamaño completo", format: Format::Mp4, max: (4096, 4096), fps: 0, crf: 18 },
    Preset { id: "mp4-720", label: "MP4 720p", format: Format::Mp4, max: (1280, 720), fps: 0, crf: 21 },
    Preset { id: "roblox", label: "MP4 para Roblox", format: Format::Mp4, max: ROBLOX_MAX, fps: 0, crf: 20 },
    Preset { id: "mov", label: "MOV con transparencia", format: Format::Mov, max: (4096, 4096), fps: 0, crf: 0 },
    Preset { id: "gif", label: "GIF", format: Format::Gif, max: (640, 640), fps: 15, crf: 0 },
    Preset { id: "png", label: "Secuencia de PNG", format: Format::Frames, max: (4096, 4096), fps: 0, crf: 0 },
    Preset { id: "wav", label: "Solo el sonido (WAV)", format: Format::Wav, max: (0, 0), fps: 0, crf: 0 },
];

pub fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

#[derive(Clone, Debug, Serialize)]
pub struct Done {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub frames: i64,
    pub seconds: f64,
    pub bytes: u64,
    /// Loudest sample, in dB; `None` if it has no sound.
    pub peak_db: Option<f32>,
    pub clipped: u64,
    pub warnings: Vec<String>,
}

/// Pixel size for a preset; codecs want it even.
pub fn size(s: &Sequence, p: &Preset) -> (u32, u32) {
    let k = (p.max.0 as f64 / s.width as f64).min(p.max.1 as f64 / s.height as f64).min(1.0);
    let even = |v: f64| {
        if matches!(p.format, Format::Frames) {
            v.round().max(1.0) as u32
        } else {
            ((v / 2.0).round() * 2.0).max(2.0) as u32
        }
    };
    (even(s.width as f64 * k), even(s.height as f64 * k))
}

/// Why a sequence cannot be exported, before starting.
pub fn blockers(stage: &Stage, doc: &Document, p: &Preset) -> Vec<String> {
    let mut out: Vec<String> = check(doc).into_iter().map(|x| x.1).collect();
    let Ok(s) = Sequence::read(doc) else {
        return out;
    };
    if s.length() == 0 {
        out.push("la secuencia está vacía".into());
    }
    out.extend(stage.problems(&s).into_iter().map(|x| x.1));
    if p.id == "roblox" && s.length() > ROBLOX_SECONDS * time::PER_SECOND {
        out.push(format!("Roblox admite {} minutos y dura {:.1} s", ROBLOX_SECONDS / 60, time::seconds(s.length())));
    }
    if p.format == Format::Wav && s.audible().iter().all(|l| l.items.is_empty()) {
        out.push("no hay ningún sonido".into());
    }
    out
}

/// Gone with whatever it holds unless it is kept.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Scratch {
    fn new(dir: &Path) -> R<Self> {
        use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
        static N: AtomicU64 = AtomicU64::new(0);
        let p = dir.join(format!(".en-curso-{}-{}", std::process::id(), N.fetch_add(1, Relaxed)));
        std::fs::create_dir_all(&p).map_err(|e| e.to_string())?;
        Ok(Self(p))
    }
}

/// Every frame of a sequence at a rate, in order.
pub fn each(stage: &Stage, doc: &Document, s: &Sequence, rate: Rate, width: u32, mut put: impl FnMut(i64, RgbaImage) -> R<()>) -> R<i64> {
    let count = rate.count(s.length());
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8) as i64;
    let scale = width as f64 / s.width as f64;
    let mut from = 0;
    while from < count {
        let to = (from + threads).min(count);
        // Videos are read in order; drawing is what takes the time.
        let ready: Vec<(Ticks, _)> = (from..to).map(|f| rate.at(f)).map(|t| stage.pictures(s, t, scale).map(|p| (t, p))).collect::<R<_>>()?;
        let drawn: Vec<R<RgbaImage>> = std::thread::scope(|x| {
            let jobs: Vec<_> = ready.iter().map(|(t, p)| x.spawn(move || stage.compose(s, doc, *t, width, 2, p))).collect();
            jobs.into_iter().map(|j| j.join().unwrap_or_else(|_| Err("el dibujo falló inesperadamente".into()))).collect()
        });
        for (k, i) in drawn.into_iter().enumerate() {
            put(from + k as i64, i?)?;
        }
        from = to;
    }
    Ok(count)
}

/// The sound of the sequence as a WAV that lasts exactly as long as its frames.
pub fn write_wav(stage: &Stage, s: &Sequence, samples: i64, path: &Path, go: Go) -> R<Mixer> {
    let mut m = Mixer::new(&stage.project, s, || go(0.0, "Preparando el sonido"))?;
    let mut f = std::io::BufWriter::new(std::fs::File::create(path).map_err(|e| e.to_string())?);
    let mut w = |b: &[u8]| f.write_all(b).map_err(|e| format!("no se pudo escribir el sonido: {e}"));
    w(&media::wav_header(s.sample_rate, samples as u64))?;
    let mut buf = vec![0f32; 8192];
    let mut at = 0;
    while at < samples {
        let n = ((samples - at) as usize).min(buf.len() / 2);
        m.mix(at, &mut buf[..n * 2]);
        let bytes: Vec<u8> = buf[..n * 2].iter().flat_map(|v| ((v * 32767.0).round() as i16).to_le_bytes()).collect();
        w(&bytes)?;
        at += n as i64;
        go(0.0, "Mezclando el sonido")?;
    }
    f.flush().map_err(|e| e.to_string())?;
    Ok(m)
}

/// Export to `exports/<name>`. `go` is called often and may stop it.
pub fn run(stage: &Stage, doc: &Document, p: &Preset, go: Go) -> R<Done> {
    if let Some(why) = blockers(stage, doc, p).into_iter().next() {
        return Err(why);
    }
    let s = Sequence::read(doc)?;
    let dir = stage.project.root.join("exports");
    let tmp = Scratch::new(&dir)?;
    let name = clean(&doc.name);
    let (w, h) = size(&s, p);
    let rate = if p.fps > 0 && s.rate.fps() > p.fps as f64 { Rate::new(p.fps as i64, 1) } else { s.rate };
    let count = rate.count(s.length());
    let sound = s.audible().iter().any(|l| l.items.iter().any(|i| i.enabled && !i.muted));
    let mut warnings = Vec::new();
    let mut mixed = None;
    let wav = tmp.0.join("sonido.wav");
    if sound && matches!(p.format, Format::Mp4 | Format::Mov | Format::Wav) {
        let samples = time::sample(rate.at(count), s.sample_rate);
        let m = write_wav(stage, &s, samples, &wav, go)?;
        if m.clipped > 0 {
            warnings.push(format!("el sonido satura en {} muestras: baja el volumen unos {:.1} dB", m.clipped, audio::db(m.peak).max(0.1)));
        }
        mixed = Some(m);
    } else if sound {
        warnings.push("este formato no lleva sonido".into());
    }
    let (part, file) = match p.format {
        Format::Wav => (wav.clone(), format!("{name}.wav")),
        Format::Frames => (tmp.0.join("fotogramas"), format!("{name}-fotogramas")),
        Format::Mp4 => (tmp.0.join("x.mp4"), if p.id == "mp4" { format!("{name}.mp4") } else { format!("{name}-{}.mp4", p.id.trim_start_matches("mp4-")) }),
        Format::Mov => (tmp.0.join("x.mov"), format!("{name}.mov")),
        Format::Gif => (tmp.0.join("x.gif"), format!("{name}.gif")),
    };
    let step = |f: i64, go: &mut dyn FnMut(f32, &str) -> R<()>| go((f + 1) as f32 / count as f32, &format!("Fotograma {} de {count}", f + 1));
    match p.format {
        Format::Wav => {}
        Format::Frames => {
            std::fs::create_dir_all(&part).map_err(|e| e.to_string())?;
            each(stage, doc, &s, rate, w, |f, i| {
                std::fs::write(part.join(format!("{name}-{f:05}.png")), creativity_graphics::render::png(&i)?).map_err(|e| e.to_string())?;
                step(f, go)
            })?;
        }
        _ => {
            let args = encoder(p, (w, h), rate, sound.then_some(&*wav).filter(|_| p.format != Format::Gif), &part, &mut warnings)?;
            let mut ff = Running::start(&args, true, false)?;
            let mut pipe = ff.child.stdin.take().expect("piped");
            let sent = each(stage, doc, &s, rate, w, |f, i| {
                let i = if i.height() == h { i } else { image::imageops::resize(&i, w, h, image::imageops::FilterType::Triangle) };
                pipe.write_all(i.as_raw()).map_err(|e| format!("pipe: {e}"))?;
                step(f, go)
            });
            drop(pipe);
            if let Err(e) = sent {
                return Err(if e.starts_with("pipe:") { format!("FFmpeg falló: {}", ff.why()) } else { e });
            }
            ff.finish(|| go(1.0, "Terminando el archivo"))?;
        }
    }
    go(1.0, "Terminando el archivo")?;
    let bytes =
        if part.is_dir() { std::fs::read_dir(&part).map_err(|e| e.to_string())?.filter_map(|f| f.ok()?.metadata().ok()).map(|m| m.len()).sum() } else { std::fs::metadata(&part).map_err(|e| e.to_string())?.len() };
    if p.id == "roblox" && bytes >= ROBLOX_BYTES {
        return Err(format!("ocupa {:.2} GB y Roblox admite 3,75", bytes as f64 / 1e9));
    }
    let path = dir.join(file);
    if path.is_dir() {
        std::fs::remove_dir_all(&path).map_err(|e| e.to_string())?;
    }
    std::fs::rename(&part, &path).map_err(|e| format!("no se pudo reemplazar {}: {e}", path.display()))?;
    Ok(Done { path, width: w, height: h, frames: count, seconds: time::seconds(rate.at(count)), bytes, peak_db: mixed.as_ref().map(|m| audio::db(m.peak)), clipped: mixed.map_or(0, |m| m.clipped), warnings })
}

fn encoder(p: &Preset, (w, h): (u32, u32), rate: Rate, wav: Option<&Path>, out: &Path, warnings: &mut Vec<String>) -> R<Vec<String>> {
    media::version()?;
    let mut a = strs(&["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-r", &format!("{}/{}", rate.num, rate.den), "-i", "-"]);
    if let Some(wav) = wav {
        a.extend(strs(&["-i", &file_arg(wav)]));
    }
    a.extend(strs(&["-map", "0:v:0"]));
    match p.format {
        Format::Mp4 => {
            let colors = ["-vf", "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"];
            if media::has_encoder("libx264") {
                a.extend(strs(&["-c:v", "libx264", "-preset", "medium", "-crf", &p.crf.to_string()]));
            } else if media::has_encoder("h264_mf") {
                warnings.push("tu FFmpeg no trae libx264: se usó el codificador de Windows".into());
                a.extend(strs(&["-c:v", "h264_mf", "-rate_control", "quality", "-quality", "85"]));
            } else {
                return Err("tu FFmpeg no puede escribir H.264".into());
            }
            a.extend(strs(&colors));
            a.extend(strs(&["-movflags", "+faststart"]));
        }
        Format::Mov => a.extend(strs(&["-c:v", "prores_ks", "-profile:v", "4444", "-pix_fmt", "yuva444p10le"])),
        _ => a.extend(strs(&["-vf", "split[a][b];[a]palettegen=reserve_transparent=0[p];[b][p]paletteuse=dither=sierra2_4a", "-loop", "0"])),
    }
    if wav.is_some() {
        a.extend(strs(&["-map", "1:a:0"]));
        a.extend(if p.format == Format::Mov { strs(&["-c:a", "pcm_s16le"]) } else { strs(&["-c:a", "aac", "-b:a", "192k"]) });
    }
    a.push(file_arg(out));
    Ok(a)
}
