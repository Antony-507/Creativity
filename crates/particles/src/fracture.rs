//! Offline Voronoi pre-fracture of a box (H09).
use crate::math::{Rng, Vec3};
use serde::{Deserialize, Serialize};

type Poly = Vec<Vec3>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fragment {
    pub id: String,
    pub site: Vec3,
    /// Center of mass, usable as pivot.
    pub pivot: Vec3,
    /// Convex polygon faces, outward CCW.
    pub faces: Vec<Poly>,
    pub volume: f32,
    pub group: usize,
}

/// Low-cost stand-in: oriented-to-world box around the fragment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimplifiedFragment {
    pub id: String,
    pub pivot: Vec3,
    pub center: Vec3,
    pub half_extents: Vec3,
    pub group: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FractureResult {
    pub fragments: Vec<Fragment>,
    pub groups: usize,
}

impl Fragment {
    pub fn triangle_count(&self) -> usize {
        self.faces.iter().map(|f| f.len().saturating_sub(2)).sum()
    }
    pub fn simplified(&self) -> SimplifiedFragment {
        let mut lo = Vec3::new(f32::MAX, f32::MAX, f32::MAX);
        let mut hi = -lo;
        for v in self.faces.iter().flatten() {
            lo = lo.min(*v);
            hi = hi.max(*v);
        }
        SimplifiedFragment {
            id: self.id.clone(),
            pivot: self.pivot,
            center: (lo + hi) * 0.5,
            half_extents: (hi - lo) * 0.5,
            group: self.group,
        }
    }
}

impl FractureResult {
    pub fn total_volume(&self) -> f32 {
        self.fragments.iter().map(|f| f.volume).sum()
    }
    pub fn simplified(&self) -> Vec<SimplifiedFragment> {
        self.fragments.iter().map(Fragment::simplified).collect()
    }
    pub fn group(&self, g: usize) -> Vec<&Fragment> {
        self.fragments.iter().filter(|f| f.group == g).collect()
    }
}

fn box_faces(min: Vec3, max: Vec3) -> Vec<Poly> {
    let v = |x: bool, y: bool, z: bool| {
        Vec3::new(if x { max.x } else { min.x }, if y { max.y } else { min.y }, if z { max.z } else { min.z })
    };
    vec![
        vec![v(false, false, false), v(false, false, true), v(false, true, true), v(false, true, false)], // -X
        vec![v(true, false, false), v(true, true, false), v(true, true, true), v(true, false, true)],     // +X
        vec![v(false, false, false), v(true, false, false), v(true, false, true), v(false, false, true)], // -Y
        vec![v(false, true, false), v(false, true, true), v(true, true, true), v(true, true, false)],     // +Y
        vec![v(false, false, false), v(false, true, false), v(true, true, false), v(true, false, false)], // -Z
        vec![v(false, false, true), v(true, false, true), v(true, true, true), v(false, true, true)],     // +Z
    ]
}

/// Keep the half-space n·x <= d.
fn clip(faces: &[Poly], n: Vec3, d: f32) -> Vec<Poly> {
    let mut out = Vec::new();
    let mut cap: Vec<Vec3> = Vec::new();
    for f in faces {
        let mut res = Vec::new();
        for i in 0..f.len() {
            let a = f[i];
            let b = f[(i + 1) % f.len()];
            let da = n.dot(a) - d;
            let db = n.dot(b) - d;
            if da <= 0.0 {
                res.push(a);
            }
            if (da <= 0.0) != (db <= 0.0) {
                let p = a.lerp(b, da / (da - db));
                res.push(p);
                cap.push(p);
            }
        }
        if res.len() >= 3 {
            out.push(res);
        }
    }
    let mut uniq: Vec<Vec3> = Vec::new();
    for p in cap {
        if !uniq.iter().any(|q| (*q - p).length() < 1e-5) {
            uniq.push(p);
        }
    }
    if uniq.len() >= 3 {
        let c = uniq.iter().fold(Vec3::ZERO, |a, b| a + *b) * (1.0 / uniq.len() as f32);
        let u = if n.x.abs() < 0.9 { Vec3::new(1.0, 0.0, 0.0) } else { Vec3::Y }.cross(n).normalize();
        let v = n.cross(u);
        uniq.sort_by(|a, b| {
            let aa = (*a - c).dot(v).atan2((*a - c).dot(u));
            let bb = (*b - c).dot(v).atan2((*b - c).dot(u));
            aa.partial_cmp(&bb).unwrap_or(std::cmp::Ordering::Equal)
        });
        out.push(uniq);
    }
    out
}

