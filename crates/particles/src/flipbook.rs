//! Flipbook generator (H12): capture RGBA frames, pack a padded atlas in a
//! Studio-supported layout, check cell borders, play back and export PNG.
use crate::math::Vec3;
use crate::particle::Particle;
use crate::sim::Simulation;
use crate::volume::{RgbaImage, SmokeCamera, SmokeGrid, ViewAxis};
use serde::{Deserialize, Serialize};

/// Max texture side accepted for Studio flipbooks.
pub const STUDIO_MAX_ATLAS: u32 = 1024;

/// Layouts accepted by `ParticleEmitter.FlipbookLayout` in Roblox Studio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlipbookLayout {
    Grid2x2,
    Grid4x4,
    Grid8x8,
}

impl FlipbookLayout {
    pub const ALL: [FlipbookLayout; 3] = [FlipbookLayout::Grid2x2, FlipbookLayout::Grid4x4, FlipbookLayout::Grid8x8];
    pub fn columns(self) -> u32 {
        match self {
            FlipbookLayout::Grid2x2 => 2,
            FlipbookLayout::Grid4x4 => 4,
            FlipbookLayout::Grid8x8 => 8,
        }
    }
    pub fn cells(self) -> usize {
        (self.columns() * self.columns()) as usize
    }
    /// Enum name as written in Studio (Enum.ParticleFlipbookLayout).
    pub fn studio_name(self) -> &'static str {
        match self {
            FlipbookLayout::Grid2x2 => "Grid2x2",
            FlipbookLayout::Grid4x4 => "Grid4x4",
            FlipbookLayout::Grid8x8 => "Grid8x8",
        }
    }
    /// Smallest layout holding `frames` cells (None if more than 64).
    pub fn for_frames(frames: usize) -> Option<FlipbookLayout> {
        Self::ALL.into_iter().find(|l| l.cells() >= frames)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FlipbookSettings {
    pub layout: FlipbookLayout,
    /// Atlas side in pixels (power of two, <= 1024).
    pub atlas_size: u32,
    /// Transparent pixels reserved on each side of every cell.
    pub padding: u32,
    /// Border alpha above this triggers a warning.
    pub edge_alpha_threshold: u8,
}

impl Default for FlipbookSettings {
    fn default() -> Self {
        Self { layout: FlipbookLayout::Grid4x4, atlas_size: 512, padding: 2, edge_alpha_threshold: 8 }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlipbookError {
    NoFrames,
    /// Atlas side not a power of two or above the Studio limit.
    InvalidAtlasSize(u32),
    /// Padding leaves no room for the cell image.
    PaddingTooLarge { padding: u32, cell: u32 },
}

impl std::fmt::Display for FlipbookError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FlipbookError::NoFrames => write!(f, "no hay fotogramas que empaquetar"),
            FlipbookError::InvalidAtlasSize(s) => {
                write!(f, "tamaño de atlas {s} no admitido: debe ser potencia de dos y como máximo {STUDIO_MAX_ATLAS}")
            }
            FlipbookError::PaddingTooLarge { padding, cell } => {
                write!(f, "el margen {padding} no deja sitio en celdas de {cell} píxeles")
            }
        }
    }
}

impl std::error::Error for FlipbookError {}

/// Cell whose border is not transparent (the image would bleed into neighbours).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EdgeWarning {
    pub cell: usize,
    pub max_alpha: u8,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Flipbook {
    pub settings: FlipbookSettings,
    pub atlas: RgbaImage,
    /// Inner (drawable) cell size in pixels.
    pub cell_inner: u32,
    /// Number of cells actually used (<= layout cells).
    pub frame_count: usize,
    pub warnings: Vec<EdgeWarning>,
}

/// Nearest-neighbour resize.
pub fn resize_nearest(img: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    let mut out = RgbaImage::new(w, h);
    if img.width == 0 || img.height == 0 {
        return out;
    }
    for y in 0..h {
        for x in 0..w {
            let sx = ((x as u64 * img.width as u64) / w as u64) as u32;
            let sy = ((y as u64 * img.height as u64) / h as u64) as u32;
            out.set(x, y, img.get(sx.min(img.width - 1), sy.min(img.height - 1)));
        }
    }
    out
}

