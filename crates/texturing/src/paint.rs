//! M02: multichannel 3D painting stored as reproducible strokes in the recipe.
use crate::layers::Surface;
use crate::math::*;
use crate::mesh::Mesh;
use serde::{Deserialize, Serialize};

/// Brush shape shared by every dab of a stroke.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Brush {
    /// Radius in UV units.
    pub radius: f32,
    /// 0 = soft falloff, 1 = hard edge.
    pub hardness: f32,
    /// Dab spacing as a fraction of the radius.
    pub spacing: f32,
    /// Overall strength multiplied by pressure.
    pub flow: f32,
    /// Seed for position/size jitter (reproducible).
    pub seed: u32,
    /// Jitter amount as a fraction of the radius (0 = none).
    pub jitter: f32,
}

impl Default for Brush {
    fn default() -> Self { Brush { radius: 0.05, hardness: 0.5, spacing: 0.25, flow: 1.0, seed: 0, jitter: 0.0 } }
}

/// Values written by a stroke; `None` leaves the channel untouched.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct PaintChannels {
    /// sRGB color.
    pub base_color: Option<V3>,
    pub roughness: Option<f32>,
    pub metallic: Option<f32>,
    pub height: Option<f32>,
}

/// One input sample of a stroke: UV position and pen pressure in [0,1].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StrokePoint {
    pub uv: [f32; 2],
    pub pressure: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaintStroke {
    pub brush: Brush,
    pub channels: PaintChannels,
    pub points: Vec<StrokePoint>,
}

/// A stamped dab (derived from a stroke; not stored).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dab {
    pub uv: [f32; 2],
    pub radius: f32,
    pub strength: f32,
}

fn hash01(seed: u32, i: u32, k: u32) -> f32 {
    let mut h = seed.wrapping_mul(0x9E37_79B9) ^ i.wrapping_mul(0x85EB_CA6B) ^ k.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846C_A68B);
    h ^= h >> 16;
    (h & 0x00FF_FFFF) as f32 / 0x00FF_FFFF as f32
}

impl PaintStroke {
    pub fn new(brush: Brush, channels: PaintChannels, points: Vec<StrokePoint>) -> Self {
        PaintStroke { brush, channels, points }
    }

    /// Builds a stroke from 3D points on the mesh surface (closest triangle -> interpolated UV).
    pub fn from_mesh_points(mesh: &Mesh, brush: Brush, channels: PaintChannels, points: &[(V3, f32)]) -> Self {
        let pts = points.iter().filter_map(|&(p, pressure)| surface_uv(mesh, p).map(|uv| StrokePoint { uv, pressure })).collect();
        PaintStroke { brush, channels, points: pts }
    }

    /// Dabs along the polyline at `spacing * radius`, with seeded jitter.
    pub fn dabs(&self) -> Vec<Dab> {
        let b = &self.brush;
        let step = (b.spacing.max(0.01) * b.radius.max(1e-6)).max(1e-5);
        let mut out = Vec::new();
        let push = |uv: [f32; 2], pressure: f32, out: &mut Vec<Dab>| {
            let i = out.len() as u32;
            let j = b.jitter * b.radius;
            let uv = [uv[0] + (hash01(b.seed, i, 0) * 2.0 - 1.0) * j, uv[1] + (hash01(b.seed, i, 1) * 2.0 - 1.0) * j];
            let p = pressure.clamp(0.0, 1.0);
            out.push(Dab { uv, radius: b.radius * (0.5 + 0.5 * p), strength: (b.flow * p).clamp(0.0, 1.0) });
        };
        let Some(first) = self.points.first() else { return out };
        push(first.uv, first.pressure, &mut out);
        let mut carry = 0.0f32;
        for w in self.points.windows(2) {
            let (a, c) = (w[0], w[1]);
            let d = [c.uv[0] - a.uv[0], c.uv[1] - a.uv[1]];
            let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
            let mut s = step - carry;
            while s <= len {
                let t = s / len;
                push([a.uv[0] + d[0] * t, a.uv[1] + d[1] * t], lerp(a.pressure, c.pressure, t), &mut out);
                s += step;
            }
            carry = len - (s - step);
        }
        out
    }

