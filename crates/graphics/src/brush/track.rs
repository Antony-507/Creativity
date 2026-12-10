//! Arc-length parameterised polylines ("tracks") that brushes lay art along.
//!
//! Adapted from vectorcraft's `vectorcraft-brush` (track.rs, MIT OR Apache-2.0,
//! commit f67be4c), with craft-geom replaced by kurbo.
//!
//! A track is one flattened subpath. `frame(s)` gives the point and unit tangent at arc length
//! `s`. Along a flattened curve the frame runs on a smooth curve through the vertices, so warped
//! art bends smoothly; along a line of the path it stays on the line. At real corners the tangent
//! stays discontinuous, so art folds there.

use vello_cpu::kurbo::{BezPath, PathEl, Point, Vec2};

/// Curves flatten into at most this many squared pieces (as craft-geom).
const MAX_FLATTEN_PER_CURVE: f64 = 4096.0;

/// Turn angle (degrees) above which a vertex is a corner.
pub const CORNER_DEG: f64 = 30.0;

#[derive(Clone, Debug)]
pub struct Track {
    /// Vertices; closed tracks repeat the first vertex at the end.
    pub verts: Vec<Point>,
    /// Cumulative arc length at each vertex.
    pub cum: Vec<f64>,
    pub closed: bool,
    /// Unit direction of each segment.
    pub dirs: Vec<Vec2>,
    /// Smoothed unit tangent at each vertex.
    pub tangents: Vec<Vec2>,
    /// Is the vertex a corner (turn > [`CORNER_DEG`])? Open ends are never corners.
    pub corner: Vec<bool>,
    /// Does the segment come from flattening a curve (rather than from a line of the path)?
    pub curved: Vec<bool>,
    /// How far (radians) a curved segment's end tangents may turn from its direction for `frame`
    /// to follow a curve through them; 0 for a line.
    turn: Vec<f64>,
}

fn unit(v: Vec2) -> Vec2 {
    let l = v.hypot();
    if l < 1e-12 { Vec2::new(1.0, 0.0) } else { v / l }
}

/// Whether two unit vectors point the same way, to within the slack a unit vector carries after
/// a few multiplications (a bend of even a thousandth of a degree fails this).
fn aligned(a: Vec2, b: Vec2) -> bool {
    a.dot(b) > 1.0 - 1e-12
}

/// How far a vertex tangent may turn from a chord of a flattened curve, as a multiple of the
/// flattening tolerance over the chord's length. A circular arc needs 4; the rest is slack for
/// flattening that lands a little inside its tolerance.
const TURN_PER_TOL: f64 = 6.0;

/// `t` turned by the smallest angle that brings it within `limit` radians of each `dir`. When no
/// angle satisfies every limit, `t` turns to the middle of the gap between them.
fn held_within(t: Vec2, limits: [Option<(Vec2, f64)>; 2]) -> Vec2 {
    let (mut lo, mut hi) = (f64::NEG_INFINITY, f64::INFINITY);
    for (d, limit) in limits.into_iter().flatten() {
        let to = t.cross(d).atan2(t.dot(d));
        lo = lo.max(to - limit);
        hi = hi.min(to + limit);
    }
    let turn = if lo <= hi { 0f64.max(lo).min(hi) } else { (lo + hi) / 2.0 };
    if turn == 0.0 || !turn.is_finite() {
        return t;
    }
    let (sin, cos) = turn.sin_cos();
    Vec2::new(t.x * cos - t.y * sin, t.x * sin + t.y * cos)
}

/// Left-hand normal in y-down document space (for a path running +x it points +y).
pub fn normal(t: Vec2) -> Vec2 {
    Vec2::new(-t.y, t.x)
}

