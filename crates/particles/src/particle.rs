use crate::math::Vec3;
use serde::{Deserialize, Serialize};

/// Per-particle attributes (H02). `id` is stable for the particle's whole life.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Particle {
    pub id: u64,
    pub position: Vec3,
    pub velocity: Vec3,
    pub age: f32,
    pub life: f32,
    pub size: f32,
    pub color: [f32; 4],
    /// 0 = primary, >0 = spawned by collision events.
    pub generation: u32,
    pub emitter: usize,
}

impl Particle {
    pub fn alive(&self) -> bool {
        self.age < self.life
    }
    pub fn normalized_age(&self) -> f32 {
        if self.life > 0.0 { (self.age / self.life).min(1.0) } else { 1.0 }
    }
    pub fn is_finite(&self) -> bool {
        self.position.is_finite() && self.velocity.is_finite() && self.age.is_finite() && self.size.is_finite()
    }
}

/// Snapshot of one tracked particle at a given time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParticleInspection {
    pub step: u64,
    pub time: f32,
    pub particle: Particle,
}
