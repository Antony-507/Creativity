use crate::math::Vec3;
use crate::particle::Particle;
use serde::{Deserialize, Serialize};

/// Composable forces (H03).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Force {
    Gravity(Vec3),
    /// Linear drag coefficient (1/s).
    Drag(f32),
    /// Pulls velocity toward `velocity` with `strength` (1/s).
    Wind { velocity: Vec3, strength: f32 },
    /// Tangential swirl around an axis through `center`; falls off with distance.
    Vortex { center: Vec3, axis: Vec3, strength: f32, radius: f32 },
}

impl Force {
    pub fn acceleration(&self, pos: Vec3, vel: Vec3) -> Vec3 {
        match *self {
            Force::Gravity(g) => g,
            Force::Drag(k) => vel * -k,
            Force::Wind { velocity, strength } => (velocity - vel) * strength,
            Force::Vortex { center, axis, strength, radius } => {
                let a = axis.normalize();
                let r = pos - center;
                let radial = r - a * r.dot(a);
                let d = radial.length();
                if d < 1e-6 {
                    return Vec3::ZERO;
                }
                let falloff = (-(d / radius.max(1e-6)).powi(2)).exp();
                a.cross(radial * (1.0 / d)) * (strength * falloff)
            }
        }
    }
    pub fn is_finite(&self) -> bool {
        match *self {
            Force::Gravity(g) => g.is_finite(),
            Force::Drag(k) => k.is_finite(),
            Force::Wind { velocity, strength } => velocity.is_finite() && strength.is_finite(),
            Force::Vortex { center, axis, strength, radius } => {
                center.is_finite() && axis.is_finite() && strength.is_finite() && radius.is_finite()
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ForceField {
    pub forces: Vec<Force>,
}

/// A field that becomes active from `start_step` on (used by the cache, H11).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForceKey {
    pub start_step: u64,
    pub field: ForceField,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldSample {
    pub position: Vec3,
    pub acceleration: Vec3,
}

impl ForceField {
    pub fn new(forces: Vec<Force>) -> Self {
        Self { forces }
    }
    pub fn acceleration(&self, pos: Vec3, vel: Vec3) -> Vec3 {
        self.forces.iter().fold(Vec3::ZERO, |acc, f| acc + f.acceleration(pos, vel))
    }
    pub fn is_finite(&self) -> bool {
        self.forces.iter().all(Force::is_finite)
    }
    /// Semi-implicit Euler step for one particle.
    pub fn integrate(&self, p: &mut Particle, dt: f32) {
        let a = self.acceleration(p.position, p.velocity);
        p.velocity += a * dt;
        p.position += p.velocity * dt;
    }
    /// Sample the field on a regular grid (for drawing), at rest velocity `probe_vel`.
    pub fn sample_grid(&self, min: Vec3, max: Vec3, res: [usize; 3], probe_vel: Vec3) -> Vec<FieldSample> {
        let mut out = Vec::new();
        let t = |i: usize, n: usize| if n <= 1 { 0.5 } else { i as f32 / (n - 1) as f32 };
        for k in 0..res[2] {
            for j in 0..res[1] {
                for i in 0..res[0] {
                    let p = Vec3::new(
                        min.x + (max.x - min.x) * t(i, res[0]),
                        min.y + (max.y - min.y) * t(j, res[1]),
                        min.z + (max.z - min.z) * t(k, res[2]),
                    );
                    out.push(FieldSample { position: p, acceleration: self.acceleration(p, probe_vel) });
                }
            }
        }
        out
    }
    /// Preview trajectory without collisions (compare before baking).
    pub fn trajectory(&self, start: Vec3, vel: Vec3, dt: f32, steps: usize) -> Vec<Vec3> {
        let mut p = Particle {
            id: 0, position: start, velocity: vel, age: 0.0, life: f32::MAX, size: 0.0,
            color: [0.0; 4], generation: 0, emitter: 0,
        };
        let mut out = vec![start];
        for _ in 0..steps {
            self.integrate(&mut p, dt);
            out.push(p.position);
        }
        out
    }
}
