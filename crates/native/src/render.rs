//! Offline CPU ray tracer (plan §10.4, Part B §3.4/§8.4): triangle meshes + BVH,
//! metal/roughness GGX PBR, smooth vertex normals, UV textures (color, roughness,
//! metal, normal) with bilinear filtering, delta/sphere/area lights with soft
//! shadows, emission, path-traced global illumination with Russian roulette,
//! progressive accumulation, an optional normal/albedo-guided bilateral denoiser,
//! seeded sampling, multithreaded deterministic tiles, cancellation, progress and PNG.

use std::collections::HashMap;
use std::ops::{Add, Mul, Neg, Sub};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

pub use crate::convert::{scene_from_creativity, to_camera, CreativityScene};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V3(pub f32, pub f32, pub f32);

impl V3 {
    pub fn dot(self, o: V3) -> f32 { self.0 * o.0 + self.1 * o.1 + self.2 * o.2 }
    pub fn cross(self, o: V3) -> V3 {
        V3(self.1 * o.2 - self.2 * o.1, self.2 * o.0 - self.0 * o.2, self.0 * o.1 - self.1 * o.0)
    }
    pub fn len(self) -> f32 { self.dot(self).sqrt() }
    pub fn norm(self) -> V3 { let l = self.len(); if l > 0.0 { self * (1.0 / l) } else { self } }
    pub fn mulv(self, o: V3) -> V3 { V3(self.0 * o.0, self.1 * o.1, self.2 * o.2) }
    fn min(self, o: V3) -> V3 { V3(self.0.min(o.0), self.1.min(o.1), self.2.min(o.2)) }
    fn max(self, o: V3) -> V3 { V3(self.0.max(o.0), self.1.max(o.1), self.2.max(o.2)) }
    fn axis(self, i: usize) -> f32 { [self.0, self.1, self.2][i] }
    fn max_c(self) -> f32 { self.0.max(self.1).max(self.2) }
    fn lum(self) -> f32 { 0.2126 * self.0 + 0.7152 * self.1 + 0.0722 * self.2 }
}
impl Add for V3 { type Output = V3; fn add(self, o: V3) -> V3 { V3(self.0 + o.0, self.1 + o.1, self.2 + o.2) } }
impl Sub for V3 { type Output = V3; fn sub(self, o: V3) -> V3 { V3(self.0 - o.0, self.1 - o.1, self.2 - o.2) } }
impl Mul<f32> for V3 { type Output = V3; fn mul(self, s: f32) -> V3 { V3(self.0 * s, self.1 * s, self.2 * s) } }
impl Neg for V3 { type Output = V3; fn neg(self) -> V3 { V3(-self.0, -self.1, -self.2) } }
impl From<[f32; 3]> for V3 { fn from(a: [f32; 3]) -> V3 { V3(a[0], a[1], a[2]) } }

#[derive(Clone, Copy, Debug)]
pub struct Material {
    /// Linear base color.
    pub base_color: V3,
    pub metallic: f32,
    pub roughness: f32,
    pub emission: V3,
}

impl Default for Material {
    fn default() -> Self {
        Material { base_color: V3(0.8, 0.8, 0.8), metallic: 0.0, roughness: 0.5, emission: V3::default() }
    }
}

/// Texture maps of a material (indices into `Scene::textures`). Map values multiply the
/// material's factors: color.rgb * base_color, roughness.r * roughness, metal.r * metallic.
#[derive(Clone, Copy, Debug, Default)]
pub struct MaterialMaps {
    pub color: Option<u32>,
    pub roughness: Option<u32>,
    pub metallic: Option<u32>,
    /// Tangent-space normal map (OpenGL convention, +Y up).
    pub normal: Option<u32>,
    /// Set to true for DirectX-style normal maps (green channel flipped).
    pub normal_flip_y: bool,
}

/// Linear RGBA f32 texture; UV (0,0) is the top-left texel, wrapping repeats.
#[derive(Clone, Debug, PartialEq)]
pub struct Texture { pub width: u32, pub height: u32, pub texels: Vec<[f32; 4]> }

impl Texture {
    /// From 8-bit RGBA; `srgb` decodes color channels to linear (use for color maps only).
    pub fn from_rgba8(width: u32, height: u32, rgba: &[u8], srgb: bool) -> Option<Texture> {
        if width == 0 || height == 0 || rgba.len() < (width * height * 4) as usize { return None; }
        let dec = |c: u8| {
            let c = c as f32 / 255.0;
            if !srgb { c } else if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        let texels = rgba.as_chunks::<4>().0.iter().take((width * height) as usize)
            .map(|p| [dec(p[0]), dec(p[1]), dec(p[2]), p[3] as f32 / 255.0]).collect();
        Some(Texture { width, height, texels })
    }
    pub fn solid(c: [f32; 4]) -> Texture { Texture { width: 1, height: 1, texels: vec![c] } }
    /// Bilinear sample with repeat wrapping.
    pub fn sample(&self, uv: [f32; 2]) -> [f32; 4] {
        let (w, h) = (self.width as i64, self.height as i64);
        let (x, y) = (uv[0] * w as f32 - 0.5, uv[1] * h as f32 - 0.5);
        if !x.is_finite() || !y.is_finite() { return self.texels[0]; }
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let (x0, y0) = (x.floor() as i64, y.floor() as i64);
        let px = |x: i64, y: i64| self.texels[(y.rem_euclid(h) * w + x.rem_euclid(w)) as usize];
        let (a, b, c, d) = (px(x0, y0), px(x0 + 1, y0), px(x0, y0 + 1), px(x0 + 1, y0 + 1));
        std::array::from_fn(|i| {
            let top = a[i] + (b[i] - a[i]) * fx;
            let bot = c[i] + (d[i] - c[i]) * fx;
            top + (bot - top) * fy
        })
    }
}

/// Per-material optical properties beyond PBR (Roblox `Transparency`, `Reflectance`,
/// Glass and `CastShadow`). Stored in [`Scene::surface`], indexed by material.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceProps {
    /// 0 = opaque, 1 = fully see-through.
    pub transparency: f32,
    /// Untinted mirror reflection fraction (0..1), for any material.
    pub reflectance: f32,
    /// Glass: transmission refracts with Fresnel using `ior` and is tinted by the base color.
    pub glass: bool,
    pub ior: f32,
    /// `false` = ignored by shadow rays.
    pub cast_shadow: bool,
}

