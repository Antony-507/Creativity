//! Photo development tools adapted from craft-libs' `craft-develop` (the
//! core of lightcraft and photocraft; MIT OR Apache-2.0, commit 4844c8b):
//! the parametric tone curve (curve.rs), the 8-band colour mixer in OkLCh
//! (colorops.rs) and 3D LUTs from `.cube` files (lut.rs). Their settings
//! model and colour-space crates were replaced by plain numbers and the
//! OkLab matrices for linear sRGB.

use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;

// ---- Parametric tone curve (curve.rs) ----

/// Resolution the curve is sampled at.
const PARAM_LUT: usize = 1024;

/// A Lightroom-style tone curve: four regions (shadows, darks, lights,
/// highlights) between three splits, each a cosine bump, summed and forced
/// monotone.
#[derive(Clone, Debug)]
pub struct ParametricCurve {
    lut: Vec<f32>,
}

impl ParametricCurve {
    /// `amounts` −100..100 in graph order; `splits` fractions of the graph.
    pub fn new(amounts: [f64; 4], splits: [f64; 3]) -> ParametricCurve {
        let s0 = splits[0].clamp(0.0, 1.0) as f32;
        let s1 = (splits[1].clamp(s0 as f64, 1.0)) as f32;
        let s2 = (splits[2].clamp(s1 as f64, 1.0)) as f32;
        let a = amounts.map(|a| if a.is_finite() { a.clamp(-100.0, 100.0) } else { 0.0 });
        let regions = [(0.0, s0, a[0]), (s0, s1, a[1]), (s1, s2, a[2]), (s2, 1.0, a[3])];
        let mut lut = vec![0.0_f32; PARAM_LUT];
        let mut prev = 0.0_f32;
        for (i, entry) in lut.iter_mut().enumerate() {
            let x = i as f32 / (PARAM_LUT - 1) as f32;
            let mut d = 0.0_f32;
            for (a, b, amt) in regions {
                if amt == 0.0 {
                    continue;
                }
                let (ctr, half) = ((a + b) / 2.0, (b - a) * 0.75 + 0.05);
                if half <= f32::EPSILON {
                    continue;
                }
                let t = ((x - ctr) / half).clamp(-1.0, 1.0);
                d += (amt / 100.0) as f32 * 0.22 * (0.5 + 0.5 * (t * PI).cos());
            }
            let y = (x + d * 4.0 * x * (1.0 - x)).clamp(0.0, 1.0);
            prev = prev.max(y);
            *entry = prev;
        }
        ParametricCurve { lut }
    }

    /// The curve at `x` (0 black, 1 white), read off the table.
    pub fn at(&self, x: f32) -> f32 {
        let x = if x.is_nan() { 0.0 } else { x.clamp(0.0, 1.0) };
        let at = x * (PARAM_LUT - 1) as f32;
        let i = (at.floor() as usize).min(PARAM_LUT - 1);
        let cur = self.lut[i];
        let next = self.lut.get(i + 1).copied().unwrap_or(cur);
        cur + (next - cur) * (at - i as f32)
    }
}

// ---- OkLab on linear sRGB ----

fn cbrt(v: f32) -> f32 {
    v.signum() * v.abs().cbrt()
}

/// Linear sRGB to OkLab (Björn Ottosson's matrices).
pub fn oklab(c: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = c;
    let l = cbrt(0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b);
    let m = cbrt(0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b);
    let s = cbrt(0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b);
    [0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s, 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s, 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s]
}

/// OkLab to linear sRGB.
pub fn from_oklab(lab: [f32; 3]) -> [f32; 3] {
    let [l0, a, b] = lab;
    let l = (l0 + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (l0 - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (l0 - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s, -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s, -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s]
}

fn wrap(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}

// ---- Colour mixer (colorops.rs) ----

/// HSV hues of the mixer's bands: red, orange, yellow, green, aqua, blue,
/// purple, magenta.
pub const MIXER_HUES: [f64; 8] = [0.0, 30.0, 60.0, 120.0, 180.0, 225.0, 270.0, 315.0];

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let c = v * s;
    let hp = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [r + m, g + m, b + m]
}

fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// OkLCh hue of each band's centre.
fn band_hues() -> &'static [f32; 8] {
    static H: OnceLock<[f32; 8]> = OnceLock::new();
    H.get_or_init(|| {
        MIXER_HUES.map(|deg| {
            let lab = oklab(hsv_to_rgb(deg as f32, 1.0, 1.0).map(srgb_to_linear));
            lab[2].atan2(lab[1])
        })
    })
}