/// Max alpha found on the 1-pixel border of a frame.
pub fn border_alpha(img: &RgbaImage) -> u8 {
    let mut m = 0u8;
    for x in 0..img.width {
        m = m.max(img.get(x, 0)[3]).max(img.get(x, img.height - 1)[3]);
    }
    for y in 0..img.height {
        m = m.max(img.get(0, y)[3]).max(img.get(img.width - 1, y)[3]);
    }
    m
}

impl Flipbook {
    /// Pack frames. If there are more frames than cells they are resampled evenly in time.
    pub fn build(frames: &[RgbaImage], settings: FlipbookSettings) -> Result<Flipbook, FlipbookError> {
        if frames.is_empty() {
            return Err(FlipbookError::NoFrames);
        }
        let size = settings.atlas_size;
        if size == 0 || !size.is_power_of_two() || size > STUDIO_MAX_ATLAS {
            return Err(FlipbookError::InvalidAtlasSize(size));
        }
        let cols = settings.layout.columns();
        let cell = size / cols;
        if 2 * settings.padding >= cell {
            return Err(FlipbookError::PaddingTooLarge { padding: settings.padding, cell });
        }
        let inner = cell - 2 * settings.padding;
        let cells = settings.layout.cells();
        let picked: Vec<&RgbaImage> = if frames.len() <= cells {
            frames.iter().collect()
        } else {
            (0..cells).map(|c| &frames[c * frames.len() / cells]).collect()
        };
        let mut atlas = RgbaImage::new(size, size);
        let mut warnings = Vec::new();
        for (n, f) in picked.iter().enumerate() {
            let img = if f.width == inner && f.height == inner { (*f).clone() } else { resize_nearest(f, inner, inner) };
            let b = border_alpha(&img);
            if b > settings.edge_alpha_threshold {
                warnings.push(EdgeWarning {
                    cell: n,
                    max_alpha: b,
                    message: format!("La celda {n} tiene borde no transparente (alfa {b}); puede verse cortada o sangrar en la vecina."),
                });
            }
            let (ox, oy) = ((n as u32 % cols) * cell + settings.padding, (n as u32 / cols) * cell + settings.padding);
            for y in 0..inner {
                for x in 0..inner {
                    atlas.set(ox + x, oy + y, img.get(x, y));
                }
            }
        }
        Ok(Flipbook { settings, atlas, cell_inner: inner, frame_count: picked.len(), warnings })
    }
    /// Cell shown at time `t` for an animation lasting `duration` seconds.
    pub fn cell_at(&self, t: f32, duration: f32, looped: bool) -> usize {
        let n = self.frame_count.max(1);
        if duration <= 0.0 {
            return 0;
        }
        let u = t / duration;
        let u = if looped { u.rem_euclid(1.0) } else { u.clamp(0.0, 1.0 - 1e-6) };
        ((u * n as f32) as usize).min(n - 1)
    }
    /// Inner UV rectangle (u0, v0, u1, v1) of a cell, v down.
    pub fn cell_uv(&self, cell: usize) -> [f32; 4] {
        let cols = self.settings.layout.columns();
        let cs = self.settings.atlas_size / cols;
        let s = self.settings.atlas_size as f32;
        let x = (cell as u32 % cols) * cs + self.settings.padding;
        let y = (cell as u32 / cols) * cs + self.settings.padding;
        [x as f32 / s, y as f32 / s, (x + self.cell_inner) as f32 / s, (y + self.cell_inner) as f32 / s]
    }
    /// Copy of the inner image of a cell (playback / preview).
    pub fn cell_image(&self, cell: usize) -> RgbaImage {
        let cols = self.settings.layout.columns();
        let cs = self.settings.atlas_size / cols;
        let (ox, oy) = ((cell as u32 % cols) * cs + self.settings.padding, (cell as u32 / cols) * cs + self.settings.padding);
        let mut out = RgbaImage::new(self.cell_inner, self.cell_inner);
        for y in 0..self.cell_inner {
            for x in 0..self.cell_inner {
                out.set(x, y, self.atlas.get(ox + x, oy + y));
            }
        }
        out
    }
    /// Frame at time t.
    pub fn frame_at(&self, t: f32, duration: f32, looped: bool) -> RgbaImage {
        self.cell_image(self.cell_at(t, duration, looped))
    }
    pub fn to_png(&self) -> Vec<u8> {
        encode_png(&self.atlas)
    }
    pub fn write_png(&self, path: &std::path::Path) -> std::io::Result<()> {
        std::fs::write(path, self.to_png())
    }
}

