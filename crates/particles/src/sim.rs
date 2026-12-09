use crate::collision::{self, Collider, CollisionEvent, SecondaryEmission};
use crate::emitter::Emitter;
use crate::forces::{ForceField, ForceKey};
use crate::math::Rng;
use crate::particle::{Particle, ParticleInspection};
use serde::{Deserialize, Serialize};

/// Full, serializable description of a particle simulation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimConfig {
    pub seed: u64,
    /// Fixed time step (s).
    pub dt: f32,
    pub emitters: Vec<Emitter>,
    /// Sorted by start_step; the last key with start_step <= step is active.
    pub force_keys: Vec<ForceKey>,
    pub colliders: Vec<Collider>,
    pub secondary: Option<SecondaryEmission>,
    pub max_particles: usize,
    /// Emission stops after this step (None = forever).
    pub emit_until_step: Option<u64>,
    /// Max collision bounces resolved per particle per step.
    #[serde(default = "default_bounces")]
    pub max_bounces: u32,
}

fn default_bounces() -> u32 {
    4
}

impl SimConfig {
    pub fn new(seed: u64, dt: f32) -> Self {
        Self {
            seed, dt, emitters: vec![], force_keys: vec![], colliders: vec![], secondary: None,
            max_particles: 100_000, emit_until_step: None, max_bounces: default_bounces(),
        }
    }
    pub fn with_field(mut self, field: ForceField) -> Self {
        self.force_keys = vec![ForceKey { start_step: 0, field }];
        self
    }
    pub fn field_at(&self, step: u64) -> ForceField {
        self.force_keys
            .iter()
            .filter(|k| k.start_step <= step)
            .max_by_key(|k| k.start_step)
            .map(|k| k.field.clone())
            .unwrap_or_default()
    }
}

/// Mutable simulation state; cloneable as a cache checkpoint.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SimState {
    pub step: u64,
    pub particles: Vec<Particle>,
    pub next_id: u64,
    /// Events of the most recent step only (history lives in Simulation).
    pub events: Vec<CollisionEvent>,
    /// Running cost counter: particle-steps processed.
    pub particle_steps: u64,
}

impl SimState {
    pub fn time(&self, dt: f32) -> f32 {
        self.step as f32 * dt
    }
    pub fn find(&self, id: u64) -> Option<&Particle> {
        self.particles.iter().find(|p| p.id == id)
    }
}

/// Advance `state` by one fixed step. Pure function of (config, state).
pub fn step_state(cfg: &SimConfig, state: &mut SimState) {
    let dt = cfg.dt;
    let step = state.step;
    let t0 = step as f32 * dt;
    if cfg.emit_until_step.is_none_or(|s| step < s) {
        for (i, e) in cfg.emitters.iter().enumerate() {
            let mut rng = Rng::derive(&[cfg.seed, e.seed, step, i as u64]);
            let born = e.emit(i, dt, &mut rng, &mut state.next_id);
            let room = cfg.max_particles.saturating_sub(state.particles.len());
            state.particles.extend(born.into_iter().take(room));
        }
    }
    let field = cfg.field_at(step);
    let mut events = Vec::new();
    let mut spawned = Vec::new();
    let mut kill = Vec::new();
    for p in state.particles.iter_mut() {
        let prev = p.position;
        field.integrate(p, dt);
        p.age += dt;
        let (evs, k) = collision::resolve_multi(p, prev, &cfg.colliders, t0, dt, step, cfg.max_bounces);
        if k {
            kill.push(p.id);
        }
        for ev in evs {
            if let Some(sec) = &cfg.secondary {
                if sec.recursive || p.generation == 0 {
                    let mut rng = Rng::derive(&[cfg.seed, step, p.id, 0x5EC]);
                    for _ in 0..sec.count {
                        let mut d = (ev.normal + rng.unit_vector() * 0.8).normalize();
                        if d.dot(ev.normal) < 0.0 {
                            d = d - ev.normal * (2.0 * d.dot(ev.normal));
                        }
                        spawned.push(Particle {
                            id: 0,
                            position: ev.point + ev.normal * 1e-3,
                            velocity: d * sec.speed,
                            age: 0.0,
                            life: sec.life,
                            size: sec.size,
                            color: p.color,
                            generation: p.generation + 1,
                            emitter: p.emitter,
                        });
                    }
                }
            }
            events.push(ev);
        }
    }
    state.particle_steps += state.particles.len() as u64;
    state.particles.retain(|p| p.alive() && !kill.contains(&p.id));
    for mut s in spawned {
        if state.particles.len() >= cfg.max_particles {
            break;
        }
        s.id = state.next_id;
        state.next_id += 1;
        state.particles.push(s);
    }
    state.events = events;
    state.step += 1;
}

/// Convenience wrapper with event history and particle tracking (H02/H04).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Simulation {
    pub config: SimConfig,
    pub state: SimState,
    pub event_log: Vec<CollisionEvent>,
}

impl Simulation {
    pub fn new(config: SimConfig) -> Self {
        Self { config, state: SimState::default(), event_log: vec![] }
    }
    pub fn step(&mut self) {
        step_state(&self.config, &mut self.state);
        self.event_log.extend(self.state.events.iter().cloned());
    }
    pub fn run(&mut self, steps: u64) {
        for _ in 0..steps {
            self.step();
        }
    }
    pub fn time(&self) -> f32 {
        self.state.time(self.config.dt)
    }
    pub fn inspect(&self, id: u64) -> Option<ParticleInspection> {
        self.state.find(id).map(|p| ParticleInspection { step: self.state.step, time: self.time(), particle: p.clone() })
    }
    /// Run `steps` and record the tracked particle each step while it lives.
    pub fn track(&mut self, id: u64, steps: u64) -> Vec<ParticleInspection> {
        let mut out = Vec::new();
        for _ in 0..steps {
            self.step();
            if let Some(i) = self.inspect(id) {
                out.push(i);
            }
        }
        out
    }
    /// Edit attributes of a live particle; returns false if not found.
    pub fn edit_particle(&mut self, id: u64, f: impl FnOnce(&mut Particle)) -> bool {
        match self.state.particles.iter_mut().find(|p| p.id == id) {
            Some(p) => {
                f(p);
                true
            }
            None => false,
        }
    }
}
