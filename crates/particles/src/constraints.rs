//! Position-based dynamics for ropes, cloth and grains (H07).
use crate::math::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PbdPoint {
    pub position: Vec3,
    pub previous: Vec3,
    /// 0 = pinned.
    pub inv_mass: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Constraint {
    Distance { a: usize, b: usize, rest: f32, stiffness: f32 },
}

/// How the result is meant to be consumed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExportMode {
    /// Engine-supported joints (rope/hinge constraints).
    Joints,
    /// Baked per-frame vertex positions.
    BakedAnimation,
    /// Preview only, not exported.
    LocalOnly,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PbdSystem {
    pub points: Vec<PbdPoint>,
    pub constraints: Vec<Constraint>,
    pub gravity: Vec3,
    pub iterations: usize,
    pub damping: f32,
    /// Optional ground plane height.
    pub ground: Option<f32>,
    /// Grain radius: if set, points repel each other below 2·radius.
    pub grain_radius: Option<f32>,
    pub export: ExportMode,
}

impl PbdSystem {
    fn empty() -> Self {
        Self {
            points: vec![], constraints: vec![], gravity: Vec3::new(0.0, -9.81, 0.0), iterations: 20,
            damping: 0.01, ground: None, grain_radius: None, export: ExportMode::LocalOnly,
        }
    }
    fn add_point(&mut self, p: Vec3) -> usize {
        self.points.push(PbdPoint { position: p, previous: p, inv_mass: 1.0 });
        self.points.len() - 1
    }
    fn link(&mut self, a: usize, b: usize, stiffness: f32) {
        let rest = (self.points[a].position - self.points[b].position).length();
        self.constraints.push(Constraint::Distance { a, b, rest, stiffness });
    }
    pub fn rope(start: Vec3, end: Vec3, segments: usize, stiffness: f32) -> Self {
        let mut s = Self::empty();
        let n = segments.max(1);
        for i in 0..=n {
            s.add_point(start.lerp(end, i as f32 / n as f32));
        }
        for i in 0..n {
            s.link(i, i + 1, stiffness);
        }
        s.export = ExportMode::Joints;
        s
    }
    /// Cloth grid in the XZ plane at `origin`, w×h vertices, structural + shear links.
    pub fn cloth(origin: Vec3, w: usize, h: usize, spacing: f32, stiffness: f32) -> Self {
        let mut s = Self::empty();
        for j in 0..h {
            for i in 0..w {
                s.add_point(origin + Vec3::new(i as f32 * spacing, 0.0, j as f32 * spacing));
            }
        }
        let id = |i: usize, j: usize| j * w + i;
        for j in 0..h {
            for i in 0..w {
                if i + 1 < w { s.link(id(i, j), id(i + 1, j), stiffness); }
                if j + 1 < h { s.link(id(i, j), id(i, j + 1), stiffness); }
                if i + 1 < w && j + 1 < h {
                    s.link(id(i, j), id(i + 1, j + 1), stiffness * 0.5);
                    s.link(id(i + 1, j), id(i, j + 1), stiffness * 0.5);
                }
            }
        }
        s.export = ExportMode::BakedAnimation;
        s
    }
    pub fn grains(positions: &[Vec3], radius: f32, ground: f32) -> Self {
        let mut s = Self::empty();
        for &p in positions {
            s.add_point(p);
        }
        s.grain_radius = Some(radius);
        s.ground = Some(ground);
        s
    }
    pub fn pin(&mut self, i: usize) {
        if let Some(p) = self.points.get_mut(i) {
            p.inv_mass = 0.0;
        }
    }
    pub fn step(&mut self, dt: f32) {
        for p in self.points.iter_mut().filter(|p| p.inv_mass > 0.0) {
            let v = (p.position - p.previous) * (1.0 - self.damping);
            p.previous = p.position;
            p.position += v + self.gravity * (dt * dt);
        }
        for _ in 0..self.iterations {
            for c in &self.constraints {
                let Constraint::Distance { a, b, rest, stiffness } = *c;
                let (pa, pb) = (self.points[a].clone(), self.points[b].clone());
                let w = pa.inv_mass + pb.inv_mass;
                if w == 0.0 { continue; }
                let d = pb.position - pa.position;
                let len = d.length();
                if len < 1e-9 { continue; }
                let corr = d * ((len - rest) / (len * w) * stiffness.clamp(0.0, 1.0));
                self.points[a].position += corr * pa.inv_mass;
                self.points[b].position -= corr * pb.inv_mass;
            }
            if let Some(r) = self.grain_radius {
                for (i, j) in self.grain_pairs(r) {
                    let d = self.points[j].position - self.points[i].position;
                    let len = d.length();
                    let w = self.points[i].inv_mass + self.points[j].inv_mass;
                    if len < 2.0 * r && len > 1e-9 && w > 0.0 {
                        let corr = d * ((len - 2.0 * r) / (len * w));
                        let (wi, wj) = (self.points[i].inv_mass, self.points[j].inv_mass);
                        self.points[i].position += corr * wi;
                        self.points[j].position -= corr * wj;
                    }
                }
            }
            if let Some(g) = self.ground {
                let r = self.grain_radius.unwrap_or(0.0);
                for p in self.points.iter_mut() {
                    if p.position.y < g + r {
                        p.position.y = g + r;
                    }
                }
            }
        }
    }
    /// Candidate grain pairs (i < j, sorted) from a uniform spatial hash with cell = 2r.
    pub fn grain_pairs(&self, r: f32) -> Vec<(usize, usize)> {
        use std::collections::HashMap;
        let cell = (2.0 * r).max(1e-6);
        let key = |p: Vec3| ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64, (p.z / cell).floor() as i64);
        let mut grid: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
        for (i, p) in self.points.iter().enumerate() {
            grid.entry(key(p.position)).or_default().push(i);
        }
        let mut pairs = Vec::new();
        for (i, p) in self.points.iter().enumerate() {
            let (x, y, z) = key(p.position);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        if let Some(list) = grid.get(&(x + dx, y + dy, z + dz)) {
                            pairs.extend(list.iter().filter(|&&j| j > i).map(|&j| (i, j)));
                        }
                    }
                }
            }
        }
        pairs.sort_unstable();
        pairs
    }
    /// Bake `frames` steps into per-frame positions.
    pub fn bake(&mut self, dt: f32, frames: usize) -> Vec<Vec<Vec3>> {
        (0..frames)
            .map(|_| {
                self.step(dt);
                self.points.iter().map(|p| p.position).collect()
            })
            .collect()
    }
    /// Max relative stretch over all distance constraints.
    pub fn max_stretch(&self) -> f32 {
        self.constraints
            .iter()
            .map(|Constraint::Distance { a, b, rest, .. }| {
                ((self.points[*a].position - self.points[*b].position).length() - rest).abs() / rest.max(1e-9)
            })
            .fold(0.0, f32::max)
    }
}