/// How much of each band hue `h` belongs to: raised cosines between
/// neighbouring bands that add up to one.
pub fn band_weights(h: f32) -> [f32; 8] {
    let hues = band_hues();
    let mut w = [0.0f32; 8];
    for i in 0..8 {
        let a = hues[i];
        let b = hues[(i + 1) % 8];
        let span = wrap(b - a).rem_euclid(TAU);
        let d = wrap(h - a).rem_euclid(TAU);
        if d <= span {
            let t = d / span;
            let s = 0.5 - 0.5 * (t * PI).cos();
            w[i] += 1.0 - s;
            w[(i + 1) % 8] += s;
            break;
        }
    }
    w
}

/// The colour mixer: per band, hue, saturation and luminance −100..100.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mixer {
    pub hue: [f32; 8],
    pub sat: [f32; 8],
    pub lum: [f32; 8],
}

impl Mixer {
    pub fn is_neutral(&self) -> bool {
        self.hue.iter().chain(&self.sat).chain(&self.lum).all(|v| *v == 0.0)
    }

    /// Linear sRGB in and out.
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        if self.is_neutral() {
            return rgb;
        }
        let lab = oklab(rgb);
        let (mut l, mut c, mut h) = (lab[0], lab[1].hypot(lab[2]), lab[2].atan2(lab[1]));
        let w = band_weights(h);
        let (mut dh, mut ds, mut dl) = (0.0, 0.0, 0.0);
        for i in 0..8 {
            dh += w[i] * self.hue[i] / 100.0 * 0.5;
            ds += w[i] * self.sat[i] / 100.0;
            dl += w[i] * self.lum[i] / 100.0 * 0.18;
        }
        // Greys have no hue: the mixer leaves them.
        let chroma_w = (c / 0.12).min(1.0);
        h += dh * chroma_w;
        c *= (1.0 + ds).max(0.0);
        l += dl * chroma_w * l.max(0.05).sqrt();
        let (s, co) = h.sin_cos();
        from_oklab([l, c * co, c * s])
    }
}

// ---- 3D LUT (lut.rs) ----

/// A 3D colour lookup table from a `.cube` file.
#[derive(Clone, Debug, PartialEq)]
pub struct Lut3d {
    pub size: usize,
    pub data: Vec<[f32; 3]>,
    pub domain_min: [f32; 3],
    pub domain_max: [f32; 3],
    pub title: Option<String>,
}

impl Lut3d {
    /// Parse a `.cube` file (`LUT_3D_SIZE`, optional `DOMAIN_MIN` and
    /// `DOMAIN_MAX`, then size³ "r g b" lines with red changing fastest).
    pub fn parse_cube(text: &str) -> Result<Lut3d, String> {
        let (mut size, mut title) = (0usize, None);
        let (mut min, mut max) = ([0.0f32; 3], [1.0f32; 3]);
        let mut data = Vec::new();
        let three = |rest: &str| -> Option<[f32; 3]> {
            let v: Vec<f32> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            (v.len() == 3 && v.iter().all(|x| x.is_finite())).then(|| [v[0], v[1], v[2]])
        };
        for line in text.lines() {
            let l = line.trim();
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            if let Some(r) = l.strip_prefix("TITLE") {
                title = Some(r.trim().trim_matches('"').to_string());
            } else if let Some(r) = l.strip_prefix("LUT_3D_SIZE") {
                size = r.trim().parse().map_err(|_| format!("LUT_3D_SIZE no válido: `{}`", r.trim()))?;
                if !(2..=256).contains(&size) {
                    return Err(format!("LUT_3D_SIZE {size} fuera de rango"));
                }
            } else if l.starts_with("LUT_1D_SIZE") {
                return Err("las LUT de una dimensión no están admitidas (solo .cube 3D)".into());
            } else if let Some(r) = l.strip_prefix("DOMAIN_MIN") {
                min = three(r).ok_or("DOMAIN_MIN no válido")?;
            } else if let Some(r) = l.strip_prefix("DOMAIN_MAX") {
                max = three(r).ok_or("DOMAIN_MAX no válido")?;
            } else if l.starts_with(|c: char| c.is_ascii_alphabetic()) {
                // `nan` or `inf` data start with a letter too: bad data, not a keyword.
                if l.split_whitespace().next().is_some_and(|w| w.parse::<f32>().is_ok()) {
                    return Err(format!("línea no válida `{l}`"));
                }
            } else {
                data.push(three(l).ok_or_else(|| format!("línea no válida `{l}`"))?);
            }
        }
        if size == 0 {
            return Err("no es una LUT .cube 3D (falta LUT_3D_SIZE)".into());
        }
        if data.len() != size * size * size {
            return Err(format!("se esperaban {} entradas y hay {}", size * size * size, data.len()));
        }
        Ok(Lut3d { size, data, domain_min: min, domain_max: max, title })
    }

