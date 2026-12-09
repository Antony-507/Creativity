//! Fixed-step temporal cache with checkpoints and invalidation (H11).
use crate::forces::{ForceField, ForceKey};
use crate::sim::{step_state, SimConfig, SimState};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameSummary {
    pub step: u64,
    pub particle_count: usize,
    pub events: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InvalidationReport {
    /// First step whose result changes.
    pub from_step: u64,
    pub removed_checkpoints: Vec<u64>,
    pub removed_frames: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CachedSimulation {
    pub config: SimConfig,
    pub checkpoint_every: u64,
    /// State *before* executing step `k`, keyed by k.
    pub checkpoints: BTreeMap<u64, SimState>,
    /// Summary of the state reached at step `k`.
    pub frames: BTreeMap<u64, FrameSummary>,
    /// Total steps simulated (for measuring cache reuse).
    pub steps_computed: u64,
}

impl CachedSimulation {
    pub fn new(config: SimConfig, checkpoint_every: u64) -> Self {
        let mut checkpoints = BTreeMap::new();
        checkpoints.insert(0, SimState::default());
        Self { config, checkpoint_every: checkpoint_every.max(1), checkpoints, frames: BTreeMap::new(), steps_computed: 0 }
    }
    pub fn step_for_time(&self, t: f32) -> u64 {
        (t / self.config.dt - 1e-4).ceil().max(0.0) as u64
    }
    /// State at `step`, resuming from the nearest checkpoint at or before it.
    pub fn state_at(&mut self, step: u64) -> SimState {
        let (&k, s) = self.checkpoints.range(..=step).next_back().expect("checkpoint 0 always exists");
        let mut state = s.clone();
        debug_assert_eq!(state.step, k);
        while state.step < step {
            step_state(&self.config, &mut state);
            self.steps_computed += 1;
            let st = state.step;
            self.frames.insert(st, FrameSummary { step: st, particle_count: state.particles.len(), events: state.events.len() });
            if st % self.checkpoint_every == 0 {
                self.checkpoints.entry(st).or_insert_with(|| state.clone());
            }
        }
        state
    }
    pub fn state_at_time(&mut self, t: f32) -> SimState {
        let s = self.step_for_time(t);
        self.state_at(s)
    }
    fn invalidate_from(&mut self, from_step: u64) -> InvalidationReport {
        let removed_checkpoints: Vec<u64> = self.checkpoints.range(from_step + 1..).map(|(k, _)| *k).collect();
        for k in &removed_checkpoints {
            self.checkpoints.remove(k);
        }
        let before = self.frames.len();
        self.frames.retain(|k, _| *k <= from_step);
        InvalidationReport { from_step, removed_checkpoints, removed_frames: before - self.frames.len() }
    }
    /// Replace the force field from time `t` on; results after `t` are invalidated.
    pub fn edit_force_at(&mut self, t: f32, field: ForceField) -> InvalidationReport {
        let start = self.step_for_time(t);
        self.config.force_keys.retain(|k| k.start_step != start);
        self.config.force_keys.push(ForceKey { start_step: start, field });
        self.config.force_keys.sort_by_key(|k| k.start_step);
        self.invalidate_from(start)
    }
    /// Generic config edit effective from `step` (caller guarantees earlier steps are unaffected).
    pub fn edit_config_from(&mut self, step: u64, f: impl FnOnce(&mut SimConfig)) -> InvalidationReport {
        f(&mut self.config);
        self.invalidate_from(step)
    }
}