impl Default for SurfaceProps {
    fn default() -> Self { SurfaceProps { transparency: 0.0, reflectance: 0.0, glass: false, ior: 1.5, cast_shadow: true } }
}

#[derive(Clone, Copy, Debug)]
pub enum Light {
    /// `dir` points from the light towards the scene.
    Directional { dir: V3, color: V3, intensity: f32 },
    /// Inverse-square falloff.
    Point { pos: V3, color: V3, intensity: f32 },
    /// Point-like light with a radius: same falloff as `Point`, soft shadows.
    Sphere { pos: V3, radius: f32, color: V3, intensity: f32 },
    /// One-sided rectangle `corner + s*edge_u + t*edge_v`, emitting towards `edge_u x edge_v`
    /// with radiance `color * intensity`. Visible to camera and specular rays.
    Area { corner: V3, edge_u: V3, edge_v: V3, color: V3, intensity: f32 },
}

#[derive(Clone, Copy, Debug)]
pub struct Camera { pub pos: V3, pub target: V3, pub up: V3, pub fov_y_deg: f32 }

/// Indexed mesh with optional per-vertex normals and UVs (same lengths as `positions` when present).
#[derive(Clone, Copy, Debug)]
pub struct MeshRef<'a> {
    pub positions: &'a [[f32; 3]],
    pub normals: &'a [[f32; 3]],
    pub uvs: &'a [[f32; 2]],
    pub triangles: &'a [[u32; 3]],
    pub material: u32,
}

#[derive(Clone, Copy, Debug)]
struct Tri {
    v0: V3, e1: V3, e2: V3, n: V3, mat: u32,
    /// Vertex normals, if smooth.
    ns: Option<[V3; 3]>,
    uv: [[f32; 2]; 3],
    /// UV tangent (world) and bitangent sign.
    tan: V3, tsign: f32,
}

#[derive(Default)]
pub struct Scene {
    tris: Vec<Tri>,
    pub materials: Vec<Material>,
    pub lights: Vec<Light>,
    pub ambient: V3,
    pub background: V3,
    /// Sky or HDRI seen and lit by in place of `background`.
    pub environment: Option<crate::look::Environment>,
    pub textures: Vec<Texture>,
    /// Texture maps by material index.
    pub maps: HashMap<u32, MaterialMaps>,
    /// Optical properties by material index (missing entries = [`SurfaceProps::default`]).
    pub surface: Vec<SurfaceProps>,
}

impl Scene {
    pub fn add_material(&mut self, m: Material) -> u32 {
        self.materials.push(m);
        (self.materials.len() - 1) as u32
    }
    pub fn add_texture(&mut self, t: Texture) -> u32 {
        self.textures.push(t);
        (self.textures.len() - 1) as u32
    }
    /// Material with texture maps.
    pub fn add_material_with_maps(&mut self, m: Material, maps: MaterialMaps) -> u32 {
        let id = self.add_material(m);
        self.maps.insert(id, maps);
        id
    }
    /// Material with transparency / reflectance / glass / shadow properties.
    pub fn add_material_with_surface(&mut self, m: Material, sp: SurfaceProps) -> u32 {
        let id = self.add_material(m);
        self.set_surface(id, sp);
        id
    }
    pub fn set_surface(&mut self, material: u32, sp: SurfaceProps) {
        let i = material as usize;
        if self.surface.len() <= i { self.surface.resize(i + 1, SurfaceProps::default()); }
        self.surface[i] = sp;
    }
    pub fn surface_of(&self, material: u32) -> SurfaceProps {
        self.surface.get(material as usize).copied().unwrap_or_default()
    }
    /// Adds an indexed triangle mesh (same layout as `creativity_scene::mesh::Mesh`).
    pub fn add_mesh(&mut self, positions: &[[f32; 3]], triangles: &[[u32; 3]], material: u32) {
        self.add_mesh_ref(MeshRef { positions, normals: &[], uvs: &[], triangles, material });
    }
    /// Adds a mesh with optional smooth normals and UVs.
    pub fn add_mesh_ref(&mut self, m: MeshRef) {
        let smooth = m.normals.len() == m.positions.len();
        let has_uv = m.uvs.len() == m.positions.len();
        for t in m.triangles {
            let p = |i: u32| m.positions.get(i as usize).copied().map(V3::from);
            let (Some(a), Some(b), Some(c)) = (p(t[0]), p(t[1]), p(t[2])) else { continue };
            let (e1, e2) = (b - a, c - a);
            let n = e1.cross(e2);
            if n.len() < 1e-12 { continue; }
            let n = n.norm();
            let ns = smooth.then(|| t.map(|i| V3::from(m.normals[i as usize]).norm())).filter(|ns| ns.iter().all(|v| v.len() > 0.5));
            let uv = if has_uv { t.map(|i| m.uvs[i as usize]) } else { [[0.0; 2]; 3] };
            let (du1, dv1, du2, dv2) = (uv[1][0] - uv[0][0], uv[1][1] - uv[0][1], uv[2][0] - uv[0][0], uv[2][1] - uv[0][1]);
            let det = du1 * dv2 - du2 * dv1;
            let (tan, tsign) = if det.abs() > 1e-12 {
                let r = 1.0 / det;
                let tg = (e1 * dv2 - e2 * dv1) * r;
                let bt = (e2 * du1 - e1 * du2) * r;
                let tg = (tg - n * n.dot(tg)).norm();
                (tg, if n.cross(tg).dot(bt) < 0.0 { -1.0 } else { 1.0 })
            } else {
                (e1.norm(), 1.0)
            };
            self.tris.push(Tri { v0: a, e1, e2, n, mat: m.material, ns, uv, tan, tsign });
        }
    }
    pub fn triangle_count(&self) -> usize { self.tris.len() }
    /// Axis-aligned bounds of all triangles.
    pub fn bounds(&self) -> Option<(V3, V3)> {
        self.tris.iter().map(tri_bounds).reduce(|(a, b), (c, d)| (a.min(c), b.max(d)))
    }
}