impl Track {
    /// `raw` pairs each vertex with the tolerance the segment ending at it was flattened with
    /// when it comes from a curve, and `None` when it is a line of the path.
    fn new(raw: Vec<(Point, Option<f64>)>, closed: bool) -> Option<Track> {
        let mut pts: Vec<Point> = Vec::with_capacity(raw.len());
        // `ends_curve[k]`: the flattening tolerance of the segment ending at vertex `k`, when it
        // comes from a curve.
        let mut ends_curve: Vec<Option<f64>> = Vec::with_capacity(raw.len());
        for (p, c) in raw {
            // A duplicate vertex adds no segment, so it is dropped with its tolerance.
            if pts.last().is_some_and(|q| q.distance(p) < 1e-9) {
                continue;
            }
            pts.push(p);
            ends_curve.push(c);
        }
        let mut closing_curve = None;
        if closed && pts.len() > 2 && pts[0].distance(pts[pts.len() - 1]) < 1e-9 {
            pts.pop();
            closing_curve = ends_curve.pop().flatten();
        }
        if pts.len() < 2 {
            return None;
        }
        let closed = closed && pts.len() > 2;
        if closed {
            pts.push(pts[0]);
            ends_curve.push(closing_curve);
        }
        let nseg = pts.len() - 1;
        let curve_tol: Vec<Option<f64>> = (0..nseg).map(|i| ends_curve.get(i + 1).copied().flatten()).collect();
        let curved: Vec<bool> = curve_tol.iter().map(Option::is_some).collect();
        let dirs: Vec<Vec2> = (0..nseg).map(|i| unit(pts[i + 1] - pts[i])).collect();
        let mut cum = vec![0.0];
        for i in 0..nseg {
            cum.push(cum[i] + pts[i].distance(pts[i + 1]));
        }
        let mut tangents = Vec::with_capacity(nseg + 1);
        let mut corner = Vec::with_capacity(nseg + 1);
        let cos_limit = CORNER_DEG.to_radians().cos();
        let seg = |i: usize| (dirs[i], cum[i + 1] - cum[i], curved[i]);
        for i in 0..=nseg {
            let incoming = if i > 0 {
                Some(seg(i - 1))
            } else if closed {
                Some(seg(nseg - 1))
            } else {
                None
            };
            let outgoing = if i < nseg {
                Some(seg(i))
            } else if closed {
                Some(seg(0))
            } else {
                None
            };
            match (incoming, outgoing) {
                (Some((a, la, ca)), Some((b, lb, cb))) => {
                    corner.push(a.dot(b) < cos_limit);
                    tangents.push(match (ca, cb) {
                        // Between two chords of a flattened curve: each direction weighted by the
                        // length of the other chord, which is the tangent of the circle through
                        // the vertex and its two neighbors.
                        (true, true) => unit(a * lb + b * la),
                        // Where a line of the path meets a curve, the line's direction.
                        (false, true) => a,
                        (true, false) => b,
                        (false, false) => unit(a + b),
                    });
                }
                (a, b) => {
                    // An end of an open track (both `None` only for a track without segments).
                    corner.push(false);
                    tangents.push(a.or(b).map_or(Vec2::new(1.0, 0.0), |(d, _, _)| d));
                }
            }
        }
        // An open track's end on a curve continues the bend of its last chord: the tangent there
        // is the neighboring vertex's tangent mirrored about the chord, as on the circle through
        // the last three vertices.
        if !closed && nseg >= 2 {
            for (end, inner, d) in [(0, 1, dirs[0]), (nseg, nseg - 1, dirs[nseg - 1])] {
                let (s_end, s_inner) = if end == 0 { (0, 1) } else { (nseg - 1, nseg - 2) };
                if !corner[inner] && curved[s_end] && curved[s_inner] {
                    let t = tangents[inner];
                    tangents[end] = unit(d * (2.0 * d.dot(t)) - t);
                }
            }
        }
        // A curve lies within its flattening tolerance `tol` of each of its chords, so its tangent
        // at a vertex turns only a little from a chord: at most about `4 * tol / len` on a
        // circular arc. Next to a long chord the estimates above can turn much further (a
        // straight curve element beside a tight bend), and `frame` would then bow off the chord.
        // Between curved chords, each vertex tangent is held within `TURN_PER_TOL * tol / len` of
        // both chords. Where a line meets a curve the tangent stays the line's direction, and a
        // curved chord whose end tangents turn further than that from it keeps to the chord.
        let turn: Vec<f64> = (0..nseg)
            .map(|j| match curve_tol.get(j) {
                Some(Some(tol)) => (TURN_PER_TOL * tol / (cum[j + 1] - cum[j]).max(1e-12)).min(1.0).asin(),
                _ => 0.0,
            })
            .collect();
        for (i, t) in tangents.iter_mut().enumerate() {
            let incoming = if i > 0 { Some(i - 1) } else { closed.then_some(nseg - 1) };
            let outgoing = if i < nseg { Some(i) } else { closed.then_some(0) };
            let sides = [incoming, outgoing];
            if corner[i] || sides.iter().flatten().any(|&j| !curved[j]) {
                continue;
            }
            *t = held_within(*t, sides.map(|j| j.map(|j| (dirs[j], turn[j]))));
        }
        Some(Track { verts: pts, cum, closed, dirs, tangents, corner, curved, turn })
    }

