//! Traceable suggestions: what produced a result, and whether it was used.

use crate::package::{sha256_file, ModelPackage, Task};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

/// Project-relative file with every suggestion of the project.
pub const SUGGESTIONS: &str = "assets/derived/suggestions.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Produced, not applied to the document.
    Pending,
    Accepted,
    Rejected,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Suggestion {
    pub id: String,
    pub task: Task,
    /// Project-relative input file and its SHA-256.
    pub source: String,
    pub source_sha256: String,
    pub model_id: String,
    pub model_version: String,
    pub model_sha256: String,
    pub runtime: String,
    pub params: serde_json::Value,
    /// Project-relative result file.
    pub output: String,
    pub status: Status,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Suggestions {
    pub items: Vec<Suggestion>,
}

fn inside(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let bad = rel.is_empty() || rel.starts_with(['/', '\\']) || rel.contains(':') || rel.split(['/', '\\']).any(|p| p == "..");
    if bad {
        return Err(format!("ruta fuera del proyecto: {rel}"));
    }
    Ok(root.join(rel))
}

impl Suggestions {
    pub fn load(root: &Path) -> Self {
        fs::read_to_string(root.join(SUGGESTIONS)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self, root: &Path) -> Result<(), String> {
        let path = root.join(SUGGESTIONS);
        fs::create_dir_all(path.parent().expect("has a parent")).map_err(|e| e.to_string())?;
        fs::write(path, serde_json::to_string_pretty(self).expect("serializable")).map_err(|e| e.to_string())
    }

    pub fn get(&self, id: &str) -> Option<&Suggestion> {
        self.items.iter().find(|s| s.id == id)
    }

    /// Mark a suggestion accepted or rejected and save.
    pub fn set_status(root: &Path, id: &str, status: Status) -> Result<Suggestion, String> {
        let mut all = Self::load(root);
        let s = all.items.iter_mut().find(|s| s.id == id).ok_or_else(|| format!("no existe la sugerencia {id}"))?;
        s.status = status;
        let out = s.clone();
        all.save(root)?;
        Ok(out)
    }

    /// Remove the background of `source` with a segmentation model. The same
    /// image, model and parameters give back the earlier result.
    pub fn segment(root: &Path, source: &str, pkg: &ModelPackage, progress: &mut dyn FnMut(f32) -> Result<(), String>) -> Result<Suggestion, String> {
        if pkg.manifest.task != Task::Segmentation {
            return Err(format!("«{}» no es un modelo de segmentación", pkg.manifest.name));
        }
        let src = inside(root, source)?;
        let source_sha256 = sha256_file(&src)?;
        let params = serde_json::json!({ "mascara": "suave", "tile": pkg.manifest.preprocess.tile, "size": pkg.manifest.preprocess.size });
        let mut all = Self::load(root);
        let same = |s: &&Suggestion| {
            s.source_sha256 == source_sha256 && s.model_sha256 == pkg.manifest.sha256 && s.params == params && s.status != Status::Rejected && root.join(&s.output).is_file()
        };
        if let Some(s) = all.items.iter().find(same) {
            progress(1.0)?;
            return Ok(s.clone());
        }
        let img = image::open(&src).map_err(|e| format!("no se pudo abrir {source}: {e}"))?.to_rgba8();
        let mask = crate::run::segment(pkg, &img, progress)?;
        let out = crate::run::apply_mask(&img, &mask);
        let mut png = Vec::new();
        out.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| e.to_string())?;
        let stem = Path::new(source).file_stem().and_then(|s| s.to_str()).unwrap_or("imagen");
        let stem: String = stem.chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_').take(40).collect();
        let output = format!("assets/derived/{stem}-sin-fondo-{}.png", &hex::encode(Sha256::digest(&png))[..8]);
        let path = inside(root, &output)?;
        fs::create_dir_all(path.parent().expect("has a parent")).map_err(|e| e.to_string())?;
        fs::write(&path, &png).map_err(|e| e.to_string())?;
        let s = Suggestion {
            id: uuid::Uuid::new_v4().simple().to_string()[..12].to_string(),
            task: Task::Segmentation,
            source: source.into(),
            source_sha256,
            model_id: pkg.manifest.id.clone(),
            model_version: pkg.manifest.version.clone(),
            model_sha256: pkg.manifest.sha256.clone(),
            runtime: crate::RUNTIME.into(),
            params,
            output,
            status: Status::Pending,
        };
        all.items.push(s.clone());
        all.save(root)?;
        Ok(s)
    }
}

/// One undo step that puts the result in place of the source in every image
/// that shows it. The Roblox id is cleared: the new picture must be uploaded.
pub fn accept_command(doc: &creativity_document::Document, s: &Suggestion) -> Option<creativity_commands::Command> {
    use creativity_commands::Command;
    let mut commands = Vec::new();
    for n in doc.nodes.values().filter(|n| n.meta.local_image.as_deref() == Some(s.source.as_str())) {
        let mut meta = n.meta.clone();
        meta.local_image = Some(s.output.clone());
        commands.push(Command::SetMeta { id: n.id.clone(), meta });
        if n.get("Image").is_some() {
            commands.push(Command::SetProperty { id: n.id.clone(), property: "Image".into(), value: None });
        }
    }
    (!commands.is_empty()).then(|| Command::Group { label: format!("Aplicar sugerencia de {}", s.model_id), commands })
}
