//! CPU renderer. The viewport, icons, thumbnails and the CLI use this one, so
//! what is drawn on screen is what is saved, with no GPU involved.

use crate::scene::{profile, scale_of, surface, target, world, Ctx, Shown};
use crate::xf::{Mat4, Quat, Vec2, Vec3, Vec4, Xf};
use creativity_core::NodeId;
use creativity_document::{Document, Node};
use creativity_graphics::schema::{cframe, color, flag, get, num, vec3};
use image::{Rgba, RgbaImage};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Raise when the picture changes, so saved renders are redone.
pub const VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// Looks along -Z.
    pub at: Xf,
    /// Vertical field of view, degrees.
    pub fov: f32,
}

impl Camera {
    pub fn view_proj(&self, w: u32, h: u32) -> Mat4 {
        let aspect = w.max(1) as f32 / h.max(1) as f32;
        let f = 1.0 / (self.fov.to_radians() / 2.0).tan();
        let (a, b) = (FAR / (NEAR - FAR), NEAR * FAR / (NEAR - FAR));
        let p = Mat4::from_cols(Vec4::X * (f / aspect), Vec4::Y * f, Vec4::new(0.0, 0.0, a, -1.0), Vec4::new(0.0, 0.0, b, 0.0));
        p * self.at.inv().mat()
    }
    /// Ray through a pixel: origin and unit direction.
    pub fn ray(&self, x: f32, y: f32, w: f32, h: f32) -> (Vec3, Vec3) {
        let t = (self.fov.to_radians() / 2.0).tan();
        let d = Vec3::new((x / w * 2.0 - 1.0) * t * w / h, (1.0 - y / h * 2.0) * t, -1.0);
        (self.at.p, (self.at.q * d).normalize())
    }
}

const NEAR: f32 = 0.05;
const FAR: f32 = 20_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Shaded,
    Wire,
    Uv,
    Normals,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub yaw: f32,
    pub pitch: f32,
    pub power: f32,
    pub ambient: f32,
    pub shadows: bool,
}

impl Default for Light {
    fn default() -> Self {
        Self { yaw: 35.0, pitch: 50.0, power: 1.0, ambient: 0.45, shadows: true }
    }
}

impl Light {
    /// Towards the light.
    fn dir(&self) -> Vec3 {
        let (y, p) = (self.yaw.to_radians(), self.pitch.to_radians());
        Vec3::new(y.sin() * p.cos(), p.sin(), y.cos() * p.cos())
    }
}

pub struct View<'a> {
    pub camera: Camera,
    pub width: u32,
    pub height: u32,
    pub mode: Mode,
    pub light: Light,
    /// RGBA, straight alpha.
    pub background: [f32; 4],
    pub grid: bool,
    /// Nodes outlined in the accent color.
    pub selected: &'a BTreeSet<NodeId>,
    /// Faces painted red, by part.
    pub marked: &'a BTreeMap<NodeId, Vec<usize>>,
}

struct Tex(Arc<RgbaImage>);

impl Tex {
    /// Bilinear, repeating.
    fn at(&self, uv: Vec2) -> [f32; 4] {
        let (w, h) = (self.0.width() as i32, self.0.height() as i32);
        let (x, y) = (uv.x * w as f32 - 0.5, uv.y * h as f32 - 0.5);
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let (x, y) = (x.floor() as i32, y.floor() as i32);
        let px = |x: i32, y: i32| self.0.get_pixel(x.rem_euclid(w) as u32, y.rem_euclid(h) as u32).0;
        let c = [px(x, y), px(x + 1, y), px(x, y + 1), px(x + 1, y + 1)];
        std::array::from_fn(|i| {
            let l = |a: u8, b: u8| a as f32 + (b as f32 - a as f32) * fx;
            let (a, b) = (l(c[0][i], c[1][i]), l(c[2][i], c[3][i]));
            (a + (b - a) * fy) / 255.0
        })
    }
}

struct Object {
    id: NodeId,
    shown: Arc<Shown>,
    at: Xf,
    scale: Vec3,
    color: Vec3,
    alpha: f32,
    metal: f32,
    rough: f32,
    glow: bool,
    double: bool,
    shadow: bool,
    color_map: Option<Tex>,
    normal_map: Option<(Tex, f32)>,
    metal_map: Option<Tex>,
    rough_map: Option<Tex>,
    overlay: bool,
}

fn lin(c: [f32; 3]) -> Vec3 {
    Vec3::from(c.map(crate::build::to_linear))
}

/// Metalness and roughness the preview gives to a Roblox material.
fn look(material: &str) -> (f32, f32) {
    match material {
        "Metal" | "DiamondPlate" => (0.9, 0.35),
        "CorrodedMetal" => (0.7, 0.7),
        "SmoothPlastic" => (0.0, 0.35),
        "Glass" | "Ice" => (0.0, 0.08),
        "Marble" => (0.0, 0.25),
        "Plastic" => (0.0, 0.55),
        _ => (0.0, 0.85),
    }
}

fn object(doc: &Document, ctx: &Ctx, n: &Node) -> Option<Object> {
    let mut shown = ctx.meshes.shown(ctx.project, n, profile(doc, &n.id)).ok()?;
    let mut scale = scale_of(n, &shown.mesh);
    if let Some(mesh) = crate::skin::deform(doc, &n.id, &shown.mesh, scale) {
        (shown, scale) = (Arc::new(Shown { mesh, hash: shown.hash.clone() }), Vec3::ONE);
    }
    let c = color(n, "Color");
    let material = get(n, "Material");
    let (metal, rough) = look(&material);
    let mut o = Object {
        id: n.id.clone(),
        at: world(doc, &n.id),
        scale,
        shown,
        color: lin([c.r, c.g, c.b]),
        alpha: 1.0 - num(n, "Transparency") as f32,
        metal,
        rough,
        glow: material == "Neon",
        double: n.class == "MeshPart" && flag(n, "DoubleSided"),
        shadow: flag(n, "CastShadow"),
        color_map: None,
        normal_map: None,
        metal_map: None,
        rough_map: None,
        overlay: false,
    };
    if material == "Glass" {
        o.alpha = o.alpha.min(0.55);
    }
    if let Some(s) = surface(doc, n).filter(|s| !s.meta.editor_hidden) {
        let tex = |f: &str| Some(get(s, f)).filter(|r| !r.is_empty()).and_then(|r| ctx.images.get(ctx.project, &r)).map(Tex);
        let t = color(s, "Color");
        o.overlay = get(s, "AlphaMode") == "Overlay";
        o.color_map = tex("ColorFile");
        o.normal_map = tex("NormalFile").map(|t| (t, if get(s, "NormalY") == "DirectX" { -1.0 } else { 1.0 }));
        o.metal_map = tex("MetalnessFile");
        o.rough_map = tex("RoughnessFile");
        if o.color_map.is_some() {
            // The part's own color shows only through an Overlay's alpha.
            let tint = lin([t.r, t.g, t.b]);
            if !o.overlay {
                o.color = Vec3::ONE;
            }
            o.color_map = o.color_map.map(|m| tinted(m, tint));
        }
        if o.metal_map.is_none() {
            o.metal = 0.0;
        }
        if o.rough_map.is_none() {
            o.rough = 0.8;
        }
    }
    Some(o)
}

