//! Segment easing. `t` and the result are progress between two keys.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ease {
    Linear,
    Constant,
    Cubic,
    Elastic,
    Bounce,
    Bezier,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    In,
    Out,
    InOut,
}

impl Ease {
    pub fn named(s: &str) -> Self {
        match s {
            "Constant" => Ease::Constant,
            "Cubic" => Ease::Cubic,
            "Elastic" => Ease::Elastic,
            "Bounce" => Ease::Bounce,
            "Bezier" => Ease::Bezier,
            _ => Ease::Linear,
        }
    }
    /// Survives a KeyframeSequence exactly. The rest are baked: what Studio
    /// does with their direction is documented as reversed for legacy reasons.
    pub fn native(self) -> bool {
        matches!(self, Ease::Linear | Ease::Constant)
    }
}

impl Dir {
    pub fn named(s: &str) -> Self {
        match s {
            "In" => Dir::In,
            "Out" => Dir::Out,
            _ => Dir::InOut,
        }
    }
}

/// Curves that arrive: the "out" shape of each family.
fn out(e: Ease, t: f64) -> f64 {
    match e {
        Ease::Cubic => 1.0 - (1.0 - t).powi(3),
        Ease::Elastic if t <= 0.0 || t >= 1.0 => t,
        Ease::Elastic => 2f64.powf(-10.0 * t) * ((t - 0.075) * std::f64::consts::TAU / 0.3).sin() + 1.0,
        Ease::Bounce => {
            let (n, d) = (7.5625, 2.75);
            if t < 1.0 / d {
                n * t * t
            } else if t < 2.0 / d {
                n * (t - 1.5 / d).powi(2) + 0.75
            } else if t < 2.5 / d {
                n * (t - 2.25 / d).powi(2) + 0.9375
            } else {
                n * (t - 2.625 / d).powi(2) + 0.984375
            }
        }
        _ => t,
    }
}

/// `h`: both handles of a Bézier segment, in progress space.
pub fn ease(e: Ease, d: Dir, h: [f32; 4], t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    match e {
        Ease::Linear => t,
        Ease::Constant => {
            if t >= 1.0 {
                1.0
            } else {
                0.0
            }
        }
        Ease::Bezier => bezier(h, t),
        _ => match d {
            Dir::Out => out(e, t),
            Dir::In => 1.0 - out(e, 1.0 - t),
            Dir::InOut if t < 0.5 => (1.0 - out(e, 1.0 - 2.0 * t)) / 2.0,
            Dir::InOut => (1.0 + out(e, 2.0 * t - 1.0)) / 2.0,
        },
    }
}

fn bezier(h: [f32; 4], t: f64) -> f64 {
    let [x1, y1, x2, y2] = h.map(f64::from);
    // Time cannot go back.
    let (x1, x2) = (x1.clamp(0.0, 1.0), x2.clamp(0.0, 1.0));
    let at = |a: f64, b: f64, s: f64| 3.0 * (1.0 - s).powi(2) * s * a + 3.0 * (1.0 - s) * s * s * b + s.powi(3);
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..40 {
        let m = (lo + hi) / 2.0;
        if at(x1, x2, m) < t {
            lo = m;
        } else {
            hi = m;
        }
    }
    at(y1, y2, (lo + hi) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: [f32; 4] = [0.33, 0.0, 0.67, 1.0];

    #[test]
    fn every_curve_starts_and_ends_on_its_keys() {
        for e in [Ease::Linear, Ease::Constant, Ease::Cubic, Ease::Elastic, Ease::Bounce, Ease::Bezier] {
            for d in [Dir::In, Dir::Out, Dir::InOut] {
                assert!(ease(e, d, H, 0.0).abs() < 1e-6, "{e:?} {d:?}");
                assert!((ease(e, d, H, 1.0) - 1.0).abs() < 1e-6, "{e:?} {d:?}");
                // Continuous except the step.
                if e != Ease::Constant {
                    let j = (0..1000).map(|i| (ease(e, d, H, (i + 1) as f64 / 1000.0) - ease(e, d, H, i as f64 / 1000.0)).abs()).fold(0.0, f64::max);
                    assert!(j < 0.08, "{e:?} {d:?} jumps {j}");
                }
            }
        }
    }

    #[test]
    fn directions_and_handles_shape_the_curve() {
        assert!(ease(Ease::Cubic, Dir::In, H, 0.3) < 0.1 && ease(Ease::Cubic, Dir::Out, H, 0.3) > 0.6);
        assert!((ease(Ease::Cubic, Dir::InOut, H, 0.5) - 0.5).abs() < 1e-9);
        assert!((ease(Ease::Bezier, Dir::In, [0.25, 0.25, 0.75, 0.75], 0.4) - 0.4).abs() < 1e-6, "straight handles are linear");
        assert!(ease(Ease::Bezier, Dir::In, [0.0, 1.0, 0.0, 1.0], 0.2) > 0.6);
        assert_eq!(ease(Ease::Constant, Dir::In, H, 0.999), 0.0);
    }
}
