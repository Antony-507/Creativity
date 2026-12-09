//! M03: procedural masks combined as a small expression tree.
use crate::math::{dot, lerp, smoothstep, V3};
use serde::{Deserialize, Serialize};

/// Inputs a mask can read at a sample point.
#[derive(Debug, Clone, Copy)]
pub struct MaskContext {
    /// Projection coordinate used by noise.
    pub coord: V3,
    /// Geometric normal (world, Y up).
    pub normal: V3,
    pub curvature: f32,
    /// 1 = fully open, 0 = fully occluded.
    pub occlusion: f32,
    pub material_id: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum CombineOp { Multiply, Add, Subtract, Max, Min, Screen }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Mask {
    Constant(f32),
    /// Seeded fractal value noise in [0,1].
    Noise { seed: u32, scale: f32, octaves: u32 },
    /// Angle from +Y in degrees, ramped between `min_deg` and `max_deg`.
    Slope { min_deg: f32, max_deg: f32 },
    /// Ramp over curvature (positive = convex).
    Curvature { min: f32, max: f32 },
    /// Ramp over cavity = 1 - occlusion.
    Occlusion { min: f32, max: f32 },
    Material { ids: Vec<u32> },
    Invert(Box<Mask>),
    Levels { input: Box<Mask>, low: f32, high: f32 },
    Combine { op: CombineOp, a: Box<Mask>, b: Box<Mask> },
    /// Grayscale map sampled bilinearly at `coord.xy` (the UV under UV projection).
    /// Row 0 is the top (v = 1); UVs wrap (repeat).
    Map { width: u32, height: u32, data: Vec<f32> },
}

impl Mask {
    /// Builds a `Mask::Map` from a baked scalar map.
    pub fn from_map(m: &crate::bake::Map<f32>) -> Mask {
        Mask::Map { width: m.width, height: m.height, data: m.data.clone() }
    }
}

fn sample_map(w: u32, h: u32, data: &[f32], u: f32, v: f32) -> f32 {
    if w == 0 || h == 0 || data.len() < (w * h) as usize { return 0.0; }
    let fx = (u - u.floor()) * w as f32 - 0.5;
    let fy = (1.0 - (v - v.floor())) * h as f32 - 0.5;
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    let at = |x: f32, y: f32| {
        let xi = (x as i64).rem_euclid(w as i64) as usize;
        let yi = (y as i64).rem_euclid(h as i64) as usize;
        data[yi * w as usize + xi]
    };
    lerp(lerp(at(x0, y0), at(x0 + 1.0, y0), tx), lerp(at(x0, y0 + 1.0), at(x0 + 1.0, y0 + 1.0), tx), ty)
}

fn ramp(x: f32, lo: f32, hi: f32) -> f32 {
    if (hi - lo).abs() < 1e-9 { return if x >= lo { 1.0 } else { 0.0 }; }
    ((x - lo) / (hi - lo)).clamp(0.0, 1.0)
}

fn hash(seed: u32, x: i32, y: i32, z: i32) -> f32 {
    let mut h = seed.wrapping_mul(0x9E37_79B9)
        ^ (x as u32).wrapping_mul(0x85EB_CA6B)
        ^ (y as u32).wrapping_mul(0xC2B2_AE35)
        ^ (z as u32).wrapping_mul(0x27D4_EB2F);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h & 0x00FF_FFFF) as f32 / 0x00FF_FFFF as f32
}

/// 3D value noise in [0,1].
pub fn value_noise(seed: u32, p: V3) -> f32 {
    let i = [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32];
    let f = [p[0] - p[0].floor(), p[1] - p[1].floor(), p[2] - p[2].floor()];
    let s = f.map(|t| t * t * (3.0 - 2.0 * t));
    let mut acc = 0.0;
    for c in 0..8 {
        let (dx, dy, dz) = (c & 1, (c >> 1) & 1, (c >> 2) & 1);
        let w = (if dx == 1 { s[0] } else { 1.0 - s[0] })
            * (if dy == 1 { s[1] } else { 1.0 - s[1] })
            * (if dz == 1 { s[2] } else { 1.0 - s[2] });
        acc += w * hash(seed, i[0] + dx, i[1] + dy, i[2] + dz);
    }
    acc
}

impl Mask {
    pub fn evaluate(&self, c: &MaskContext) -> f32 {
        let v = match self {
            Mask::Constant(v) => *v,
            Mask::Noise { seed, scale, octaves } => {
                let (mut sum, mut amp, mut norm, mut freq) = (0.0, 1.0, 0.0, *scale);
                for o in 0..(*octaves).max(1) {
                    let p = [c.coord[0] * freq, c.coord[1] * freq, c.coord[2] * freq];
                    sum += amp * value_noise(seed.wrapping_add(o), p);
                    norm += amp;
                    amp *= 0.5;
                    freq *= 2.0;
                }
                sum / norm
            }
            Mask::Slope { min_deg, max_deg } => {
                let ang = dot(crate::math::normalize(c.normal), [0.0, 1.0, 0.0]).clamp(-1.0, 1.0).acos().to_degrees();
                ramp(ang, *min_deg, *max_deg)
            }
            Mask::Curvature { min, max } => ramp(c.curvature, *min, *max),
            Mask::Occlusion { min, max } => ramp(1.0 - c.occlusion, *min, *max),
            Mask::Material { ids } => if ids.contains(&c.material_id) { 1.0 } else { 0.0 },
            Mask::Invert(m) => 1.0 - m.evaluate(c),
            Mask::Levels { input, low, high } => smoothstep(*low, *high, input.evaluate(c)),
            Mask::Map { width, height, data } => sample_map(*width, *height, data, c.coord[0], c.coord[1]),
            Mask::Combine { op, a, b } => {
                let (x, y) = (a.evaluate(c), b.evaluate(c));
                match op {
                    CombineOp::Multiply => x * y,
                    CombineOp::Add => x + y,
                    CombineOp::Subtract => x - y,
                    CombineOp::Max => x.max(y),
                    CombineOp::Min => x.min(y),
                    CombineOp::Screen => 1.0 - (1.0 - x) * (1.0 - y),
                }
            }
        };
        v.clamp(0.0, 1.0)
    }
}
