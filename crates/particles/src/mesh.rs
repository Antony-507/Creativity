use crate::math::{Rng, Vec3};
use serde::{Deserialize, Serialize};

/// Minimal triangle mesh used for emission, collision and scattering.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TriMesh {
    pub positions: Vec<Vec3>,
    pub indices: Vec<[u32; 3]>,
}

impl TriMesh {
    pub fn tri(&self, f: usize) -> (Vec3, Vec3, Vec3) {
        let [a, b, c] = self.indices[f];
        (self.positions[a as usize], self.positions[b as usize], self.positions[c as usize])
    }
    pub fn face_area(&self, f: usize) -> f32 {
        let (a, b, c) = self.tri(f);
        (b - a).cross(c - a).length() * 0.5
    }
    pub fn face_normal(&self, f: usize) -> Vec3 {
        let (a, b, c) = self.tri(f);
        (b - a).cross(c - a).normalize()
    }
    pub fn total_area(&self) -> f32 {
        (0..self.indices.len()).map(|f| self.face_area(f)).sum()
    }
    /// Axis-aligned quad in XZ plane centered at origin, facing +Y, split into n×n cells.
    pub fn plane(size: f32, n: usize) -> TriMesh {
        let n = n.max(1);
        let mut positions = Vec::new();
        let mut indices = Vec::new();
        for j in 0..=n {
            for i in 0..=n {
                let u = i as f32 / n as f32 - 0.5;
                let v = j as f32 / n as f32 - 0.5;
                positions.push(Vec3::new(u * size, 0.0, v * size));
            }
        }
        let w = (n + 1) as u32;
        for j in 0..n as u32 {
            for i in 0..n as u32 {
                let a = j * w + i;
                indices.push([a, a + w, a + 1]);
                indices.push([a + 1, a + w, a + w + 1]);
            }
        }
        TriMesh { positions, indices }
    }
    /// Uniform random point on face `f`.
    pub fn sample_face(&self, f: usize, rng: &mut Rng) -> Vec3 {
        let (a, b, c) = self.tri(f);
        let mut u = rng.next_f32();
        let mut v = rng.next_f32();
        if u + v > 1.0 {
            u = 1.0 - u;
            v = 1.0 - v;
        }
        a + (b - a) * u + (c - a) * v
    }
    /// Pick a face proportionally to area × weight; None if total weight is zero.
    pub fn pick_face(&self, weights: Option<&[f32]>, rng: &mut Rng) -> Option<usize> {
        let w = |f: usize| self.face_area(f) * weights.map_or(1.0, |ws| ws.get(f).copied().unwrap_or(0.0).max(0.0));
        let total: f32 = (0..self.indices.len()).map(w).sum();
        if total <= 0.0 {
            return None;
        }
        let mut r = rng.next_f32() * total;
        for f in 0..self.indices.len() {
            r -= w(f);
            if r <= 0.0 {
                return Some(f);
            }
        }
        (0..self.indices.len()).rev().find(|&f| w(f) > 0.0)
    }
    /// Segment p0→p1 vs triangle; returns (t in [0,1], face).
    pub fn segment_hit(&self, p0: Vec3, p1: Vec3) -> Option<(f32, usize)> {
        let d = p1 - p0;
        let mut best: Option<(f32, usize)> = None;
        for f in 0..self.indices.len() {
            let (a, b, c) = self.tri(f);
            let e1 = b - a;
            let e2 = c - a;
            let p = d.cross(e2);
            let det = e1.dot(p);
            if det.abs() < 1e-12 {
                continue;
            }
            let inv = 1.0 / det;
            let s = p0 - a;
            let u = s.dot(p) * inv;
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let q = s.cross(e1);
            let v = d.dot(q) * inv;
            if v < 0.0 || u + v > 1.0 {
                continue;
            }
            let t = e2.dot(q) * inv;
            if (0.0..=1.0).contains(&t) && best.is_none_or(|(bt, _)| t < bt) {
                best = Some((t, f));
            }
        }
        best
    }
}