fn tinted(t: Tex, by: Vec3) -> Tex {
    if by.abs_diff_eq(Vec3::ONE, 1e-3) {
        return t;
    }
    let mut i = (*t.0).clone();
    let lut: [[u8; 256]; 3] = std::array::from_fn(|c| std::array::from_fn(|v| (crate::build::to_srgb(crate::build::to_linear(v as f32 / 255.0) * by[c]) * 255.0).round() as u8));
    i.pixels_mut().for_each(|p| (0..3).for_each(|c| p[c] = lut[c][p[c] as usize]));
    Tex(Arc::new(i))
}

/// Parts under `roots` that are visible in the editor.
pub fn visible_parts(doc: &Document, roots: &[NodeId]) -> Vec<NodeId> {
    roots.iter().flat_map(|r| crate::scene::parts(doc, r)).filter(|i| crate::ops::visible(doc, i)).collect()
}

/// A corner after projection.
#[derive(Clone, Copy)]
struct V {
    clip: Vec4,
    world: Vec3,
    normal: Vec3,
    uv: Vec2,
}

struct Tri {
    v: [V; 3],
    obj: usize,
    face: u32,
    /// UV tangent in world space.
    tangent: Vec3,
    /// Handedness of the UVs, and whether the back is being seen.
    hand: f32,
    back: bool,
}

struct Shadow {
    m: Mat4,
    side: usize,
    depth: Vec<f32>,
}

const SHADOW: usize = 1024;

fn shadow_map(objs: &[Object], to_light: Vec3) -> Option<Shadow> {
    let mut lo = Vec3::MAX;
    let mut hi = Vec3::MIN;
    let cam = Xf::look(Vec3::ZERO, -to_light);
    let inv = cam.inv();
    let verts: Vec<Vec<Vec3>> = objs.iter().filter(|o| o.shadow && o.alpha > 0.4).map(|o| o.shown.mesh.positions.iter().map(|p| inv.point(o.at.point(Vec3::from(*p) * o.scale))).collect()).collect();
    for p in verts.iter().flatten() {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    if verts.is_empty() || lo.x > hi.x {
        return None;
    }
    let size = (hi - lo).max(Vec3::splat(1e-3));
    let k = Vec3::new(1.0 / size.x, 1.0 / size.y, 1.0);
    let map = |p: Vec3| ((p.x - lo.x) * k.x * SHADOW as f32, (p.y - lo.y) * k.y * SHADOW as f32, hi.z - p.z);
    // Triangles in map space, once; then bands of rows in parallel. Each band
    // only writes its own rows and keeps the nearest depth, so the result
    // does not depend on the order or the number of threads.
    let tris: Vec<[(f32, f32, f32); 3]> = objs
        .iter()
        .filter(|o| o.shadow && o.alpha > 0.4)
        .zip(&verts)
        .flat_map(|(o, vs)| o.shown.mesh.triangles.iter().map(move |t| t.map(|i| map(vs[i as usize]))))
        .filter(|[a, b, c]| ((b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1)).abs() >= 1e-9)
        .collect();
    let mut depth = vec![f32::MAX; SHADOW * SHADOW];
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(16);
    let rows = SHADOW.div_ceil(threads * 4);
    let nbands = SHADOW.div_ceil(rows);
    let mut bins: Vec<Vec<usize>> = vec![Vec::new(); nbands];
    for (k, [a, b, c]) in tris.iter().enumerate() {
        let (lo, hi) = (a.1.min(b.1).min(c.1), a.1.max(b.1).max(c.1));
        if !lo.is_finite() || !hi.is_finite() || hi < 0.0 || lo > SHADOW as f32 {
            continue;
        }
        let band = |y: f32| (y.max(0.0) as usize / rows).min(nbands - 1);
        for list in &mut bins[band(lo)..=band(hi.ceil())] {
            list.push(k);
        }
    }
    let queue = std::sync::Mutex::new(depth.chunks_mut(rows * SHADOW).enumerate());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let Some((band, out)) = queue.lock().unwrap_or_else(|e| e.into_inner()).next() else {
                    break;
                };
                let (top, bottom) = (band * rows, band * rows + out.len() / SHADOW);
                for &k in &bins[band] {
                    let [a, b, c] = tris[k];
                    let min = |x: f32, y: f32, z: f32| x.min(y).min(z).floor().max(0.0) as usize;
                    let max = |x: f32, y: f32, z: f32| (x.max(y).max(z).ceil().max(0.0) as usize).min(SHADOW - 1);
                    let (y0, y1) = (min(a.1, b.1, c.1).max(top), max(a.1, b.1, c.1).min(bottom.saturating_sub(1)));
                    if y0 > y1 || bottom == 0 {
                        continue;
                    }
                    let area = (b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1);
                    for y in y0..=y1 {
                        for x in min(a.0, b.0, c.0)..=max(a.0, b.0, c.0) {
                            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                            let w0 = ((b.0 - px) * (c.1 - py) - (c.0 - px) * (b.1 - py)) / area;
                            let w1 = ((c.0 - px) * (a.1 - py) - (a.0 - px) * (c.1 - py)) / area;
                            let w2 = 1.0 - w0 - w1;
                            if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                                let d = w0 * a.2 + w1 * b.2 + w2 * c.2;
                                let s = &mut out[(y - top) * SHADOW + x];
                                *s = s.min(d);
                            }
                        }
                    }
                }
            });
        }
    });
    let m = Mat4::from_scale(Vec3::new(k.x * SHADOW as f32, k.y * SHADOW as f32, -1.0)) * Mat4::from_translation(Vec3::new(-lo.x, -lo.y, -hi.z)) * inv.mat();
    Some(Shadow { m, side: SHADOW, depth })
}