/// Orthographic particle splat camera.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ParticleCamera {
    pub axis: ViewAxis,
    pub center: Vec3,
    /// Half-width of the visible square in world units.
    pub half_extent: f32,
    pub width: u32,
    pub height: u32,
}

/// Render particles as soft discs (alpha fades with age), "over" compositing.
pub fn render_particles(particles: &[Particle], cam: &ParticleCamera) -> RgbaImage {
    let (w, h) = (cam.width, cam.height);
    let mut acc = vec![[0f32; 4]; (w * h) as usize];
    let scale = w as f32 / (2.0 * cam.half_extent.max(1e-6));
    for p in particles {
        let d = p.position - cam.center;
        let (u, v) = match cam.axis {
            ViewAxis::Front => (d.x, d.y),
            ViewAxis::Top => (d.x, -d.z),
            ViewAxis::Side => (-d.z, d.y),
        };
        let cx = w as f32 * 0.5 + u * scale;
        let cy = h as f32 * 0.5 - v * scale;
        let r = (p.size * 0.5 * scale).max(0.75);
        let fade = 1.0 - p.normalized_age();
        let (x0, x1) = ((cx - r).floor().max(0.0) as i64, (cx + r).ceil().min(w as f32 - 1.0) as i64);
        let (y0, y1) = ((cy - r).floor().max(0.0) as i64, (cy + r).ceil().min(h as f32 - 1.0) as i64);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let dd = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt() / r;
                if dd >= 1.0 {
                    continue;
                }
                let a = (p.color[3] * fade * (1.0 - dd)).clamp(0.0, 1.0);
                let c = &mut acc[(y as u32 * w + x as u32) as usize];
                for k in 0..3 {
                    c[k] = p.color[k] * a + c[k] * (1.0 - a);
                }
                c[3] = a + c[3] * (1.0 - a);
            }
        }
    }
    let mut img = RgbaImage::new(w, h);
    let to8 = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    for (i, c) in acc.iter().enumerate() {
        let un = if c[3] > 1e-6 { 1.0 / c[3] } else { 0.0 };
        img.pixels[i * 4..i * 4 + 4].copy_from_slice(&[to8(c[0] * un), to8(c[1] * un), to8(c[2] * un), to8(c[3])]);
    }
    img
}

/// Capture `frames` frames of a particle simulation, `steps_per_frame` steps apart.
pub fn capture_particles(sim: &mut Simulation, frames: usize, steps_per_frame: u64, cam: &ParticleCamera) -> Vec<RgbaImage> {
    (0..frames)
        .map(|_| {
            sim.run(steps_per_frame);
            render_particles(&sim.state.particles, cam)
        })
        .collect()
}

/// Capture `frames` frames of a smoke grid.
pub fn capture_smoke(grid: &mut SmokeGrid, dt: f32, frames: usize, steps_per_frame: usize, cam: &SmokeCamera) -> Vec<RgbaImage> {
    (0..frames)
        .map(|_| {
            for _ in 0..steps_per_frame {
                grid.step(dt);
            }
            grid.capture_with(cam)
        })
        .collect()
}

/// Composite `top` over `bottom` (same size) — e.g. sparks over smoke.
pub fn composite_over(bottom: &RgbaImage, top: &RgbaImage) -> RgbaImage {
    let mut out = bottom.clone();
    for (o, t) in out.pixels.chunks_mut(4).zip(top.pixels.chunks(4)) {
        let ta = t[3] as f32 / 255.0;
        let ba = o[3] as f32 / 255.0;
        let a = ta + ba * (1.0 - ta);
        for k in 0..3 {
            let c = if a > 0.0 { (t[k] as f32 * ta + o[k] as f32 * ba * (1.0 - ta)) / a } else { 0.0 };
            o[k] = c.round().clamp(0.0, 255.0) as u8;
        }
        o[3] = (a * 255.0).round() as u8;
    }
    out
}

