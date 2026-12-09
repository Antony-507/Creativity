//! Video sequences from the terminal (plan §7.2).

use crate::{open, writable};
use anyhow::{anyhow, bail, Result};
use clap::Subcommand;
use creativity_commands::Command;
use creativity_document::{Document, Project};
use creativity_timeline::export::{self, PRESETS};
use creativity_timeline::{deliver, flow, media, ops, seq, time, Rate, Stage};
use std::path::{Path, PathBuf};

#[derive(Subcommand)]
pub enum VideoCmd {
    /// Sequences of the project, and the FFmpeg in use.
    List { dir: PathBuf },
    New {
        dir: PathBuf,
        name: String,
        #[arg(long, default_value_t = 1920)]
        width: u32,
        #[arg(long, default_value_t = 1080)]
        height: u32,
        /// 30, 29.97 or 30000/1001.
        #[arg(long, default_value = "30")]
        fps: String,
    },
    /// Copy images, videos or audio into the project and say what they are.
    Import {
        dir: PathBuf,
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Make the light copies of videos too.
        #[arg(long)]
        proxy: bool,
    },
    /// The sequence as JSON; times in seconds.
    Inspect { dir: PathBuf, video: String },
    /// A JSON array of edits (file or `-`), each one with its `do`.
    Edit { dir: PathBuf, video: String, file: String },
    /// A PNG of one instant, in seconds.
    Frame {
        dir: PathBuf,
        video: String,
        at: f64,
        #[arg(long, default_value_t = 1280)]
        width: u32,
    },
    /// Write the video to exports/. Ctrl+C stops it and leaves nothing half-made.
    Export {
        dir: PathBuf,
        video: String,
        /// mp4, mp4-720, roblox, mov, gif, png or wav.
        #[arg(long, default_value = "mp4")]
        preset: String,
    },
    /// The VideoFrame with its player and game markers, for Studio.
    Roblox { dir: PathBuf, video: String },
    /// Frames as an atlas with its player, for 2D effects.
    Flipbook {
        dir: PathBuf,
        video: String,
        #[arg(long, default_value_t = 12)]
        fps: u32,
        #[arg(long, default_value_t = 128)]
        height: u32,
        #[arg(long, default_value_t = 1024)]
        page: u32,
        /// Memory it may take, in MB.
        #[arg(long, default_value_t = 16)]
        budget: u32,
    },
    /// OpenTimelineIO for other editors.
    Otio { dir: PathBuf, video: String },
    /// Note the id Roblox gave after uploading the video by hand.
    Published { dir: PathBuf, video: String, id: String },
}

fn load(p: &Project, name: &str) -> Result<Document> {
    flow::load(p, name).map_err(|e| anyhow!(e))
}

fn change(dir: &Path, name: &str, f: impl FnOnce(&Project, &Document) -> Result<Command, String>) -> Result<u64> {
    let s = writable(dir)?;
    let d = load(&s.project, name)?;
    let c = f(&s.project, &d).map_err(|e| anyhow!(e))?;
    seq::accept(&d, &c).map_err(|e| anyhow!(e))?;
    let mut e = match s.open_document(&d.document_id)? {
        (e, None) => e,
        (_, Some(r)) => bail!("hay {} cambios de una sesión interrumpida: ábrelo en Creativity", r.entries),
    };
    e.execute(c, None, "cli")?;
    e.save()?;
    Ok(e.doc.revision)
}

/// Progress on one line.
fn progress() -> impl FnMut(f32, &str) -> Result<(), String> {
    let mut last = -1;
    move |f, m| {
        let p = (f * 100.0) as i32;
        if p != last {
            last = p;
            eprint!("\r{p:3} %  {m}          ");
        }
        Ok(())
    }
}

