//! Pixel effects for a layer once it is drawn: motion, zoom and spin blurs,
//! a glow and distortions (twirl, bulge, ripple and wave).
//!
//! Adapted from EffectCraft (MIT, commit 92b6014): the box radii that
//! approximate a Gaussian (`crates/raster/src/blur.rs`, Kovesi's "boxes for
//! Gauss"), the directional and radial blurs from the same file, the inverse
//! mapped warps of `crates/effects/src/distort.rs` and the bright pass of the
//! glow in `crates/effects/src/misc.rs`. Here they work on premultiplied
//! pixels with transparency outside, in plain threads instead of rayon.

/// Premultiplied RGBA, 0 to 1.
pub type Px = [f32; 4];

pub struct Img {
    pub w: usize,
    pub h: usize,
    pub data: Vec<Px>,
}

impl Img {
    pub fn new(w: usize, h: usize) -> Self {
        Self { w, h, data: vec![[0.0; 4]; w * h] }
    }

    fn get(&self, x: i64, y: i64) -> Px {
        if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 {
            return [0.0; 4];
        }
        self.data[y as usize * self.w + x as usize]
    }

    /// Bilinear sample with pixel centres at +0.5 and transparency outside.
    pub fn sample(&self, x: f64, y: f64) -> Px {
        let (fx, fy) = (x - 0.5, y - 0.5);
        if !fx.is_finite() || !fy.is_finite() {
            return [0.0; 4];
        }
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = ((fx - x0) as f32, (fy - y0) as f32);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let (a, b, c, d) = (self.get(x0, y0), self.get(x0 + 1, y0), self.get(x0, y0 + 1), self.get(x0 + 1, y0 + 1));
        std::array::from_fn(|i| {
            let top = a[i] + (b[i] - a[i]) * tx;
            let bot = c[i] + (d[i] - c[i]) * tx;
            top + (bot - top) * ty
        })
    }
}

/// Run `f(y, row)` over every row, split among a few threads when the image
/// is big enough to pay for them.
fn par_rows(data: &mut [Px], w: usize, f: impl Fn(usize, &mut [Px]) + Sync) {
    if w == 0 {
        return;
    }
    let h = data.len() / w;
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(16).min(h.max(1));
    if threads <= 1 || data.len() < 1 << 15 {
        for (y, row) in data.chunks_mut(w).enumerate() {
            f(y, row);
        }
        return;
    }
    let per = h.div_ceil(threads);
    std::thread::scope(|s| {
        for (i, chunk) in data.chunks_mut(per * w).enumerate() {
            let f = &f;
            s.spawn(move || {
                for (j, row) in chunk.chunks_mut(w).enumerate() {
                    f(i * per + j, row);
                }
            });
        }
    });
}

/// Each output pixel takes the source at `f(x, y)` (pixel coordinates,
/// centres at +0.5).
pub fn remap(src: &Img, f: impl Fn(f64, f64) -> (f64, f64) + Sync) -> Img {
    let mut out = Img::new(src.w, src.h);
    par_rows(&mut out.data, src.w, |y, row| {
        for (x, px) in row.iter_mut().enumerate() {
            let (sx, sy) = f(x as f64 + 0.5, y as f64 + 0.5);
            *px = src.sample(sx, sy);
        }
    });
    out
}

/// Turns the pixels around `c` by up to `angle` radians at the centre,
/// fading to none at radius `r`.
pub fn twirl(src: &Img, c: (f64, f64), r: f64, angle: f64) -> Img {
    let r = r.max(1.0);
    remap(src, |x, y| {
        let (dx, dy) = (x - c.0, y - c.1);
        let d = (dx * dx + dy * dy).sqrt();
        if d >= r {
            return (x, y);
        }
        let t = 1.0 - d / r;
        let (s, co) = (-angle * t * t).sin_cos();
        (c.0 + dx * co - dy * s, c.1 + dx * s + dy * co)
    })
}

