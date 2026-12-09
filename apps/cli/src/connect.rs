//! Connectors with other programs (Premiere, OTIO, Unity, Unreal).

use anyhow::{anyhow, bail, Result};
use clap::Subcommand;
use creativity_connectors::{all, get, report, Adapter};
use creativity_document::Project;
use std::path::PathBuf;

#[derive(Subcommand)]
pub enum ConnectCmd {
    /// Connectors, what each needs and what does not travel.
    List,
    /// What a connector could carry from this project, and why not when it cannot.
    Inspect { adapter: String, dir: PathBuf },
    /// Files it would write and what would be lost, without writing.
    Preview {
        adapter: String,
        dir: PathBuf,
        #[arg(long)]
        only: Option<String>,
    },
    /// Write the files into exports/ and report per resource.
    Run {
        adapter: String,
        dir: PathBuf,
        #[arg(long)]
        only: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

fn adapter(id: &str) -> Result<Box<dyn Adapter>> {
    get(id).ok_or_else(|| anyhow!("no hay conector «{id}»; usa: {}", all().iter().map(|a| a.info().id).collect::<Vec<_>>().join(", ")))
}

pub fn run(cmd: ConnectCmd) -> Result<()> {
    match cmd {
        ConnectCmd::List => {
            for a in all() {
                let i = a.info();
                println!("{}  {} {}\n  destino: {}\n  instala: {}\n  licencia: {}\n  no viaja: {}\n", i.id, i.name, i.version, i.target, i.install, i.licence, i.losses.join("; "));
            }
            Ok(())
        }
        ConnectCmd::Inspect { adapter: id, dir } => {
            let (a, p) = (adapter(&id)?, Project::open(&dir)?);
            let res = a.inspect(&p);
            if res.is_empty() {
                println!("{}: el proyecto no tiene nada que pueda llevar", a.info().name);
            }
            for r in res {
                match a.validate(&p, &r) {
                    Ok(()) => println!("{}  listo", r.name),
                    Err(e) => println!("{}  no puede: {e}", r.name),
                }
            }
            Ok(())
        }
        ConnectCmd::Preview { adapter: id, dir, only } => {
            let (a, p) = (adapter(&id)?, Project::open(&dir)?);
            for r in a.inspect(&p).into_iter().filter(|r| only.as_ref().is_none_or(|o| *o == r.name)) {
                match a.preview(&p, &r) {
                    Ok(pv) => {
                        println!("{}:", r.name);
                        pv.files.iter().for_each(|f| println!("  escribiría {}", f.display()));
                        pv.lost.iter().for_each(|l| println!("  no viaja: {l}"));
                    }
                    Err(e) => println!("{}: no puede: {e}", r.name),
                }
            }
            Ok(())
        }
        ConnectCmd::Run { adapter: id, dir, only, json } => {
            let (a, p) = (adapter(&id)?, Project::open(&dir)?);
            let rep = report(a.as_ref(), &p, only.as_deref()).map_err(|e| anyhow!(e))?;
            if json {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                for o in &rep.outcomes {
                    match &o.error {
                        Some(e) => println!("{}: falló: {e}", o.resource),
                        None => {
                            println!("{}:", o.resource);
                            o.files.iter().for_each(|f| println!("  {}", f.display()));
                            o.lost.iter().for_each(|l| println!("  no viaja: {l}"));
                        }
                    }
                }
            }
            if !rep.ok() {
                bail!("{} no pudo llevar todo", a.info().name);
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{self, SceneCmd};
    use crate::video::{self, VideoCmd};

    #[test]
    fn every_connector_carries_what_it_can_and_says_what_it_cannot() {
        let dir = std::env::temp_dir().join(format!("crt-con-{}", uuid::Uuid::new_v4()));
        crate::new_project(&dir, "P").unwrap();
        let p = || Project::open(&dir).unwrap();
        // Nothing to carry: an explicit error, never an empty success.
        for id in ["premiere", "otio", "unity", "unreal"] {
            assert!(run(ConnectCmd::Run { adapter: id.into(), dir: dir.clone(), only: None, json: false }).is_err(), "{id}");
        }

        let obj = dir.join("caja.obj");
        std::fs::write(&obj, "o Caja\nv 0 0 0\nv 2 0 0\nv 0 2 0\nv 0 0 2\nf 1 3 2\nf 1 2 4\nf 1 4 3\nf 2 3 4\n").unwrap();
        scene::run(SceneCmd::Import { dir: dir.clone(), scene: "Props".into(), file: obj, onto: None, scale: None, check: false, force: true }).unwrap();
        for id in ["unity", "unreal"] {
            run(ConnectCmd::Preview { adapter: id.into(), dir: dir.clone(), only: None }).unwrap();
            assert!(!dir.join("exports").join(id).exists(), "preview writes nothing");
            run(ConnectCmd::Run { adapter: id.into(), dir: dir.clone(), only: None, json: true }).unwrap();
            let out = dir.join("exports").join(id).join("Props");
            let m: serde_json::Value = serde_json::from_slice(&std::fs::read(out.join("creativity.json")).unwrap()).unwrap();
            assert_eq!(m["units"], "meters");
            let glb = out.join(m["file"].as_str().unwrap());
            let back = creativity_scene::import::read(&glb).unwrap();
            assert!(!back.nodes.is_empty(), "the model reads back");
        }
        assert!(dir.join("exports/unity/Props/CreativityImporter.cs").exists());
        assert!(dir.join("exports/unreal/Props/importar_creativity.py").exists());

        let png = dir.join("rojo.png");
        std::fs::write(&png, creativity_assets::png::encode_rgba(2, 2, &[255, 0, 0, 255].repeat(4))).unwrap();
        video::run(VideoCmd::New { dir: dir.clone(), name: "Corto".into(), width: 64, height: 36, fps: "30".into() }).unwrap();
        video::run(VideoCmd::Import { dir: dir.clone(), files: vec![png], proxy: false }).unwrap();
        let file = dir.join("e.json");
        std::fs::write(&file, r#"[{"do":"media","file":"assets/originals/rojo.png","seconds":2},{"do":"text","text":"Hola","seconds":1},{"do":"marker","name":"Golpe","at":0.5,"game":true}]"#).unwrap();
        video::run(VideoCmd::Edit { dir: dir.clone(), video: "Corto".into(), file: file.display().to_string() }).unwrap();
        for id in ["premiere", "otio"] {
            run(ConnectCmd::Run { adapter: id.into(), dir: dir.clone(), only: Some("Corto".into()), json: false }).unwrap();
        }
        let xml = std::fs::read_to_string(dir.join("exports/Corto.premiere.xml")).unwrap();
        assert!(xml.starts_with("<?xml") && xml.contains("<xmeml version=\"5\">"));
        assert!(xml.contains("<timebase>30</timebase>") && xml.contains("<end>60</end>"), "two seconds at 30 fps");
        assert!(xml.contains("rojo.png") && xml.contains("<name>Golpe</name>"));
        assert_eq!(xml.matches("<clipitem").count(), 1, "the text has no file: it is reported, not faked");
        assert!(dir.join("exports/importar-en-premiere.jsx").exists());
        assert!(run(ConnectCmd::Run { adapter: "nada".into(), dir: dir.clone(), only: None, json: false }).is_err());
        let _ = p();
        std::fs::remove_dir_all(dir).ok();
    }
}
