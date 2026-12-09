//! The clock (plan §7.2): rational time as whole ticks of 1/705 600 000 s, a
//! rate that divides every usual frame and sample rate, NTSC ones included.
//! Three times are kept apart: the sequence's, the source's and audio samples.

use serde::{Deserialize, Serialize};

pub const PER_SECOND: i64 = 705_600_000;

/// Ticks of the sequence or of a source.
pub type Ticks = i64;

/// Longest sequence: two hours.
pub const MAX: Ticks = 2 * 3600 * PER_SECOND;

/// `a × b / c`, to the nearest.
pub fn scale(a: i64, b: i64, c: i64) -> i64 {
    let (n, d) = (a as i128 * b as i128, c as i128);
    let (n, d) = if d < 0 { (-n, -d) } else { (n, d) };
    (n + d / 2).div_euclid(d) as i64
}

/// `a × b / c`, down.
pub fn scale_down(a: i64, b: i64, c: i64) -> i64 {
    (a as i128 * b as i128).div_euclid(c as i128) as i64
}

pub fn seconds(t: Ticks) -> f64 {
    t as f64 / PER_SECOND as f64
}

pub fn ticks(s: f64) -> Ticks {
    (s * PER_SECOND as f64).round() as Ticks
}

/// Frames per second as a fraction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rate {
    pub num: i64,
    pub den: i64,
}

pub const RATES: &[(Rate, &str)] = &[
    (Rate::new(24_000, 1001), "23,976"),
    (Rate::new(24, 1), "24"),
    (Rate::new(25, 1), "25"),
    (Rate::new(30_000, 1001), "29,97"),
    (Rate::new(30, 1), "30"),
    (Rate::new(50, 1), "50"),
    (Rate::new(60_000, 1001), "59,94"),
    (Rate::new(60, 1), "60"),
];

impl Rate {
    pub const fn new(num: i64, den: i64) -> Self {
        Self { num, den }
    }
    pub fn fps(self) -> f64 {
        self.num as f64 / self.den as f64
    }
    /// `30`, `29.97` or `30000/1001`.
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim().replace(',', ".");
        let r = match s.split_once('/') {
            Some((a, b)) => Self::new(a.trim().parse().ok()?, b.trim().parse().ok()?),
            None => {
                let f: f64 = s.parse().ok()?;
                match RATES.iter().find(|(r, _)| (r.fps() - f).abs() < 0.006) {
                    Some((r, _)) => *r,
                    None if f.fract() == 0.0 => Self::new(f as i64, 1),
                    None => return None,
                }
            }
        };
        r.valid().then_some(r)
    }
    pub fn valid(self) -> bool {
        self.num > 0 && self.den > 0 && self.den <= 100_000 && (1.0..=240.0).contains(&self.fps())
    }
    /// Start of a frame.
    pub fn at(self, frame: i64) -> Ticks {
        scale(frame, PER_SECOND * self.den, self.num)
    }
    /// Frame shown at a time.
    pub fn frame(self, t: Ticks) -> i64 {
        // A frame may start up to half a tick after its exact place.
        scale_down(t * 2 + 1, self.num, 2 * PER_SECOND * self.den)
    }
    pub fn nearest(self, t: Ticks) -> i64 {
        scale(t, self.num, PER_SECOND * self.den)
    }
    /// Frames needed to cover a duration.
    pub fn count(self, t: Ticks) -> i64 {
        let n = self.frame(t);
        n + (self.at(n) < t) as i64
    }
    pub fn snap(self, t: Ticks) -> Ticks {
        self.at(self.nearest(t))
    }
    pub fn on_grid(self, t: Ticks) -> bool {
        self.snap(t) == t
    }
}

impl std::fmt::Display for Rate {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match RATES.iter().find(|(r, _)| r == self) {
            Some((_, n)) => f.write_str(n),
            None if self.den == 1 => write!(f, "{}", self.num),
            None => write!(f, "{}/{}", self.num, self.den),
        }
    }
}

/// Audio sample at a time.
pub fn sample(t: Ticks, rate: u32) -> i64 {
    scale(t, rate as i64, PER_SECOND)
}

/// `1:02:03:04` — hours only if there are any; the last part is the frame.
pub fn label(t: Ticks, r: Rate) -> String {
    let whole = (r.fps().round() as i64).max(1);
    let n = r.frame(t.max(0));
    // Count of frames, as editors do: it drifts from the wall clock at NTSC rates.
    let (s, f) = (n / whole, n % whole);
    let head = if s >= 3600 { format!("{}:", s / 3600) } else { String::new() };
    format!("{head}{:02}:{:02}:{:02}", s / 60 % 60, s % 60, f)
}

/// Speed as thousandths, so source times stay exact.
pub fn speed_milli(v: f64) -> i64 {
    (v * 1000.0).round().clamp(50.0, 20_000.0) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usual_rates_are_exact_and_frames_go_back_and_forth() {
        for (r, _) in RATES {
            assert_eq!(PER_SECOND as i128 * r.den as i128 % r.num as i128, 0, "{r}");
            for f in (0..400).chain([107_892, 5_000_001]) {
                let t = r.at(f);
                assert_eq!((r.frame(t), r.nearest(t), r.count(t)), (f, f, f), "{r} {f}");
                assert_eq!((r.frame(t - 1), r.count(t + 1), r.on_grid(t + 1)), (f - 1, f + 1, false));
            }
        }
        for s in [22_050, 24_000, 44_100, 48_000, 96_000] {
            assert_eq!(PER_SECOND % s, 0);
        }
        // An odd rate still goes back and forth.
        let odd = Rate::new(17, 3);
        assert!((0..5000).all(|f| odd.frame(odd.at(f)) == f));
        assert_eq!(Rate::parse("29.97"), Some(Rate::new(30_000, 1001)));
        assert_eq!(Rate::parse("12"), Some(Rate::new(12, 1)));
        assert_eq!((Rate::parse("0"), Rate::parse("30/0"), Rate::parse("nan"), Rate::parse("12.34")), (None, None, None, None));
        assert_eq!(label(Rate::new(30, 1).at(95), Rate::new(30, 1)), "00:03:05");
        assert_eq!(sample(PER_SECOND / 3, 48_000), 16_000);
    }
}