/// Swells the middle of a circle of radius `r` (negative `height` pinches
/// it); 1 shows the centre twice as big.
pub fn bulge(src: &Img, c: (f64, f64), r: f64, height: f64) -> Img {
    let r = r.max(1.0);
    remap(src, |x, y| {
        let (dx, dy) = ((x - c.0) / r, (y - c.1) / r);
        let d2 = dx * dx + dy * dy;
        if d2 >= 1.0 {
            return (x, y);
        }
        let k = 1.0 - height * (1.0 - d2) * 0.5;
        (c.0 + dx * r * k, c.1 + dy * r * k)
    })
}

/// Rings that move the pixels towards and away from `c`, `height` pixels at
/// most, one every `wavelength` pixels, fading out at radius `r`.
pub fn ripple(src: &Img, c: (f64, f64), r: f64, wavelength: f64, height: f64) -> Img {
    let (r, wl) = (r.max(1.0), wavelength.max(1.0));
    remap(src, |x, y| {
        let (dx, dy) = (x - c.0, y - c.1);
        let d = (dx * dx + dy * dy).sqrt();
        if d >= r || d == 0.0 {
            return (x, y);
        }
        let o = (d / wl * std::f64::consts::TAU).sin() * height * (1.0 - d / r);
        (x + dx / d * o, y + dy / d * o)
    })
}

/// Waves across the layer: each column moves up or down `height` pixels at
/// most, one wave every `wavelength` pixels along `dir` (a unit vector).
pub fn wave(src: &Img, dir: (f64, f64), wavelength: f64, height: f64) -> Img {
    let wl = wavelength.max(1.0);
    let n = (-dir.1, dir.0);
    remap(src, |x, y| {
        let along = x * dir.0 + y * dir.1;
        let o = (along / wl * std::f64::consts::TAU).sin() * height;
        (x + n.0 * o, y + n.1 * o)
    })
}

/// Motion blur along `dir` (a unit vector) over `length` pixels.
pub fn directional_blur(src: &Img, dir: (f64, f64), length: f64) -> Img {
    if length < 0.5 {
        return Img { w: src.w, h: src.h, data: src.data.clone() };
    }
    let n = (length.ceil() as usize * 2 + 1).clamp(3, 257);
    let mut out = Img::new(src.w, src.h);
    par_rows(&mut out.data, src.w, |y, row| {
        for (x, px) in row.iter_mut().enumerate() {
            let mut acc = [0.0f32; 4];
            for i in 0..n {
                let t = (i as f64 / (n - 1) as f64 - 0.5) * length;
                let p = src.sample(x as f64 + 0.5 + dir.0 * t, y as f64 + 0.5 + dir.1 * t);
                for ch in 0..4 {
                    acc[ch] += p[ch];
                }
            }
            *px = acc.map(|v| v / n as f32);
        }
    });
    out
}

/// Samples a radial blur averages per pixel at every amount.
const RADIAL_SAMPLES: usize = 32;

/// Blur around `c`: a zoom of `amount` (a fraction of the distance to the
/// centre) or a spin of `amount` degrees.
pub fn radial_blur(src: &Img, c: (f64, f64), amount: f64, zoom: bool) -> Img {
    if amount.abs() < 1e-6 {
        return Img { w: src.w, h: src.h, data: src.data.clone() };
    }
    let n = RADIAL_SAMPLES;
    let t = |i: usize| i as f64 / (n - 1) as f64 - 0.5;
    // Zoom scales and spin turns, worked out once.
    let steps: Vec<(f64, f64)> = (0..n)
        .map(|i| {
            if zoom {
                let k = if amount.abs() <= 2.0 { 1.0 + t(i) * amount } else { (t(i) + 0.5) * (1.0 + amount.abs() / 2.0) };
                (k, 0.0)
            } else {
                let (s, co) = (t(i) * amount).to_radians().sin_cos();
                (co, s)
            }
        })
        .collect();
    let mut out = Img::new(src.w, src.h);
    par_rows(&mut out.data, src.w, |y, row| {
        for (x, px) in row.iter_mut().enumerate() {
            let (vx, vy) = (x as f64 + 0.5 - c.0, y as f64 + 0.5 - c.1);
            let mut acc = [0.0f32; 4];
            for &(a, b) in &steps {
                let p = src.sample(c.0 + vx * a - vy * b, c.1 + vx * b + vy * a);
                for ch in 0..4 {
                    acc[ch] += p[ch];
                }
            }
            *px = acc.map(|v| v / n as f32);
        }
    });
    out
}