impl Shadow {
    /// Share of light that arrives, from a 3×3 neighborhood.
    fn lit(&self, p: Vec3, n: Vec3, l: Vec3) -> f32 {
        let texel = 1.0 / (self.m.x_axis.truncate().length().max(self.m.y_axis.truncate().length()).max(1e-6));
        let bias = texel * (1.5 + 2.5 * (1.0 - n.dot(l).max(0.0)));
        let q = self.m.transform_point3(p + n * texel * 1.5);
        let (x, y) = (q.x.floor() as i32, q.y.floor() as i32);
        let mut sum = 0.0;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (sx, sy) = (x + dx, y + dy);
                let hidden = sx >= 0 && sy >= 0 && (sx as usize) < self.side && (sy as usize) < self.side && self.depth[sy as usize * self.side + sx as usize] + bias < q.z;
                sum += if hidden { 0.0 } else { 1.0 };
            }
        }
        sum / 9.0
    }
}

pub fn render(doc: &Document, ctx: &Ctx, roots: &[NodeId], v: &View) -> RgbaImage {
    let ids = visible_parts(doc, roots);
    let objs: Vec<Object> = ids.iter().filter_map(|i| object(doc, ctx, &doc.nodes[i])).collect();
    draw(&objs, v)
}

fn draw(objs: &[Object], v: &View) -> RgbaImage {
    let (w, h) = (v.width.max(1), v.height.max(1));
    let vp = v.camera.view_proj(w, h);
    let eye = v.camera.at.p;
    let mut tris: Vec<Tri> = Vec::new();
    for (k, o) in objs.iter().enumerate() {
        let m = &o.shown.mesh;
        let inv = Vec3::ONE / o.scale.abs().max(Vec3::splat(1e-6));
        let corner = |i: u32| -> (Vec3, Option<Vec3>, Vec2) {
            let i = i as usize;
            let p = o.at.point(Vec3::from(m.positions[i]) * o.scale);
            let n = m.normals.get(i).map(|n| o.at.q * (Vec3::from(*n) * inv).normalize_or_zero());
            (p, n, m.uvs.get(i).map_or(Vec2::ZERO, |u| Vec2::from(*u)))
        };
        for (f, t) in m.triangles.iter().enumerate() {
            let c = t.map(corner);
            let face = (c[1].0 - c[0].0).cross(c[2].0 - c[0].0);
            let back = face.dot(eye - c[0].0) < 0.0;
            if (back && !o.double && v.mode != Mode::Wire) || face.length_squared() < 1e-18 {
                continue;
            }
            let face = face.normalize();
            let (e1, e2, d1, d2) = (c[1].0 - c[0].0, c[2].0 - c[0].0, c[1].2 - c[0].2, c[2].2 - c[0].2);
            let det = d1.perp_dot(d2);
            let tangent = if det.abs() > 1e-12 { (e1 * d2.y - e2 * d1.y) / det } else { e1 };
            let corners = c.map(|(p, n, uv)| V { clip: vp * p.extend(1.0), world: p, normal: n.unwrap_or(face), uv });
            clip(corners, |v3| tris.push(Tri { v: v3, obj: k, face: f as u32, tangent, hand: if det < 0.0 { -1.0 } else { 1.0 }, back }));
        }
    }
    // Opaque first; the rest back to front.
    let clear = |t: &Tri| {
        let o = &objs[t.obj];
        o.alpha < 0.999 || (o.color_map.is_some() && !o.overlay)
    };
    let far = |t: &Tri| t.v.iter().map(|x| x.clip.w).sum::<f32>();
    tris.sort_by(|a, b| match (clear(a), clear(b)) {
        (false, false) => std::cmp::Ordering::Equal,
        (true, true) => far(b).total_cmp(&far(a)),
        (a, b) => a.cmp(&b),
    });
    let solid = tris.iter().position(&clear).unwrap_or(tris.len());
    let shadow = (v.light.shadows && v.mode == Mode::Shaded).then(|| shadow_map(objs, v.light.dir())).flatten();
    let shade = Shade { objs, v, shadow, eye };

    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(16);
    let rows = (h as usize).div_ceil(threads * 4).max(1);
    let mut color = vec![Vec4::ZERO; (w * h) as usize];
    let mut depth = vec![0f32; (w * h) as usize];
    let mut owner = vec![u32::MAX; (w * h) as usize];
    // Each triangle projected once and listed in the bands it touches, in
    // drawing order, instead of every band looking at every triangle.
    let proj: Vec<[(Vec2, f32); 3]> = tris
        .iter()
        .map(|t| {
            t.v.map(|v| {
                let iw = 1.0 / v.clip.w;
                (Vec2::new((v.clip.x * iw * 0.5 + 0.5) * w as f32, (0.5 - v.clip.y * iw * 0.5) * h as f32), iw)
            })
        })
        .collect();
    let nbands = (h as usize).div_ceil(rows);
    let mut bins: Vec<Vec<usize>> = vec![Vec::new(); nbands];
    for (k, p) in proj.iter().enumerate() {
        let lo = p[0].0.y.min(p[1].0.y).min(p[2].0.y);
        let hi = p[0].0.y.max(p[1].0.y).max(p[2].0.y);
        if !lo.is_finite() || !hi.is_finite() || hi < 0.0 || lo > h as f32 {
            continue;
        }
        let band = |y: f32| (y.max(0.0) as usize / rows).min(nbands - 1);
        for b in &mut bins[band(lo)..=band(hi)] {
            b.push(k);
        }
    }
    let bands: Vec<_> = color.chunks_mut(rows * w as usize).zip(depth.chunks_mut(rows * w as usize)).zip(owner.chunks_mut(rows * w as usize)).enumerate().collect();
    let queue = std::sync::Mutex::new(bands.into_iter());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let Some((i, ((c, d), o))) = queue.lock().unwrap_or_else(|e| e.into_inner()).next() else {
                    break;
                };
                let mut band = Band { y0: i * rows, w: w as usize, h: h as usize, color: c, depth: d, owner: o };
                for &k in &bins[i] {
                    band.triangle(&tris[k], &proj[k], &shade, k < solid);
                }
                if v.grid {
                    band.grid(v);
                }
            });
        }
    });

    let mut out = RgbaImage::new(w, h);
    let bg = Vec4::from(v.background);
    let back = lin([bg.x, bg.y, bg.z]) * bg.w;
    // Each pixel on its own: the conversion runs in parallel, same result.
    let per = (color.len().div_ceil(threads)).max(1);
    std::thread::scope(|s| {
        for (px, cs) in out.chunks_mut(per * 4).zip(color.chunks(per)) {
            s.spawn(move || {
                for (p, c) in px.as_chunks_mut::<4>().0.iter_mut().zip(cs) {
                    // Premultiplied over the background.
                    let a = c.w + bg.w * (1.0 - c.w);
                    let rgb = c.truncate() + back * (1.0 - c.w);
                    let s = |x: f32| (crate::build::to_srgb(if a > 1e-4 { x / a } else { 0.0 }) * 255.0).round() as u8;
                    p.copy_from_slice(&[s(rgb.x), s(rgb.y), s(rgb.z), (a * 255.0).round() as u8]);
                }
            });
        }
    });
    if !v.selected.is_empty() {
        outline(&mut out, &owner, objs, v.selected);
    }
    out
}