// --- PNG I/O (via the `png` crate: compressed output, any input format) ---

/// Encode an RGBA image as compressed PNG.
pub fn encode_png(img: &RgbaImage) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = ::png::Encoder::new(&mut out, img.width, img.height);
        enc.set_color(::png::ColorType::Rgba);
        enc.set_depth(::png::BitDepth::Eight);
        enc.set_compression(::png::Compression::Balanced);
        // Writing into a Vec only fails on invalid dimensions/sizes, which RgbaImage rules out.
        let mut w = enc.write_header().expect("cabecera PNG válida");
        w.write_image_data(&img.pixels).expect("datos PNG válidos");
        w.finish().expect("PNG terminado");
    }
    out
}

/// Decode any PNG (palette, gray, gray+alpha, RGB, RGBA, 16-bit, interlaced) to RGBA8.
pub fn decode_png(data: &[u8]) -> Result<RgbaImage, String> {
    let mut dec = ::png::Decoder::new(std::io::Cursor::new(data));
    dec.set_transformations(::png::Transformations::EXPAND | ::png::Transformations::STRIP_16);
    let mut reader = dec.read_info().map_err(|e| e.to_string())?;
    let size = reader.output_buffer_size().ok_or("PNG demasiado grande")?;
    let mut buf = vec![0u8; size];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    buf.truncate(info.buffer_size());
    let pixels: Vec<u8> = match info.color_type {
        ::png::ColorType::Rgba => buf,
        ::png::ColorType::Rgb => buf.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        ::png::ColorType::GrayscaleAlpha => buf.chunks(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        ::png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        ::png::ColorType::Indexed => return Err("paleta PNG sin expandir".into()),
    };
    let mut img = RgbaImage::new(info.width, info.height);
    if pixels.len() != img.pixels.len() {
        return Err("tamaño de datos PNG incorrecto".into());
    }
    img.pixels = pixels;
    Ok(img)
}

/// Decode a PNG to RGBA8 (kept for compatibility; now accepts any PNG, compressed or not).
pub fn decode_stored_png(data: &[u8]) -> Option<RgbaImage> {
    decode_png(data).ok()
}

#[cfg(test)]
mod png_tests {
    use super::*;

    fn make(w: u32, h: u32, ct: ::png::ColorType, depth: ::png::BitDepth, data: &[u8], plte: Option<(&[u8], &[u8])>) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut e = ::png::Encoder::new(&mut out, w, h);
            e.set_color(ct);
            e.set_depth(depth);
            if let Some((p, t)) = plte {
                e.set_palette(p.to_vec());
                e.set_trns(t.to_vec());
            }
            e.write_header().unwrap().write_image_data(data).unwrap();
        }
        out
    }

    #[test]
    fn decodes_compressed_color_types() {
        use ::png::{BitDepth::*, ColorType::*};
        assert_eq!(decode_png(&make(1, 1, Grayscale, Eight, &[5], None)).unwrap().pixels, vec![5, 5, 5, 255]);
        assert_eq!(decode_png(&make(1, 1, GrayscaleAlpha, Eight, &[5, 6], None)).unwrap().pixels, vec![5, 5, 5, 6]);
        assert_eq!(decode_png(&make(1, 1, Rgb, Sixteen, &[1, 0, 2, 0, 3, 0], None)).unwrap().pixels, vec![1, 2, 3, 255]);
        assert_eq!(decode_png(&make(2, 1, Indexed, Eight, &[0, 1], Some((&[9, 8, 7, 1, 2, 3], &[0])))).unwrap().pixels, vec![9, 8, 7, 0, 1, 2, 3, 255]);
    }

    #[test]
    fn roundtrip_and_smaller_than_raw() {
        let mut img = RgbaImage::new(64, 64);
        for (i, p) in img.pixels.iter_mut().enumerate() {
            *p = (i * 13 % 256) as u8;
        }
        assert_eq!(decode_png(&encode_png(&img)).unwrap(), img);
        let mut flat = RgbaImage::new(128, 128);
        flat.pixels.iter_mut().for_each(|p| *p = 77);
        let bytes = encode_png(&flat);
        assert!(bytes.len() < flat.pixels.len() / 10);
        assert_eq!(decode_stored_png(&bytes).unwrap(), flat);
    }
}
