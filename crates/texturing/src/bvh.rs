//! Bounding volume hierarchy over mesh triangles for ray queries.
use crate::math::*;
use crate::mesh::{ray_triangle, Mesh};

#[derive(Debug, Clone)]
struct Node { lo: V3, hi: V3, /// Leaf: first..first+count into `order`; inner: children at `left`, `left+1`.
    left: u32, first: u32, count: u32 }

#[derive(Debug, Clone)]
pub struct Bvh {
    nodes: Vec<Node>,
    order: Vec<u32>,
    tris: Vec<[V3; 3]>,
}

fn tri_bounds(t: &[V3; 3]) -> (V3, V3) {
    let mut lo = t[0];
    let mut hi = t[0];
    for p in &t[1..] { for k in 0..3 { lo[k] = lo[k].min(p[k]); hi[k] = hi[k].max(p[k]); } }
    (lo, hi)
}

impl Bvh {
    pub fn build(mesh: &Mesh) -> Bvh {
        let tris: Vec<[V3; 3]> = (0..mesh.triangle_count()).map(|f| mesh.tri(f).map(|i| mesh.positions[i])).collect();
        let mut b = Bvh { nodes: Vec::new(), order: (0..tris.len() as u32).collect(), tris };
        let n = b.order.len() as u32;
        b.nodes.push(Node { lo: [0.0; 3], hi: [0.0; 3], left: 0, first: 0, count: n });
        b.split(0);
        b
    }

    pub fn node_count(&self) -> usize { self.nodes.len() }

    fn split(&mut self, ni: usize) {
        let (first, count) = (self.nodes[ni].first as usize, self.nodes[ni].count as usize);
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        let mut clo = [f32::MAX; 3];
        let mut chi = [f32::MIN; 3];
        for &t in &self.order[first..first + count] {
            let (a, b) = tri_bounds(&self.tris[t as usize]);
            let c = scale(add(self.tris[t as usize][0], add(self.tris[t as usize][1], self.tris[t as usize][2])), 1.0 / 3.0);
            for k in 0..3 { lo[k] = lo[k].min(a[k]); hi[k] = hi[k].max(b[k]); clo[k] = clo[k].min(c[k]); chi[k] = chi[k].max(c[k]); }
        }
        self.nodes[ni].lo = lo;
        self.nodes[ni].hi = hi;
        if count <= 4 { return; }
        let ext = sub(chi, clo);
        let axis = if ext[0] >= ext[1] && ext[0] >= ext[2] { 0 } else if ext[1] >= ext[2] { 1 } else { 2 };
        if ext[axis] <= 1e-12 { return; }
        let tris = &self.tris;
        let cen = |t: u32| tris[t as usize][0][axis] + tris[t as usize][1][axis] + tris[t as usize][2][axis];
        self.order[first..first + count].sort_by(|&a, &b| cen(a).partial_cmp(&cen(b)).unwrap_or(std::cmp::Ordering::Equal));
        let half = count / 2;
        let left = self.nodes.len() as u32;
        self.nodes.push(Node { lo, hi, left: 0, first: first as u32, count: half as u32 });
        self.nodes.push(Node { lo, hi, left: 0, first: (first + half) as u32, count: (count - half) as u32 });
        self.nodes[ni].left = left;
        self.nodes[ni].count = 0;
        self.split(left as usize);
        self.split(left as usize + 1);
    }

    fn slab(o: V3, inv: V3, lo: V3, hi: V3, tmin: f32, tmax: f32) -> bool {
        let (mut t0, mut t1) = (tmin, tmax);
        for k in 0..3 {
            let (mut a, mut b) = ((lo[k] - o[k]) * inv[k], (hi[k] - o[k]) * inv[k]);
            if a > b { std::mem::swap(&mut a, &mut b); }
            if a.is_nan() || b.is_nan() { if o[k] < lo[k] || o[k] > hi[k] { return false; } continue; }
            t0 = t0.max(a);
            t1 = t1.min(b);
            if t0 > t1 + 1e-6 { return false; }
        }
        true
    }

    /// Hit in [tmin, tmax] whose t is closest to `target`: (face, t, barycentrics).
    pub fn closest_to(&self, o: V3, d: V3, tmin: f32, tmax: f32, target: f32) -> Option<(usize, f32, V3)> {
        if self.order.is_empty() { return None; }
        let inv = d.map(|c| 1.0 / c);
        let mut best: Option<(usize, f32, V3)> = None;
        let mut stack = vec![0usize];
        while let Some(ni) = stack.pop() {
            let n = &self.nodes[ni];
            // Prune by the best distance to target found so far.
            let (lo_t, hi_t) = match best { Some((_, bt, _)) => { let e = (bt - target).abs(); ((target - e).max(tmin), (target + e).min(tmax)) } None => (tmin, tmax) };
            if !Self::slab(o, inv, n.lo, n.hi, lo_t - 1e-5, hi_t + 1e-5) { continue; }
            if n.count == 0 { stack.push(n.left as usize); stack.push(n.left as usize + 1); continue; }
            for &f in &self.order[n.first as usize..(n.first + n.count) as usize] {
                let [a, b, c] = self.tris[f as usize];
                if let Some((t, u, v)) = ray_triangle(o, d, a, b, c) {
                    if t < tmin || t > tmax { continue; }
                    if best.is_none_or(|(_, bt, _)| (t - target).abs() < (bt - target).abs()) { best = Some((f as usize, t, [1.0 - u - v, u, v])); }
                }
            }
        }
        best
    }

    /// True if any hit lies in [tmin, tmax].
    pub fn any_hit(&self, o: V3, d: V3, tmin: f32, tmax: f32) -> bool {
        if self.order.is_empty() { return false; }
        let inv = d.map(|c| 1.0 / c);
        let mut stack = vec![0usize];
        while let Some(ni) = stack.pop() {
            let n = &self.nodes[ni];
            if !Self::slab(o, inv, n.lo, n.hi, tmin - 1e-5, tmax + 1e-5) { continue; }
            if n.count == 0 { stack.push(n.left as usize); stack.push(n.left as usize + 1); continue; }
            for &f in &self.order[n.first as usize..(n.first + n.count) as usize] {
                let [a, b, c] = self.tris[f as usize];
                if let Some((t, _, _)) = ray_triangle(o, d, a, b, c) { if t >= tmin && t <= tmax { return true; } }
            }
        }
        false
    }
}

/// Brute-force reference of `Bvh::closest_to` (kept for tests and validation).
pub fn closest_hit_brute(mesh: &Mesh, o: V3, d: V3, tmin: f32, tmax: f32, target: f32) -> Option<(usize, f32, V3)> {
    let mut best: Option<(usize, f32, V3)> = None;
    for f in 0..mesh.triangle_count() {
        let [a, b, c] = mesh.tri(f);
        if let Some((t, u, v)) = ray_triangle(o, d, mesh.positions[a], mesh.positions[b], mesh.positions[c]) {
            if t < tmin || t > tmax { continue; }
            if best.is_none_or(|(_, bt, _)| (t - target).abs() < (bt - target).abs()) { best = Some((f, t, [1.0 - u - v, u, v])); }
        }
    }
    best
}