// ---------- BVH ----------

#[derive(Clone, Copy)]
struct Node { lo: V3, hi: V3, /* leaf: first tri, else right child */ idx: u32, count: u32 }

struct Bvh { nodes: Vec<Node>, order: Vec<u32> }

fn tri_bounds(t: &Tri) -> (V3, V3) {
    let (b, c) = (t.v0 + t.e1, t.v0 + t.e2);
    (t.v0.min(b).min(c), t.v0.max(b).max(c))
}

impl Bvh {
    fn build(tris: &[Tri]) -> Bvh {
        let mut b = Bvh { nodes: Vec::new(), order: (0..tris.len() as u32).collect() };
        if !tris.is_empty() {
            let n = tris.len();
            b.split(tris, 0, n);
        }
        b
    }
    fn split(&mut self, tris: &[Tri], s: usize, e: usize) -> usize {
        let (mut lo, mut hi) = (V3(f32::MAX, f32::MAX, f32::MAX), V3(f32::MIN, f32::MIN, f32::MIN));
        let (mut clo, mut chi) = (lo, hi);
        for &i in &self.order[s..e] {
            let (a, z) = tri_bounds(&tris[i as usize]);
            lo = lo.min(a);
            hi = hi.max(z);
            let c = (a + z) * 0.5;
            clo = clo.min(c);
            chi = chi.max(c);
        }
        let me = self.nodes.len();
        self.nodes.push(Node { lo, hi, idx: s as u32, count: (e - s) as u32 });
        if e - s <= 4 { return me; }
        let ext = chi - clo;
        let ax = if ext.0 >= ext.1 && ext.0 >= ext.2 { 0 } else if ext.1 >= ext.2 { 1 } else { 2 };
        let mid = (s + e) / 2;
        let key = |i: &u32| { let (a, z) = tri_bounds(&tris[*i as usize]); (a + z).axis(ax) };
        self.order[s..e].select_nth_unstable_by(mid - s, |a, b| key(a).total_cmp(&key(b)));
        self.split(tris, s, mid);
        let right = self.split(tris, mid, e);
        self.nodes[me].idx = right as u32;
        self.nodes[me].count = 0;
        me
    }
}

struct Ray { o: V3, d: V3, inv: V3 }

impl Ray {
    fn new(o: V3, d: V3) -> Ray { Ray { o, d, inv: V3(1.0 / d.0, 1.0 / d.1, 1.0 / d.2) } }
}

fn hit_box(r: &Ray, lo: V3, hi: V3, tmax: f32) -> bool {
    let (mut t0, mut t1) = (0.0f32, tmax);
    for a in 0..3 {
        let (ta, tb) = ((lo.axis(a) - r.o.axis(a)) * r.inv.axis(a), (hi.axis(a) - r.o.axis(a)) * r.inv.axis(a));
        t0 = t0.max(ta.min(tb));
        t1 = t1.min(ta.max(tb));
    }
    t0 <= t1
}

/// Möller–Trumbore: (t, u, v).
fn hit_tri(r: &Ray, t: &Tri) -> Option<(f32, f32, f32)> {
    let p = r.d.cross(t.e2);
    let det = t.e1.dot(p);
    if det.abs() < 1e-9 { return None; }
    let inv = 1.0 / det;
    let s = r.o - t.v0;
    let u = s.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) { return None; }
    let q = s.cross(t.e1);
    let v = r.d.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 { return None; }
    let d = t.e2.dot(q) * inv;
    (d > 1e-4).then_some((d, u, v))
}

#[derive(Clone, Copy)]
struct Hit { t: f32, ti: usize, u: f32, v: f32 }

struct World<'a> {
    scene: &'a Scene,
    bvh: Bvh,
    /// Emissive triangles (index) with cumulative power for NEE.
    emitters: Vec<(usize, f32)>,
    emit_total: f32,
}

impl<'a> World<'a> {
    fn new(scene: &'a Scene) -> World<'a> {
        let mut emitters = Vec::new();
        let mut total = 0.0;
        for (i, t) in scene.tris.iter().enumerate() {
            let e = scene.materials.get(t.mat as usize).map(|m| m.emission).unwrap_or_default();
            let p = e.lum().max(0.0) * t.e1.cross(t.e2).len() * 0.5;
            if p > 0.0 && p.is_finite() {
                total += p;
                emitters.push((i, total));
            }
        }
        World { scene, bvh: Bvh::build(&scene.tris), emitters, emit_total: total }
    }
}

impl World<'_> {
    /// Closest hit, or any hit below `tmax` when `any`.
    fn trace(&self, r: &Ray, mut tmax: f32, any: bool) -> Option<Hit> {
        if self.bvh.nodes.is_empty() { return None; }
        let mut best = None;
        let mut stack = [0usize; 64];
        let mut sp = 1;
        while sp > 0 {
            sp -= 1;
            let ni = stack[sp];
            let n = self.bvh.nodes[ni];
            if !hit_box(r, n.lo, n.hi, tmax) { continue; }
            if n.count > 0 {
                for &ti in &self.bvh.order[n.idx as usize..(n.idx + n.count) as usize] {
                    if let Some((t, u, v)) = hit_tri(r, &self.scene.tris[ti as usize]) {
                        if t < tmax {
                            tmax = t;
                            best = Some(Hit { t, ti: ti as usize, u, v });
                            if any { return best; }
                        }
                    }
                }
            } else if sp + 2 <= stack.len() {
                stack[sp] = ni + 1; // left child follows its parent
                stack[sp + 1] = n.idx as usize;
                sp += 2;
            }
        }
        best
    }
    /// Light transmittance along a shadow ray: 0 when blocked, colored when crossing
    /// transparent parts; parts with `cast_shadow == false` are ignored.
    fn transmittance(&self, o: V3, d: V3, dist: f32) -> V3 {
        let sc = self.scene;
        if sc.surface.is_empty() {
            return if self.trace(&Ray::new(o, d), dist, true).is_some() { V3::default() } else { V3(1.0, 1.0, 1.0) };
        }
        let mut att = V3(1.0, 1.0, 1.0);
        let mut o = o;
        let mut left = dist;
        for _ in 0..32 {
            let r = Ray::new(o, d);
            let Some(h) = self.trace(&r, left, false) else { return att };
            let tri = &sc.tris[h.ti];
            let sp = sc.surface_of(tri.mat);
            if sp.cast_shadow {
                let tr = sp.transparency.clamp(0.0, 1.0);
                if tr <= 0.0 { return V3::default(); }
                // Count entering faces only (one attenuation per closed part).
                if tri.n.dot(d) < 0.0 {
                    let base = sc.materials.get(tri.mat as usize).map(|m| m.base_color).unwrap_or(V3(1.0, 1.0, 1.0));
                    let tint = if sp.glass { base } else { V3(1.0, 1.0, 1.0) };
                    att = att.mulv(tint) * (tr * (1.0 - sp.reflectance.clamp(0.0, 1.0)));
                    if att.max_c() <= 1e-4 { return V3::default(); }
                }
            }
            if left != f32::MAX { left -= h.t; }
            if left <= 1e-4 { return att; }
            o = r.o + d * (h.t + 1e-3);
        }
        att
    }
}

