//! Artistic brushes: a path's stroke drawn as filled art. Calligraphic (an
//! elliptical nib swept along the path), art (one drawing bent along the
//! whole path), scatter (copies along it) and pattern (a tile repeated along
//! it).
//!
//! Adapted from vectorcraft's `vectorcraft-brush` (calli.rs, warp.rs,
//! defaults.rs; MIT OR Apache-2.0, commit f67be4c): the nib sweep, the
//! along-the-path map, the scatter placement and the default art are theirs;
//! their document types were replaced by plain (path, colour) art.
//!
//! Art is drawn at stroke weight 1, left to right, centred on y = 0; the
//! stroke weight scales it across.

pub mod track;

use crate::geom;
use creativity_core::Color3;
use track::{normal, seed_of, tracks, Rng, Track};
use vello_cpu::kurbo::{Affine, BezPath, Ellipse, PathEl, Point, Rect, Shape, Vec2};

/// Brush art: filled outlines with their colours.
pub type Art = Vec<(BezPath, Color3)>;

/// The most pieces one brushed stroke makes.
const MAX_PIECES: usize = 20_000;
/// Longest step (in canvas units) between bent points.
const MAX_SEG: f64 = 1.5;
/// How finely the path is followed.
const TRACK_TOL: f64 = 0.05;
/// The most points one bent outline gets.
const MAX_POINTS: usize = 200_000;

/// How brush art takes the stroke colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Colorize {
    /// The art keeps its own colours.
    Keep,
    /// Black becomes the stroke colour, lighter colours tints of it, white stays white.
    Tints,
}

#[derive(Clone, Debug)]
pub enum Kind {
    /// An elliptical nib: angle (degrees, counter-clockwise), roundness (%), size (at weight 1).
    Calligraphic { angle: f64, roundness: f64, size: f64 },
    /// The art bent along the whole path; `width` in % of the art, `guides` the part of the art
    /// (fractions of its length) that stretches while the ends keep their size.
    Art { art: Art, width: f64, guides: Option<(f64, f64)>, colorize: Colorize },
    /// Copies of the art: size and spacing in %, scatter in % of the art height, rotation in
    /// degrees; each a range picked at random (seeded by the path).
    Scatter { art: Art, size: (f64, f64), spacing: (f64, f64), scatter: (f64, f64), rotation: (f64, f64), along_path: bool, colorize: Colorize },
    /// A tile repeated along the path, stretched so whole tiles fit; `width` the slot each takes
    /// (None: the art's own width), `spacing` in % of it.
    Pattern { tile: Art, width: Option<f64>, spacing: f64, colorize: Colorize },
}

#[derive(Clone, Debug)]
pub struct Brush {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: Kind,
}

fn tolerance(scale: f64) -> f64 {
    (0.02 * scale).clamp(0.01, 0.25)
}

fn tint(c: Color3, stroke: Color3, how: Colorize) -> Color3 {
    match how {
        Colorize::Keep => c,
        Colorize::Tints => {
            let light = (0.299 * c.r + 0.587 * c.g + 0.114 * c.b).clamp(0.0, 1.0);
            let k = |s: f32| s * (1.0 - light) + light;
            Color3 { r: k(stroke.r), g: k(stroke.g), b: k(stroke.b) }
        }
    }
}

fn art_box(art: &Art) -> Option<Rect> {
    art.iter().map(|(p, _)| p.bounding_box()).filter(|b| b.is_finite()).reduce(|a, b| a.union(b))
}

// ---- Calligraphic (calli.rs) ----

/// An elliptical nib.
#[derive(Clone, Copy, Debug)]
struct Nib {
    u: Vec2,
    v: Vec2,
    a: f64,
    b: f64,
}

impl Nib {
    /// `angle` in degrees counter-clockwise on the page (y down), `size` the major diameter,
    /// `roundness` the minor/major ratio (0..1].
    fn new(angle_deg: f64, roundness: f64, size: f64) -> Self {
        let t = angle_deg.to_radians();
        let u = Vec2::new(t.cos(), -t.sin());
        let v = Vec2::new(-u.y, u.x);
        let a = (size / 2.0).max(1e-4);
        Nib { u, v, a, b: (a * roundness.clamp(0.01, 1.0)).max(1e-4) }
    }

