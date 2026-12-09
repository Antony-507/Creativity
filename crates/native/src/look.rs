//! What surrounds the scene and how the image is developed: a gradient sky
//! or an HDRI environment map that lights the scene, then exposure and a
//! filmic curve that keeps bright highlights from clipping to flat white.

use crate::render::{RenderImage, V3};
use std::f32::consts::PI;
use std::path::Path;

/// The light that comes from everywhere a ray escapes to.
#[derive(Clone, Debug, PartialEq)]
pub enum Environment {
    /// A sky that goes from the horizon to the zenith, with the ground below
    /// and a glow around the sun. `sun_dir` points towards the sun.
    Sky { zenith: V3, horizon: V3, ground: V3, sun_dir: V3, sun: V3 },
    /// An equirectangular picture in linear RGB, as HDRI files are.
    /// `rotation` turns it around the vertical axis, in radians.
    Map { width: u32, height: u32, texels: Vec<V3>, intensity: f32, rotation: f32 },
}

fn mix(a: V3, b: V3, t: f32) -> V3 {
    a * (1.0 - t) + b * t
}

impl Environment {
    /// A clear daytime sky.
    pub fn day() -> Self {
        Environment::Sky { zenith: V3(0.25, 0.45, 0.9), horizon: V3(0.85, 0.9, 1.0), ground: V3(0.25, 0.22, 0.2), sun_dir: V3(0.4, 0.7, 0.3).norm(), sun: V3(20.0, 18.0, 15.0) }
    }

    /// Light arriving from direction `d` (unit, Y up).
    pub fn radiance(&self, d: V3) -> V3 {
        match self {
            Environment::Sky { zenith, horizon, ground, sun_dir, sun } => {
                let base = if d.1 >= 0.0 { mix(*horizon, *zenith, d.1.sqrt()) } else { mix(*horizon, *ground, (-d.1).sqrt().min(1.0) * 0.9 + 0.1) };
                let glow = d.dot(*sun_dir).max(0.0).powi(512) + 0.02 * d.dot(*sun_dir).max(0.0).powi(8);
                base + *sun * glow
            }
            Environment::Map { width, height, texels, intensity, rotation } => {
                let (w, h) = (*width as usize, *height as usize);
                if w == 0 || h == 0 || texels.len() < w * h {
                    return V3::default();
                }
                let u = (0.5 + d.0.atan2(-d.2) / (2.0 * PI) + rotation / (2.0 * PI)).rem_euclid(1.0);
                let v = d.1.clamp(-1.0, 1.0).acos() / PI;
                let (x, y) = (u * w as f32 - 0.5, (v * h as f32 - 0.5).clamp(0.0, h as f32 - 1.0));
                let (x0, y0) = (x.floor(), y.floor());
                let (fx, fy) = (x - x0, y - y0);
                let at = |x: f32, y: f32| texels[(y as usize).min(h - 1) * w + (x.rem_euclid(w as f32) as usize).min(w - 1)];
                let top = mix(at(x0, y0), at(x0 + 1.0, y0), fx);
                let bottom = mix(at(x0, y0 + 1.0), at(x0 + 1.0, y0 + 1.0), fx);
                mix(top, bottom, fy) * *intensity
            }
        }
    }

    /// The average light, for scenes rendered with direct light only.
    pub fn average(&self) -> V3 {
        let mut sum = V3::default();
        let n = 16;
        for i in 0..n {
            for j in 0..n {
                let (t, p) = ((i as f32 + 0.5) / n as f32, (j as f32 + 0.5) / n as f32 * 2.0 * PI);
                let y = 1.0 - 2.0 * t;
                let r = (1.0 - y * y).max(0.0).sqrt();
                sum = sum + self.radiance(V3(r * p.cos(), y, r * p.sin()));
            }
        }
        sum * (1.0 / (n * n) as f32)
    }

    /// An HDRI (`.hdr`) or an ordinary picture (PNG, JPEG, taken as sRGB).
    pub fn load(path: &Path, intensity: f32, rotation: f32) -> Result<Self, String> {
        let img = image::open(path).map_err(|e| format!("no se pudo leer {}: {e}", path.display()))?;
        let hdr = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("hdr"));
        let rgb = img.to_rgb32f();
        let (width, height) = rgb.dimensions();
        let lin = |c: f32| if hdr { c } else if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        let texels = rgb.pixels().map(|p| V3(lin(p.0[0]), lin(p.0[1]), lin(p.0[2]))).collect();
        Ok(Environment::Map { width, height, texels, intensity, rotation })
    }
}

/// How linear light becomes screen colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToneMap {
    /// Clipped at white, as before.
    Standard,
    /// A film-like curve (ACES fit): highlights roll off and keep their colour.
    #[default]
    Filmic,
}

/// Exposure in stops and the curve.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Develop {
    pub exposure: f32,
    pub tone: ToneMap,
}

fn aces(x: f32) -> f32 {
    let x = x.max(0.0);
    ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0.0, 1.0)
}

fn srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

impl RenderImage {
    /// 8-bit sRGB pixels after exposure and the curve.
    pub fn developed(&self, d: Develop) -> Vec<u8> {
        let k = 2f32.powf(d.exposure);
        self.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| {
                let f = |c: f32| {
                    let c = c * k;
                    let c = match d.tone {
                        ToneMap::Standard => c,
                        // The fit expects scene light scaled down a little.
                        ToneMap::Filmic => aces(c * 0.6),
                    };
                    (srgb(c) * 255.0 + 0.5) as u8
                };
                [f(p[0]), f(p[1]), f(p[2]), (p[3].clamp(0.0, 1.0) * 255.0 + 0.5) as u8]
            })
            .collect()
    }
}

fn write_png(path: &Path, w: u32, h: u32, rgba: Vec<u8>) -> Result<(), String> {
    let img = image::RgbaImage::from_raw(w, h, rgba).ok_or("tamaño de imagen inválido")?;
    img.save_with_format(path, image::ImageFormat::Png).map_err(|e| format!("no se pudo guardar {}: {e}", path.display()))
}

impl RenderImage {
    /// A PNG of the image as [`RenderImage::developed`] shows it.
    pub fn save_developed(&self, path: &Path, d: Develop) -> Result<(), String> {
        write_png(path, self.width, self.height, self.developed(d))
    }

    /// Values 0..1 straight to bytes, for data such as normals and depth.
    fn raw8(&self) -> Vec<u8> {
        self.rgba.iter().map(|c| (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect()
    }
}

impl crate::render::Passes {
    /// `<name>_color.png` (base colour), `<name>_normales.png` and
    /// `<name>_profundidad.png` (near is white) next to `base`.
    pub fn save(&self, base: &Path) -> Result<Vec<std::path::PathBuf>, String> {
        let stem = base.file_stem().and_then(|s| s.to_str()).unwrap_or("render");
        let dir = base.parent().unwrap_or(Path::new("."));
        let (w, h) = (self.albedo.width, self.albedo.height);
        let files = [
            (dir.join(format!("{stem}_color.png")), self.albedo.developed(Develop { exposure: 0.0, tone: ToneMap::Standard })),
            (dir.join(format!("{stem}_normales.png")), self.normal.raw8()),
            (dir.join(format!("{stem}_profundidad.png")), self.depth_image(w, h).raw8()),
        ];
        let mut out = Vec::new();
        for (p, bytes) in files {
            write_png(&p, w, h, bytes)?;
            out.push(p);
        }
        Ok(out)
    }
}