/// Cut a triangle at the near plane.
fn clip(c: [V; 3], mut out: impl FnMut([V; 3])) {
    let inside = |v: &V| v.clip.w > NEAR;
    let n = c.iter().filter(|v| inside(v)).count();
    if n == 0 {
        return;
    }
    if n == 3 {
        return out(c);
    }
    let mut poly: Vec<V> = Vec::with_capacity(4);
    for i in 0..3 {
        let (a, b) = (c[i], c[(i + 1) % 3]);
        if inside(&a) {
            poly.push(a);
        }
        if inside(&a) != inside(&b) {
            let t = (NEAR * 1.001 - a.clip.w) / (b.clip.w - a.clip.w);
            poly.push(V { clip: a.clip.lerp(b.clip, t), world: a.world.lerp(b.world, t), normal: a.normal.lerp(b.normal, t), uv: a.uv.lerp(b.uv, t) });
        }
    }
    for i in 1..poly.len().saturating_sub(1) {
        out([poly[0], poly[i], poly[i + 1]]);
    }
}

fn outline(img: &mut RgbaImage, owner: &[u32], objs: &[Object], selected: &BTreeSet<NodeId>) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let on: Vec<bool> = objs.iter().map(|o| selected.contains(&o.id)).collect();
    let is = |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h && on.get(owner[(y * w + x) as usize] as usize).copied().unwrap_or(false);
    for y in 0..h {
        for x in 0..w {
            let me = is(x, y);
            if [(-1, 0), (1, 0), (0, -1), (0, 1), (-2, 0), (2, 0), (0, -2), (0, 2)].iter().any(|(dx, dy)| is(x + dx, y + dy) != me) && !me {
                img.put_pixel(x as u32, y as u32, Rgba([0, 162, 255, 255]));
            }
        }
    }
}

struct Shade<'a> {
    objs: &'a [Object],
    v: &'a View<'a>,
    shadow: Option<Shadow>,
    eye: Vec3,
}

impl Shade<'_> {
    /// Premultiplied linear color.
    fn pixel(&self, t: &Tri, o: &Object, p: Vec3, mut n: Vec3, uv: Vec2) -> Vec4 {
        if t.back {
            n = -n;
        }
        n = n.normalize_or(Vec3::Y);
        match self.v.mode {
            Mode::Normals => return lin((n * 0.5 + 0.5).to_array()).extend(1.0),
            Mode::Uv => {
                if o.shown.mesh.uvs.is_empty() {
                    return Vec4::new(0.6, 0.02, 0.3, 1.0);
                }
                let dark = ((uv.x * 8.0).floor() as i64 + (uv.y * 8.0).floor() as i64) % 2 != 0;
                let c = Vec3::new(uv.x.rem_euclid(1.0), uv.y.rem_euclid(1.0), 0.35) * if dark { 0.45 } else { 1.0 };
                return (c * (0.4 + 0.6 * n.dot(self.v.light.dir()).max(0.0))).extend(1.0);
            }
            _ => {}
        }
        let (mut base, mut alpha) = (o.color, o.alpha);
        if let Some(m) = &o.color_map {
            let c = m.at(uv);
            let rgb = lin([c[0], c[1], c[2]]);
            if o.overlay {
                base = o.color.lerp(rgb, c[3]);
            } else {
                base = rgb;
                alpha *= c[3];
            }
        }
        if o.glow {
            return (base * 1.15 * alpha).extend(alpha);
        }
        let metal = o.metal_map.as_ref().map_or(o.metal, |m| m.at(uv)[0]);
        let rough = o.rough_map.as_ref().map_or(o.rough, |m| m.at(uv)[0]).clamp(0.05, 1.0);
        if let Some((m, y)) = &o.normal_map {
            let c = m.at(uv);
            let tn = Vec3::new(c[0] * 2.0 - 1.0, (c[1] * 2.0 - 1.0) * y, (c[2] * 2.0 - 1.0).max(0.05));
            let tg = (t.tangent - n * n.dot(t.tangent)).normalize_or(n.any_orthonormal_vector());
            // V grows down, so the bitangent points against it.
            let bt = n.cross(tg) * -t.hand;
            n = (tg * tn.x + bt * tn.y + n * tn.z).normalize_or(n);
        }
        let l = self.v.light.dir();
        let view = (self.eye - p).normalize_or(Vec3::Z);
        let half = (l + view).normalize_or(n);
        let (nl, nv, nh, vh) = (n.dot(l).max(0.0), n.dot(view).max(1e-3), n.dot(half).max(0.0), view.dot(half).max(0.0));
        let lit = match &self.shadow {
            Some(s) if nl > 0.0 => s.lit(p, n, l),
            _ => 1.0,
        };
        let f0 = Vec3::splat(0.04).lerp(base, metal);
        let a2 = (rough * rough).powi(2);
        let d = a2 / (std::f32::consts::PI * (nh * nh * (a2 - 1.0) + 1.0).powi(2)).max(1e-6);
        let k = (rough + 1.0).powi(2) / 8.0;
        let g = 1.0 / ((nl * (1.0 - k) + k) * (nv * (1.0 - k) + k)) / 4.0;
        let fr = f0 + (Vec3::ONE - f0) * (1.0 - vh).powi(5);
        let diffuse = base * (1.0 - metal);
        let sun = (diffuse * 0.85 + fr * (d * g).min(8.0)) * nl * lit * self.v.light.power;
        // Sky above, warm ground below; a soft reflection of both.
        let sky = |y: f32| Vec3::new(0.46, 0.44, 0.42).lerp(Vec3::new(0.92, 0.97, 1.05), y * 0.5 + 0.5);
        let r = (n * 2.0 * n.dot(view) - view).normalize_or(n);
        let fa = f0 + (Vec3::ONE.max(f0) - f0) * (1.0 - nv).powi(5) * (1.0 - rough);
        let amb = (diffuse * sky(n.y) + fa * sky(r.y) * (1.0 - rough * 0.5)) * self.v.light.ambient * 1.25;
        ((sun + amb) * alpha).extend(alpha)
    }
}

