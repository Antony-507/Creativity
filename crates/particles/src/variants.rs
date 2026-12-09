//! Batch variant sweep with thumbnails and cost (H10).
use crate::forces::Force;
use crate::math::Vec3;
use crate::sim::{SimConfig, Simulation};
use crate::volume::RgbaImage;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VariantParams {
    pub seed: u64,
    pub wind: Vec3,
    pub density_scale: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VariantCost {
    pub particle_steps: u64,
    pub collisions: usize,
    pub final_particles: usize,
    /// Rough CPU estimate (ms) from particle-steps.
    pub estimated_ms: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VariantResult {
    pub index: usize,
    pub params: VariantParams,
    pub cost: VariantCost,
    pub thumbnail: RgbaImage,
}

/// Selected combination stored with its config and cost.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChosenVariant {
    pub params: VariantParams,
    pub config: SimConfig,
    pub cost: VariantCost,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VariantSweep {
    pub base: SimConfig,
    pub seeds: Vec<u64>,
    pub winds: Vec<Vec3>,
    pub density_scales: Vec<f32>,
    pub steps: u64,
    pub thumb_size: u32,
    /// World XY window mapped to the thumbnail.
    pub view_min: Vec3,
    pub view_max: Vec3,
}

impl VariantSweep {
    pub fn combinations(&self) -> Vec<VariantParams> {
        let one = |v: &Vec<Vec3>| if v.is_empty() { vec![Vec3::ZERO] } else { v.clone() };
        let seeds = if self.seeds.is_empty() { vec![self.base.seed] } else { self.seeds.clone() };
        let dens = if self.density_scales.is_empty() { vec![1.0] } else { self.density_scales.clone() };
        let mut out = Vec::new();
        for &seed in &seeds {
            for &wind in &one(&self.winds) {
                for &density_scale in &dens {
                    out.push(VariantParams { seed, wind, density_scale });
                }
            }
        }
        out
    }
    pub fn config_for(&self, p: &VariantParams) -> SimConfig {
        let mut c = self.base.clone();
        c.seed = p.seed;
        for e in c.emitters.iter_mut() {
            e.density *= p.density_scale;
        }
        if p.wind != Vec3::ZERO {
            if c.force_keys.is_empty() {
                c = c.with_field(Default::default());
            }
            for k in c.force_keys.iter_mut() {
                k.field.forces.push(Force::Wind { velocity: p.wind, strength: 1.0 });
            }
        }
        c
    }
    pub fn run_one(&self, index: usize, p: &VariantParams) -> VariantResult {
        let mut sim = Simulation::new(self.config_for(p));
        sim.run(self.steps);
        let ps = sim.state.particle_steps;
        let cost = VariantCost {
            particle_steps: ps,
            collisions: sim.event_log.len(),
            final_particles: sim.state.particles.len(),
            estimated_ms: ps as f32 * 5e-5,
        };
        let s = self.thumb_size.max(1);
        let mut img = RgbaImage::new(s, s);
        let ext = self.view_max - self.view_min;
        for q in &sim.state.particles {
            let u = (q.position.x - self.view_min.x) / ext.x.max(1e-6);
            let v = (q.position.y - self.view_min.y) / ext.y.max(1e-6);
            if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) {
                let (x, y) = ((u * s as f32) as u32, s - 1 - (v * s as f32) as u32);
                let c = img.get(x, y);
                img.set(x, y, [255, 255, 255, c[3].saturating_add(64)]);
            }
        }
        VariantResult { index, params: p.clone(), cost, thumbnail: img }
    }
    pub fn run(&self) -> Vec<VariantResult> {
        self.combinations().iter().enumerate().map(|(i, p)| self.run_one(i, p)).collect()
    }
    pub fn choose(&self, result: &VariantResult) -> ChosenVariant {
        ChosenVariant { params: result.params.clone(), config: self.config_for(&result.params), cost: result.cost.clone() }
    }
}