    /// The nib's point furthest in direction `d`.
    fn support(&self, d: Vec2) -> Vec2 {
        let (du, dv) = (self.u.dot(d), self.v.dot(d));
        let den = ((self.a * du).powi(2) + (self.b * dv).powi(2)).sqrt().max(1e-12);
        (self.u * (self.a * self.a * du) + self.v * (self.b * self.b * dv)) / den
    }
}

/// Unit vector at `angle` radians from `base` towards its left normal.
fn rot(base: Vec2, angle: f64) -> Vec2 {
    base * angle.cos() + normal(base) * angle.sin()
}

/// Samples (point, tangent) along a track, with tangents fanned in at corners so the outer edge
/// of the sweep follows the nib around the corner.
fn samples(t: &Track) -> Vec<(Point, Vec2)> {
    let mut out = vec![];
    for i in 0..=t.segments() {
        let p = t.verts[i];
        if t.corner[i] {
            let (a, b) = t.in_out(i);
            let turn = a.cross(b).atan2(a.dot(b));
            let steps = (turn.abs() / 10f64.to_radians()).ceil().max(1.0) as usize;
            for k in 0..=steps {
                out.push((p, rot(a, turn * k as f64 / steps as f64)));
            }
        } else {
            out.push((p, t.tangents[i]));
        }
    }
    out
}

fn polygon(points: &[Point], out: &mut BezPath) {
    let Some((first, rest)) = points.split_first() else { return };
    out.move_to(*first);
    for p in rest {
        out.line_to(*p);
    }
    out.close_path();
}

/// The area the nib sweeps along `t`, as closed outlines.
fn sweep(t: &Track, nib: Nib, out: &mut BezPath) {
    let s = samples(t);
    let left: Vec<Point> = s.iter().map(|(p, tg)| *p + nib.support(normal(*tg))).collect();
    let right: Vec<Point> = s.iter().map(|(p, tg)| *p + nib.support(-normal(*tg))).collect();
    if t.closed {
        let mut r = right;
        r.reverse();
        polygon(&left, out);
        polygon(&r, out);
        return;
    }
    let cap = |(p, tg): (Point, Vec2), from: f64, to: f64, out: &mut Vec<Point>| {
        for k in 1..16 {
            let ang = from + (to - from) * k as f64 / 16.0;
            out.push(p + nib.support(rot(tg, ang)));
        }
    };
    let half = std::f64::consts::FRAC_PI_2;
    let mut poly = left.clone();
    let (Some(&end), Some(&start)) = (s.last(), s.first()) else { return };
    cap(end, half, -half, &mut poly);
    poly.extend(right.iter().rev());
    cap(start, -half, -3.0 * half, &mut poly);
    polygon(&poly, out);
}

fn calligraphic(path: &BezPath, (angle, roundness, size): (f64, f64, f64), weight: f64, colour: Color3) -> Art {
    let nib = Nib::new(angle, roundness / 100.0, size * weight);
    let mut swept = BezPath::new();
    // Followed as finely as the stroke's narrowest width needs.
    for t in tracks(path, tolerance(size * weight * roundness / 100.0)) {
        sweep(&t, nib, &mut swept);
    }
    // The sweep crosses itself at tight turns: one clean outline.
    let clean = geom::boolean("Union", &[(swept, false)]);
    if clean.is_empty() {
        return vec![];
    }
    vec![(clean, colour)]
}

// ---- Bending art along a track (warp.rs) ----

/// Art x (from its left edge) to arc length, in up to three linear pieces.
#[derive(Clone, Copy, Debug)]
struct AlongMap {
    xs: [f64; 4],
    ss: [f64; 4],
}

impl AlongMap {
    fn linear(width: f64, s0: f64, s1: f64) -> Self {
        AlongMap { xs: [0.0, 0.0, width, width], ss: [s0, s0, s1, s1] }
    }

    fn at(&self, x: f64) -> f64 {
        let (xs, ss) = (&self.xs, &self.ss);
        if x <= xs[0] {
            return ss[0] + (x - xs[0]) * self.slope(0);
        }
        for i in 0..3 {
            if x <= xs[i + 1] {
                let w = xs[i + 1] - xs[i];
                return if w <= 1e-12 { ss[i + 1] } else { ss[i] + (x - xs[i]) / w * (ss[i + 1] - ss[i]) };
            }
        }
        ss[3] + (x - xs[3]) * self.slope(2)
    }

