//! Image tracing: a picture becomes a few filled vector shapes, one per
//! colour. Colours are found with k-means; each shape covers its colour and
//! every less common one, so the stack leaves no gaps between colours. The
//! pixel staircases are cut at their midpoints, simplified and fitted with
//! curves, keeping sharp corners.

use image::RgbaImage;
use std::collections::HashMap;
use vello_cpu::kurbo::{BezPath, Point};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TraceOptions {
    /// Colours to keep, 2 or more.
    pub colors: usize,
    /// How far, in pixels, the outline may stray to stay simple.
    pub tolerance: f64,
    /// Specks smaller than this many pixels are dropped.
    pub min_area: f64,
}

impl Default for TraceOptions {
    fn default() -> Self {
        TraceOptions { colors: 6, tolerance: 1.0, min_area: 6.0 }
    }
}

/// One colour of the result, in image pixels, drawn bottom first.
#[derive(Clone, Debug)]
pub struct Traced {
    pub color: [u8; 3],
    pub path: BezPath,
}

fn dist2(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

/// The `k` main colours of the opaque pixels.
pub fn palette(img: &RgbaImage, k: usize) -> Vec<[f32; 3]> {
    let opaque: Vec<[f32; 3]> = img.pixels().filter(|p| p[3] >= 128).map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).collect();
    if opaque.is_empty() {
        return Vec::new();
    }
    let step = (opaque.len() / 40_000).max(1);
    let sample: Vec<[f32; 3]> = opaque.iter().step_by(step).copied().collect();
    let k = k.clamp(1, 64).min(sample.len());
    // Start far apart: each new centre is the sample farthest from the others.
    let mean = sample.iter().fold([0.0f32; 3], |a, c| [a[0] + c[0], a[1] + c[1], a[2] + c[2]]).map(|v| v / sample.len() as f32);
    let mut centres = vec![*sample.iter().min_by(|a, b| dist2(**a, mean).total_cmp(&dist2(**b, mean))).unwrap()];
    while centres.len() < k {
        let far = sample.iter().max_by(|a, b| {
            let da = centres.iter().map(|c| dist2(**a, *c)).fold(f32::MAX, f32::min);
            let db = centres.iter().map(|c| dist2(**b, *c)).fold(f32::MAX, f32::min);
            da.total_cmp(&db)
        });
        match far {
            Some(f) if !centres.contains(f) => centres.push(*f),
            _ => break,
        }
    }
    for _ in 0..12 {
        let mut sums = vec![([0.0f64; 3], 0usize); centres.len()];
        for s in &sample {
            let i = nearest(&centres, *s);
            sums[i].0[0] += s[0] as f64;
            sums[i].0[1] += s[1] as f64;
            sums[i].0[2] += s[2] as f64;
            sums[i].1 += 1;
        }
        for (c, (s, n)) in centres.iter_mut().zip(sums) {
            if n > 0 {
                *c = s.map(|v| (v / n as f64) as f32);
            }
        }
    }
    centres
}

fn nearest(centres: &[[f32; 3]], c: [f32; 3]) -> usize {
    (0..centres.len()).min_by(|a, b| dist2(centres[*a], c).total_cmp(&dist2(centres[*b], c))).unwrap_or(0)
}

/// The image as stacked shapes, the most common colour first.
pub fn trace(img: &RgbaImage, o: &TraceOptions) -> Vec<Traced> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let centres = palette(img, o.colors.max(2));
    if centres.is_empty() || w == 0 || h == 0 {
        return Vec::new();
    }
    const CLEAR: u8 = u8::MAX;
    let labels: Vec<u8> = img.pixels().map(|p| if p[3] < 128 { CLEAR } else { nearest(&centres, [p[0] as f32, p[1] as f32, p[2] as f32]) as u8 }).collect();
    let mut count = vec![0usize; centres.len()];
    for &l in labels.iter().filter(|l| **l != CLEAR) {
        count[l as usize] += 1;
    }
    let mut order: Vec<usize> = (0..centres.len()).filter(|i| count[*i] > 0).collect();
    order.sort_by(|a, b| count[*b].cmp(&count[*a]));
    let mut rank = vec![usize::MAX; centres.len()];
    for (r, c) in order.iter().enumerate() {
        rank[*c] = r;
    }
    order
        .iter()
        .enumerate()
        .filter_map(|(r, &c)| {
            let mask: Vec<bool> = labels.iter().map(|&l| l != CLEAR && rank[l as usize] >= r).collect();
            let path = outline(&mask, w, h, o);
            (!path.is_empty()).then(|| Traced { color: centres[c].map(|v| v.round().clamp(0.0, 255.0) as u8), path })
        })
        .collect()
}