/// Box radii for `n` passes that together blur like a Gaussian of `sigma`.
pub fn box_radii(sigma: f64, n: usize) -> Vec<usize> {
    if !sigma.is_finite() || sigma <= 0.0 || n == 0 {
        return vec![0; n];
    }
    let sigma = sigma.min(1e6);
    let w_ideal = (12.0 * sigma * sigma / n as f64 + 1.0).sqrt();
    let mut wl = w_ideal.floor() as i64;
    if wl % 2 == 0 {
        wl -= 1;
    }
    let wu = wl + 2;
    let m_ideal = (12.0 * sigma * sigma - (n as i64 * wl * wl) as f64 - 4.0 * n as f64 * wl as f64 - 3.0 * n as f64) / (-4.0 * wl as f64 - 4.0);
    let m = m_ideal.round() as i64;
    (0..n as i64).map(|i| (((if i < m { wl } else { wu }) - 1) / 2).max(0) as usize).collect()
}

/// One box pass of radius `r` along a line, transparent past its ends.
fn box_line(line: &[Px], r: usize, out: &mut [Px]) {
    let n = line.len();
    if r == 0 || n == 0 {
        out.copy_from_slice(line);
        return;
    }
    let norm = 1.0 / (2 * r + 1) as f32;
    let mut acc = [0.0f32; 4];
    for p in &line[..=r.min(n - 1)] {
        for c in 0..4 {
            acc[c] += p[c];
        }
    }
    for x in 0..n {
        out[x] = acc.map(|v| v * norm);
        if let Some(p) = line.get(x + r + 1) {
            for c in 0..4 {
                acc[c] += p[c];
            }
        }
        if x >= r {
            let p = line[x - r];
            for c in 0..4 {
                acc[c] -= p[c];
            }
        }
    }
}

/// Gaussian blur of `sigma` pixels: three box passes per axis.
pub fn gaussian(src: &Img, sigma: f64) -> Img {
    let radii = box_radii(sigma, 3);
    let (w, h) = (src.w, src.h);
    let mut a = src.data.clone();
    if radii.iter().all(|r| *r == 0) || w == 0 || h == 0 {
        return Img { w, h, data: a };
    }
    let mut tmp = vec![[0.0f32; 4]; w];
    for row in a.chunks_mut(w) {
        for &r in &radii {
            box_line(row, r, &mut tmp);
            row.copy_from_slice(&tmp);
        }
    }
    let (mut col, mut tmp) = (vec![[0.0f32; 4]; h], vec![[0.0f32; 4]; h]);
    for x in 0..w {
        for y in 0..h {
            col[y] = a[y * w + x];
        }
        for &r in &radii {
            box_line(&col, r, &mut tmp);
            std::mem::swap(&mut col, &mut tmp);
        }
        for y in 0..h {
            a[y * w + x] = col[y];
        }
    }
    Img { w, h, data: a }
}