// ---------- Shading ----------

const PI: f32 = std::f32::consts::PI;

struct Surf { p: V3, ng: V3, n: V3, base: V3, metallic: f32, rough: f32, emission: V3, sp: SurfaceProps, entering: bool }

fn surface(w: &World, r: &Ray, h: &Hit) -> Surf {
    let sc = w.scene;
    let tri = &sc.tris[h.ti];
    let m = sc.materials.get(tri.mat as usize).copied().unwrap_or_default();
    let p = r.o + r.d * h.t;
    let b0 = 1.0 - h.u - h.v;
    let mut ng = tri.n;
    let mut n = match tri.ns { Some(ns) => (ns[0] * b0 + ns[1] * h.u + ns[2] * h.v).norm(), None => ng };
    let uv = [0, 1].map(|i| tri.uv[0][i] * b0 + tri.uv[1][i] * h.u + tri.uv[2][i] * h.v);
    let (mut base, mut metallic, mut rough) = (m.base_color, m.metallic, m.roughness);
    if let Some(maps) = sc.maps.get(&tri.mat) {
        let tex = |i: Option<u32>| i.and_then(|i| sc.textures.get(i as usize)).map(|t| t.sample(uv));
        if let Some(c) = tex(maps.color) { base = base.mulv(V3(c[0], c[1], c[2])); }
        if let Some(c) = tex(maps.roughness) { rough *= c[0]; }
        if let Some(c) = tex(maps.metallic) { metallic *= c[0]; }
        if let Some(c) = tex(maps.normal) {
            let y = if maps.normal_flip_y { -1.0 } else { 1.0 };
            let tn = V3(c[0] * 2.0 - 1.0, (c[1] * 2.0 - 1.0) * y, c[2] * 2.0 - 1.0);
            let t = (tri.tan - n * n.dot(tri.tan)).norm();
            let b = n.cross(t) * tri.tsign;
            let mapped = (t * tn.0 + b * tn.1 + n * tn.2).norm();
            if mapped.len() > 0.5 { n = mapped; }
        }
    }
    let entering = ng.dot(r.d) < 0.0;
    if !entering { ng = -ng; n = -n; }
    if n.dot(ng) < 0.0 { n = (n - ng * (2.0 * n.dot(ng))).norm(); }
    Surf { p, ng, n, base, metallic: metallic.clamp(0.0, 1.0), rough: rough.clamp(0.02, 1.0), emission: m.emission, sp: sc.surface_of(tri.mat), entering }
}

fn f0(s: &Surf) -> V3 { V3(0.04, 0.04, 0.04) * (1.0 - s.metallic) + s.base * s.metallic }

/// Cook-Torrance GGX + Schlick + Smith plus Lambert, without the cosine.
fn brdf(s: &Surf, v: V3, l: V3) -> V3 {
    let n = s.n;
    let nl = n.dot(l);
    if nl <= 0.0 { return V3::default(); }
    let a = (s.rough * s.rough).max(1e-3);
    let h = (v + l).norm();
    let (nh, nv, vh) = (n.dot(h).max(0.0), n.dot(v).max(1e-4), v.dot(h).max(0.0));
    let a2 = a * a;
    let dn = nh * nh * (a2 - 1.0) + 1.0;
    let d = a2 / (PI * dn * dn);
    let k = a / 2.0;
    let g = (nv / (nv * (1.0 - k) + k)) * (nl / (nl * (1.0 - k) + k));
    let fw = (1.0 - vh).powi(5);
    let f = f0(s) * (1.0 - fw) + V3(fw, fw, fw);
    let spec = f * (d * g / (4.0 * nv * nl));
    let kd = V3(1.0 - f.0, 1.0 - f.1, 1.0 - f.2);
    kd.mulv(s.base * ((1.0 - s.metallic) / PI)) + spec
}