/// Closed outlines of the `true` pixels, holes included (non-zero filling).
pub fn outline(mask: &[bool], w: usize, h: usize, o: &TraceOptions) -> BezPath {
    let inside = |x: i64, y: i64| x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && mask[y as usize * w + x as usize];
    // Pixel edges with the inside on their right (y grows downward).
    let mut edges: Vec<((i64, i64), (i64, i64))> = Vec::new();
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            if !inside(x, y) {
                continue;
            }
            if !inside(x, y - 1) {
                edges.push(((x, y), (x + 1, y)));
            }
            if !inside(x + 1, y) {
                edges.push(((x + 1, y), (x + 1, y + 1)));
            }
            if !inside(x, y + 1) {
                edges.push(((x + 1, y + 1), (x, y + 1)));
            }
            if !inside(x - 1, y) {
                edges.push(((x, y + 1), (x, y)));
            }
        }
    }
    let mut from: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, e) in edges.iter().enumerate() {
        from.entry(e.0).or_default().push(i);
    }
    let mut used = vec![false; edges.len()];
    let mut out = BezPath::new();
    for start in 0..edges.len() {
        if used[start] {
            continue;
        }
        let mut lp: Vec<(i64, i64)> = Vec::new();
        let mut cur = start;
        loop {
            used[cur] = true;
            let (a, b) = edges[cur];
            lp.push(a);
            let dir = (b.0 - a.0, b.1 - a.1);
            // Where two ways leave a corner, turn right: blobs that only
            // touch at a corner stay apart.
            let next = from.get(&b).and_then(|c| {
                let free: Vec<usize> = c.iter().copied().filter(|i| !used[*i]).collect();
                let right = (-dir.1, dir.0);
                free.iter().copied().find(|i| (edges[*i].1 .0 - b.0, edges[*i].1 .1 - b.1) == right).or(free.first().copied())
            });
            match next {
                Some(n) => cur = n,
                None => break,
            }
        }
        let area = shoelace(&lp.iter().map(|p| (p.0 as f64, p.1 as f64)).collect::<Vec<_>>());
        if area.abs() < o.min_area {
            continue;
        }
        let corners = corners(&lp);
        // Midpoints cut the staircase into a slope.
        let mids: Vec<(f64, f64)> = (0..corners.len())
            .map(|i| {
                let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
                ((a.0 + b.0) as f64 / 2.0, (a.1 + b.1) as f64 / 2.0)
            })
            .collect();
        let pts = simplify_closed(&mids, o.tolerance.max(0.0));
        if pts.len() < 3 {
            continue;
        }
        curves(&mut out, &pts);
    }
    out
}

fn shoelace(p: &[(f64, f64)]) -> f64 {
    (0..p.len()).map(|i| {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        a.0 * b.1 - b.0 * a.1
    }).sum::<f64>() / 2.0
}

/// Only the points where the direction changes.
fn corners(lp: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let n = lp.len();
    (0..n)
        .filter(|&i| {
            let (p, c, q) = (lp[(i + n - 1) % n], lp[i], lp[(i + 1) % n]);
            (c.0 - p.0, c.1 - p.1) != (q.0 - c.0, q.1 - c.1)
        })
        .map(|i| lp[i])
        .collect()
}

fn seg_dist(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l = dx * dx + dy * dy;
    let t = if l > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l).clamp(0.0, 1.0) } else { 0.0 };
    ((p.0 - a.0 - t * dx).powi(2) + (p.1 - a.1 - t * dy).powi(2)).sqrt()
}

fn douglas(p: &[(f64, f64)], tol: f64, keep: &mut Vec<bool>, lo: usize, hi: usize) {
    if hi <= lo + 1 {
        return;
    }
    let (mut far, mut at) = (0.0, lo);
    for i in lo + 1..hi {
        let d = seg_dist(p[i], p[lo], p[hi]);
        if d > far {
            far = d;
            at = i;
        }
    }
    if far > tol {
        keep[at] = true;
        douglas(p, tol, keep, lo, at);
        douglas(p, tol, keep, at, hi);
    }
}

/// Douglas–Peucker on a closed outline, split at its two farthest points.
fn simplify_closed(p: &[(f64, f64)], tol: f64) -> Vec<(f64, f64)> {
    let n = p.len();
    if n < 4 || tol == 0.0 {
        return p.to_vec();
    }
    let far = (1..n).max_by(|a, b| {
        let d = |i: usize| (p[i].0 - p[0].0).powi(2) + (p[i].1 - p[0].1).powi(2);
        d(*a).total_cmp(&d(*b))
    }).unwrap();
    let mut ring: Vec<(f64, f64)> = p.to_vec();
    ring.push(p[0]);
    let mut keep = vec![false; ring.len()];
    keep[0] = true;
    keep[far] = true;
    douglas(&ring, tol, &mut keep, 0, far);
    douglas(&ring, tol, &mut keep, far, n);
    (0..n).filter(|i| keep[*i]).map(|i| ring[i]).collect()
}