    pub fn len(&self) -> f64 {
        *self.cum.last().unwrap_or(&0.0)
    }
    pub fn is_empty(&self) -> bool {
        self.len() <= 1e-9
    }
    pub fn segments(&self) -> usize {
        self.dirs.len()
    }

    /// Incoming and outgoing unit directions at vertex `i`.
    pub fn in_out(&self, i: usize) -> (Vec2, Vec2) {
        let n = self.segments();
        let inc = if i > 0 {
            self.dirs[i - 1]
        } else if self.closed {
            self.dirs[n - 1]
        } else {
            self.dirs[0]
        };
        let out = if i < n {
            self.dirs[i]
        } else if self.closed {
            self.dirs[0]
        } else {
            self.dirs[n - 1]
        };
        (inc, out)
    }

    /// Arc-length positions of the corner vertices (closed tracks list vertex 0 once).
    pub fn corner_positions(&self) -> Vec<(usize, f64)> {
        let last = if self.closed { self.segments() } else { self.segments() + 1 };
        (0..last).filter(|i| self.corner[*i]).map(|i| (i, self.cum[i])).collect()
    }

    /// Point and unit tangent at arc length `s`. Open tracks extrapolate beyond their ends along
    /// the end tangents; closed tracks wrap.
    pub fn frame(&self, s: f64) -> (Point, Vec2) {
        let l = self.len();
        let n = self.segments();
        let s = if self.closed && l > 0.0 { s.rem_euclid(l) } else { s };
        if s <= 0.0 && !self.closed {
            let t = self.tangents[0];
            return (self.verts[0] + t * s, t);
        }
        if s >= l && !self.closed {
            let t = self.tangents[n];
            return (self.verts[n] + t * (s - l), t);
        }
        // Binary search the segment.
        let i = match self.cum.binary_search_by(|c| c.partial_cmp(&s).unwrap_or(std::cmp::Ordering::Less)) {
            Ok(i) => i.min(n - 1),
            Err(i) => i.saturating_sub(1).min(n - 1),
        };
        let seg = self.cum[i + 1] - self.cum[i];
        let u = if seg > 1e-12 { ((s - self.cum[i]) / seg).clamp(0.0, 1.0) } else { 0.0 };
        self.frame_in(i, u)
    }

    /// Segment `i`'s direction and the tangents [`Self::frame`] uses at its two ends: the vertex
    /// tangents, or the segment's direction at a corner.
    fn end_tangents(&self, i: usize) -> Option<(Vec2, Vec2, Vec2)> {
        let (&d, &c0, &c1, &t0, &t1) =
            (self.dirs.get(i)?, self.corner.get(i)?, self.corner.get(i + 1)?, self.tangents.get(i)?, self.tangents.get(i + 1)?);
        Some((d, if c0 { d } else { t0 }, if c1 { d } else { t1 }))
    }

    /// Point and unit tangent at the fraction `u` (0 to 1) of segment `i`, as [`Self::frame`]
    /// gives them. `i` must be below [`Self::segments`].
    pub fn frame_in(&self, i: usize, u: f64) -> (Point, Vec2) {
        let (Some(&p0), Some(&p1), Some((d, t0, t1))) = (self.verts.get(i), self.verts.get(i + 1), self.end_tangents(i)) else {
            return (self.verts.last().copied().unwrap_or(Point::ZERO), Vec2::new(1.0, 0.0));
        };
        let seg = self.cum.get(i + 1).zip(self.cum.get(i)).map_or(0.0, |(b, a)| b - a);
        if aligned(t0, d) && aligned(t1, d) {
            return (p0.lerp(p1, u), d);
        }
        // The tangents may turn this far from a curved chord, a little beyond it for rounding.
        let within = self.turn.get(i).map_or(-1.0, |a| a.sin() + 1e-9);
        let bends = |t: Vec2| t.dot(d) <= 0.0 || t.cross(d).abs() > within;
        if !self.curved.get(i).copied().unwrap_or(false) || bends(t0) || bends(t1) {
            // A line of the path, or a curved chord at a sharper turn than the curve can make
            // there: the point stays on it, and the tangent turns across it toward the vertex
            // tangents.
            return (p0.lerp(p1, u), unit(t0 + (t1 - t0) * u));
        }
        // On a chord of a flattened curve the frame follows the cubic through both vertices with
        // their tangents, at the chord's length per unit of `u`. Its position and tangent then
        // meet those of the next segment at each vertex.
        let (u2, u3) = (u * u, u * u * u);
        let (m0, m1) = (t0 * seg, t1 * seg);
        let p = p0 + (p1 - p0) * (3.0 * u2 - 2.0 * u3) + m0 * (u3 - 2.0 * u2 + u) + m1 * (u3 - u2);
        let dp = (p1 - p0) * (6.0 * u - 6.0 * u2) + m0 * (3.0 * u2 - 4.0 * u + 1.0) + m1 * (3.0 * u2 - 2.0 * u);
        (p, unit(dp))
    }