    fn slope(&self, i: usize) -> f64 {
        let w = self.xs[i + 1] - self.xs[i];
        if w <= 1e-12 {
            1.0
        } else {
            (self.ss[i + 1] - self.ss[i]) / w
        }
    }

    fn max_scale(&self) -> f64 {
        (0..3).map(|i| self.slope(i).abs()).fold(1e-6, f64::max)
    }
}

/// `p` flattened and cut into steps of at most `step`, each subpath's points and whether it closes.
fn densified(p: &BezPath, tol: f64, step: f64) -> Vec<(Vec<Point>, bool)> {
    let mut out: Vec<(Vec<Point>, bool)> = vec![];
    let mut total = 0usize;
    let step = step.max(1e-3);
    vello_cpu::kurbo::flatten(p.iter(), tol.max(1e-4), |el| match el {
        PathEl::MoveTo(a) => out.push((vec![a], false)),
        PathEl::LineTo(b) => {
            let Some((pts, _)) = out.last_mut() else { return };
            let a = *pts.last().unwrap_or(&b);
            let n = ((a.distance(b) / step).ceil() as usize).clamp(1, 10_000);
            if total + n > MAX_POINTS {
                return;
            }
            total += n;
            for k in 1..=n {
                pts.push(a.lerp(b, k as f64 / n as f64));
            }
        }
        PathEl::ClosePath => {
            if let Some((pts, closed)) = out.last_mut() {
                let (a, b) = (*pts.last().unwrap_or(&Point::ZERO), pts[0]);
                let n = ((a.distance(b) / step).ceil() as usize).clamp(1, 10_000);
                if total + n <= MAX_POINTS {
                    total += n;
                    for k in 1..n {
                        pts.push(a.lerp(b, k as f64 / n as f64));
                    }
                }
                *closed = true;
            }
        }
        _ => {}
    });
    out
}

/// The art in `b` bent along `t`: art x through `along`, art y (from the box's middle) times
/// `cross` along the track's normal.
fn bend(t: &Track, art: &Art, b: Rect, along: AlongMap, cross: f64, stroke: Color3, how: Colorize) -> Art {
    let cy = b.center().y;
    let f = |p: Point| t.map(along.at(p.x - b.x0), (p.y - cy) * cross);
    let scale = along.max_scale().max(cross.abs()).max(1e-6);
    let flat = tolerance(b.height().max(b.width()) * scale) / scale;
    let mut out = vec![];
    for (piece, colour) in art {
        let mut bent = BezPath::new();
        for (pts, closed) in densified(piece, flat, MAX_SEG / along.max_scale()) {
            let mapped: Vec<Point> = pts.into_iter().map(f).collect();
            if mapped.len() < 2 {
                continue;
            }
            bent.move_to(mapped[0]);
            for p in &mapped[1..] {
                bent.line_to(*p);
            }
            if closed {
                bent.close_path();
            }
        }
        if bent.is_empty() {
            continue;
        }
        // Bent chords back to a few curves.
        let smooth = vello_cpu::kurbo::simplify::simplify_bezpath(bent.iter(), 0.05, &Default::default());
        out.push((if smooth.is_empty() { bent } else { smooth }, tint(*colour, stroke, how)));
    }
    out
}

fn art_brush(path: &BezPath, art: &Art, width: f64, guides: Option<(f64, f64)>, how: Colorize, weight: f64, stroke: Color3) -> Art {
    let Some(b) = art_box(art) else { return vec![] };
    let w = b.width().max(1e-6);
    let cross = weight * width / 100.0;
    let mut out = vec![];
    for t in tracks(path, TRACK_TOL) {
        let l = t.len();
        if l <= 1e-9 {
            continue;
        }
        let along = match guides {
            Some((start, end)) => {
                let (g0, g1) = (start.clamp(0.0, 1.0) * w, end.clamp(0.0, 1.0) * w);
                let (g0, g1) = (g0.min(g1), g0.max(g1));
                // The ends keep the art's proportions at the stroke's width.
                let fixed = (g0 + (w - g1)) * cross;
                if fixed >= l || g1 - g0 < 1e-9 {
                    AlongMap::linear(w, 0.0, l)
                } else {
                    AlongMap { xs: [0.0, g0, g1, w], ss: [0.0, g0 * cross, l - (w - g1) * cross, l] }
                }
            }
            None => AlongMap::linear(w, 0.0, l),
        };
        out.extend(bend(&t, art, b, along, cross, stroke, how));
    }
    out
}