struct Band<'a> {
    y0: usize,
    w: usize,
    h: usize,
    color: &'a mut [Vec4],
    /// 1/w of what is drawn: bigger is nearer.
    depth: &'a mut [f32],
    owner: &'a mut [u32],
}

impl Band<'_> {
    fn triangle(&mut self, t: &Tri, px: &[(Vec2, f32); 3], s: &Shade, solid: bool) {
        let rows = self.color.len() / self.w;
        let (a, b, c) = (px[0].0, px[1].0, px[2].0);
        let lo = a.min(b).min(c);
        let hi = a.max(b).max(c);
        if hi.y < self.y0 as f32 || lo.y > (self.y0 + rows) as f32 || hi.x < 0.0 || lo.x > self.w as f32 {
            return;
        }
        let area = (b - a).perp_dot(c - a);
        if area.abs() < 1e-7 || !area.is_finite() {
            return;
        }
        let o = &s.objs[t.obj];
        let marked = s.v.marked.get(&o.id).is_some_and(|f| f.binary_search(&(t.face as usize)).is_ok());
        let wire = s.v.mode == Mode::Wire;
        let (x0, x1) = (lo.x.floor().max(0.0) as usize, (hi.x.ceil().max(0.0) as usize).min(self.w));
        let (y0, y1) = ((lo.y.floor().max(0.0) as usize).max(self.y0), (hi.y.ceil().max(0.0) as usize).min(self.y0 + rows));
        // Distance in pixels to an edge, for the wireframe.
        let edge = [(c - b).length(), (a - c).length(), (b - a).length()].map(|l| area.abs() / l.max(1e-6));
        for y in y0..y1 {
            for x in x0..x1 {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let w0 = (b - p).perp_dot(c - p) / area;
                let w1 = (c - p).perp_dot(a - p) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let iw = w0 * px[0].1 + w1 * px[1].1 + w2 * px[2].1;
                let i = (y - self.y0) * self.w + x;
                if iw <= self.depth[i] {
                    continue;
                }
                if wire {
                    if (w0 * edge[0]).min(w1 * edge[1]).min(w2 * edge[2]) < 0.9 {
                        let col = if marked { Vec4::new(1.0, 0.05, 0.05, 1.0) } else { Vec4::new(0.55, 0.65, 0.75, 1.0) };
                        self.color[i] = col * if t.back { 0.35 } else { 1.0 };
                        self.owner[i] = t.obj as u32;
                        if !t.back {
                            self.depth[i] = iw * 0.999;
                        }
                    }
                    continue;
                }
                let k = [w0 * px[0].1 / iw, w1 * px[1].1 / iw, w2 * px[2].1 / iw];
                let mix3 = |f: fn(&V) -> Vec3| f(&t.v[0]) * k[0] + f(&t.v[1]) * k[1] + f(&t.v[2]) * k[2];
                let uv = t.v[0].uv * k[0] + t.v[1].uv * k[1] + t.v[2].uv * k[2];
                let mut col = s.pixel(t, o, mix3(|v| v.world), mix3(|v| v.normal), uv);
                if marked {
                    col = Vec4::new(0.9, 0.04, 0.04, 1.0) * 0.75 + col * 0.25;
                }
                if col.w <= 0.004 {
                    continue;
                }
                if solid || marked {
                    self.color[i] = col;
                    self.depth[i] = iw;
                } else {
                    self.color[i] = col + self.color[i] * (1.0 - col.w);
                    if col.w > 0.95 {
                        self.depth[i] = iw;
                    }
                }
                self.owner[i] = t.obj as u32;
            }
        }
    }

    /// Floor grid at Y = 0: a line per stud near the camera, one every four
    /// farther, and the X and Z axes.
    fn grid(&mut self, v: &View) {
        let rows = self.color.len() / self.w;
        let (w, h) = (self.w as f32, self.h as f32);
        let eye = v.camera.at.p;
        if eye.y.abs() < 1e-3 {
            return;
        }
        // Directions per pixel, with one unit of depth: they change linearly.
        let q = v.camera.at.q;
        let t = (v.camera.fov.to_radians() / 2.0).tan() * 2.0 / h;
        let (dx, dy) = (q * Vec3::X * t, q * Vec3::Y * -t);
        let first = q * Vec3::NEG_Z + dx * (0.5 - w / 2.0) + dy * (0.5 - h / 2.0);
        for y in 0..rows {
            let row = first + dy * (self.y0 + y) as f32;
            for x in 0..self.w {
                let d = row + dx * x as f32;
                let z = -eye.y / d.y;
                if !z.is_finite() || z <= NEAR {
                    continue;
                }
                let p = eye + d * z;
                let i = y * self.w + x;
                if 1.0 / z <= self.depth[i] * 1.0002 {
                    continue;
                }
                // Floor covered by one pixel along each axis.
                let step_of = |e: Vec3| (e - d * (e.y / d.y)) * z;
                let (ex, ey) = (step_of(dx), step_of(dy));
                let (px, pz) = (ex.x.hypot(ey.x).max(1e-6), ex.z.hypot(ey.z).max(1e-6));
                let one = |c: f32, width: f32, step: f32| {
                    let f = (c / step - (c / step).round()).abs() * step;
                    (1.0 - f / (width * 0.8)).clamp(0.0, 1.0) * (1.0 - (width / step) * 2.0).clamp(0.0, 1.0)
                };
                let lines = |step: f32| one(p.x, px, step).max(one(p.z, pz, step));
                let minor = lines(1.0) * 0.16;
                let major = lines(4.0) * 0.3;
                let wide = lines(32.0) * 0.35;
                let mut c = Vec3::splat(0.35);
                let mut a = minor.max(major).max(wide) * (1.0 - z / 600.0).clamp(0.0, 1.0);
                let axis = |c: f32, width: f32| (1.0 - c.abs() / (width * 1.3)).clamp(0.0, 1.0);
                if axis(p.z, pz) > 0.0 {
                    c = Vec3::new(0.75, 0.09, 0.12);
                    a = a.max(axis(p.z, pz) * 0.8);
                }
                if axis(p.x, px) > 0.0 {
                    c = Vec3::new(0.06, 0.3, 0.85);
                    a = a.max(axis(p.x, px) * 0.8);
                }
                let col = (c * a).extend(a);
                self.color[i] = col + self.color[i] * (1.0 - a);
            }
        }
    }
}