/// Direct light from all scene lights with shadow rays (one sample per extended light).
fn direct(w: &World, s: &Surf, v: V3, rng: &mut Rng) -> V3 {
    let origin = s.p + s.ng * 1e-3;
    let mut out = V3::default();
    for l in &w.scene.lights {
        let (ldir, dist, radiance) = match *l {
            Light::Directional { dir, color, intensity } => (-dir.norm(), f32::MAX, color * intensity),
            Light::Point { pos, color, intensity } => point(s.p, pos, color, intensity),
            Light::Sphere { pos, radius, color, intensity } => {
                // Sample the disk facing the shading point.
                let axis = (s.p - pos).norm();
                let (t, b) = basis(axis);
                let (r1, r2) = (rng.next(), rng.next());
                let (rr, phi) = (radius.max(0.0) * r1.sqrt(), 2.0 * PI * r2);
                point(s.p, pos + t * (rr * phi.cos()) + b * (rr * phi.sin()), color, intensity)
            }
            Light::Area { corner, edge_u, edge_v, color, intensity } => {
                let q = corner + edge_u * rng.next() + edge_v * rng.next();
                let ln = edge_u.cross(edge_v);
                let area = ln.len();
                let d = q - s.p;
                let dist = d.len();
                if dist < 1e-6 || area <= 0.0 { continue; }
                let ldir = d * (1.0 / dist);
                let cl = -ldir.dot(ln * (1.0 / area));
                if cl <= 0.0 { continue; }
                (ldir, dist * 0.999, color * (intensity * cl * area / (dist * dist)))
            }
        };
        let nl = s.n.dot(ldir);
        if nl <= 0.0 || s.ng.dot(ldir) <= 0.0 { continue; }
        let tr = w.transmittance(origin, ldir, dist);
        if tr.max_c() <= 0.0 { continue; }
        out = out + brdf(s, v, ldir).mulv(radiance.mulv(tr)) * nl;
    }
    // One sample on an emissive triangle chosen by power.
    if w.emit_total > 0.0 {
        let x = rng.next() * w.emit_total;
        let k = w.emitters.partition_point(|e| e.1 < x).min(w.emitters.len() - 1);
        let (ti, cum) = w.emitters[k];
        let pk = cum - if k > 0 { w.emitters[k - 1].1 } else { 0.0 };
        let tri = &w.scene.tris[ti];
        let (r1, r2) = (rng.next().sqrt(), rng.next());
        let q = tri.v0 + tri.e1 * (r1 * (1.0 - r2)) + tri.e2 * (r1 * r2);
        let d = q - s.p;
        let dist = d.len();
        let ldir = d * (1.0 / dist.max(1e-6));
        let nl = s.n.dot(ldir);
        let cl = tri.n.dot(ldir).abs();
        let area = tri.e1.cross(tri.e2).len() * 0.5;
        if dist > 1e-4 && nl > 0.0 && s.ng.dot(ldir) > 0.0 && cl > 1e-4 {
            let tr = w.transmittance(origin, ldir, dist * 0.999);
            if tr.max_c() > 0.0 {
                let e = w.scene.materials[tri.mat as usize].emission;
                let g = cl * area * (w.emit_total / pk) / (dist * dist).max(1e-4);
                out = out + brdf(s, v, ldir).mulv(e.mulv(tr)) * (nl * g);
            }
        }
    }
    out
}

/// Radiance of the closest front-facing area light hit by `r` before `tmax`.
fn area_hit(sc: &Scene, r: &Ray, tmax: f32) -> V3 {
    let mut best = (tmax, V3::default());
    for l in &sc.lights {
        if let Light::Area { corner, edge_u, edge_v, color, intensity } = *l {
            let ln = edge_u.cross(edge_v);
            let den = r.d.dot(ln);
            if den >= 0.0 { continue; }
            let t = (corner - r.o).dot(ln) / den;
            if !(t > 1e-4 && t < best.0) { continue; }
            let q = r.o + r.d * t - corner;
            let (a, b) = (q.dot(edge_u) / edge_u.dot(edge_u), q.dot(edge_v) / edge_v.dot(edge_v));
            if (0.0..=1.0).contains(&a) && (0.0..=1.0).contains(&b) { best = (t, color * intensity); }
        }
    }
    best.1
}

/// Handles transparency, glass and reflectance at a hit: `Some(new direction, origin, tint)`
/// for a specular continuation, `None` to shade the surface normally.
fn specular_event(s: &Surf, d: V3, rng: &mut Rng) -> Option<(V3, V3, V3)> {
    let sp = s.sp;
    let tr = sp.transparency.clamp(0.0, 1.0);
    let refl = sp.reflectance.clamp(0.0, 1.0);
    if tr <= 0.0 && refl <= 0.0 { return None; }
    let white = V3(1.0, 1.0, 1.0);
    let through = s.p - s.ng * 1e-3;
    let mirror = |n: V3| (d - n * (2.0 * n.dot(d))).norm();
    if sp.glass && tr > 0.0 {
        // Glass: the transparent share is a dielectric interface.
        if s.entering && rng.next() >= tr {
            // Opaque share.
        } else {
            let eta = if s.entering { 1.0 / sp.ior.max(1.0) } else { sp.ior.max(1.0) };
            let n = s.ng;
            let ci = (-d.dot(n)).clamp(0.0, 1.0);
            let k = 1.0 - eta * eta * (1.0 - ci * ci);
            let r0 = ((1.0 - sp.ior) / (1.0 + sp.ior)).powi(2);
            let f = if k < 0.0 { 1.0 } else { r0 + (1.0 - r0) * (1.0 - ci).powi(5) };
            if rng.next() < f { return Some((mirror(n), s.p + s.ng * 1e-3, white)); }
            let t = (d * eta + n * (eta * ci - k.sqrt())).norm();
            return Some((t, through, if s.entering { s.base } else { white }));
        }
    } else if tr > 0.0 {
        // Straight pass; back faces of a transparent part always pass.
        if !s.entering || rng.next() < tr { return Some((d, through, white)); }
    }
    if refl > 0.0 && rng.next() < refl { return Some((mirror(s.n), s.p + s.ng * 1e-3, white)); }
    None
}

fn point(p: V3, pos: V3, color: V3, intensity: f32) -> (V3, f32, V3) {
    let d = pos - p;
    let dist = d.len().max(1e-6);
    (d * (1.0 / dist), dist, color * (intensity / (dist * dist).max(1e-4)))
}

fn basis(n: V3) -> (V3, V3) {
    let a = if n.0.abs() > 0.9 { V3(0.0, 1.0, 0.0) } else { V3(1.0, 0.0, 0.0) };
    let t = a.cross(n).norm();
    (t, n.cross(t))
}

/// Integrator and post-process options.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TraceOptions {
    /// Indirect bounces. 0 = direct light + `Scene::ambient` (the classic look, used by [`render`]).
    pub bounces: u32,
    /// Bounce depth from which Russian roulette may stop paths.
    pub rr_depth: u32,
    /// Clamp of each sample's channels (0 = off); trims fireflies at the cost of bias.
    pub clamp: f32,
    /// Apply the bilateral denoiser to the final image.
    pub denoise: bool,
    pub denoise_radius: u32,
    /// Samples per pixel added per progressive pass.
    pub pass_samples: u32,
    /// Lens radius in world units for depth of field; 0 = everything sharp.
    pub aperture: f32,
    /// Distance in focus; 0 = the camera's target.
    pub focus: f32,
}