pub fn run(cmd: VideoCmd) -> Result<()> {
    let e = |e: String| anyhow!(e);
    match cmd {
        VideoCmd::List { dir } => {
            let (p, _) = open(&dir)?;
            match media::version() {
                Ok(v) => println!("FFmpeg {v}"),
                Err(e) => println!("aviso: {e}"),
            }
            let stage = Stage::open(&p);
            for r in p.videos() {
                let v = flow::inspect(&p.load_document(&r.document_id)?, Some(&stage)).map_err(e)?;
                println!("{}  {}×{}  {} fps  {:.2} s", r.name, v["width"], v["height"], Rate::new(v["fps"][0].as_i64().unwrap_or(0), v["fps"][1].as_i64().unwrap_or(1)), v["seconds"].as_f64().unwrap_or(0.0));
                for w in v["problems"].as_array().into_iter().flatten() {
                    println!("  aviso: {}", w.as_str().unwrap_or(""));
                }
            }
            Ok(())
        }
        VideoCmd::New { dir, name, width, height, fps } => {
            let mut s = writable(&dir)?;
            let rate = Rate::parse(&fps).ok_or_else(|| anyhow!("«{fps}» no son fotogramas por segundo válidos"))?;
            if name.trim().is_empty() || s.project.videos().any(|v| v.name == name) {
                bail!("ya hay un vídeo «{name}» o falta el nombre");
            }
            let d = seq::new(s.project.manifest.project_id.clone(), &name, width, height, rate);
            if let Some((_, why)) = seq::check(&d).into_iter().next() {
                bail!(why);
            }
            s.project.add_document(&d)?;
            println!("{}", d.document_id);
            Ok(())
        }
        VideoCmd::Import { dir, files, proxy } => {
            let (p, _) = open(&dir)?;
            for f in files {
                let m = media::bring(&p, &f, &mut || Ok(())).map_err(e)?;
                let size = m.info.size.map_or(String::new(), |(w, h)| format!("  {w}×{h}"));
                let rate = m.info.rate.map_or(String::new(), |r| format!("  {r} fps{}", if m.info.variable { " (variable: se convierte a constante)" } else { "" }));
                println!("{}{size}{rate}{}", m.file, if m.info.audio { "  con sonido" } else { "" });
                if proxy && m.info.rate.is_some() {
                    println!("{}", media::proxy(&p, &m, || Ok(())).map_err(e)?.display());
                }
            }
            Ok(())
        }
        VideoCmd::Inspect { dir, video } => {
            let (p, _) = open(&dir)?;
            println!("{}", serde_json::to_string_pretty(&flow::inspect(&load(&p, &video)?, Some(&Stage::open(&p))).map_err(e)?)?);
            Ok(())
        }
        VideoCmd::Edit { dir, video, file } => {
            let text = if file == "-" { std::io::read_to_string(std::io::stdin())? } else { std::fs::read_to_string(file)? };
            let list: Vec<flow::Edit> = serde_json::from_str(&text)?;
            let rev = change(&dir, &video, |p, d| flow::edits(d, p, &Stage::open(p), &list))?;
            println!("{} cambios (rev {rev})", list.len());
            Ok(())
        }
        VideoCmd::Frame { dir, video, at, width } => {
            let (p, _) = open(&dir)?;
            if !(0.0..=7200.0).contains(&at) {
                bail!("el instante no es válido");
            }
            println!("{}", flow::still(&Stage::open(&p), &load(&p, &video)?, time::ticks(at), width).map_err(e)?.display());
            Ok(())
        }
        VideoCmd::Export { dir, video, preset } => {
            let (p, _) = open(&dir)?;
            let known = PRESETS.iter().map(|p| p.id).collect::<Vec<_>>().join(", ");
            let preset = export::preset(&preset).ok_or_else(|| anyhow!("no existe el formato «{preset}»: usa {known}"))?;
            let done = export::run(&Stage::open(&p), &load(&p, &video)?, preset, &mut progress()).map_err(e);
            eprintln!();
            let done = done?;
            println!("{}", done.path.display());
            println!("{}×{}  {} fotogramas  {:.2} s  {:.1} MB", done.width, done.height, done.frames, done.seconds, done.bytes as f64 / 1e6);
            done.warnings.iter().for_each(|w| println!("aviso: {w}"));
            Ok(())
        }
        VideoCmd::Roblox { dir, video } => {
            let (p, _) = open(&dir)?;
            deliver::video_frame(&Stage::open(&p), &load(&p, &video)?).map_err(e)?.iter().for_each(|f| println!("{}", f.display()));
            Ok(())
        }
        VideoCmd::Flipbook { dir, video, fps, height, page, budget } => {
            let (p, _) = open(&dir)?;
            let b = deliver::flipbook(&Stage::open(&p), &load(&p, &video)?, &deliver::FlipOptions { fps, height, page, budget }, &mut progress()).map_err(e);
            eprintln!();
            println!("{}", serde_json::to_string_pretty(&b?)?);
            Ok(())
        }
        VideoCmd::Otio { dir, video } => {
            let (p, _) = open(&dir)?;
            let (f, lost) = flow::save_otio(&p, &load(&p, &video)?).map_err(e)?;
            println!("{}", f.display());
            lost.iter().for_each(|l| println!("no viaja: {l}"));
            Ok(())
        }
        VideoCmd::Published { dir, video, id } => {
            println!("rev {}", change(&dir, &video, |_, d| ops::record_published(d, &id))?);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_is_made_and_exported_without_the_app() {
        let dir = std::env::temp_dir().join(format!("crt-cli-video-{}", uuid::Uuid::new_v4()));
        crate::new_project(&dir, "P").unwrap();
        let new = |name: &str, fps: &str| run(VideoCmd::New { dir: dir.clone(), name: name.into(), width: 64, height: 36, fps: fps.into() });
        new("Corto", "30").unwrap();
        assert!(new("Corto", "30").is_err() && new("Otro", "cero").is_err());
        let png = dir.join("rojo.png");
        std::fs::write(&png, creativity_assets::png::encode_rgba(2, 2, &[255, 0, 0, 255].repeat(4))).unwrap();
        run(VideoCmd::Import { dir: dir.clone(), files: vec![png], proxy: false }).unwrap();
        let file = dir.join("e.json");
        let edit = |t: &str| {
            std::fs::write(&file, t).unwrap();
            run(VideoCmd::Edit { dir: dir.clone(), video: "Corto".into(), file: file.display().to_string() })
        };
        edit(r#"[{"do":"media","file":"assets/originals/rojo.png","seconds":1},{"do":"text","text":"Hola","seconds":0.5},{"do":"marker","name":"Golpe","at":0.5,"game":true}]"#).unwrap();
        assert!(edit(r#"[{"do":"media","file":"assets/originals/nada.png"}]"#).is_err());
        for p in ["mp4", "gif"] {
            run(VideoCmd::Export { dir: dir.clone(), video: "Corto".into(), preset: p.into() }).unwrap();
        }
        assert!(run(VideoCmd::Export { dir: dir.clone(), video: "Corto".into(), preset: "avi".into() }).is_err());
        run(VideoCmd::Frame { dir: dir.clone(), video: "Corto".into(), at: 0.7, width: 64 }).unwrap();
        run(VideoCmd::Published { dir: dir.clone(), video: "Corto".into(), id: "77".into() }).unwrap();
        run(VideoCmd::Roblox { dir: dir.clone(), video: "Corto".into() }).unwrap();
        run(VideoCmd::Flipbook { dir: dir.clone(), video: "Corto".into(), fps: 5, height: 36, page: 256, budget: 4 }).unwrap();
        run(VideoCmd::Otio { dir: dir.clone(), video: "Corto".into() }).unwrap();
        for f in ["Corto.mp4", "Corto.gif", "Corto-21.png", "Corto.video.rbxmx", "Corto.atlas.luau", "Corto-1.png", "Corto.otio"] {
            assert!(dir.join("exports").join(f).exists(), "{f}");
        }
        run(VideoCmd::List { dir: dir.clone() }).unwrap();
        run(VideoCmd::Inspect { dir: dir.clone(), video: "Corto".into() }).unwrap();
        assert!(run(VideoCmd::Inspect { dir: dir.clone(), video: "Nada".into() }).is_err());
        std::fs::remove_dir_all(dir).ok();
    }
}