    /// Look up `c` (trilinear).
    pub fn apply(&self, c: [f32; 3]) -> [f32; 3] {
        let n = self.size;
        let s = (n - 1) as f32;
        let mut idx = [0usize; 3];
        let mut frac = [0.0f32; 3];
        for k in 0..3 {
            let span = (self.domain_max[k] - self.domain_min[k]).max(1e-6);
            let x = ((c[k] - self.domain_min[k]) / span).clamp(0.0, 1.0) * s;
            let i = (x.floor() as usize).min(n - 2);
            idx[k] = i;
            frac[k] = x - i as f32;
        }
        let at = |r: usize, g: usize, b: usize| self.data[r + n * (g + n * b)];
        let lerp = |a: [f32; 3], b: [f32; 3], t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
        let (r, g, b) = (idx[0], idx[1], idx[2]);
        let c00 = lerp(at(r, g, b), at(r + 1, g, b), frac[0]);
        let c10 = lerp(at(r, g + 1, b), at(r + 1, g + 1, b), frac[0]);
        let c01 = lerp(at(r, g, b + 1), at(r + 1, g, b + 1), frac[0]);
        let c11 = lerp(at(r, g + 1, b + 1), at(r + 1, g + 1, b + 1), frac[0]);
        lerp(lerp(c00, c10, frac[1]), lerp(c01, c11, frac[1]), frac[2])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(f: impl Fn([f32; 3]) -> [f32; 3], n: usize) -> String {
        let mut s = format!("TITLE \"prueba\"\nLUT_3D_SIZE {n}\n");
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    let c = f([r as f32 / (n - 1) as f32, g as f32 / (n - 1) as f32, b as f32 / (n - 1) as f32]);
                    s.push_str(&format!("{} {} {}\n", c[0], c[1], c[2]));
                }
            }
        }
        s
    }

    #[test]
    fn a_cube_lut_reads_and_looks_up_colours() {
        let id = Lut3d::parse_cube(&cube(|c| c, 17)).unwrap();
        assert_eq!(id.title.as_deref(), Some("prueba"));
        let v = id.apply([0.2, 0.55, 0.9]);
        assert!(v.iter().zip([0.2, 0.55, 0.9]).all(|(a, b)| (a - b).abs() < 1e-5), "{v:?}");
        let swap = Lut3d::parse_cube(&cube(|c| [c[2], c[1], c[0]], 9)).unwrap();
        let v = swap.apply([0.1, 0.5, 0.8]);
        assert!((v[0] - 0.8).abs() < 1e-5 && (v[2] - 0.1).abs() < 1e-5, "{v:?}");
        assert!(Lut3d::parse_cube("LUT_1D_SIZE 4\n0 0 0").is_err());
        assert!(Lut3d::parse_cube("LUT_3D_SIZE 2\n0 0 0\n").is_err(), "too few entries");
        assert!(Lut3d::parse_cube(&format!("LUT_3D_SIZE 2\n{}", "nan 0 0\n".repeat(8))).is_err());
    }

    #[test]
    fn the_curve_is_monotone_and_each_region_moves_its_tones() {
        let flat = ParametricCurve::new([0.0; 4], [0.25, 0.5, 0.75]);
        assert!((flat.at(0.3) - 0.3).abs() < 1e-3);
        let c = ParametricCurve::new([0.0, 0.0, 100.0, 0.0], [0.25, 0.5, 0.75]);
        assert!(c.at(0.62) > 0.66, "lights up: {}", c.at(0.62));
        assert!((c.at(0.1) - 0.1).abs() < 0.01, "shadows stay: {}", c.at(0.1));
        let wild = ParametricCurve::new([-100.0, 100.0, -100.0, 100.0], [0.25, 0.5, 0.75]);
        let mut prev = 0.0;
        for i in 0..=100 {
            let y = wild.at(i as f32 / 100.0);
            assert!(y >= prev);
            prev = y;
        }
        assert_eq!((wild.at(0.0), wild.at(1.0)), (0.0, 1.0));
    }

    #[test]
    fn the_mixer_changes_its_own_band_and_leaves_greys() {
        let mut m = Mixer::default();
        m.sat[5] = -100.0; // blue
        let blue = m.apply([0.02, 0.1, 0.8]);
        let lab = oklab(blue);
        assert!(lab[1].hypot(lab[2]) < 0.02, "blue loses its colour: {blue:?}");
        let red = m.apply([0.8, 0.05, 0.03]);
        assert!((red[0] - 0.8).abs() < 0.01, "red is another band: {red:?}");
        let grey = m.apply([0.2, 0.2, 0.2]);
        assert!(grey.iter().all(|v| (v - 0.2).abs() < 1e-3), "{grey:?}");
        let w = band_weights(band_hues()[3]);
        assert!(w[3] > 0.99 && (w.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        // OkLab round trip.
        let back = from_oklab(oklab([0.3, 0.6, 0.1]));
        assert!(back.iter().zip([0.3, 0.6, 0.1]).all(|(a, b)| (a - b).abs() < 1e-4), "{back:?}");
    }
}