impl Default for TraceOptions {
    fn default() -> Self { TraceOptions { bounces: 4, rr_depth: 2, clamp: 10.0, denoise: false, denoise_radius: 3, pass_samples: 1, aperture: 0.0, focus: 0.0 } }
}

impl TraceOptions {
    /// Direct lighting only, as [`render`] does.
    pub fn direct() -> Self { TraceOptions { bounces: 0, clamp: 0.0, ..Default::default() } }
}

/// One camera sample: (radiance, first-hit albedo, first-hit normal,
/// first-hit distance or infinity).
fn radiance(w: &World, ray: Ray, o: &TraceOptions, rng: &mut Rng) -> (V3, V3, V3, f32) {
    let sc = w.scene;
    let mut l = V3::default();
    let mut thr = V3(1.0, 1.0, 1.0);
    let mut ray = ray;
    let mut depth = 0;
    let mut events = 0;
    // Camera and specular rays see emitters and area lights directly; diffuse bounces
    // already got them from NEE.
    let mut specular = true;
    let mut first: Option<(V3, V3)> = None;
    let mut first_t = f32::INFINITY;
    loop {
        let h = w.trace(&ray, f32::MAX, false);
        if specular { l = l + thr.mulv(area_hit(sc, &ray, h.map_or(f32::MAX, |h| h.t))); }
        let Some(h) = h else {
            let bg = sc.environment.as_ref().map_or(sc.background, |e| e.radiance(ray.d));
            l = l + thr.mulv(bg);
            if first.is_none() { first = Some((bg, V3::default())); }
            break;
        };
        let s = surface(w, &ray, &h);
        if first.is_none() { first = Some((s.base, s.n)); first_t = h.t; }
        if events < 24 {
            if let Some((dir, org, tint)) = specular_event(&s, ray.d, rng) {
                events += 1;
                thr = thr.mulv(tint);
                if thr.max_c().partial_cmp(&1e-5) != Some(std::cmp::Ordering::Greater) { break; }
                ray = Ray::new(org, dir);
                specular = true;
                continue;
            }
        }
        let v = -ray.d;
        if specular || w.emit_total <= 0.0 { l = l + thr.mulv(s.emission); }
        if o.bounces == 0 {
            l = l + thr.mulv(sc.ambient.mulv(s.base) + direct(w, &s, v, rng));
            break;
        }
        l = l + thr.mulv(direct(w, &s, v, rng));
        if depth >= o.bounces { break; }
        // Sample diffuse or specular lobe.
        let fv = f0(&s).max_c();
        let ps = (fv + (1.0 - fv) * s.metallic).clamp(0.1, 0.9) * (1.0 - 0.5 * s.rough) + 0.05;
        let (t, b) = basis(s.n);
        let (r1, r2, r3) = (rng.next(), rng.next(), rng.next());
        let a = (s.rough * s.rough).max(1e-3);
        let dir = if r3 < ps {
            let a2 = a * a;
            let ct = ((1.0 - r1) / (1.0 + (a2 - 1.0) * r1)).max(0.0).sqrt();
            let st = (1.0 - ct * ct).max(0.0).sqrt();
            let phi = 2.0 * PI * r2;
            let hv = t * (st * phi.cos()) + b * (st * phi.sin()) + s.n * ct;
            hv * (2.0 * v.dot(hv)) - v
        } else {
            let (rr, phi) = (r1.sqrt(), 2.0 * PI * r2);
            t * (rr * phi.cos()) + b * (rr * phi.sin()) + s.n * (1.0 - r1).max(0.0).sqrt()
        };
        let dir = dir.norm();
        let nl = s.n.dot(dir);
        if nl <= 0.0 || s.ng.dot(dir) <= 0.0 { break; }
        // Mixture pdf.
        let hv = (v + dir).norm();
        let (nh, vh) = (s.n.dot(hv).max(0.0), v.dot(hv).max(1e-4));
        let a2 = a * a;
        let dn = nh * nh * (a2 - 1.0) + 1.0;
        let pdf_s = a2 / (PI * dn * dn) * nh / (4.0 * vh);
        let pdf = ps * pdf_s + (1.0 - ps) * nl / PI;
        if pdf <= 1e-8 { break; }
        thr = thr.mulv(brdf(&s, v, dir) * (nl / pdf));
        depth += 1;
        if depth >= o.rr_depth {
            let q = thr.max_c().clamp(0.05, 0.95);
            if rng.next() > q { break; }
            thr = thr * (1.0 / q);
        }
        if thr.max_c().partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) { break; }
        ray = Ray::new(s.p + s.ng * 1e-3, dir);
        specular = false;
    }
    if o.clamp > 0.0 { l = V3(l.0.min(o.clamp), l.1.min(o.clamp), l.2.min(o.clamp)); }
    let (albedo, normal) = first.unwrap_or_default();
    (l, albedo, normal, first_t)
}

// ---------- Driver ----------

#[derive(Clone, Copy, Debug)]
pub struct RenderSettings {
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    pub seed: u64,
    pub tile: u32,
    /// 0 = all available cores.
    pub threads: usize,
}

impl Default for RenderSettings {
    fn default() -> Self { RenderSettings { width: 320, height: 240, samples: 4, seed: 1, tile: 32, threads: 0 } }
}

#[derive(Debug, PartialEq, Eq)]
pub enum RenderError { Cancelled, BadSettings, Io(String) }

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenderError::Cancelled => write!(f, "render cancelled"),
            RenderError::BadSettings => write!(f, "invalid render settings"),
            RenderError::Io(e) => write!(f, "io: {e}"),
        }
    }
}
impl std::error::Error for RenderError {}

/// Linear RGBA f32 output.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderImage { pub width: u32, pub height: u32, pub rgba: Vec<f32> }

