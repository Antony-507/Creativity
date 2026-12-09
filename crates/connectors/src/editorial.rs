//! Timelines for editors: Premiere Pro (FCP 7 XML) and OpenTimelineIO.

use crate::*;
use creativity_timeline::seq::Sequence;
use creativity_timeline::{otio, xmeml};

const PREMIERE_SCRIPT: &str = include_str!("../../../integrations/adobe/importar-en-premiere.jsx");

fn sequence(p: &Project, r: &Resource) -> Result<Sequence, String> {
    if r.kind != Kind::Video {
        return Err("solo lleva vídeos".into());
    }
    Sequence::read(&load(p, DocumentKind::Video, &r.name)?)
}

fn videos(p: &Project) -> Vec<Resource> {
    docs(p, DocumentKind::Video).into_iter().map(|name| Resource { kind: Kind::Video, name }).collect()
}

/// Adobe Premiere Pro (and After Effects through Premiere).
pub struct Premiere;

impl Premiere {
    fn paths(p: &Project, r: &Resource) -> (PathBuf, PathBuf) {
        (exports(p, "").join(format!("{}.premiere.xml", clean(&r.name))), exports(p, "").join("importar-en-premiere.jsx"))
    }
}

impl Adapter for Premiere {
    fn info(&self) -> Info {
        Info {
            id: "premiere",
            name: "Adobe Premiere Pro",
            version: "1.0",
            target: "Premiere Pro (Archivo > Importar) · XML de Final Cut Pro 7 (xmeml 5)",
            exports: &["Secuencias de vídeo"],
            imports: &[],
            licence: "El XML y el script son tuyos. Premiere Pro requiere su propia licencia de Adobe; Creativity no incluye código de Adobe.",
            install: "Premiere Pro. El script ExtendScript es opcional: el XML se abre con Archivo > Importar.",
            losses: &["Textos, gráficos, escenas y animaciones (no tienen archivo)", "Posición, escala, color y fusión", "Velocidad y claves de animación"],
            ownership: "Los medios se enlazan donde están; no se copian ni se suben.",
            writes_project: false,
        }
    }
    fn inspect(&self, p: &Project) -> Vec<Resource> {
        videos(p)
    }
    fn validate(&self, p: &Project, r: &Resource) -> Result<(), String> {
        xmeml::export(&sequence(p, r)?, p).map(|_| ())
    }
    fn preview(&self, p: &Project, r: &Resource) -> Result<Preview, String> {
        let (_, lost) = xmeml::export(&sequence(p, r)?, p)?;
        let (x, s) = Self::paths(p, r);
        Ok(Preview { files: vec![x, s], lost })
    }
    fn execute(&self, p: &Project, r: &Resource) -> Result<Preview, String> {
        let (b, lost) = xmeml::export(&sequence(p, r)?, p)?;
        let (x, s) = Self::paths(p, r);
        write(&x, &b)?;
        write(&s, PREMIERE_SCRIPT.as_bytes())?;
        Ok(Preview { files: vec![x, s], lost })
    }
}

/// OpenTimelineIO: DaVinci Resolve, Avid, Nuke Studio and the OTIO tools.
pub struct Otio;

impl Adapter for Otio {
    fn info(&self) -> Info {
        Info {
            id: "otio",
            name: "OpenTimelineIO",
            version: "1.0",
            target: "Programas con OTIO (DaVinci Resolve, Avid, Nuke Studio, otioconvert)",
            exports: &["Secuencias de vídeo"],
            imports: &[],
            licence: "Formato abierto (Apache-2.0, Academy Software Foundation).",
            install: "Un programa que lea .otio; para After Effects o Premiere, mejor el conector de Premiere.",
            losses: &["Lo que no es un corte: posición, escala, color, fusión", "Claves y transiciones que no son fundidos"],
            ownership: "Los medios se enlazan donde están; no se copian ni se suben.",
            writes_project: false,
        }
    }
    fn inspect(&self, p: &Project) -> Vec<Resource> {
        videos(p)
    }
    fn validate(&self, p: &Project, r: &Resource) -> Result<(), String> {
        sequence(p, r).map(|_| ())
    }
    fn preview(&self, p: &Project, r: &Resource) -> Result<Preview, String> {
        let (_, lost) = otio::export(&sequence(p, r)?, p)?;
        Ok(Preview { files: vec![exports(p, "").join(format!("{}.otio", clean(&r.name)))], lost })
    }
    fn execute(&self, p: &Project, r: &Resource) -> Result<Preview, String> {
        let (b, lost) = otio::export(&sequence(p, r)?, p)?;
        let f = exports(p, "").join(format!("{}.otio", clean(&r.name)));
        write(&f, &b)?;
        Ok(Preview { files: vec![f], lost })
    }
}