    /// The point at arc length `s`, offset `d` along the left normal.
    pub fn map(&self, s: f64, d: f64) -> Point {
        let (p, t) = self.frame(s);
        p + normal(t) * d
    }
}

/// The most flattened elements of a path kept.
const MAX_FLATTENED: usize = 4_000_000;

/// Flatten `bp` into tracks (one per subpath) with `tol` accuracy.
pub fn tracks(bp: &BezPath, tol: f64) -> Vec<Track> {
    let tol = tol.max(1e-4);
    let mut out = vec![];
    let mut cur: Vec<(Point, Option<f64>)> = vec![];
    let flush = |cur: &mut Vec<(Point, Option<f64>)>, closed: bool, out: &mut Vec<Track>| {
        if let Some(t) = Track::new(std::mem::take(cur), closed) {
            out.push(t);
        }
    };
    // Far outside any drawing a curve flattens to millions of points; past a few million, the
    // rest are not kept.
    let b = bp.control_box();
    let extent = b.x0.abs().max(b.x1.abs()).max(b.y0.abs()).max(b.y1.abs());
    // NaN coordinates must be rejected too, so keep the negation of the `<=` check.
    if extent.is_nan() || extent > 1e9 {
        return out;
    }
    let mut els = vec![];
    // When the element being flattened is a curve, the tolerance `flatten` uses for it: `flatten`
    // pulls each element before it reports that element's lines, and raises the tolerance of a
    // long curve as craft-geom's `flatten` describes.
    let in_curve = std::cell::Cell::new(None);
    let (last, start) = (std::cell::Cell::new(Point::ZERO), std::cell::Cell::new(Point::ZERO));
    let source = bp.iter().inspect(|el| {
        let from = last.get();
        let (curve, to) = match *el {
            PathEl::MoveTo(p) => {
                start.set(p);
                (None, p)
            }
            PathEl::LineTo(p) => (None, p),
            PathEl::QuadTo(a, p) => (Some(from.distance(a) + a.distance(p)), p),
            PathEl::CurveTo(a, b, p) => (Some(from.distance(a) + a.distance(b) + b.distance(p)), p),
            PathEl::ClosePath => (None, start.get()),
        };
        last.set(to);
        let per = MAX_FLATTEN_PER_CURVE * MAX_FLATTEN_PER_CURVE;
        in_curve.set(curve.map(|length| if length.is_finite() { tol.max(length / per) } else { f64::INFINITY }));
    });
    // Guarded: kurbo works out every subdivision of a curve even when the callback drops them.
    vello_cpu::kurbo::flatten(source, tol, |el| {
        if els.len() < MAX_FLATTENED {
            els.push((el, in_curve.get()));
        }
    });
    for (el, from_curve) in els {
        match el {
            PathEl::MoveTo(p) => {
                flush(&mut cur, false, &mut out);
                cur.push((p, None));
            }
            PathEl::LineTo(p) => cur.push((p, from_curve)),
            PathEl::ClosePath => flush(&mut cur, true, &mut out),
            _ => {}
        }
    }
    flush(&mut cur, false, &mut out);
    out
}

/// Deterministic pseudo-random numbers (SplitMix64), seeded from the path so a brushed stroke
/// looks the same on every frame and in exports.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed ^ 0x9e37_79b9_7f4a_7c15)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    /// Uniform in [0, 1).
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Uniform in [a, b] (a == b returns a without consuming randomness differently).
    pub fn range(&mut self, a: f64, b: f64) -> f64 {
        let u = self.unit();
        if (b - a).abs() < 1e-12 { a } else { a + (b - a) * u }
    }
}

/// A stable seed for a path (FNV-1a over its coordinates' bits, quantised to 1/64 pt).
pub fn seed_of(bp: &BezPath, salt: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    for b in salt.bytes() {
        eat(b as u64);
    }
    for el in bp.elements() {
        let pts: Vec<Point> = match *el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) => vec![p],
            PathEl::QuadTo(a, b) => vec![a, b],
            PathEl::CurveTo(a, b, c) => vec![a, b, c],
            PathEl::ClosePath => vec![],
        };
        for p in pts {
            eat((p.x * 64.0).round() as i64 as u64);
            eat((p.y * 64.0).round() as i64 as u64);
        }
    }
    h
}