fn pattern(path: &BezPath, tile: &Art, slot: Option<f64>, spacing: f64, how: Colorize, weight: f64, stroke: Color3) -> Art {
    let Some(b) = art_box(tile) else { return vec![] };
    // The slot runs from the art box's left edge; spacing widens it.
    let slot = slot.unwrap_or(b.width()).max(1e-3) * (1.0 + spacing.max(0.0) / 100.0);
    let frame = Rect::new(b.x0, b.y0, b.x0 + slot, b.y1);
    let mut out = vec![];
    for t in tracks(path, TRACK_TOL) {
        let l = t.len();
        let natural = slot * weight;
        if l <= 1e-9 || natural <= 1e-9 {
            continue;
        }
        let n = ((l / natural).round() as usize).clamp(1, MAX_PIECES);
        let each = l / n as f64;
        for i in 0..n {
            if out.len() >= MAX_PIECES {
                return out;
            }
            let s0 = each * i as f64;
            out.extend(bend(&t, tile, frame, AlongMap::linear(slot, s0, s0 + each), weight, stroke, how));
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn scatter(path: &BezPath, art: &Art, size: (f64, f64), spacing: (f64, f64), spread: (f64, f64), rotation: (f64, f64), along_path: bool, how: Colorize, weight: f64, stroke: Color3, seed: &str) -> Art {
    let Some(b) = art_box(art) else { return vec![] };
    let (aw, ah) = (b.width().max(1e-3), b.height().max(1e-3));
    let mut rng = Rng::new(seed_of(path, seed));
    let mut out = vec![];
    for t in tracks(path, TRACK_TOL) {
        let l = t.len();
        let mut s: Option<f64> = None;
        for _ in 0..MAX_PIECES {
            if out.len() >= MAX_PIECES {
                return out;
            }
            let k = rng.range(size.0, size.1).max(1.0) / 100.0 * weight;
            let gap = rng.range(spacing.0, spacing.1).max(1.0) / 100.0;
            let step = aw * k * gap;
            let pos = s.map_or(step / 2.0, |prev| prev + step);
            if pos > l + 1e-9 || (t.closed && pos >= l - 1e-9 && s.is_some()) {
                break;
            }
            s = Some(pos);
            let off = rng.range(spread.0, spread.1) / 100.0 * ah * k;
            let turn = rng.range(rotation.0, rotation.1).to_radians();
            let (p, tg) = t.frame(pos);
            let place = p + normal(tg) * off;
            let base = if along_path { tg.y.atan2(tg.x) } else { 0.0 };
            let xf = Affine::translate(place.to_vec2()) * Affine::rotate(base - turn) * Affine::scale(k) * Affine::translate(-b.center().to_vec2());
            for (piece, colour) in art {
                out.push((xf * piece.clone(), tint(*colour, stroke, how)));
            }
        }
    }
    out
}

/// The filled art one brushed stroke along `path` makes, `weight` its
/// thickness (1 draws the art at its own size) and `stroke` its colour.
/// Random choices are seeded by the path and the brush, so the same stroke
/// always comes out the same.
pub fn pieces(brush: &Brush, path: &BezPath, weight: f64, stroke: Color3) -> Art {
    let weight = if weight.is_finite() && weight > 0.0 { weight } else { 1.0 };
    match &brush.kind {
        Kind::Calligraphic { angle, roundness, size } => calligraphic(path, (*angle, *roundness, *size), weight, stroke),
        Kind::Art { art, width, guides, colorize } => art_brush(path, art, *width, *guides, *colorize, weight, stroke),
        Kind::Scatter { art, size, spacing, scatter: spread, rotation, along_path, colorize } => scatter(path, art, *size, *spacing, *spread, *rotation, *along_path, *colorize, weight, stroke, brush.id),
        Kind::Pattern { tile, width, spacing, colorize } => pattern(path, tile, *width, *spacing, *colorize, weight, stroke),
    }
}

// ---- The library (defaults.rs) ----

const BLACK: Color3 = Color3 { r: 0.0, g: 0.0, b: 0.0 };
const WHITE: Color3 = Color3 { r: 1.0, g: 1.0, b: 1.0 };

fn gray(v: f32) -> Color3 {
    Color3 { r: v, g: v, b: v }
}

fn poly(pts: &[(f64, f64)]) -> BezPath {
    let mut p = BezPath::new();
    polygon(&pts.iter().map(|&(x, y)| Point::new(x, y)).collect::<Vec<_>>(), &mut p);
    p
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> BezPath {
    Rect::new(x0, y0, x1, y1).to_path(0.01)
}

fn oval(x0: f64, y0: f64, x1: f64, y1: f64) -> BezPath {
    Ellipse::from_rect(Rect::new(x0, y0, x1, y1)).to_path(0.01)
}

/// A closed curve through `pts`, smooth at each.
fn smooth_closed(pts: &[(f64, f64)]) -> BezPath {
    let n = pts.len();
    let p = |i: usize| Point::new(pts[i % n].0, pts[i % n].1);
    let t = |i: usize| (p(i + 1) - p(i + n - 1)) / 6.0;
    let mut out = BezPath::new();
    out.move_to(p(0));
    for i in 0..n {
        out.curve_to(p(i) + t(i), p(i + 1) - t(i + 1), p(i + 1));
    }
    out.close_path();
    out
}

/// A ring: `outer` less `inner`.
fn ring(outer: BezPath, inner: BezPath) -> BezPath {
    geom::boolean("Subtract", &[(outer, false), (inner, false)])
}

/// A 4 pt dot.
fn dot_art() -> Art {
    vec![(oval(-2.0, -2.0, 2.0, 2.0), BLACK)]
}

/// A smooth lens tapering to points at both ends, 100 × 4 pt.
fn taper_art() -> Art {
    let mut p = BezPath::new();
    p.move_to((0.0, 0.0));
    p.curve_to((30.0, -2.7), (70.0, -2.7), (100.0, 0.0));
    p.curve_to((70.0, 2.7), (30.0, 2.7), (0.0, 0.0));
    p.close_path();
    vec![(p, BLACK)]
}

/// A rough, tapered charcoal smear, 100 × 6 pt, with grainy streaks.
fn charcoal_art() -> Art {
    let n = 24;
    let jitter = [0.82, 1.0, 0.9, 0.7, 0.95, 0.85, 1.0, 0.75, 0.92, 0.8, 0.98, 0.72, 0.88, 1.0, 0.78, 0.93, 0.86, 0.7, 0.97, 0.83, 0.9, 0.76, 1.0, 0.85];
    let env = |x: f64| (std::f64::consts::PI * x / 100.0).sin().powf(0.6);
    let mut pts = vec![];
    for i in 0..=n {
        let x = 100.0 * i as f64 / n as f64;
        pts.push((x, -3.0 * env(x) * jitter[i % jitter.len()]));
    }
    for i in (1..n).rev() {
        let x = 100.0 * i as f64 / n as f64;
        pts.push((x, 3.0 * env(x) * jitter[(i * 7 + 3) % jitter.len()]));
    }
    let streak = |y: f64, x0: f64, x1: f64| (oval(x0, y - 0.35, x1, y + 0.35), WHITE);
    vec![(poly(&pts), gray(0.15)), streak(-1.2, 20.0, 45.0), streak(0.9, 55.0, 85.0), streak(0.1, 8.0, 22.0)]
}

/// A shaft with a triangular head at the right end, 100 × 8 pt.
fn arrow_art() -> Art {
    vec![(rect(0.0, -1.0, 84.0, 1.0), BLACK), (poly(&[(80.0, -4.0), (100.0, 0.0), (80.0, 4.0)]), BLACK)]
}

/// A small leaf, 12 × 6 pt, pointing right, with its vein.
fn leaf_art() -> Art {
    let green = Color3::rgb8(0x3f, 0x8f, 0x4a);
    let vein = Color3::rgb8(0xc9, 0xe8, 0xb5);
    vec![(smooth_closed(&[(0.0, 0.0), (6.0, -3.0), (12.0, 0.0), (6.0, 3.0)]), green), (rect(1.0, -0.2, 11.0, 0.2), vein)]
}

/// Two confetti squares of different greys (tinted by the stroke colour).
fn confetti_art() -> Art {
    vec![(rect(-1.5, -1.5, 1.5, 1.5), BLACK), (rect(0.5, 0.5, 2.5, 2.5), gray(0.45))]
}

/// One chain link and half of each connecting bar, 14 × 6 pt.
fn chain_tile() -> Art {
    vec![(ring(oval(1.0, -3.0, 13.0, 3.0), oval(3.0, -1.4, 11.0, 1.4)), BLACK), (rect(0.0, -0.6, 1.5, 0.6), BLACK), (rect(12.5, -0.6, 14.0, 0.6), BLACK)]
}

/// A dash in a 10 pt slot (running stitches).
fn stitch_tile() -> Art {
    vec![(vello_cpu::kurbo::RoundedRect::new(1.5, -0.75, 8.5, 0.75, 0.75).to_path(0.01), BLACK)]
}

/// A diamond, 8 × 6 pt.
fn diamond_tile() -> Art {
    vec![(poly(&[(0.0, 0.0), (4.0, -3.0), (8.0, 0.0), (4.0, 3.0)]), BLACK)]
}

fn calli(id: &'static str, name: &'static str, angle: f64, roundness: f64, size: f64) -> Brush {
    Brush { id, name, kind: Kind::Calligraphic { angle, roundness, size } }
}

/// The brushes Creativity offers.
pub fn library() -> Vec<Brush> {
    let tints = Colorize::Tints;
    vec![
        calli("round3", "Redondo 3 pt", 0.0, 100.0, 3.0),
        calli("flat6", "Plano 6 pt", 45.0, 15.0, 6.0),
        calli("oval10", "Óvalo 10 pt", 30.0, 45.0, 10.0),
        Brush { id: "charcoal", name: "Carboncillo", kind: Kind::Art { art: charcoal_art(), width: 100.0, guides: None, colorize: tints } },
        Brush { id: "taper", name: "Trazo afilado", kind: Kind::Art { art: taper_art(), width: 100.0, guides: None, colorize: tints } },
        // The shaft stretches; the head keeps its size.
        Brush { id: "arrow", name: "Flecha", kind: Kind::Art { art: arrow_art(), width: 100.0, guides: Some((0.0, 0.78)), colorize: tints } },
        Brush { id: "dots", name: "Puntos", kind: Kind::Scatter { art: dot_art(), size: (100.0, 100.0), spacing: (160.0, 160.0), scatter: (0.0, 0.0), rotation: (0.0, 0.0), along_path: false, colorize: tints } },
        Brush { id: "confetti", name: "Confeti", kind: Kind::Scatter { art: confetti_art(), size: (60.0, 140.0), spacing: (120.0, 220.0), scatter: (-150.0, 150.0), rotation: (-180.0, 180.0), along_path: false, colorize: tints } },
        Brush { id: "leaves", name: "Hojas", kind: Kind::Scatter { art: leaf_art(), size: (80.0, 120.0), spacing: (90.0, 130.0), scatter: (-60.0, 60.0), rotation: (-35.0, 35.0), along_path: true, colorize: Colorize::Keep } },
        Brush { id: "chain", name: "Cadena", kind: Kind::Pattern { tile: chain_tile(), width: None, spacing: 0.0, colorize: tints } },
        Brush { id: "stitches", name: "Puntadas", kind: Kind::Pattern { tile: stitch_tile(), width: Some(10.0), spacing: 0.0, colorize: tints } },
        Brush { id: "diamonds", name: "Rombos", kind: Kind::Pattern { tile: diamond_tile(), width: None, spacing: 25.0, colorize: tints } },
    ]
}

/// A brush of the library by its id.
pub fn by_id(id: &str) -> Option<Brush> {
    library().into_iter().find(|b| b.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: (f64, f64), b: (f64, f64)) -> BezPath {
        let mut p = BezPath::new();
        p.move_to(a);
        p.line_to(b);
        p
    }

    fn red() -> Color3 {
        Color3 { r: 1.0, g: 0.0, b: 0.0 }
    }

    #[test]
    fn a_round_nib_along_a_line_is_a_capsule_as_wide_as_the_nib() {
        let art = pieces(&by_id("round3").unwrap(), &line((0.0, 0.0), (100.0, 0.0)), 2.0, red());
        assert_eq!(art.len(), 1);
        let b = art[0].0.bounding_box();
        // 3 pt at weight 2: 6 across, with round ends of radius 3.
        assert!((b.height() - 6.0).abs() < 0.05, "{b:?}");
        assert!((b.x0 + 3.0).abs() < 0.05 && (b.x1 - 103.0).abs() < 0.05, "{b:?}");
        assert!((art[0].0.area().abs() - (100.0 * 6.0 + std::f64::consts::PI * 9.0)).abs() < 2.0);
        assert_eq!(art[0].1, red());
    }

    #[test]
    fn a_flat_nib_is_thin_where_it_runs_along_its_edge() {
        let brush = by_id("flat6").unwrap();
        // The nib leans 45°: a stroke along it is thin, one across it is wide.
        let along = pieces(&brush, &line((0.0, 0.0), (50.0, -50.0)), 1.0, red());
        let across = pieces(&brush, &line((0.0, 0.0), (50.0, 50.0)), 1.0, red());
        let (a, c) = (along[0].0.area().abs(), across[0].0.area().abs());
        assert!(c > a * 3.0, "across {c} along {a}");
    }

    #[test]
    fn art_bends_along_a_curve_and_keeps_its_ends() {
        let mut arc = BezPath::new();
        arc.move_to((0.0, 0.0));
        arc.curve_to((50.0, -60.0), (150.0, -60.0), (200.0, 0.0));
        let art = pieces(&by_id("taper").unwrap(), &arc, 3.0, red());
        assert_eq!(art.len(), 1);
        let b = art[0].0.bounding_box();
        assert!(b.x0 > -1.0 && b.x1 < 201.0, "the ends stay at the path's ends: {b:?}");
        assert!(b.y0 < -40.0, "it follows the arch up: {b:?}");
        // Black art takes the stroke colour.
        assert_eq!(art[0].1, red());
        // The arrow's head keeps its size whatever the length.
        let short = pieces(&by_id("arrow").unwrap(), &line((0.0, 0.0), (60.0, 0.0)), 1.0, red());
        let long = pieces(&by_id("arrow").unwrap(), &line((0.0, 0.0), (300.0, 0.0)), 1.0, red());
        let head = |a: &Art| a[1].0.bounding_box().width();
        assert!((head(&short) - 20.0).abs() < 0.5 && (head(&long) - 20.0).abs() < 0.5, "{} {}", head(&short), head(&long));
    }

    #[test]
    fn scatter_is_the_same_every_time_and_spaced_along_the_path() {
        let brush = by_id("dots").unwrap();
        let path = line((0.0, 0.0), (160.0, 0.0));
        let a = pieces(&brush, &path, 1.0, red());
        let b = pieces(&brush, &path, 1.0, red());
        // 4 pt dots 160% apart: one every 6.4 along 160.
        assert_eq!(a.len(), 25);
        assert_eq!(a.iter().map(|p| p.0.bounding_box().center().x.round() as i64).collect::<Vec<_>>(), b.iter().map(|p| p.0.bounding_box().center().x.round() as i64).collect::<Vec<_>>());
        let confetti = pieces(&by_id("confetti").unwrap(), &path, 1.0, red());
        let again = pieces(&by_id("confetti").unwrap(), &path, 1.0, red());
        assert_eq!(confetti.len(), again.len());
        assert!(confetti.iter().zip(&again).all(|(x, y)| x.0.bounding_box() == y.0.bounding_box()), "seeded by the path");
        // Leaves keep their own green.
        let leaves = pieces(&by_id("leaves").unwrap(), &path, 1.0, red());
        assert_eq!(leaves[0].1, Color3::rgb8(0x3f, 0x8f, 0x4a));
    }

    #[test]
    fn a_pattern_fits_whole_tiles_round_a_closed_path() {
        let square = Rect::new(0.0, 0.0, 100.0, 100.0).to_path(0.01);
        let art = pieces(&by_id("stitches").unwrap(), &square, 1.0, red());
        // 400 around, a 10 slot each: 40 stitches.
        assert_eq!(art.len(), 40);
        let chain = pieces(&by_id("chain").unwrap(), &line((0.0, 0.0), (140.0, 0.0)), 1.0, red());
        assert_eq!(chain.len(), 30, "10 links of 3 parts");
    }

    #[test]
    fn every_brush_draws_something_on_a_curve() {
        let mut s = BezPath::new();
        s.move_to((0.0, 50.0));
        s.curve_to((60.0, 0.0), (140.0, 100.0), (200.0, 50.0));
        for b in library() {
            let art = pieces(&b, &s, 2.0, red());
            assert!(!art.is_empty(), "{}", b.name);
            assert!(art.iter().all(|(p, _)| p.bounding_box().is_finite() && !p.is_empty()), "{}", b.name);
        }
    }
}