fn luminance(r: f32, g: f32, b: f32) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Light that spills around the bright parts: what is brighter than
/// `threshold` (0 to 1) is tinted, blurred by `sigma` pixels and added on top,
/// `intensity` times. A threshold of 0 makes the whole layer glow.
pub fn glow(img: &mut Img, threshold: f32, sigma: f64, intensity: f32, tint: [f32; 3]) {
    let thr = threshold.clamp(0.0, 0.999);
    let mut bright = Img { w: img.w, h: img.h, data: img.data.clone() };
    for px in &mut bright.data {
        let a = px[3];
        if a <= 0.0 {
            *px = [0.0; 4];
            continue;
        }
        let l = luminance(px[0] / a, px[1] / a, px[2] / a);
        let k = ((l - thr) / (1.0 - thr)).clamp(0.0, 1.0);
        *px = [px[0] * k * tint[0], px[1] * k * tint[1], px[2] * k * tint[2], a * k];
    }
    let g = gaussian(&bright, sigma.max(0.5));
    for (o, g) in img.data.iter_mut().zip(&g.data) {
        for c in 0..3 {
            o[c] += g[c] * intensity;
        }
        o[3] = (o[3] + (g[3] * intensity).min(1.0) * (1.0 - o[3])).min(1.0);
        // Premultiplied colour never passes its own coverage.
        for c in 0..3 {
            o[c] = o[c].min(o[3]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A white square of side `s` in the middle of an `n` × `n` image.
    fn square(n: usize, s: usize) -> Img {
        let mut img = Img::new(n, n);
        let o = (n - s) / 2;
        for y in o..o + s {
            for x in o..o + s {
                img.data[y * n + x] = [1.0; 4];
            }
        }
        img
    }

    fn alpha(img: &Img, x: usize, y: usize) -> f32 {
        img.data[y * img.w + x][3]
    }

    #[test]
    fn blurs_spread_the_way_they_say() {
        let img = square(64, 16);
        let total = |i: &Img| i.data.iter().map(|p| p[3]).sum::<f32>();
        // A Gaussian keeps what there is and spreads it out on every side.
        let g = gaussian(&img, 4.0);
        assert!((total(&g) - total(&img)).abs() < 1.0);
        assert!(alpha(&g, 32, 21) > 0.05 && alpha(&g, 21, 32) > 0.05 && alpha(&g, 32, 32) > 0.9);
        // A horizontal motion blur smears sideways only.
        let m = directional_blur(&img, (1.0, 0.0), 20.0);
        assert!(alpha(&m, 18, 32) > 0.1 && alpha(&m, 32, 20) == 0.0);
        // A zoom blur stretches away from the centre, a spin blur around it:
        // a corner reaches further out along the diagonal with zoom.
        let z = radial_blur(&img, (32.0, 32.0), 0.6, true);
        let s = radial_blur(&img, (32.0, 32.0), 40.0, false);
        assert!(alpha(&z, 42, 42) > alpha(&img, 42, 42));
        assert!(alpha(&s, 39, 39) < 0.99 && alpha(&s, 32, 32) > 0.99);
    }

    #[test]
    fn distortions_move_pixels_around_the_centre_only_inside_their_reach() {
        // A vertical stripe through the middle.
        let mut img = Img::new(64, 64);
        for y in 0..64 {
            for x in 30..34 {
                img.data[y * 64 + x] = [1.0; 4];
            }
        }
        let c = (32.0, 32.0);
        let t = twirl(&img, c, 20.0, 1.5);
        // Turned near the centre, untouched past the radius.
        assert!(alpha(&t, 32, 24) < 0.5 && alpha(&t, 32, 32) > 0.5);
        assert_eq!(alpha(&t, 31, 2), 1.0);
        // A bulge widens the stripe in the middle, a pinch narrows it.
        let wide = |i: &Img| (0..64).filter(|x| alpha(i, *x, 32) > 0.5).count();
        assert!(wide(&bulge(&img, c, 24.0, 0.8)) > wide(&img));
        assert!(wide(&bulge(&img, c, 24.0, -0.8)) < wide(&img));
        // Waves bend the stripe; at zero height nothing moves.
        let w = wave(&img, (0.0, 1.0), 16.0, 6.0);
        assert!((0..64).any(|y| alpha(&w, 37, y) > 0.5));
        assert_eq!(wave(&img, (0.0, 1.0), 16.0, 0.0).data, img.data);
        let r = ripple(&img, c, 30.0, 8.0, 3.0);
        assert!(r.data != img.data && alpha(&r, 31, 1) == 1.0);
    }

    #[test]
    fn a_glow_lights_around_bright_parts_and_skips_dark_ones() {
        let mut lit = square(48, 10);
        glow(&mut lit, 0.5, 4.0, 1.0, [1.0, 0.5, 0.0]);
        // Light spills outside the square, tinted.
        let p = lit.data[24 * 48 + 16];
        assert!(p[3] > 0.05 && p[0] > p[2]);
        // A dark square under the threshold gives nothing.
        let mut dark = square(48, 10);
        for px in &mut dark.data {
            *px = [px[0] * 0.2, px[1] * 0.2, px[2] * 0.2, px[3]];
        }
        glow(&mut dark, 0.5, 4.0, 1.0, [1.0; 3]);
        assert_eq!(dark.data[24 * 48 + 16][3], 0.0);
        // Colour never passes coverage.
        assert!(lit.data.iter().all(|p| p[0] <= p[3] + 1e-6 && p[1] <= p[3] + 1e-6));
    }
}