fn volume_centroid(faces: &[Poly]) -> (f32, Vec3) {
    let verts: Vec<Vec3> = faces.iter().flatten().copied().collect();
    if verts.is_empty() {
        return (0.0, Vec3::ZERO);
    }
    let o = verts.iter().fold(Vec3::ZERO, |a, b| a + *b) * (1.0 / verts.len() as f32);
    let (mut vol, mut cen) = (0.0f32, Vec3::ZERO);
    for f in faces {
        for i in 1..f.len().saturating_sub(1) {
            let (a, b, c) = (f[0] - o, f[i] - o, f[i + 1] - o);
            let v = a.dot(b.cross(c)) / 6.0;
            vol += v;
            cen += (o * 4.0 + a + b + c) * (0.25 * v);
        }
    }
    if vol.abs() < 1e-12 {
        return (0.0, o);
    }
    (vol.abs(), cen * (1.0 / vol))
}

/// Fracture the box [min,max] into `pieces` Voronoi cells, grouped into `groups` clusters.
pub fn voronoi_fracture(min: Vec3, max: Vec3, pieces: usize, groups: usize, seed: u64) -> FractureResult {
    let mut rng = Rng::new(seed);
    let sites: Vec<Vec3> = (0..pieces.max(1))
        .map(|_| Vec3::new(rng.range(min.x, max.x), rng.range(min.y, max.y), rng.range(min.z, max.z)))
        .collect();
    let groups = groups.clamp(1, sites.len());
    let base = box_faces(min, max);
    let mut fragments = Vec::new();
    for (i, s) in sites.iter().enumerate() {
        let mut faces = base.clone();
        for (j, o) in sites.iter().enumerate() {
            if i == j || (*o - *s).length() < 1e-9 {
                continue;
            }
            let n = (*o - *s).normalize();
            faces = clip(&faces, n, n.dot((*s + *o) * 0.5));
            if faces.is_empty() {
                break;
            }
        }
        if faces.len() < 4 {
            continue;
        }
        let (volume, pivot) = volume_centroid(&faces);
        let group = (0..groups)
            .min_by(|&a, &b| {
                let da = (sites[a] - *s).length();
                let db = (sites[b] - *s).length();
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            })
            .unwrap_or(0);
        fragments.push(Fragment { id: format!("frag_{i:03}"), site: *s, pivot, faces, volume, group });
    }
    FractureResult { fragments, groups }
}

/// Clip a closed (possibly non-convex) polygon soup to n·x <= d; caps are rebuilt by
/// fanning the cut segments from an anchor, so concave cross-sections and holes stay correct.
fn clip_closed(faces: &[Poly], n: Vec3, d: f32, eps: f32) -> Vec<Poly> {
    let mut out = Vec::new();
    let mut segs: Vec<(Vec3, Vec3)> = Vec::new();
    for f in faces {
        let mut res = Vec::new();
        let (mut exit, mut entry) = (None, None);
        for i in 0..f.len() {
            let a = f[i];
            let b = f[(i + 1) % f.len()];
            let da = n.dot(a) - d;
            let db = n.dot(b) - d;
            if da <= 0.0 {
                res.push(a);
            }
            if (da <= 0.0) != (db <= 0.0) {
                // Interpolate from the inside vertex for symmetric results on shared edges.
                let p = if da <= 0.0 { a.lerp(b, da / (da - db)) } else { b.lerp(a, db / (db - da)) };
                res.push(p);
                if da <= 0.0 { exit = Some(p) } else { entry = Some(p) }
            }
        }
        if let (Some(x), Some(e)) = (exit, entry) {
            if (x - e).length() > eps * 0.01 {
                segs.push((e, x)); // cap runs opposite to the face's new edge exit→entry
            }
        }
        if res.len() >= 3 {
            out.push(res);
        }
    }
    // Cap: fan every cut segment from a common anchor on the plane. Correct for any set of
    // loops (concave sections, holes) without needing to chain segments.
    if !segs.is_empty() {
        let c = segs.iter().fold(Vec3::ZERO, |a, s| a + s.0) * (1.0 / segs.len() as f32);
        let c = c - n * (n.dot(c) - d);
        for (e, x) in segs {
            out.push(vec![c, e, x]);
        }
    }
    out
}

