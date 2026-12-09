//! Model packages, their verification and the per-user registry.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use tract_onnx::prelude::*;

pub const MANIFEST: &str = "model.json";
pub const MODEL: &str = "model.onnx";
const SETTINGS: &str = "inference.json";
/// Largest model file accepted.
const MAX_MODEL: u64 = 512 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Task {
    /// Image → mask (1 = keep). The only task wired to the editor for now.
    Segmentation,
}

impl Task {
    pub fn label(self) -> &'static str {
        match self {
            Task::Segmentation => "Segmentación (imagen → máscara)",
        }
    }
}

/// How pixels become the input tensor (NCHW, RGB, float32).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preprocess {
    /// Per channel, applied as `(v / 255 - mean) / std`.
    #[serde(default = "zeros")]
    pub mean: [f32; 3],
    #[serde(default = "ones")]
    pub std: [f32; 3],
    /// Run in square tiles of this side (models that only look at nearby
    /// pixels). Mutually exclusive with `size`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile: Option<u32>,
    /// Fixed input `[height, width]`: the image is resized in and the mask
    /// resized back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[u32; 2]>,
}

fn zeros() -> [f32; 3] {
    [0.0; 3]
}
fn ones() -> [f32; 3] {
    [1.0; 3]
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub task: Task,
    pub description: String,
    /// SPDX id or licence name; required.
    pub license: String,
    /// Where it came from (URL, author or "generado por Creativity").
    pub source: String,
    /// SHA-256 of `model.onnx`, lowercase hex.
    pub sha256: String,
    pub input: String,
    pub output: String,
    pub preprocess: Preprocess,
    /// Output above this counts as "keep" when a hard mask is wanted.
    #[serde(default = "half")]
    pub threshold: f32,
    /// Peak memory the author measured, in MiB (informative).
    #[serde(default)]
    pub memory_mb: u32,
}

fn half() -> f32 {
    0.5
}

impl ModelManifest {
    fn check(&self) -> Result<(), String> {
        let id_ok = !self.id.is_empty() && self.id.len() <= 64 && self.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !id_ok {
            return Err(format!("identificador de modelo no válido: «{}»", self.id));
        }
        for (k, v) in [("licencia", &self.license), ("origen", &self.source), ("nombre", &self.name), ("versión", &self.version)] {
            if v.trim().is_empty() {
                return Err(format!("el paquete no declara {k}"));
            }
        }
        if self.sha256.len() != 64 || !self.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("el paquete no declara un SHA-256 válido".into());
        }
        let p = &self.preprocess;
        match (p.tile, p.size) {
            (Some(_), Some(_)) => return Err("usa «tile» o «size», no ambos".into()),
            (None, None) => return Err("falta «tile» o «size» en el preprocesado".into()),
            (Some(t), None) if !(16..=2048).contains(&t) => return Err("«tile» debe estar entre 16 y 2048".into()),
            (None, Some([h, w])) if !(8..=4096).contains(&h) || !(8..=4096).contains(&w) => return Err("«size» fuera de rango".into()),
            _ => {}
        }
        if p.std.iter().any(|s| *s == 0.0 || !s.is_finite()) || p.mean.iter().any(|m| !m.is_finite()) {
            return Err("«mean» y «std» deben ser números finitos y «std» distinto de 0".into());
        }
        Ok(())
    }
}

/// What the runtime found when loading the model.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ModelReport {
    pub runtime: String,
    pub opset: i64,
    pub operators: Vec<String>,
    pub device: String,
    pub memory_mb: u32,
    pub bytes: u64,
}

/// A package on disk whose checksum matched.
#[derive(Clone, Debug)]
pub struct ModelPackage {
    pub dir: PathBuf,
    pub manifest: ModelManifest,
}

pub(crate) fn sha256_file(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(hex::encode(Sha256::digest(&bytes)))
}

impl ModelPackage {
    /// Read the manifest and verify the checksum. Does not load the model.
    pub fn open(dir: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(dir.join(MANIFEST)).map_err(|e| format!("falta {MANIFEST} en {}: {e}", dir.display()))?;
        let manifest: ModelManifest = serde_json::from_str(&text).map_err(|e| format!("{MANIFEST} no es válido: {e}"))?;
        manifest.check()?;
        let model = dir.join(MODEL);
        let len = fs::metadata(&model).map_err(|e| format!("falta {MODEL}: {e}"))?.len();
        if len > MAX_MODEL {
            return Err(format!("el modelo pesa {} MiB; el máximo es {}", len >> 20, MAX_MODEL >> 20));
        }
        let found = sha256_file(&model)?;
        if !found.eq_ignore_ascii_case(&manifest.sha256) {
            return Err(format!("el SHA-256 de {MODEL} no coincide con el paquete (esperado {}, encontrado {found})", manifest.sha256));
        }
        Ok(Self { dir: dir.to_path_buf(), manifest })
    }

