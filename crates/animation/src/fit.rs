//! Few keys for a motion: what is sampled becomes linear keys, only where the
//! error asks for them.

use crate::clip::{Bound, Clip, ClipRef, SAME};
use crate::ease::Ease;
use crate::export::angle;
use creativity_core::NodeId;
use creativity_scene::rig;
use creativity_scene::xf::Xf;
use std::collections::{BTreeMap, BTreeSet};

type Pose = BTreeMap<NodeId, Xf>;

/// How far before a jump the value is still the one before it.
pub const HOLD: f64 = 0.01;
const MAX_SAMPLES: f64 = 16_000.0;

fn tidy(mut f: Vec<f64>, length: f64) -> Vec<f64> {
    f.retain(|x| (0.0..=length).contains(x));
    f.sort_by(f64::total_cmp);
    f.dedup_by(|a, b| (*a - *b).abs() < SAME);
    f
}

fn of_clip(c: &Clip, jumps: bool) -> Vec<f64> {
    let mut f = c.key_frames();
    f.extend(c.markers.iter().map(|m| m.frame));
    if jumps {
        let steps: Vec<f64> = c.all().into_iter().flat_map(|(_, _, t)| t.keys.windows(2).filter(|w| w[0].ease == Ease::Constant).map(|w| w[1].frame - HOLD)).collect();
        f.extend(steps);
    }
    f
}

/// Instants of some uses of other clips that cannot be skipped.
pub fn of_refs(b: &Bound, refs: &[ClipRef]) -> Vec<f64> {
    let mut f = Vec::new();
    for r in refs.iter().filter(|r| r.enabled) {
        let (Some(s), Some((used, end))) = (b.sources.get(&r.source), b.span(r)) else {
            continue;
        };
        f.extend([r.start - HOLD, r.start, r.start + r.fade_in, end - r.fade_out, end, end + HOLD]);
        for turn in 0..r.repeat as usize {
            let at = |x: f64| r.start + (x - r.offset + turn as f64 * used) / s.clip.fps / r.speed * b.clip.fps;
            f.extend(of_clip(&s.clip, true).into_iter().chain([r.offset + used - HOLD]).filter(|x| (r.offset..=r.offset + used).contains(x)).map(at));
        }
        f.extend(b.markers_of(std::slice::from_ref(r)).iter().map(|m| m.frame));
    }
    f
}

/// Instants of a clip that cannot be skipped: keys, markers, ends and jumps.
pub fn instants(b: &Bound) -> Vec<f64> {
    let mut f = vec![0.0, b.clip.length];
    f.extend(of_clip(&b.clip, !b.clip.plain()));
    f.extend(of_refs(b, &b.clip.refs));
    tidy(f, b.clip.length)
}

/// The same, for an actor.
pub fn actor_instants(b: &Bound, a: &crate::clip::Actor) -> Vec<f64> {
    let mut f = vec![0.0, b.clip.length];
    f.extend(a.path.iter().flat_map(|t| t.keys.iter().map(|k| k.frame)));
    f.extend(of_refs(b, &a.refs));
    tidy(f, b.clip.length)
}

fn grid(instants: &[f64]) -> Vec<f64> {
    let length = instants.last().copied().unwrap_or(0.0);
    let step = (length / MAX_SAMPLES).max(0.125);
    let n = (length / step).floor() as usize;
    tidy(instants.iter().copied().chain((0..=n).map(|i| i as f64 * step)).collect(), length)
}

/// Keep the samples a line through the others would miss.
fn thin(v: &[(f64, Xf)], (studs, degrees): (f32, f32)) -> Vec<(f64, Xf)> {
    let mut keep = vec![false; v.len()];
    let Some(last) = v.len().checked_sub(1) else {
        return Vec::new();
    };
    (keep[0], keep[last]) = (true, true);
    let mut todo = vec![(0, last)];
    while let Some((a, b)) = todo.pop() {
        let mut worst = (1.0f32, None);
        for i in a + 1..b {
            let t = ((v[i].0 - v[a].0) / (v[b].0 - v[a].0)) as f32;
            let x = rig::mix(v[a].1, v[b].1, t);
            let e = (x.p.distance(v[i].1.p) / studs).max(angle(x.q, v[i].1.q) / degrees);
            if e > worst.0 {
                worst = (e, Some(i));
            }
        }
        if let Some(i) = worst.1 {
            keep[i] = true;
            todo.extend([(a, i), (i, b)]);
        }
    }
    let mut out: Vec<(f64, Xf)> = v.iter().zip(keep).filter(|x| x.1).map(|x| *x.0).collect();
    // A thing that does not move needs one key.
    if out.len() == 2 && out[0].1.p.distance(out[1].1.p) < studs * 0.01 && angle(out[0].1.q, out[1].1.q) < degrees * 0.01 {
        out.pop();
    }
    out
}