// ---- picking --------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Hit {
    pub id: NodeId,
    pub face: usize,
    pub at: Vec3,
    pub normal: Vec3,
    pub distance: f32,
}

/// Nearest part a ray crosses.
pub fn pick(doc: &Document, ctx: &Ctx, roots: &[NodeId], from: Vec3, dir: Vec3) -> Option<Hit> {
    let mut best: Option<Hit> = None;
    for id in visible_parts(doc, roots) {
        let n = &doc.nodes[&id];
        let Ok(s) = ctx.meshes.shown(ctx.project, n, profile(doc, &id)) else {
            continue;
        };
        let (x, mut k) = (world(doc, &id), scale_of(n, &s.mesh));
        let mut mesh = std::borrow::Cow::Borrowed(&s.mesh);
        if let Some(m) = crate::skin::deform(doc, &id, &s.mesh, k) {
            (mesh, k) = (std::borrow::Cow::Owned(m), Vec3::ONE);
        }
        let inv = x.inv();
        let (o, d) = (inv.point(from) / k, (inv.q * dir) / k);
        let Some((lo, hi)) = mesh.bounds() else {
            continue;
        };
        let (t0, t1) = ((Vec3::from(lo) - 1e-4 - o) / d, (Vec3::from(hi) + 1e-4 - o) / d);
        if t0.min(t1).max_element() > t0.max(t1).min_element() || t0.max(t1).min_element() < 0.0 {
            continue;
        }
        for (f, t) in mesh.triangles.iter().enumerate() {
            let [a, b, c] = t.map(|i| mesh.pos(i));
            let (e1, e2) = (b - a, c - a);
            let p = d.cross(e2);
            let det = e1.dot(p);
            if det.abs() < 1e-12 {
                continue;
            }
            let q = o - a;
            let u = q.dot(p) / det;
            let r = q.cross(e1);
            let v = d.dot(r) / det;
            let t = e2.dot(r) / det;
            if u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t > 1e-4 && best.as_ref().is_none_or(|b| t < b.distance) {
                let normal = (x.q * (mesh.face_normal(mesh.triangles[f]) / k)).normalize_or(Vec3::Y);
                best = Some(Hit { id: id.clone(), face: f, at: from + dir * t, normal: if normal.dot(dir) > 0.0 { -normal } else { normal }, distance: t });
            }
        }
    }
    best
}

// ---- cameras --------------------------------------------------------------

/// Camera that shows a box from a direction, with a margin.
pub fn frame(lo: Vec3, hi: Vec3, q: Quat, fov: f32, aspect: f32, margin: f32) -> Camera {
    let c = (lo + hi) / 2.0;
    let (ty, tx) = {
        let t = (fov.to_radians() / 2.0).tan() * (1.0 - margin * 2.0).max(0.1);
        (t, t * aspect)
    };
    // Back off until every corner is inside both half-angles.
    let mut dist: f32 = 0.1;
    for k in 0..8 {
        let p = Vec3::new(if k & 1 > 0 { lo.x } else { hi.x }, if k & 2 > 0 { lo.y } else { hi.y }, if k & 4 > 0 { lo.z } else { hi.z }) - c;
        let v = q.conjugate() * p;
        dist = dist.max(v.z + v.x.abs() / tx).max(v.z + v.y.abs() / ty);
    }
    Camera { at: Xf::new(c + q * Vec3::Z * dist, q), fov }
}

/// Default three-quarter direction.
pub fn three_quarter() -> Quat {
    Xf::look(Vec3::new(1.0, 0.75, 1.4), Vec3::ZERO).q
}

pub fn light_of(r: &Node) -> Light {
    Light { yaw: num(r, "LightYaw") as f32, pitch: num(r, "LightPitch") as f32, power: num(r, "Light") as f32, ambient: num(r, "Ambient") as f32, shadows: flag(r, "Shadows") }
}

/// Roots a Render node shows.
pub fn shown_by(doc: &Document, r: &Node) -> Vec<NodeId> {
    match target(doc, r, "Target") {
        Some(t) => vec![t],
        None => doc.roots.iter().filter(|i| doc.nodes[*i].class != "Render").cloned().collect(),
    }
}

pub fn camera_of(doc: &Document, r: &Node) -> Camera {
    let x = Xf::from(cframe(r, "CFrame"));
    let fov = num(r, "Fov") as f32;
    if !flag(r, "Fit") {
        return Camera { at: x, fov };
    }
    let ids = visible_parts(doc, &shown_by(doc, r));
    let (lo, hi) = crate::scene::bounds(doc, &ids, Xf::ID).unwrap_or((Vec3::splat(-1.0), Vec3::ONE));
    frame(lo, hi, x.q, fov, (num(r, "Width") / num(r, "Height")) as f32, num(r, "Margin") as f32)
}

