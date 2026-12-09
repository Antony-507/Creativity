//! Minimal triangle mesh used for baking.
use crate::math::*;
use crate::{Result, TexturingError};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Mesh {
    pub positions: Vec<V3>,
    pub normals: Vec<V3>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    /// Material id per triangle (empty = 0).
    pub face_materials: Vec<u32>,
}

impl Mesh {
    pub fn triangle_count(&self) -> usize { self.indices.len() / 3 }

    pub fn tri(&self, f: usize) -> [usize; 3] {
        [self.indices[3 * f] as usize, self.indices[3 * f + 1] as usize, self.indices[3 * f + 2] as usize]
    }

    pub fn face_material(&self, f: usize) -> u32 { self.face_materials.get(f).copied().unwrap_or(0) }

    pub fn validate(&self, need_uv: bool) -> Result<()> {
        if !self.indices.len().is_multiple_of(3) { return Err(TexturingError::Mesh("los índices no son múltiplo de 3".into())); }
        if self.indices.iter().any(|&i| i as usize >= self.positions.len()) {
            return Err(TexturingError::Mesh("hay índices fuera de rango".into()));
        }
        if need_uv && self.uvs.len() != self.positions.len() {
            return Err(TexturingError::Mesh("faltan coordenadas UV".into()));
        }
        Ok(())
    }

    /// Area-weighted vertex normals.
    pub fn compute_normals(&mut self) {
        let mut n = vec![[0.0f32; 3]; self.positions.len()];
        for f in 0..self.triangle_count() {
            let [a, b, c] = self.tri(f);
            let fnrm = cross(sub(self.positions[b], self.positions[a]), sub(self.positions[c], self.positions[a]));
            for v in [a, b, c] { n[v] = add(n[v], fnrm); }
        }
        self.normals = n.into_iter().map(normalize).collect();
    }

    pub fn ensure_normals(&mut self) {
        if self.normals.len() != self.positions.len() { self.compute_normals(); }
    }

    /// Mean curvature estimate per vertex (positive = convex, ~1/R on a sphere).
    pub fn vertex_curvature(&self) -> Vec<f32> {
        let mut sum = vec![0.0f32; self.positions.len()];
        let mut cnt = vec![0u32; self.positions.len()];
        for f in 0..self.triangle_count() {
            let t = self.tri(f);
            for k in 0..3 {
                let (i, j) = (t[k], t[(k + 1) % 3]);
                for (a, b) in [(i, j), (j, i)] {
                    let d = sub(self.positions[b], self.positions[a]);
                    let l2 = dot(d, d);
                    if l2 > 1e-12 {
                        sum[a] += -2.0 * dot(self.normals[a], d) / l2;
                        cnt[a] += 1;
                    }
                }
            }
        }
        sum.iter().zip(cnt).map(|(s, c)| if c > 0 { s / c as f32 } else { 0.0 }).collect()
    }

    /// Per-face (tangent, bitangent) from positions and UVs (+U, +V directions).
    pub fn face_tangents(&self) -> Vec<(V3, V3)> {
        (0..self.triangle_count()).map(|f| {
            let [a, b, c] = self.tri(f);
            let (e1, e2) = (sub(self.positions[b], self.positions[a]), sub(self.positions[c], self.positions[a]));
            let (uv0, uv1, uv2) = (self.uvs.get(a).copied().unwrap_or_default(), self.uvs.get(b).copied().unwrap_or_default(), self.uvs.get(c).copied().unwrap_or_default());
            let (du1, dv1, du2, dv2) = (uv1[0] - uv0[0], uv1[1] - uv0[1], uv2[0] - uv0[0], uv2[1] - uv0[1]);
            let det = du1 * dv2 - du2 * dv1;
            if det.abs() < 1e-12 {
                let n = normalize(cross(e1, e2));
                let t = normalize(e1);
                return (t, cross(n, t));
            }
            let r = 1.0 / det;
            let t = scale(sub(scale(e1, dv2), scale(e2, dv1)), r);
            let bt = scale(sub(scale(e2, du1), scale(e1, du2)), r);
            (normalize(t), normalize(bt))
        }).collect()
    }

    pub fn bounds(&self) -> (V3, V3) {
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for p in &self.positions {
            for k in 0..3 { lo[k] = lo[k].min(p[k]); hi[k] = hi[k].max(p[k]); }
        }
        (lo, hi)
    }
}

/// Barycentric coordinates of `p` in 2D triangle; None if degenerate.
pub fn barycentric2(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> Option<V3> {
    let d = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1]);
    if d.abs() < 1e-12 { return None; }
    let w0 = ((b[1] - c[1]) * (p[0] - c[0]) + (c[0] - b[0]) * (p[1] - c[1])) / d;
    let w1 = ((c[1] - a[1]) * (p[0] - c[0]) + (a[0] - c[0]) * (p[1] - c[1])) / d;
    Some([w0, w1, 1.0 - w0 - w1])
}

/// Moller-Trumbore; returns (t, u, v) with barycentrics (1-u-v, u, v).
pub fn ray_triangle(o: V3, d: V3, a: V3, b: V3, c: V3) -> Option<(f32, f32, f32)> {
    let e1 = sub(b, a);
    let e2 = sub(c, a);
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-9 { return None; }
    let inv = 1.0 / det;
    let s = sub(o, a);
    let u = dot(s, p) * inv;
    if !(-1e-5..=1.0 + 1e-5).contains(&u) { return None; }
    let q = cross(s, e1);
    let v = dot(d, q) * inv;
    if v < -1e-5 || u + v > 1.0 + 1e-5 { return None; }
    Some((dot(e2, q) * inv, u, v))
}