/// Smooth curves through the points, straight where the outline turns sharply.
fn curves(out: &mut BezPath, p: &[(f64, f64)]) {
    let n = p.len();
    let pt = |i: usize| Point::new(p[i % n].0, p[i % n].1);
    let sharp: Vec<bool> = (0..n)
        .map(|i| {
            let (a, b, c) = (pt(i + n - 1), pt(i), pt(i + 1));
            let (u, v) = (b - a, c - b);
            let cos = u.dot(v) / (u.hypot() * v.hypot()).max(1e-9);
            cos < 0.35
        })
        .collect();
    out.move_to(pt(0));
    for i in 0..n {
        let (a, b) = (pt(i), pt(i + 1));
        let c1 = if sharp[i] { a } else { a + (b - pt(i + n - 1)) / 6.0 };
        let c2 = if sharp[(i + 1) % n] { b } else { b - (pt(i + 2) - a) / 6.0 };
        if c1 == a && c2 == b {
            out.line_to(b);
        } else {
            out.curve_to(c1, c2, b);
        }
    }
    out.close_path();
}

#[cfg(test)]
mod tests {
    use super::*;
    use vello_cpu::kurbo::Shape;

    /// White square with a red disc and a hole in the middle.
    fn picture() -> RgbaImage {
        RgbaImage::from_fn(64, 64, |x, y| {
            let d = ((x as f32 - 32.0).powi(2) + (y as f32 - 32.0).powi(2)).sqrt();
            if (8.0..22.0).contains(&d) { image::Rgba([220, 30, 30, 255]) } else { image::Rgba([250, 250, 250, 255]) }
        })
    }

    #[test]
    fn a_disc_with_a_hole_becomes_two_colours_with_the_hole_kept() {
        let t = trace(&picture(), &TraceOptions { colors: 2, ..Default::default() });
        assert_eq!(t.len(), 2);
        assert!(t[0].color[1] > 200, "the background, most common, is first: {:?}", t[0].color);
        assert!(t[1].color[0] > 180 && t[1].color[1] < 80, "then the red: {:?}", t[1].color);
        let ring = &t[1].path;
        let inside = |x: f64, y: f64| ring.winding(Point::new(x, y)) != 0;
        assert!(inside(32.0 + 15.0, 32.0), "on the ring");
        assert!(!inside(32.0, 32.0), "the hole stays open");
        assert!(!inside(2.0, 2.0));
        // Area close to the ring's: π(22² − 8²).
        let area = ring.area().abs();
        let expect = std::f64::consts::PI * (22.0f64.powi(2) - 8.0f64.powi(2));
        assert!((area - expect).abs() < expect * 0.06, "{area} vs {expect}");
        // Curves, not a pixel staircase.
        assert!(ring.elements().len() < 120, "{}", ring.elements().len());
    }

    #[test]
    fn transparent_pixels_stay_empty_and_specks_go() {
        let mut img = RgbaImage::from_pixel(40, 40, image::Rgba([0, 0, 0, 0]));
        for y in 10..30 {
            for x in 10..30 {
                img.put_pixel(x, y, image::Rgba([0, 0, 255, 255]));
            }
        }
        img.put_pixel(2, 2, image::Rgba([0, 0, 255, 255]));
        let t = trace(&img, &TraceOptions { colors: 2, tolerance: 0.5, min_area: 4.0 });
        assert_eq!(t.len(), 1, "only one colour among opaque pixels");
        let b = t[0].path.bounding_box();
        assert!((b.x0 - 10.0).abs() < 1.0 && (b.x1 - 30.0).abs() < 1.0, "{b:?}");
        assert!(t[0].path.winding(Point::new(2.5, 2.5)) == 0, "the lone pixel is dropped");
    }

    #[test]
    fn blobs_that_touch_at_a_corner_stay_apart() {
        let mut mask = vec![false; 16];
        mask[0] = true; // (0,0)
        mask[5] = true; // (1,1)
        let p = outline(&mask, 4, 4, &TraceOptions { colors: 2, tolerance: 0.0, min_area: 0.0 });
        let loops = p.elements().iter().filter(|e| matches!(e, vello_cpu::kurbo::PathEl::MoveTo(_))).count();
        assert_eq!(loops, 2);
    }
}