/// Picture of a Render node, with edges smoothed by supersampling.
pub fn picture(doc: &Document, ctx: &Ctx, r: &Node) -> Result<RgbaImage, String> {
    if r.class != "Render" {
        return Err("no es una cámara".into());
    }
    let roots = shown_by(doc, r);
    if visible_parts(doc, &roots).is_empty() {
        return Err(format!("{}: no hay nada que mostrar", r.name));
    }
    let (w, h) = (num(r, "Width").round() as u32, num(r, "Height").round() as u32);
    let b = color(r, "Background");
    let k = if w.max(h) <= 1024 { 3 } else { 2 };
    let big = render(
        doc,
        ctx,
        &roots,
        &View {
            camera: camera_of(doc, r),
            width: w * k,
            height: h * k,
            mode: Mode::Shaded,
            light: light_of(r),
            background: [b.r, b.g, b.b, 1.0 - num(r, "BackgroundTransparency") as f32],
            grid: false,
            selected: &BTreeSet::new(),
            marked: &BTreeMap::new(),
        },
    );
    Ok(shrink(&big, k))
}

/// Average blocks of `k` pixels with premultiplied alpha.
pub fn shrink(i: &RgbaImage, k: u32) -> RgbaImage {
    RgbaImage::from_fn(i.width() / k, i.height() / k, |x, y| {
        let mut s = [0f32; 4];
        for dy in 0..k {
            for dx in 0..k {
                let p = i.get_pixel(x * k + dx, y * k + dy).0;
                let a = p[3] as f32;
                (0..3).for_each(|c| s[c] += p[c] as f32 * a);
                s[3] += a;
            }
        }
        let c = |v: f32| {
            if s[3] > 0.0 {
                (v / s[3]).round() as u8
            } else {
                0
            }
        };
        Rgba([c(s[0]), c(s[1]), c(s[2]), (s[3] / (k * k) as f32).round() as u8])
    })
}

/// Quick picture of some nodes.
pub fn thumbnail(doc: &Document, ctx: &Ctx, roots: &[NodeId], side: u32) -> Option<RgbaImage> {
    let (lo, hi) = crate::scene::bounds(doc, &visible_parts(doc, roots), Xf::ID)?;
    let camera = frame(lo, hi, three_quarter(), 35.0, 1.0, 0.06);
    let big =
        render(doc, ctx, roots, &View { camera, width: side * 2, height: side * 2, mode: Mode::Shaded, light: Light::default(), background: [0.0; 4], grid: false, selected: &BTreeSet::new(), marked: &BTreeMap::new() });
    Some(shrink(&big, 2))
}