    /// Coverage of the stroke at `uv` in [0,1] (dabs accumulate like layered stamps).
    pub fn coverage(&self, uv: [f32; 2]) -> f32 {
        let hard = self.brush.hardness.clamp(0.0, 1.0);
        // Cheap bounding-box reject before stamping dabs.
        let m = self.brush.radius * (1.0 + self.brush.jitter.abs());
        let (lo, hi) = self.points.iter().fold(([f32::MAX; 2], [f32::MIN; 2]), |(lo, hi), p| ([lo[0].min(p.uv[0]), lo[1].min(p.uv[1])], [hi[0].max(p.uv[0]), hi[1].max(p.uv[1])]));
        if self.points.is_empty() || (uv[0] < lo[0] - m || uv[0] > hi[0] + m || uv[1] < lo[1] - m || uv[1] > hi[1] + m) { return 0.0; }
        let mut keep = 1.0f32;
        for d in self.dabs() {
            let (dx, dy) = (uv[0] - d.uv[0], uv[1] - d.uv[1]);
            let r = (dx * dx + dy * dy).sqrt() / d.radius.max(1e-6);
            if r >= 1.0 { continue; }
            let f = if hard >= 1.0 { 1.0 } else { 1.0 - smoothstep(hard, 1.0, r) };
            keep *= 1.0 - f * d.strength;
        }
        1.0 - keep
    }

    /// Applies the stroke to a surface sample.
    pub fn apply(&self, s: &mut Surface, uv: [f32; 2]) {
        let w = self.coverage(uv);
        if w <= 0.0 { return; }
        let c = &self.channels;
        if let Some(col) = c.base_color {
            let lin = lerp3(s.base_color.map(srgb_to_linear), col.map(srgb_to_linear), w);
            s.base_color = lin.map(linear_to_srgb);
        }
        if let Some(v) = c.roughness { s.roughness = lerp(s.roughness, v, w); }
        if let Some(v) = c.metallic { s.metallic = lerp(s.metallic, v, w); }
        if let Some(v) = c.height { s.height = lerp(s.height, v, w); }
    }
}

/// Paint layer on top of the stack, with per-stroke undo/redo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaintLayer {
    pub strokes: Vec<PaintStroke>,
    /// Undone strokes, most recent last.
    #[serde(default)]
    pub redo: Vec<PaintStroke>,
    #[serde(default = "yes")]
    pub visible: bool,
}

fn yes() -> bool { true }

impl Default for PaintLayer {
    fn default() -> Self { PaintLayer { strokes: Vec::new(), redo: Vec::new(), visible: true } }
}

impl PaintLayer {
    pub fn is_empty(&self) -> bool { self.strokes.is_empty() }
    pub fn add(&mut self, s: PaintStroke) { self.strokes.push(s); self.redo.clear(); }
    pub fn undo(&mut self) -> bool {
        match self.strokes.pop() { Some(s) => { self.redo.push(s); true } None => false }
    }
    pub fn redo(&mut self) -> bool {
        match self.redo.pop() { Some(s) => { self.strokes.push(s); true } None => false }
    }
    pub fn apply(&self, s: &mut Surface, uv: [f32; 2]) {
        if !self.visible { return; }
        for st in &self.strokes { st.apply(s, uv); }
    }
}

/// UV of the closest surface point of `mesh` to `p`.
pub fn surface_uv(mesh: &Mesh, p: V3) -> Option<[f32; 2]> {
    if mesh.uvs.len() != mesh.positions.len() { return None; }
    let mut best: Option<(f32, [f32; 2])> = None;
    for f in 0..mesh.triangle_count() {
        let t = mesh.tri(f);
        let (q, bc) = closest_on_triangle(p, mesh.positions[t[0]], mesh.positions[t[1]], mesh.positions[t[2]]);
        let d = length(sub(q, p));
        if best.is_none_or(|(bd, _)| d < bd) {
            let uv = [0, 1].map(|k| mesh.uvs[t[0]][k] * bc[0] + mesh.uvs[t[1]][k] * bc[1] + mesh.uvs[t[2]][k] * bc[2]);
            best = Some((d, uv));
        }
    }
    best.map(|b| b.1)
}

/// Closest point on triangle (Ericson) with barycentrics.
fn closest_on_triangle(p: V3, a: V3, b: V3, c: V3) -> (V3, V3) {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 { return (a, [1.0, 0.0, 0.0]); }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 { return (b, [0.0, 1.0, 0.0]); }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (add(a, scale(ab, v)), [1.0 - v, v, 0.0]);
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 { return (c, [0.0, 0.0, 1.0]); }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (add(a, scale(ac, w)), [1.0 - w, 0.0, w]);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (add(b, scale(sub(c, b), w)), [0.0, 1.0 - w, w]);
    }
    let denom = 1.0 / (va + vb + vc);
    let (v, w) = (vb * denom, vc * denom);
    (add(add(a, scale(ab, v)), scale(ac, w)), [1.0 - v - w, v, w])
}
