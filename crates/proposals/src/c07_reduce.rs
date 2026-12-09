//! C07: generate cheaper variants, measure cost and a creator-fixed priority trait, pick the cheapest that keeps it.
use creativity_particles::{SimConfig, Simulation};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectSpec {
    pub config: SimConfig,
    pub atlas_size: u32,
    pub steps: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reduction {
    pub name: String,
    /// Multiplier on emitter density (fewer particles).
    pub particle_scale: f32,
    pub atlas_size: u32,
    /// Keep only the first N emitters.
    pub max_emitters: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum PriorityTrait {
    /// Seconds with at least one live particle.
    FlashDuration,
    /// Mean horizontal extent of the cloud (silhouette width).
    Silhouette,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VariantMeasure {
    pub name: String,
    pub cost: f64,
    pub trait_value: f32,
    pub kept: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReductionReport {
    pub priority: PriorityTrait,
    pub tolerance: f32,
    pub baseline: VariantMeasure,
    pub variants: Vec<VariantMeasure>,
    pub chosen: String,
}

/// Particle-steps + atlas texels/1000 + 50 per emitter.
fn measure(spec: &EffectSpec, r: Option<&Reduction>, priority: PriorityTrait) -> VariantMeasure {
    let mut cfg = spec.config.clone();
    let mut atlas = spec.atlas_size;
    if let Some(r) = r {
        cfg.emitters.truncate(r.max_emitters.max(1));
        cfg.emitters.iter_mut().for_each(|e| e.density *= r.particle_scale);
        atlas = r.atlas_size;
    }
    let mut sim = Simulation::new(cfg.clone());
    let (mut alive_steps, mut ext_sum, mut ext_n) = (0u64, 0.0f32, 0u32);
    for _ in 0..spec.steps {
        sim.step();
        let ps = &sim.state.particles;
        if !ps.is_empty() {
            alive_steps += 1;
            let (lo, hi) = ps.iter().fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p.position.x), h.max(p.position.x)));
            ext_sum += hi - lo;
            ext_n += 1;
        }
    }
    let cost = sim.state.particle_steps as f64 + (atlas as f64 * atlas as f64) / 1000.0 + 50.0 * cfg.emitters.len() as f64;
    let trait_value = match priority {
        PriorityTrait::FlashDuration => alive_steps as f32 * cfg.dt,
        PriorityTrait::Silhouette => ext_sum / ext_n.max(1) as f32,
    };
    VariantMeasure { name: r.map(|r| r.name.clone()).unwrap_or_else(|| "original".into()), cost, trait_value, kept: true }
}

/// Default sweep: fewer particles, smaller atlas, fewer emitters and combinations.
pub fn default_reductions(spec: &EffectSpec) -> Vec<Reduction> {
    let n = spec.config.emitters.len();
    let mut v = Vec::new();
    for &ps in &[1.0, 0.5, 0.25] {
        for &a in &[spec.atlas_size, spec.atlas_size / 2] {
            for &e in &[n, n.div_ceil(2)] {
                if ps == 1.0 && a == spec.atlas_size && e == n { continue; }
                v.push(Reduction { name: format!("p{ps}_a{a}_e{e}"), particle_scale: ps, atlas_size: a.max(1), max_emitters: e });
            }
        }
    }
    v
}

/// Cheapest variant whose trait stays within relative `tolerance` of the original.
pub fn reduce_cost(spec: &EffectSpec, reductions: &[Reduction], priority: PriorityTrait, tolerance: f32) -> ReductionReport {
    let base = measure(spec, None, priority);
    let mut variants: Vec<VariantMeasure> = reductions.iter().map(|r| {
        let mut m = measure(spec, Some(r), priority);
        m.kept = (m.trait_value - base.trait_value).abs() <= tolerance * base.trait_value.abs().max(1e-6);
        m
    }).collect();
    variants.sort_by(|a, b| a.cost.partial_cmp(&b.cost).unwrap());
    let chosen = variants.iter().find(|v| v.kept && v.cost < base.cost).map(|v| v.name.clone()).unwrap_or_else(|| base.name.clone());
    ReductionReport { priority, tolerance, baseline: base, variants, chosen }
}