/// Keys of one value.
pub fn keys(instants: &[f64], at: impl Fn(f64) -> Xf, tol: (f32, f32)) -> Vec<(f64, Xf)> {
    thin(&grid(instants).into_iter().map(|f| (f, at(f))).collect::<Vec<_>>(), tol)
}

fn value(k: &[(f64, Xf)], f: f64) -> Xf {
    let i = k.partition_point(|x| x.0 <= f + 1e-9);
    match (i.checked_sub(1).map(|i| k[i]), k.get(i)) {
        (Some(a), Some(b)) => rig::mix(a.1, b.1, ((f - a.0) / (b.0 - a.0)) as f32),
        (Some(a), None) => a.1,
        (None, b) => b.map_or(Xf::ID, |b| b.1),
    }
}

/// Keys of every joint that moves, so that no part is further off than the
/// tolerance. The error of a joint adds to those above it, so each one gets a
/// share of it.
pub fn rig_keys(r: &rig::RigDocument, instants: &[f64], at: impl Fn(f64) -> Pose, tol: (f32, f32)) -> Vec<(NodeId, Vec<(f64, Xf)>)> {
    let samples: Vec<(f64, Pose)> = grid(instants).into_iter().map(|f| (f, at(f))).collect();
    let joints: BTreeSet<&NodeId> = samples.iter().flat_map(|s| s.1.keys()).collect();
    let mut out = Vec::new();
    for share in [2.0, 4.0, 8.0, 16.0, 32.0] {
        out = joints
            .iter()
            .map(|j| {
                let v: Vec<(f64, Xf)> = samples.iter().map(|(f, p)| (*f, p.get(*j).copied().unwrap_or(Xf::ID))).collect();
                ((*j).clone(), thin(&v, (tol.0 / share, tol.1 / share)))
            })
            .collect::<Vec<_>>();
        let off = samples.iter().any(|(f, p)| {
            let got: Pose = out.iter().map(|(j, k)| (j.clone(), value(k, *f))).collect();
            let (x, y) = (rig::pose(r, Xf::ID, p), rig::pose(r, Xf::ID, &got));
            x.iter().any(|(i, a)| a.p.distance(y[i].p) > tol.0 || angle(a.q, y[i].q) > tol.1)
        });
        if !off {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use creativity_scene::xf::{Quat, Vec3};

    #[test]
    fn a_line_needs_two_keys_a_curve_some_and_a_jump_both_sides() {
        let line = keys(&[0.0, 100.0], |f| Xf::at(Vec3::X * f as f32), (0.01, 0.5));
        assert_eq!(line.len(), 2);
        assert_eq!(keys(&[0.0, 100.0], |_| Xf::at(Vec3::X), (0.01, 0.5)).len(), 1);
        let wave = |f: f64| Xf::new(Vec3::ZERO, Quat::from_rotation_x((f as f32 * 0.1).sin()));
        let k = keys(&[0.0, 100.0], wave, (0.01, 0.5));
        assert!(k.len() > 8 && k.len() < 60, "{}", k.len());
        assert!((0..=1000).all(|i| angle(value(&k, i as f64 / 10.0).q, wave(i as f64 / 10.0).q) < 0.6));
        let jump = |f: f64| Xf::at(Vec3::X * if f < 50.0 { 0.0 } else { 1.0 });
        let k = keys(&[0.0, 50.0 - HOLD, 50.0, 100.0], jump, (0.01, 0.5));
        assert!(k.len() == 4 && value(&k, 49.9).p.x < 0.01 && value(&k, 50.0).p.x > 0.99, "{k:?}");
    }
}
