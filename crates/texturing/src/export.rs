//! M09: export presets (separate Studio maps or packed channels) written as PNG.
use crate::bake::{bake_recipe, BakeSettings, BakedTextures, Map};
use crate::inspector::NormalConvention;
use crate::layers::Recipe;
use crate::math::*;
use crate::mesh::Mesh;
use crate::png::{write_png, PngColor};
use crate::{Result, TexturingError};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Encoding of the color map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorSpace { Srgb, Linear }

/// Source of one packed channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChannelSource { Occlusion, Roughness, Metallic, Height, One, Zero }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PackedMap {
    /// File suffix, e.g. "ORM".
    pub suffix: String,
    pub r: ChannelSource,
    pub g: ChannelSource,
    pub b: ChannelSource,
    pub a: Option<ChannelSource>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ExportTarget {
    /// Roblox SurfaceAppearance: ColorMap, NormalMap, RoughnessMap, MetalnessMap.
    Studio,
    /// Color + normal plus packed linear maps (e.g. ORM).
    Packed { maps: Vec<PackedMap> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportPreset {
    pub name: String,
    pub target: ExportTarget,
    pub width: u32,
    pub height: u32,
    pub margin: u32,
    pub normal_convention: NormalConvention,
    pub color_space: ColorSpace,
}

impl ExportPreset {
    /// Roblox Studio SurfaceAppearance (OpenGL normals, sRGB color).
    pub fn studio(size: u32) -> Self {
        ExportPreset { name: "Studio".into(), target: ExportTarget::Studio, width: size, height: size, margin: 4, normal_convention: NormalConvention::OpenGl, color_space: ColorSpace::Srgb }
    }
    /// glTF-style ORM packing (R occlusion, G roughness, B metallic).
    pub fn orm(size: u32) -> Self {
        ExportPreset {
            name: "ORM".into(),
            target: ExportTarget::Packed { maps: vec![PackedMap { suffix: "ORM".into(), r: ChannelSource::Occlusion, g: ChannelSource::Roughness, b: ChannelSource::Metallic, a: None }] },
            width: size, height: size, margin: 4, normal_convention: NormalConvention::OpenGl, color_space: ColorSpace::Srgb,
        }
    }
    /// Unreal-style packing with DirectX normals.
    pub fn unreal(size: u32) -> Self {
        ExportPreset { name: "Unreal".into(), normal_convention: NormalConvention::DirectX, ..Self::orm(size) }
    }
}

/// One encoded image ready to write.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportedMap {
    pub file_name: String,
    pub width: u32,
    pub height: u32,
    pub color: PngColor,
    pub pixels: Vec<u8>,
}

fn q(v: f32) -> u8 { (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8 }

/// Encodes baked textures with the preset. `occlusion` defaults to 1 (open).
pub fn export_maps(t: &BakedTextures, p: &ExportPreset, prefix: &str, occlusion: Option<&Map<f32>>) -> Result<Vec<ExportedMap>> {
    let (w, h) = (t.base_color.width, t.base_color.height);
    if w != p.width || h != p.height { return Err(TexturingError::Resolution(w, h)); }
    if let Some(o) = occlusion { if o.width != w || o.height != h { return Err(TexturingError::Resolution(o.width, o.height)); } }
    let n = (w * h) as usize;
    let color: Vec<u8> = t.base_color.data.iter().flat_map(|c| {
        let c = match p.color_space { ColorSpace::Srgb => *c, ColorSpace::Linear => c.map(srgb_to_linear) };
        c.map(q)
    }).collect();
    let normal: Vec<u8> = t.normal.data.iter().flat_map(|nv| p.normal_convention.convert(normalize(*nv)).map(|c| q(c * 0.5 + 0.5))).collect();
    let gray = |m: &Map<f32>| m.data.iter().map(|&v| q(v)).collect::<Vec<u8>>();
    let img = |suffix: &str, color: PngColor, pixels: Vec<u8>| ExportedMap { file_name: format!("{prefix}_{suffix}.png"), width: w, height: h, color, pixels };
    let mut out = Vec::new();
    match &p.target {
        ExportTarget::Studio => {
            out.push(img("ColorMap", PngColor::Rgb, color));
            out.push(img("NormalMap", PngColor::Rgb, normal));
            out.push(img("RoughnessMap", PngColor::Gray, gray(&t.roughness)));
            out.push(img("MetalnessMap", PngColor::Gray, gray(&t.metallic)));
        }
        ExportTarget::Packed { maps } => {
            out.push(img("BaseColor", PngColor::Rgb, color));
            out.push(img("Normal", PngColor::Rgb, normal));
            let src = |s: ChannelSource, i: usize| match s {
                ChannelSource::Occlusion => occlusion.map_or(1.0, |o| o.data[i]),
                ChannelSource::Roughness => t.roughness.data[i],
                ChannelSource::Metallic => t.metallic.data[i],
                ChannelSource::Height => t.height.data[i],
                ChannelSource::One => 1.0,
                ChannelSource::Zero => 0.0,
            };
            for m in maps {
                let ch = if m.a.is_some() { 4 } else { 3 };
                let mut px = Vec::with_capacity(n * ch);
                for i in 0..n {
                    px.extend([q(src(m.r, i)), q(src(m.g, i)), q(src(m.b, i))]);
                    if let Some(a) = m.a { px.push(q(src(a, i))); }
                }
                out.push(img(&m.suffix, if ch == 4 { PngColor::Rgba } else { PngColor::Rgb }, px));
            }
        }
    }
    Ok(out)
}

/// Writes the maps into `dir` and returns the written paths.
pub fn write_exports(maps: &[ExportedMap], dir: &Path) -> Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    maps.iter().map(|m| {
        let path = dir.join(&m.file_name);
        write_png(&path, m.width, m.height, m.color, &m.pixels)?;
        Ok(path)
    }).collect()
}

/// Bakes the recipe at its stored preset (Studio 1024 if none) and writes the PNGs.
pub fn export_recipe(recipe: &Recipe, mesh: &Mesh, occlusion: Option<&[f32]>, dir: &Path) -> Result<Vec<PathBuf>> {
    let preset = recipe.export.clone().unwrap_or_else(|| ExportPreset::studio(1024));
    let t = bake_recipe(recipe, mesh, None, occlusion, &BakeSettings { width: preset.width, height: preset.height, margin: preset.margin })?;
    let prefix: String = recipe.name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    let prefix = if prefix.is_empty() { "material".to_string() } else { prefix };
    write_exports(&export_maps(&t, &preset, &prefix, None)?, dir)
}
