//! C05: run the local graph and its exportable approximation on a shared clock/seed; per-frame diff.
use crate::{ProposalError, Result};
use creativity_particles::{Graph, Particle, Vec3};
use serde::{Deserialize, Serialize};

/// Summary of one frame on one side (also the format for a Studio capture).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FrameStats {
    pub count: usize,
    pub centroid: Vec3,
    pub extent: Vec3,
}

impl FrameStats {
    pub fn from_particles(ps: &[Particle]) -> Self {
        if ps.is_empty() { return FrameStats::default(); }
        let mut lo = ps[0].position;
        let mut hi = lo;
        let mut sum = Vec3::ZERO;
        for p in ps { lo = lo.min(p.position); hi = hi.max(p.position); sum += p.position; }
        FrameStats { count: ps.len(), centroid: sum * (1.0 / ps.len() as f32), extent: hi - lo }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameDiff {
    pub frame: u64,
    pub time: f32,
    pub local: FrameStats,
    pub approx: FrameStats,
    pub count_diff: i64,
    pub centroid_distance: f32,
    pub extent_diff: f32,
}

fn diff(frame: u64, time: f32, a: &FrameStats, b: &FrameStats) -> FrameDiff {
    FrameDiff {
        frame, time, local: a.clone(), approx: b.clone(),
        count_diff: b.count as i64 - a.count as i64,
        centroid_distance: (a.centroid - b.centroid).length(),
        extent_diff: (a.extent - b.extent).length(),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComparisonReport {
    pub seed: u64,
    pub dt: f32,
    pub frames: Vec<FrameDiff>,
    /// Slot for the final check against a real Studio capture.
    pub studio: Option<Vec<FrameDiff>>,
}

impl ComparisonReport {
    pub fn max_count_diff(&self) -> i64 { self.frames.iter().map(|f| f.count_diff.abs()).max().unwrap_or(0) }
    pub fn mean_centroid_distance(&self) -> f32 {
        self.frames.iter().map(|f| f.centroid_distance).sum::<f32>() / self.frames.len().max(1) as f32
    }
    /// Compare a Studio capture (one FrameStats per frame) against the local graph.
    pub fn attach_studio_capture(&mut self, capture: &[FrameStats]) -> Result<()> {
        if capture.len() != self.frames.len() {
            return Err(ProposalError::Invalid("la captura de Studio no tiene los mismos fotogramas".into()));
        }
        self.studio = Some(self.frames.iter().zip(capture).map(|(f, c)| diff(f.frame, f.time, &f.local, c)).collect());
        Ok(())
    }
}

/// Both graphs run with the local seed and dt (the approximation's own values are overridden).
pub fn compare(local: &Graph, approx: &Graph, frames: u64) -> Result<ComparisonReport> {
    let mut ap = approx.clone();
    ap.seed = local.seed;
    ap.dt = local.dt;
    let mut out = Vec::new();
    for f in 1..=frames {
        let a = local.run(f).map_err(|e| ProposalError::Invalid(e.to_string()))?;
        let b = ap.run(f).map_err(|e| ProposalError::Invalid(e.to_string()))?;
        out.push(diff(f, f as f32 * local.dt, &FrameStats::from_particles(&a.particles), &FrameStats::from_particles(&b.particles)));
    }
    Ok(ComparisonReport { seed: local.seed, dt: local.dt, frames: out, studio: None })
}
