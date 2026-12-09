//! C02: simulate a hinge, accumulate contacts on the frame UVs, turn them into an editable wear layer.
use crate::{sample_map, ProposalError, Result};
use creativity_particles::CollisionEvent;
use creativity_relations::{Body, Joint, JointKind};
use creativity_texturing::{Layer, Map, Mask, Surface};
use serde::{Deserialize, Serialize};

/// Door/frame setup: frame lies on the z = 0 plane, UV = (x / width, y / height) in frame space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DoorRig {
    pub frame: Body,
    pub door: Body,
    pub hinge: Joint,
    pub width: f32,
    pub height: f32,
    /// Distance under which a door point touches the frame.
    pub contact_gap: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Contact {
    pub uv: [f32; 2],
    pub impulse: f32,
}

fn rotate(p: [f32; 3], axis: [f32; 3], a: f32) -> [f32; 3] {
    let l = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt().max(1e-6);
    let k = [axis[0] / l, axis[1] / l, axis[2] / l];
    let (s, c) = a.sin_cos();
    let d = k[0] * p[0] + k[1] * p[1] + k[2] * p[2];
    let x = [k[1] * p[2] - k[2] * p[1], k[2] * p[0] - k[0] * p[2], k[0] * p[1] - k[1] * p[0]];
    [0, 1, 2].map(|i| p[i] * c + x[i] * s + k[i] * d * (1.0 - c))
}

/// Swing the door through its hinge limits for `cycles` open/close cycles; collect frame contacts.
pub fn simulate_hinge(rig: &DoorRig, cycles: u32, steps_per_cycle: u32) -> Result<Vec<Contact>> {
    if rig.hinge.kind != JointKind::Hinge {
        return Err(ProposalError::Invalid("la articulación no es una bisagra".into()));
    }
    let sock = rig.frame.socket(&rig.hinge.a.1)
        .ok_or_else(|| ProposalError::NotFound(format!("socket {}", rig.hinge.a.1)))?;
    let pivot = sock.position;
    let lim = rig.hinge.limits.map(|l| (l.min, l.max)).unwrap_or((0.0, 90.0));
    let (lo, hi) = (lim.0.to_radians(), lim.1.to_radians());
    // Door sample points in its closed pose (frame space), relative to pivot.
    let samples: Vec<[f32; 3]> = (0..=8).flat_map(|i| (0..=16).map(move |j| (i, j)))
        .map(|(i, j)| [rig.width * i as f32 / 8.0 - pivot[0], rig.height * j as f32 / 16.0 - pivot[1], 0.02 - pivot[2]])
        .collect();
    let n = steps_per_cycle.max(2);
    let mut out = Vec::new();
    let mut prev = hi;
    for _ in 0..cycles {
        for s in 0..n {
            let t = s as f32 / (n - 1) as f32;
            let a = lo + (hi - lo) * (0.5 + 0.5 * (std::f32::consts::TAU * t).cos());
            let speed = (a - prev).abs();
            prev = a;
            for p in &samples {
                let q = rotate(*p, rig.hinge.axis, a);
                let w = [q[0] + pivot[0], q[1] + pivot[1], q[2] + pivot[2]];
                if w[2].abs() <= rig.contact_gap && w[0] >= 0.0 && w[0] <= rig.width && w[1] >= 0.0 && w[1] <= rig.height && speed > 0.0 {
                    out.push(Contact { uv: [w[0] / rig.width, w[1] / rig.height], impulse: speed });
                }
            }
        }
    }
    Ok(out)
}

/// Particle collision events projected onto frame UVs (same frame convention).
pub fn contacts_from_events(events: &[CollisionEvent], width: f32, height: f32) -> Vec<Contact> {
    events.iter().map(|e| Contact { uv: [e.point.x / width, e.point.y / height], impulse: e.impact_speed }).collect()
}

/// Accumulate contacts into a normalised UV map.
pub fn accumulate(contacts: &[Contact], size: u32) -> Map<f32> {
    let mut m = Map::new(size, size, 0.0f32);
    for c in contacts {
        let x = (c.uv[0].clamp(0.0, 1.0) * (size - 1) as f32).round() as u32;
        let y = ((1.0 - c.uv[1].clamp(0.0, 1.0)) * (size - 1) as f32).round() as u32;
        let v = m.get(x, y) + c.impulse;
        m.set(x, y, v);
    }
    let max = m.data.iter().cloned().fold(0.0, f32::max);
    if max > 0.0 { m.data.iter_mut().for_each(|v| *v /= max); }
    m
}

/// Editable wear layer: texturing Layer + its painted map mask.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WearLayer {
    pub layer: Layer,
    pub mask_map: Map<f32>,
    pub source_joint: String,
}

impl WearLayer {
    pub fn from_contacts(name: &str, joint: &str, map: Map<f32>, surface: Surface) -> Self {
        WearLayer { layer: Layer::new(name, surface), mask_map: map, source_joint: joint.into() }
    }
    /// Manual retouch of one texel.
    pub fn paint(&mut self, x: u32, y: u32, v: f32) { self.mask_map.set(x, y, v.clamp(0.0, 1.0)); }
    /// Remap the mask through levels.
    pub fn levels(&mut self, low: f32, high: f32) {
        let r = (high - low).max(1e-6);
        self.mask_map.data.iter_mut().for_each(|v| *v = ((*v - low) / r).clamp(0.0, 1.0));
    }
    pub fn coverage_at(&self, uv: [f32; 2]) -> f32 { sample_map(&self.mask_map, uv) }
    /// Recipe layer; texturing masks are procedural, so the map is carried as its mean strength.
    pub fn to_recipe_layer(&self) -> Layer {
        // The full map travels, so the wear keeps its detail when baked.
        let mut l = self.layer.clone();
        l.mask = Some(Mask::from_map(&self.mask_map));
        l
    }
}
