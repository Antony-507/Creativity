//! M07: transfer from a high-detail mesh onto the low mesh UVs.
use crate::bake::{dilate, rasterize, Map};
use crate::math::*;
use crate::bvh::Bvh;
use crate::mesh::Mesh;
use crate::{Result, TexturingError};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DetailBakeSettings {
    pub width: u32,
    pub height: u32,
    /// Search distance along the low normal (both directions).
    pub max_distance: f32,
    pub ao_rays: u32,
    pub ao_distance: f32,
    pub margin: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FaceRayReport {
    pub face: usize,
    pub texels: u32,
    pub misses: u32,
}

#[derive(Debug, Clone)]
pub struct DetailBake {
    /// Object-space normals of the high mesh, encoded as-is in [-1,1].
    pub normal: Map<V3>,
    /// Tangent-space normals (OpenGL, +Y = +V) relative to the low mesh TBN from UVs.
    pub tangent_normal: Map<V3>,
    pub curvature: Map<f32>,
    /// Position normalized to the high mesh bounds, [0,1].
    pub position: Map<V3>,
    pub occlusion: Map<f32>,
    /// Texels where a ray hit the high mesh.
    pub hit: Map<bool>,
    /// One entry per low-mesh face.
    pub faces: Vec<FaceRayReport>,
}

impl DetailBake {
    pub fn faces_with_misses(&self) -> Vec<FaceRayReport> {
        self.faces.iter().copied().filter(|f| f.misses > 0).collect()
    }
}

fn hemisphere_dirs(n: V3, count: u32) -> Vec<V3> {
    let up = if n[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let t = normalize(cross(up, n));
    let b = cross(n, t);
    let golden = std::f32::consts::PI * (3.0 - 5f32.sqrt());
    (0..count)
        .map(|i| {
            // Cosine-weighted Fibonacci hemisphere.
            let r = ((i as f32 + 0.5) / count as f32).sqrt();
            let phi = i as f32 * golden;
            let z = (1.0 - r * r).max(0.0).sqrt();
            normalize(add(add(scale(t, r * phi.cos()), scale(b, r * phi.sin())), scale(n, z)))
        })
        .collect()
}

pub fn bake_from_detail(low: &Mesh, high: &Mesh, s: &DetailBakeSettings) -> Result<DetailBake> {
    if s.width == 0 || s.height == 0 { return Err(TexturingError::Resolution(s.width, s.height)); }
    low.validate(true)?;
    high.validate(false)?;
    if high.triangle_count() == 0 { return Err(TexturingError::Mesh("la malla de detalle está vacía".into())); }
    let mut low = low.clone();
    low.ensure_normals();
    let mut high = high.clone();
    high.ensure_normals();
    let curv = high.vertex_curvature();
    let (lo, hi) = high.bounds();
    let ext = sub(hi, lo).map(|e| if e > 1e-9 { e } else { 1.0 });
    let (w, h) = (s.width, s.height);
    let mut out = DetailBake {
        normal: Map::new(w, h, [0.0, 0.0, 1.0]),
        tangent_normal: Map::new(w, h, [0.0, 0.0, 1.0]),
        curvature: Map::new(w, h, 0.0),
        position: Map::new(w, h, [0.0; 3]),
        occlusion: Map::new(w, h, 1.0),
        hit: Map::new(w, h, false),
        faces: (0..low.triangle_count()).map(|face| FaceRayReport { face, texels: 0, misses: 0 }).collect(),
    };
    let bvh = Bvh::build(&high);
    let tangents = low.face_tangents();
    let mut covered = Map::new(w, h, false);
    rasterize(&low, w, h, |x, y, face, bc| {
        let t = low.tri(face);
        let ip = |v: &[V3]| add(add(scale(v[t[0]], bc[0]), scale(v[t[1]], bc[1])), scale(v[t[2]], bc[2]));
        let p = ip(&low.positions);
        let n = normalize(ip(&low.normals));
        let origin = sub(p, scale(n, s.max_distance));
        covered.set(x, y, true);
        out.faces[face].texels += 1;
        match bvh.closest_to(origin, n, 0.0, 2.0 * s.max_distance, s.max_distance) {
            None => out.faces[face].misses += 1,
            Some((hf, _t, hb)) => {
                let ht = high.tri(hf);
                let ih = |v: &[V3]| add(add(scale(v[ht[0]], hb[0]), scale(v[ht[1]], hb[1])), scale(v[ht[2]], hb[2]));
                let hp = ih(&high.positions);
                let hn = normalize(ih(&high.normals));
                out.hit.set(x, y, true);
                out.normal.set(x, y, hn);
                // Gram-Schmidt TBN from the low face tangent frame and interpolated normal.
                let (ft, fb) = tangents[face];
                let tt = normalize(sub(ft, scale(n, dot(n, ft))));
                let handed = if dot(cross(n, tt), fb) < 0.0 { -1.0 } else { 1.0 };
                let bb = scale(cross(n, tt), handed);
                out.tangent_normal.set(x, y, normalize([dot(hn, tt), dot(hn, bb), dot(hn, n)]));
                out.curvature.set(x, y, curv[ht[0]] * hb[0] + curv[ht[1]] * hb[1] + curv[ht[2]] * hb[2]);
                out.position.set(x, y, [(hp[0] - lo[0]) / ext[0], (hp[1] - lo[1]) / ext[1], (hp[2] - lo[2]) / ext[2]]);
                if s.ao_rays > 0 {
                    let o = add(hp, scale(hn, 1e-4));
                    let dirs = hemisphere_dirs(hn, s.ao_rays);
                    let open = dirs.iter().filter(|&&d| !bvh.any_hit(o, d, 1e-4, s.ao_distance)).count();
                    out.occlusion.set(x, y, open as f32 / dirs.len() as f32);
                }
            }
        }
    });
    let hit = out.hit.clone();
    let _ = covered;
    dilate(&mut out.normal, &hit, s.margin);
    dilate(&mut out.tangent_normal, &hit, s.margin);
    dilate(&mut out.curvature, &hit, s.margin);
    dilate(&mut out.position, &hit, s.margin);
    dilate(&mut out.occlusion, &hit, s.margin);
    Ok(out)
}