/// True if `p` is inside the closed mesh (ray parity along a skewed direction).
pub fn point_in_mesh(mesh: &crate::mesh::TriMesh, p: Vec3) -> bool {
    let dir = Vec3::new(0.5773, 0.5779, 0.5767).normalize();
    let mut hits = 0;
    for f in 0..mesh.indices.len() {
        let (a, b, c) = mesh.tri(f);
        let (e1, e2) = (b - a, c - a);
        let h = dir.cross(e2);
        let det = e1.dot(h);
        if det.abs() < 1e-12 { continue; }
        let s = p - a;
        let u = s.dot(h) / det;
        if !(0.0..=1.0).contains(&u) { continue; }
        let q = s.cross(e1);
        let v = dir.dot(q) / det;
        if v < 0.0 || u + v > 1.0 { continue; }
        if e2.dot(q) / det > 0.0 { hits += 1; }
    }
    hits % 2 == 1
}

/// Signed volume of a closed mesh (outward CCW winding gives positive).
pub fn mesh_volume(mesh: &crate::mesh::TriMesh) -> f32 {
    (0..mesh.indices.len()).map(|f| { let (a, b, c) = mesh.tri(f); a.dot(b.cross(c)) / 6.0 }).sum()
}

/// Voronoi fracture of an arbitrary closed triangle mesh by successive plane cuts.
/// Sites are sampled inside the mesh; total fragment volume ≈ mesh volume.
pub fn voronoi_fracture_mesh(mesh: &crate::mesh::TriMesh, pieces: usize, groups: usize, seed: u64) -> FractureResult {
    let mut lo = Vec3::new(f32::MAX, f32::MAX, f32::MAX);
    let mut hi = -lo;
    for p in &mesh.positions {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    if mesh.indices.is_empty() {
        return FractureResult { fragments: vec![], groups: groups.max(1) };
    }
    let eps = (hi - lo).length() * 1e-5;
    let mut rng = Rng::new(seed);
    let mut sites = Vec::new();
    let mut tries = 0;
    while sites.len() < pieces.max(1) && tries < pieces.max(1) * 1000 {
        tries += 1;
        let s = Vec3::new(rng.range(lo.x, hi.x), rng.range(lo.y, hi.y), rng.range(lo.z, hi.z));
        if point_in_mesh(mesh, s) {
            sites.push(s);
        }
    }
    let groups = groups.clamp(1, sites.len().max(1));
    let base: Vec<Poly> = (0..mesh.indices.len()).map(|f| { let (a, b, c) = mesh.tri(f); vec![a, b, c] }).collect();
    let mut fragments = Vec::new();
    for (i, s) in sites.iter().enumerate() {
        let mut faces = base.clone();
        for (j, o) in sites.iter().enumerate() {
            if i == j || (*o - *s).length() < 1e-9 {
                continue;
            }
            let n = (*o - *s).normalize();
            faces = clip_closed(&faces, n, n.dot((*s + *o) * 0.5), eps);
            if faces.is_empty() {
                break;
            }
        }
        if faces.len() < 4 {
            continue;
        }
        let (volume, pivot) = volume_centroid(&faces);
        let group = (0..groups)
            .min_by(|&a, &b| (sites[a] - *s).length().partial_cmp(&(sites[b] - *s).length()).unwrap_or(std::cmp::Ordering::Equal))
            .unwrap_or(0);
        fragments.push(Fragment { id: format!("frag_{i:03}"), site: *s, pivot, faces, volume, group });
    }
    FractureResult { fragments, groups }
}
