//! M05: rasterize a recipe onto target UVs, derive normals from height, dilate seams.
use crate::layers::{GeometrySample, Recipe};
use crate::math::*;
use crate::mesh::{barycentric2, Mesh};
use crate::{Result, TexturingError};
use serde::{Deserialize, Serialize};

/// Row-major image; row 0 is the top (v = 1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Map<T> {
    pub width: u32,
    pub height: u32,
    pub data: Vec<T>,
}

impl<T: Copy> Map<T> {
    pub fn new(width: u32, height: u32, fill: T) -> Self {
        Map { width, height, data: vec![fill; (width * height) as usize] }
    }
    pub fn get(&self, x: u32, y: u32) -> T { self.data[(y * self.width + x) as usize] }
    pub fn set(&mut self, x: u32, y: u32, v: T) { let i = (y * self.width + x) as usize; self.data[i] = v; }
    /// Texel center in UV space.
    pub fn texel_uv(&self, x: u32, y: u32) -> [f32; 2] {
        [(x as f32 + 0.5) / self.width as f32, 1.0 - (y as f32 + 0.5) / self.height as f32]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BakeSettings {
    pub width: u32,
    pub height: u32,
    /// Dilation margin in texels.
    pub margin: u32,
}

#[derive(Debug, Clone)]
pub struct BakedTextures {
    pub base_color: Map<V3>,
    pub roughness: Map<f32>,
    pub metallic: Map<f32>,
    pub height: Map<f32>,
    /// Tangent-space normal (OpenGL, +Y up), combined layer normal + height relief.
    pub normal: Map<V3>,
    /// Texels covered by a triangle before dilation.
    pub coverage: Map<bool>,
}

/// Visits every texel covered by a UV triangle with its barycentrics.
pub(crate) fn rasterize<F: FnMut(u32, u32, usize, V3)>(mesh: &Mesh, w: u32, h: u32, mut f: F) {
    for face in 0..mesh.triangle_count() {
        let [a, b, c] = mesh.tri(face);
        let (ua, ub, uc) = (mesh.uvs[a], mesh.uvs[b], mesh.uvs[c]);
        let minx = ((ua[0].min(ub[0]).min(uc[0]) * w as f32).floor().max(0.0)) as u32;
        let maxx = ((ua[0].max(ub[0]).max(uc[0]) * w as f32).ceil().min(w as f32)) as u32;
        let miny = (((1.0 - ua[1].max(ub[1]).max(uc[1])) * h as f32).floor().max(0.0)) as u32;
        let maxy = (((1.0 - ua[1].min(ub[1]).min(uc[1])) * h as f32).ceil().min(h as f32)) as u32;
        for y in miny..maxy {
            for x in minx..maxx {
                let p = [(x as f32 + 0.5) / w as f32, 1.0 - (y as f32 + 0.5) / h as f32];
                if let Some(bc) = barycentric2(p, ua, ub, uc) {
                    if bc.iter().all(|&v| v >= -1e-6) { f(x, y, face, bc); }
                }
            }
        }
    }
}

fn interp3(v: &[V3], t: [usize; 3], bc: V3) -> V3 {
    add(add(scale(v[t[0]], bc[0]), scale(v[t[1]], bc[1])), scale(v[t[2]], bc[2]))
}

/// Bakes a recipe onto the mesh UVs. `curvature`/`occlusion` are optional per-vertex inputs.
pub fn bake_recipe(recipe: &Recipe, mesh: &Mesh, curvature: Option<&[f32]>, occlusion: Option<&[f32]>, s: &BakeSettings) -> Result<BakedTextures> {
    if s.width == 0 || s.height == 0 { return Err(TexturingError::Resolution(s.width, s.height)); }
    mesh.validate(true)?;
    let mut mesh = mesh.clone();
    mesh.ensure_normals();
    let (w, h) = (s.width, s.height);
    let mut out = BakedTextures {
        base_color: Map::new(w, h, [0.0; 3]),
        roughness: Map::new(w, h, 0.0),
        metallic: Map::new(w, h, 0.0),
        height: Map::new(w, h, 0.0),
        normal: Map::new(w, h, [0.0, 0.0, 1.0]),
        coverage: Map::new(w, h, false),
    };
    rasterize(&mesh, w, h, |x, y, face, bc| {
        let t = mesh.tri(face);
        let sc = |v: Option<&[f32]>, d: f32| v.map_or(d, |v| v[t[0]] * bc[0] + v[t[1]] * bc[1] + v[t[2]] * bc[2]);
        let uvs: Vec<V3> = mesh.uvs.iter().map(|u| [u[0], u[1], 0.0]).collect();
        let uv = interp3(&uvs, t, bc);
        let g = GeometrySample {
            position: interp3(&mesh.positions, t, bc),
            normal: normalize(interp3(&mesh.normals, t, bc)),
            uv: [uv[0], uv[1]],
            curvature: sc(curvature, 0.0),
            occlusion: sc(occlusion, 1.0),
            material_id: mesh.face_material(face),
        };
        let su = recipe.sample(&g);
        out.base_color.set(x, y, su.base_color);
        out.roughness.set(x, y, su.roughness);
        out.metallic.set(x, y, su.metallic);
        out.height.set(x, y, su.height);
        out.normal.set(x, y, su.normal);
        out.coverage.set(x, y, true);
    });
    let m = s.margin;
    let cov = out.coverage.clone();
    dilate(&mut out.height, &cov, m);
    let relief = normals_from_height(&out.height, recipe.height_normal_strength);
    for i in 0..out.normal.data.len() {
        let (a, b) = (relief.data[i], out.normal.data[i]);
        // Whiteout blend of relief and layer normal.
        out.normal.data[i] = normalize([a[0] + b[0], a[1] + b[1], a[2] * b[2]]);
    }
    dilate(&mut out.base_color, &cov, m);
    dilate(&mut out.roughness, &cov, m);
    dilate(&mut out.metallic, &cov, m);
    dilate(&mut out.normal, &cov, m);
    Ok(out)
}

/// Tangent-space normals from a height map (OpenGL convention). Strength is height units per texel.
pub fn normals_from_height(hm: &Map<f32>, strength: f32) -> Map<V3> {
    let (w, h) = (hm.width, hm.height);
    let mut out = Map::new(w, h, [0.0, 0.0, 1.0]);
    for y in 0..h {
        for x in 0..w {
            let xl = x.saturating_sub(1);
            let xr = (x + 1).min(w - 1);
            let yu = y.saturating_sub(1);
            let yd = (y + 1).min(h - 1);
            let dx = (hm.get(xr, y) - hm.get(xl, y)) / ((xr - xl).max(1) as f32);
            // Row index grows downward, v grows upward.
            let dv = (hm.get(x, yu) - hm.get(x, yd)) / ((yd - yu).max(1) as f32);
            out.set(x, y, normalize([-dx * strength, -dv * strength, 1.0]));
        }
    }
    out
}

trait Avg: Copy { fn zero() -> Self; fn plus(self, o: Self) -> Self; fn div(self, n: f32) -> Self; }
impl Avg for f32 { fn zero() -> Self { 0.0 } fn plus(self, o: Self) -> Self { self + o } fn div(self, n: f32) -> Self { self / n } }
impl Avg for V3 { fn zero() -> Self { [0.0; 3] } fn plus(self, o: Self) -> Self { add(self, o) } fn div(self, n: f32) -> Self { scale(self, 1.0 / n) } }

/// Grows covered texels outward by `margin` texels (8-neighbour average).
#[allow(private_bounds)]
pub fn dilate<T: Avg>(map: &mut Map<T>, coverage: &Map<bool>, margin: u32) {
    let mut cov = coverage.clone();
    let (w, h) = (map.width as i64, map.height as i64);
    for _ in 0..margin {
        let mut next = cov.clone();
        let snapshot = map.clone();
        for y in 0..h {
            for x in 0..w {
                if cov.get(x as u32, y as u32) { continue; }
                let (mut acc, mut n) = (T::zero(), 0.0);
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let (nx, ny) = (x + dx, y + dy);
                        if (dx, dy) == (0, 0) || nx < 0 || ny < 0 || nx >= w || ny >= h { continue; }
                        if cov.get(nx as u32, ny as u32) { acc = acc.plus(snapshot.get(nx as u32, ny as u32)); n += 1.0; }
                    }
                }
                if n > 0.0 { map.set(x as u32, y as u32, acc.div(n)); next.set(x as u32, y as u32, true); }
            }
        }
        cov = next;
    }
}