impl RenderImage {
    /// sRGB 8-bit RGBA (conversion done by the C core).
    pub fn to_srgb8(&self) -> Vec<u8> {
        let mut v = self.rgba.clone();
        crate::linear_to_srgb(&mut v);
        v.iter().enumerate()
            .map(|(i, &c)| { let c = if i % 4 == 3 { self.rgba[i] } else { c }; (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8 })
            .collect()
    }
    pub fn png_bytes(&self) -> Result<Vec<u8>, RenderError> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, self.width, self.height);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().map_err(|e| RenderError::Io(e.to_string()))?;
            w.write_image_data(&self.to_srgb8()).map_err(|e| RenderError::Io(e.to_string()))?;
        }
        Ok(out)
    }
    pub fn save_png(&self, path: &Path) -> Result<(), RenderError> {
        std::fs::write(path, self.png_bytes()?).map_err(|e| RenderError::Io(e.to_string()))
    }
}

/// Per-pixel feature buffers (linear RGB albedo and unit normals of the first hit).
#[derive(Clone, Debug, PartialEq)]
pub struct Features { pub albedo: Vec<V3>, pub normal: Vec<V3> }

/// Edge-avoiding bilateral filter guided by normals and albedo (and, loosely, color).
pub fn denoise_bilateral(img: &RenderImage, f: &Features, radius: u32) -> RenderImage {
    let (w, h) = (img.width as i64, img.height as i64);
    let r = radius as i64;
    if r == 0 || f.albedo.len() != (w * h) as usize || f.normal.len() != (w * h) as usize { return img.clone(); }
    let col = |i: usize| V3(img.rgba[i * 4], img.rgba[i * 4 + 1], img.rgba[i * 4 + 2]);
    let (ss, sn, sa, sc) = (2.0 * (r as f32 * 0.5).max(1.0).powi(2), 0.1f32, 0.02f32, 0.5f32);
    let mut out = img.rgba.clone();
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            let (c0, n0, a0) = (col(i), f.normal[i], f.albedo[i]);
            let (mut sum, mut wsum) = (V3::default(), 0.0f32);
            for dy in -r..=r {
                for dx in -r..=r {
                    let (xx, yy) = (x + dx, y + dy);
                    if xx < 0 || yy < 0 || xx >= w || yy >= h { continue; }
                    let j = (yy * w + xx) as usize;
                    let dn = n0 - f.normal[j];
                    let da = a0 - f.albedo[j];
                    let dc = (c0.lum() - col(j).lum()) / (c0.lum() + col(j).lum() + 0.05);
                    let e = (dx * dx + dy * dy) as f32 / ss + dn.dot(dn) / sn + da.dot(da) / sa + dc * dc / sc;
                    let wt = (-e).exp();
                    sum = sum + col(j) * wt;
                    wsum += wt;
                }
            }
            let c = sum * (1.0 / wsum.max(1e-12));
            out[i * 4..i * 4 + 3].copy_from_slice(&[c.0, c.1, c.2]);
        }
    }
    RenderImage { width: img.width, height: img.height, rgba: out }
}

fn hash(mut x: u64) -> u64 {
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51afd7ed558ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ceb9fe1a85ec53);
    x ^ (x >> 33)
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// Renders the scene with direct lighting (see [`TraceOptions::direct`]).
/// `progress(done_tiles, total_tiles)` is called from worker threads;
/// setting `cancel` aborts with [`RenderError::Cancelled`]. Output is independent of thread count.
pub fn render(
    scene: &Scene,
    cam: &Camera,
    s: &RenderSettings,
    cancel: &AtomicBool,
    progress: &(dyn Fn(usize, usize) + Sync),
) -> Result<RenderImage, RenderError> {
    render_with(scene, cam, s, &TraceOptions::direct(), cancel, progress)
}

/// Renders `s.samples` per pixel in a single pass with the given integrator options.
pub fn render_with(
    scene: &Scene,
    cam: &Camera,
    s: &RenderSettings,
    o: &TraceOptions,
    cancel: &AtomicBool,
    progress: &(dyn Fn(usize, usize) + Sync),
) -> Result<RenderImage, RenderError> {
    let o = TraceOptions { pass_samples: s.samples, ..*o };
    render_progressive(scene, cam, s, &o, cancel, progress, &mut |_, _| true)
}

/// Accumulates samples in passes of `o.pass_samples` until `s.samples` per pixel.
/// After each pass `on_pass(average_so_far, samples_done)` gets the intermediate (not
/// denoised) image; returning `false` stops early with that image. `progress` counts
/// tiles over all passes. Deterministic for a given seed regardless of thread count.
pub fn render_progressive(
    scene: &Scene,
    cam: &Camera,
    s: &RenderSettings,
    o: &TraceOptions,
    cancel: &AtomicBool,
    progress: &(dyn Fn(usize, usize) + Sync),
    on_pass: &mut dyn FnMut(&RenderImage, u32) -> bool,
) -> Result<RenderImage, RenderError> {
    render_passes(scene, cam, s, o, cancel, progress, on_pass).map(|(img, _)| img)
}

/// The image's separate layers, for compositing: base colour and normals of
/// what each pixel first sees, and its distance from the camera.
#[derive(Clone, Debug, PartialEq)]
pub struct Passes {
    pub albedo: RenderImage,
    /// Unit normals mapped to 0..1 colour.
    pub normal: RenderImage,
    /// Distance along the view ray; infinity where nothing was hit.
    pub depth: Vec<f32>,
}

impl Passes {
    /// Depth as a grey picture: near is white, far is black, nothing is clear.
    pub fn depth_image(&self, width: u32, height: u32) -> RenderImage {
        let finite = self.depth.iter().copied().filter(|d| d.is_finite());
        let (near, far) = finite.fold((f32::MAX, 0.0f32), |(a, b), d| (a.min(d), b.max(d)));
        let span = (far - near).max(1e-6);
        let rgba = self.depth.iter().flat_map(|d| if d.is_finite() { let g = 1.0 - (d - near) / span; [g, g, g, 1.0] } else { [0.0; 4] }).collect();
        RenderImage { width, height, rgba }
    }
}