    pub fn model_path(&self) -> PathBuf {
        self.dir.join(MODEL)
    }

    /// Load with the runtime and check the declared input and output.
    pub fn validate(&self) -> Result<ModelReport, String> {
        let path = self.model_path();
        let proto = tract_onnx::onnx().proto_model_for_path(&path).map_err(|e| format!("no se pudo leer el ONNX: {e}"))?;
        let opset = proto.opset_import.iter().filter(|o| o.domain.is_empty() || o.domain == "ai.onnx").map(|o| o.version).max().unwrap_or(0);
        let graph = proto.graph.as_ref().ok_or("el ONNX no tiene grafo")?;
        let mut operators: Vec<String> = graph.node.iter().map(|n| n.op_type.clone()).collect();
        operators.sort();
        operators.dedup();
        let m = &self.manifest;
        if !graph.input.iter().any(|i| i.name == m.input) {
            return Err(format!("el modelo no tiene la entrada «{}»", m.input));
        }
        if !graph.output.iter().any(|o| o.name == m.output) {
            return Err(format!("el modelo no tiene la salida «{}»", m.output));
        }
        // Load for real: unsupported operators fail here, not at run time.
        crate::run::plan(self, 64, 64).map_err(|e| format!("el motor no admite este modelo: {e}"))?;
        let bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        Ok(ModelReport { runtime: crate::RUNTIME.into(), opset, operators, device: "CPU".into(), memory_mb: m.memory_mb, bytes })
    }
}

/// Opt-in switch, kept next to the installed models.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub enabled: bool,
}

/// Installed models of this user: `<dir>/<id>/model.{json,onnx}`.
#[derive(Clone, Debug)]
pub struct Registry {
    pub dir: PathBuf,
}

impl Registry {
    /// `%APPDATA%\Creativity\models` (or `$CREATIVITY_MODELS`).
    pub fn default_dir() -> PathBuf {
        if let Some(d) = std::env::var_os("CREATIVITY_MODELS") {
            return PathBuf::from(d);
        }
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(std::env::temp_dir);
        base.join("Creativity").join("models")
    }

    pub fn open_default() -> Self {
        Self { dir: Self::default_dir() }
    }

    pub fn settings(&self) -> Settings {
        fs::read_to_string(self.dir.join(SETTINGS)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn set_enabled(&self, enabled: bool) -> Result<(), String> {
        fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let json = serde_json::to_string_pretty(&Settings { enabled }).expect("serializable");
        fs::write(self.dir.join(SETTINGS), json).map_err(|e| e.to_string())
    }

    /// `Err(DISABLED)` unless the user turned assistance on.
    pub fn require_enabled(&self) -> Result<(), String> {
        if self.settings().enabled {
            Ok(())
        } else {
            Err(crate::DISABLED.into())
        }
    }

    /// Installed packages; broken ones come back as errors, not hidden.
    pub fn list(&self) -> Vec<Result<ModelPackage, (String, String)>> {
        let Ok(rd) = fs::read_dir(&self.dir) else { return vec![] };
        let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        dirs.into_iter()
            .map(|d| ModelPackage::open(&d).map_err(|e| (d.file_name().unwrap_or_default().to_string_lossy().into_owned(), e)))
            .collect()
    }

    pub fn get(&self, id: &str) -> Result<ModelPackage, String> {
        if id.contains(['/', '\\', '.']) {
            return Err(format!("identificador de modelo no válido: «{id}»"));
        }
        ModelPackage::open(&self.dir.join(id))
    }

    /// First valid package for a task.
    pub fn for_task(&self, task: Task) -> Option<ModelPackage> {
        self.list().into_iter().flatten().find(|p| p.manifest.task == task)
    }

    /// Verify, validate and copy a package from `src`. Returns its report.
    pub fn install(&self, src: &Path) -> Result<(ModelPackage, ModelReport), String> {
        let pkg = ModelPackage::open(src)?;
        let report = pkg.validate()?;
        let dst = self.dir.join(&pkg.manifest.id);
        if dst != src {
            fs::create_dir_all(&dst).map_err(|e| e.to_string())?;
            for f in [MANIFEST, MODEL] {
                fs::copy(src.join(f), dst.join(f)).map_err(|e| format!("{f}: {e}"))?;
            }
            for f in ["LICENSE", "LICENSE.txt", "README.md"] {
                if src.join(f).is_file() {
                    fs::copy(src.join(f), dst.join(f)).map_err(|e| format!("{f}: {e}"))?;
                }
            }
        }
        Ok((ModelPackage::open(&dst)?, report))
    }

    /// Delete an installed package (only its own folder).
    pub fn remove(&self, id: &str) -> Result<(), String> {
        let pkg = self.get(id)?;
        fs::remove_dir_all(&pkg.dir).map_err(|e| e.to_string())
    }
}
