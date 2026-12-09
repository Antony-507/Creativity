use crate::math::{Rng, Vec3};
use crate::mesh::TriMesh;
use crate::particle::Particle;
use serde::{Deserialize, Serialize};

/// Emission source (H01).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EmitterShape {
    /// A socket: `rate` is particles per second.
    Point { position: Vec3, direction: Vec3 },
    /// Whole mesh or a face selection; density is per unit area per second.
    Surface { mesh: TriMesh, faces: Option<Vec<usize>> },
    /// Painted region: one weight per face in [0,1].
    Mask { mesh: TriMesh, weights: Vec<f32> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Emitter {
    pub shape: EmitterShape,
    /// Particles/s for points, particles/(area·s) for surfaces and masks.
    pub density: f32,
    pub speed: f32,
    /// 0 = along normal, 1 = fully random direction.
    pub spread: f32,
    pub life: f32,
    pub size: f32,
    pub color: [f32; 4],
    pub seed: u64,
}

impl Emitter {
    pub fn point(position: Vec3, direction: Vec3, rate: f32) -> Self {
        Self::with_shape(EmitterShape::Point { position, direction }, rate)
    }
    pub fn with_shape(shape: EmitterShape, density: f32) -> Self {
        Self { shape, density, speed: 1.0, spread: 0.0, life: 5.0, size: 0.1, color: [1.0; 4], seed: 0 }
    }

    fn weights(&self) -> Option<(&TriMesh, Vec<f32>)> {
        match &self.shape {
            EmitterShape::Point { .. } => None,
            EmitterShape::Surface { mesh, faces } => {
                let w = match faces {
                    None => vec![1.0; mesh.indices.len()],
                    Some(sel) => {
                        let mut w = vec![0.0; mesh.indices.len()];
                        for &f in sel {
                            if f < w.len() {
                                w[f] = 1.0;
                            }
                        }
                        w
                    }
                };
                Some((mesh, w))
            }
            EmitterShape::Mask { mesh, weights } => Some((mesh, weights.clone())),
        }
    }

    /// Effective emitting area (weighted); 1.0 for points.
    pub fn effective_area(&self) -> f32 {
        match self.weights() {
            None => 1.0,
            Some((m, w)) => (0..m.indices.len()).map(|f| m.face_area(f) * w[f].clamp(0.0, 1.0)).sum(),
        }
    }

    /// Expected births in `dt`.
    pub fn expected_count(&self, dt: f32) -> f32 {
        self.density.max(0.0) * self.effective_area() * dt
    }

    /// Deterministic emission for one step. `rng` must be derived from (seed, step, emitter).
    pub fn emit(&self, index: usize, dt: f32, rng: &mut Rng, next_id: &mut u64) -> Vec<Particle> {
        let expected = self.expected_count(dt);
        let n = (expected + rng.next_f32()).floor() as usize;
        let w = self.weights();
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            let (pos, normal) = match (&self.shape, &w) {
                (EmitterShape::Point { position, direction }, _) => (*position, direction.normalize()),
                (_, Some((mesh, ws))) => {
                    let Some(f) = mesh.pick_face(Some(ws), rng) else { break };
                    (mesh.sample_face(f, rng), mesh.face_normal(f))
                }
                _ => break,
            };
            let dir = (normal * (1.0 - self.spread) + rng.unit_vector() * self.spread).normalize();
            let dir = if dir == Vec3::ZERO { normal } else { dir };
            out.push(Particle {
                id: *next_id,
                position: pos,
                velocity: dir * self.speed,
                age: 0.0,
                life: self.life,
                size: self.size,
                color: self.color,
                generation: 0,
                emitter: index,
            });
            *next_id += 1;
        }
        out
    }
}
