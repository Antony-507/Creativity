//! M10: on-disk material library (recipe + thumbnail + parameters + provenance + required files).
use crate::layers::{GeometrySample, Recipe};
use crate::math::*;
use crate::{Result, TexturingError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Origin {
    Own,
    External { source: String, license: String, conditions: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Provenance {
    pub author: String,
    pub origin: Origin,
    pub created: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialEntry {
    pub id: String,
    pub name: String,
    pub recipe: Recipe,
    pub parameters: BTreeMap<String, f64>,
    pub provenance: Provenance,
    /// Paths relative to the entry folder.
    pub required_files: Vec<String>,
}

/// RGBA8 thumbnail.
#[derive(Debug, Clone, PartialEq)]
pub struct Thumbnail {
    pub size: u32,
    pub rgba: Vec<u8>,
}

/// Shaded sphere preview of a recipe (UV projection over the sphere).
pub fn render_thumbnail(recipe: &Recipe, size: u32) -> Thumbnail {
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    let light = normalize([0.4, 0.6, 0.7]);
    for y in 0..size {
        for x in 0..size {
            let px = (x as f32 + 0.5) / size as f32 * 2.0 - 1.0;
            let py = 1.0 - (y as f32 + 0.5) / size as f32 * 2.0;
            let r2 = px * px + py * py;
            if r2 > 1.0 { rgba.extend_from_slice(&[0, 0, 0, 0]); continue; }
            let n = [px, py, (1.0 - r2).sqrt()];
            let uv = [0.5 + n[0].atan2(n[2]) / std::f32::consts::TAU, 0.5 + n[1].asin() / std::f32::consts::PI];
            let s = recipe.sample(&GeometrySample { position: n, normal: n, uv, ..Default::default() });
            let lit = 0.15 + 0.85 * dot(n, light).max(0.0);
            let c = s.base_color.map(|c| linear_to_srgb(srgb_to_linear(c) * lit));
            rgba.extend(c.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8));
            rgba.push(255);
        }
    }
    Thumbnail { size, rgba }
}

pub struct MaterialLibrary {
    pub root: PathBuf,
}

fn check_id(id: &str) -> Result<()> {
    let ok = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if ok { Ok(()) } else { Err(TexturingError::MaterialId(id.into())) }
}

impl MaterialLibrary {
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        std::fs::create_dir_all(&root)?;
        Ok(MaterialLibrary { root })
    }

    pub fn entry_dir(&self, id: &str) -> Result<PathBuf> { check_id(id)?; Ok(self.root.join(id)) }

    /// Writes `material.json`, `thumbnail.png` (RGBA, alpha kept) and a legacy
    /// `thumbnail.ppm` (alpha dropped) into `<root>/<id>/`.
    pub fn save(&self, entry: &MaterialEntry, thumb: &Thumbnail) -> Result<PathBuf> {
        let dir = self.entry_dir(&entry.id)?;
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("material.json"), serde_json::to_string_pretty(entry)?)?;
        crate::png::write_png(&dir.join("thumbnail.png"), thumb.size, thumb.size, crate::png::PngColor::Rgba, &thumb.rgba)?;
        let mut ppm = format!("P6\n{} {}\n255\n", thumb.size, thumb.size).into_bytes();
        for px in thumb.rgba.chunks(4) { ppm.extend_from_slice(&px[..3]); }
        std::fs::write(dir.join("thumbnail.ppm"), ppm)?;
        Ok(dir)
    }

    /// Reads `thumbnail.png`, falling back to a legacy `thumbnail.ppm` (opaque alpha).
    pub fn load_thumbnail(&self, id: &str) -> Result<Thumbnail> {
        let dir = self.entry_dir(id)?;
        let png = dir.join("thumbnail.png");
        if png.exists() {
            let d = crate::png::decode_png(&std::fs::read(png)?)?;
            let rgba = match d.color {
                crate::png::PngColor::Rgba => d.pixels,
                crate::png::PngColor::Rgb => d.pixels.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
                crate::png::PngColor::Gray => d.pixels.iter().flat_map(|&g| [g, g, g, 255]).collect(),
            };
            return Ok(Thumbnail { size: d.width, rgba });
        }
        let ppm = dir.join("thumbnail.ppm");
        if !ppm.exists() { return Err(TexturingError::MaterialMissing(id.into())); }
        read_ppm(&std::fs::read(ppm)?)
    }

    pub fn load(&self, id: &str) -> Result<MaterialEntry> {
        let p = self.entry_dir(id)?.join("material.json");
        if !p.exists() { return Err(TexturingError::MaterialMissing(id.into())); }
        Ok(serde_json::from_str(&std::fs::read_to_string(p)?)?)
    }

    pub fn list(&self) -> Result<Vec<String>> {
        let mut ids = Vec::new();
        for e in std::fs::read_dir(&self.root)? {
            let e = e?;
            if e.path().join("material.json").exists() {
                ids.push(e.file_name().to_string_lossy().into_owned());
            }
        }
        ids.sort();
        Ok(ids)
    }

    /// Required files missing from the entry folder (also rejects paths escaping it).
    pub fn missing_files(&self, id: &str) -> Result<Vec<String>> {
        let entry = self.load(id)?;
        let dir = self.entry_dir(id)?;
        Ok(entry.required_files.into_iter().filter(|f| {
            let rel = Path::new(f);
            rel.is_absolute() || rel.components().any(|c| matches!(c, std::path::Component::ParentDir)) || !dir.join(rel).exists()
        }).collect())
    }

    /// Entries that use external resources, with their conditions.
    pub fn external_resources(&self) -> Result<Vec<(String, Origin)>> {
        let mut v = Vec::new();
        for id in self.list()? {
            let e = self.load(&id)?;
            if matches!(e.provenance.origin, Origin::External { .. }) { v.push((id, e.provenance.origin)); }
        }
        Ok(v)
    }
}

/// Parses a binary P6 PPM (legacy thumbnails).
fn read_ppm(b: &[u8]) -> Result<Thumbnail> {
    let bad = || TexturingError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, "miniatura PPM no válida"));
    let mut fields = Vec::new();
    let mut i = 0;
    while fields.len() < 4 && i < b.len() {
        while i < b.len() && b[i].is_ascii_whitespace() { i += 1; }
        if i < b.len() && b[i] == b'#' { while i < b.len() && b[i] != b'\n' { i += 1; } continue; }
        let s = i;
        while i < b.len() && !b[i].is_ascii_whitespace() { i += 1; }
        fields.push(std::str::from_utf8(&b[s..i]).map_err(|_| bad())?.to_string());
    }
    if fields.len() < 4 || fields[0] != "P6" { return Err(bad()); }
    let w: u32 = fields[1].parse().map_err(|_| bad())?;
    let h: u32 = fields[2].parse().map_err(|_| bad())?;
    let data = b.get(i + 1..i + 1 + (w * h * 3) as usize).ok_or_else(bad)?;
    Ok(Thumbnail { size: w, rgba: data.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect() })
}