/// Size of a part in studs, for dimension labels.
pub fn size_label(n: &Node) -> String {
    let s = vec3(n, "Size");
    let f = |v: f32| format!("{:.2}", v).trim_end_matches('0').trim_end_matches('.').to_string();
    format!("{} × {} × {}", f(s.x), f(s.y), f(s.z))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::testing::*;
    use crate::scene::Meshes;
    use creativity_core::{Color3, Value};
    use creativity_graphics::render::Images;

    struct T(Images, Meshes);
    impl T {
        fn new() -> Self {
            T(Images::default(), Meshes::default())
        }
        fn ctx(&self) -> Ctx<'_> {
            Ctx { project: None, images: &self.0, meshes: &self.1 }
        }
    }

    fn front(d: &Document, t: &T, mode: Mode, marked: &BTreeMap<NodeId, Vec<usize>>, sel: &BTreeSet<NodeId>) -> RgbaImage {
        let camera = Camera { at: Xf::at(Vec3::new(0.0, 0.0, 10.0)), fov: 45.0 };
        render(d, &t.ctx(), &d.roots, &View { camera, width: 101, height: 101, mode, light: Light { shadows: true, ..Light::default() }, background: [0.0; 4], grid: false, selected: sel, marked })
    }

    #[test]
    fn nearer_parts_hide_farther_ones_and_glass_lets_them_through() {
        let t = T::new();
        let mut d = doc();
        let red = Value::Color3(Color3::rgb8(230, 20, 20));
        let blue = Value::Color3(Color3::rgb8(20, 20, 230));
        add(&mut d, None, at(size(Node::new("Part", "fondo"), 4.0, 4.0, 1.0), 0.0, 0.0, -2.0).prop("Color", red));
        let near = add(&mut d, None, at(size(Node::new("Part", "frente"), 2.0, 2.0, 1.0), 0.0, 0.0, 2.0).prop("Color", blue));
        let none = (BTreeMap::new(), BTreeSet::new());
        let i = front(&d, &t, Mode::Shaded, &none.0, &none.1);
        let c = i.get_pixel(50, 50).0;
        assert!(c[2] > c[0] * 2 && c[3] == 255, "{c:?}");
        assert_eq!(i.get_pixel(2, 2)[3], 0, "transparent background");
        let side = i.get_pixel(69, 50).0;
        assert!(side[0] > side[2], "{side:?}");
        d.set_property(&near, "Transparency", Some(Value::Number(0.6))).unwrap();
        let c = front(&d, &t, Mode::Shaded, &none.0, &none.1).get_pixel(50, 50).0;
        assert!(c[0] > 60 && c[2] > 60, "{c:?}");
        // Selection outline and marked faces.
        let sel = BTreeSet::from([near.clone()]);
        let marked = BTreeMap::from([(near.clone(), vec![0, 1])]);
        d.set_property(&near, "Transparency", None).unwrap();
        let i = front(&d, &t, Mode::Shaded, &marked, &sel);
        assert!(i.pixels().any(|p| p.0 == [0, 162, 255, 255]));
        let c = i.get_pixel(50, 50).0;
        assert!(c[0] > 180 && c[2] < 150, "{c:?}");
        assert!(front(&d, &t, Mode::Wire, &none.0, &none.1).get_pixel(42, 52)[3] == 0);
        let n = front(&d, &t, Mode::Normals, &none.0, &none.1).get_pixel(50, 50).0;
        assert!(n[2] > 250 && (120..136).contains(&n[0]), "faces the camera: {n:?}");
    }

    #[test]
    fn textures_are_upright_and_normal_maps_follow_their_orientation() {
        let t = T::new();
        // Red on top, green below; U grows to the right on the front face.
        t.0.insert(
            "c.png",
            RgbaImage::from_fn(8, 8, |x, y| {
                if x < 4 {
                    Rgba([0, 0, 255, 255])
                } else if y < 4 {
                    Rgba([255, 0, 0, 255])
                } else {
                    Rgba([0, 255, 0, 255])
                }
            }),
        );
        t.1.insert("m", crate::shape::primitive("Block"));
        let mut d = doc();
        let a = add(&mut d, None, size(Node::new("MeshPart", "A"), 4.0, 4.0, 4.0).prop("Mesh", Value::String("m".into())));
        let s = add(&mut d, Some(&a), Node::new("SurfaceAppearance", "S").prop("ColorFile", Value::String("c.png".into())).prop("AlphaMode", Value::enum_item("AlphaMode", "Transparency")));
        let none = (BTreeMap::new(), BTreeSet::new());
        let i = front(&d, &t, Mode::Shaded, &none.0, &none.1);
        let (tr, br, tl) = (i.get_pixel(60, 40).0, i.get_pixel(60, 60).0, i.get_pixel(40, 40).0);
        assert!(tr[0] > 80 && tr[1] < 60 && br[1] > 80 && br[0] < 60 && tl[2] > 80, "{tr:?} {br:?} {tl:?}");
        // Normals leaning up (+Y in OpenGL) catch more of a light from above.
        t.0.insert("n.png", RgbaImage::from_pixel(4, 4, Rgba([128, 210, 210, 255])));
        d.set_property(&s, "ColorFile", None).unwrap();
        d.set_property(&s, "NormalFile", Some(Value::String("n.png".into()))).unwrap();
        let up = front(&d, &t, Mode::Shaded, &none.0, &none.1).get_pixel(50, 50)[0];
        d.set_property(&s, "NormalY", Some(Value::enum_item("ScnNormal", "DirectX"))).unwrap();
        let down = front(&d, &t, Mode::Shaded, &none.0, &none.1).get_pixel(50, 50)[0];
        assert!(up > down + 15, "{up} {down}");
    }

    #[test]
    fn shadows_frames_and_picking() {
        let t = T::new();
        let mut d = doc();
        add(&mut d, None, at(size(Node::new("Part", "suelo"), 20.0, 1.0, 20.0), 0.0, -0.5, 0.0));
        let b = add(&mut d, None, at(size(Node::new("Part", "caja"), 2.0, 2.0, 2.0), 0.0, 4.0, 0.0));
        let camera = Camera { at: Xf::look(Vec3::new(0.0, 12.0, 14.0), Vec3::ZERO), fov: 45.0 };
        let shot = |shadows| {
            let v = View {
                camera,
                width: 120,
                height: 120,
                mode: Mode::Shaded,
                light: Light { yaw: 0.0, pitch: 89.0, shadows, ..Light::default() },
                background: [0.0; 4],
                grid: false,
                selected: &BTreeSet::new(),
                marked: &BTreeMap::new(),
            };
            render(&d, &t.ctx(), &d.roots, &v)
        };
        let vp = camera.view_proj(120, 120);
        let px = |p: Vec3| {
            let c = vp * p.extend(1.0);
            (((c.x / c.w * 0.5 + 0.5) * 120.0) as u32, ((0.5 - c.y / c.w * 0.5) * 120.0) as u32)
        };
        let (x, y) = px(Vec3::new(0.0, 0.0, 0.6));
        let (with, without) = (shot(true), shot(false));
        assert!(with.get_pixel(x, y)[0] + 25 < without.get_pixel(x, y)[0], "{:?} {:?}", with.get_pixel(x, y), without.get_pixel(x, y));
        let (x2, y2) = px(Vec3::new(5.0, 0.0, 5.0));
        assert!(with.get_pixel(x2, y2)[0].abs_diff(without.get_pixel(x2, y2)[0]) < 3, "no acne");

        let (px1, py1) = px(Vec3::new(0.0, 4.0, 1.0));
        let (o, dir) = camera.ray(px1 as f32 + 0.5, py1 as f32 + 0.5, 120.0, 120.0);
        let h = pick(&d, &t.ctx(), &d.roots, o, dir).unwrap();
        assert!(h.id == b && h.normal.abs_diff_eq(Vec3::Z, 1e-3));

        let r =
            Node::new("Render", "Icono").prop("Target", Value::Ref(b.clone())).prop("Width", Value::Number(64.0)).prop("Height", Value::Number(32.0)).prop("CFrame", crate::ops::cf(Xf::new(Vec3::ZERO, three_quarter())));
        let i = picture(&d, &t.ctx(), &r).unwrap();
        assert_eq!((i.width(), i.height()), (64, 32));
        // Framed: nothing touches the border, and it fills the height.
        let rows: Vec<u32> = (0..32).filter(|y| (0..64).any(|x| i.get_pixel(x, *y)[3] > 0)).collect();
        assert!(*rows.first().unwrap() >= 1 && *rows.last().unwrap() <= 30 && rows.len() > 20, "{rows:?}");
        assert!(picture(&d, &t.ctx(), &Node::new("Part", "x")).is_err());
    }

    #[test]
    fn floor_axes_stay_thin_when_seen_at_a_low_angle() {
        let d = crate::scene::testing::doc();
        let t = T::new();
        let camera = Camera { at: Xf { p: Vec3::new(1.5, 2.0, 10.0), q: Quat::from_rotation_x(-0.1) }, fov: 60.0 };
        let img = render(&d, &t.ctx(), &[], &View { camera, width: 160, height: 120, mode: Mode::Shaded, light: Light::default(), background: [0.0; 4], grid: true, selected: &BTreeSet::new(), marked: &BTreeMap::new() });
        // The Z axis runs away from the camera: a line, not a wedge.
        let blue = |y: u32| (0..160).filter(|x| img.get_pixel(*x, y)[2] > 120 && img.get_pixel(*x, y)[0] < 120).count();
        assert!((55..120).any(|y| blue(y) > 0) && (55..120).all(|y| blue(y) <= 5), "{:?}", (55..120).map(blue).collect::<Vec<_>>());
    }
}