/// As [`render_progressive`], also returning the [`Passes`].
pub fn render_passes(
    scene: &Scene,
    cam: &Camera,
    s: &RenderSettings,
    o: &TraceOptions,
    cancel: &AtomicBool,
    progress: &(dyn Fn(usize, usize) + Sync),
    on_pass: &mut dyn FnMut(&RenderImage, u32) -> bool,
) -> Result<(RenderImage, Passes), RenderError> {
    if s.width == 0 || s.height == 0 || s.samples == 0 || s.tile == 0 || o.pass_samples == 0 {
        return Err(RenderError::BadSettings);
    }
    let world = World::new(scene);
    let (w, h) = (s.width as usize, s.height as usize);
    let ts = s.tile as usize;
    let (tx, ty) = (w.div_ceil(ts), h.div_ceil(ts));
    let tiles = tx * ty;
    let passes = s.samples.div_ceil(o.pass_samples) as usize;
    let total = tiles * passes;
    let fwd = (cam.target - cam.pos).norm();
    let right = fwd.cross(cam.up).norm();
    let up = right.cross(fwd);
    let half = (cam.fov_y_deg.to_radians() * 0.5).tan();
    let aspect = w as f32 / h as f32;
    // Thin lens: rays start across the aperture and meet on the focal plane.
    let focus = if o.focus > 0.0 { o.focus } else { (cam.target - cam.pos).len().max(1e-3) };
    // Sums per pixel: color, albedo, normal; nearest depth.
    let acc = Mutex::new((vec![V3::default(); w * h], vec![V3::default(); w * h], vec![V3::default(); w * h]));
    let depth = Mutex::new(vec![f32::INFINITY; w * h]);
    let done = AtomicUsize::new(0);
    let threads = if s.threads == 0 {
        std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
    } else { s.threads };
    let mut spp = 0u32;
    let average = |acc: &(Vec<V3>, Vec<V3>, Vec<V3>), n: u32| {
        let k = 1.0 / n as f32;
        RenderImage { width: s.width, height: s.height, rgba: acc.0.iter().flat_map(|c| [c.0 * k, c.1 * k, c.2 * k, 1.0]).collect() }
    };
    for _ in 0..passes {
        let (k0, k1) = (spp, (spp + o.pass_samples).min(s.samples));
        let next = AtomicUsize::new(0);
        std::thread::scope(|sc| {
            for _ in 0..threads.min(tiles) {
                sc.spawn(|| loop {
                    if cancel.load(Ordering::Relaxed) { return; }
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= tiles { return; }
                    let (x0, y0) = ((k % tx) * ts, (k / tx) * ts);
                    let (x1, y1) = ((x0 + ts).min(w), (y0 + ts).min(h));
                    let mut buf = Vec::with_capacity((x1 - x0) * (y1 - y0));
                    let mut near = Vec::with_capacity((x1 - x0) * (y1 - y0));
                    for y in y0..y1 {
                        for x in x0..x1 {
                            let pix = hash(s.seed ^ hash(((y as u64) << 32) | x as u64));
                            let (mut c, mut a, mut n) = (V3::default(), V3::default(), V3::default());
                            let mut z = f32::INFINITY;
                            for si in k0..k1 {
                                let mut rng = Rng(hash(pix ^ hash(si as u64 + 0x9e37)) | 1);
                                let px = ((x as f32 + rng.next()) / w as f32 * 2.0 - 1.0) * half * aspect;
                                let py = (1.0 - (y as f32 + rng.next()) / h as f32 * 2.0) * half;
                                let dir = (fwd + right * px + up * py).norm();
                                let ray = if o.aperture > 0.0 {
                                    let (r, phi) = (rng.next().sqrt() * o.aperture, rng.next() * 2.0 * PI);
                                    let origin = cam.pos + right * (r * phi.cos()) + up * (r * phi.sin());
                                    let target = cam.pos + dir * (focus / dir.dot(fwd).max(1e-4));
                                    Ray::new(origin, (target - origin).norm())
                                } else {
                                    Ray::new(cam.pos, dir)
                                };
                                let (lc, la, ln, lz) = radiance(&world, ray, o, &mut rng);
                                z = z.min(lz);
                                let lc = if lc.0.is_finite() && lc.1.is_finite() && lc.2.is_finite() { lc } else { V3::default() };
                                c = c + lc;
                                a = a + la;
                                n = n + ln;
                            }
                            buf.push((c, a, n));
                            near.push(z);
                        }
                    }
                    {
                        let mut g = acc.lock().unwrap();
                        let mut it = buf.iter();
                        for y in y0..y1 {
                            for x in x0..x1 {
                                let (c, a, n) = it.next().unwrap();
                                let i = y * w + x;
                                g.0[i] = g.0[i] + *c;
                                g.1[i] = g.1[i] + *a;
                                g.2[i] = g.2[i] + *n;
                            }
                        }
                    }
                    {
                        let mut d = depth.lock().unwrap();
                        let mut it = near.iter();
                        for y in y0..y1 {
                            for x in x0..x1 {
                                let i = y * w + x;
                                d[i] = d[i].min(*it.next().unwrap());
                            }
                        }
                    }
                    progress(done.fetch_add(1, Ordering::Relaxed) + 1, total);
                });
            }
        });
        if cancel.load(Ordering::Relaxed) && done.load(Ordering::Relaxed) < total {
            return Err(RenderError::Cancelled);
        }
        spp = k1;
        let img = average(&acc.lock().unwrap(), spp);
        if spp >= s.samples || !on_pass(&img, spp) { break; }
    }
    let g = acc.into_inner().unwrap();
    let img = average(&g, spp);
    let k = 1.0 / spp as f32;
    let f = Features { albedo: g.1.iter().map(|a| *a * k).collect(), normal: g.2.iter().map(|n| n.norm()).collect() };
    let passes = Passes {
        albedo: RenderImage { width: s.width, height: s.height, rgba: f.albedo.iter().flat_map(|c| [c.0, c.1, c.2, 1.0]).collect() },
        normal: RenderImage { width: s.width, height: s.height, rgba: f.normal.iter().flat_map(|n| [n.0 * 0.5 + 0.5, n.1 * 0.5 + 0.5, n.2 * 0.5 + 0.5, 1.0]).collect() },
        depth: depth.into_inner().unwrap(),
    };
    if !o.denoise { return Ok((img, passes)); }
    Ok((denoise_bilateral(&img, &f, o.denoise_radius), passes))
}
