use creativity_native::render::*;
use std::sync::atomic::AtomicBool;

fn quad(s: &mut Scene, p: [[f32; 3]; 4], m: u32) { s.add_mesh(&p, &[[0, 1, 2], [0, 2, 3]], m); }

fn cube(s: &mut Scene, c: [f32; 3], h: f32, m: u32) {
    let mut p = Vec::new();
    for i in 0..8 { p.push([c[0] + if i & 1 > 0 { h } else { -h }, c[1] + if i & 2 > 0 { h } else { -h }, c[2] + if i & 4 > 0 { h } else { -h }]); }
    let t = [[0, 2, 3], [0, 3, 1], [4, 5, 7], [4, 7, 6], [0, 1, 5], [0, 5, 4], [2, 6, 7], [2, 7, 3], [0, 4, 6], [0, 6, 2], [1, 3, 7], [1, 7, 5]];
    s.add_mesh(&p, &t, m);
}

fn sphere(s: &mut Scene, r: f32, m: u32) {
    let (nu, nv) = (48u32, 24u32);
    let mut p = Vec::new();
    for j in 0..=nv {
        let th = std::f32::consts::PI * j as f32 / nv as f32;
        for i in 0..=nu {
            let ph = 2.0 * std::f32::consts::PI * i as f32 / nu as f32;
            p.push([r * th.sin() * ph.cos(), r * th.cos(), r * th.sin() * ph.sin()]);
        }
    }
    let mut t = Vec::new();
    for j in 0..nv { for i in 0..nu {
        let a = j * (nu + 1) + i; let b = a + nu + 1;
        t.push([a, a + 1, b]); t.push([a + 1, b + 1, b]);
    } }
    s.add_mesh(&p, &t, m);
}

fn set(w: u32, samples: u32, threads: usize) -> RenderSettings { RenderSettings { width: w, height: w, samples, seed: 7, tile: 8, threads } }

fn px(img: &RenderImage, x: u32, y: u32) -> V3 { let i = ((y * img.width + x) * 4) as usize; V3(img.rgba[i], img.rgba[i + 1], img.rgba[i + 2]) }

fn go(s: &Scene, c: &Camera, st: &RenderSettings) -> RenderImage { render(s, c, st, &AtomicBool::new(false), &|_, _| {}).unwrap() }

fn panel(tr: f32) -> (Scene, Camera) {
    let mut s = Scene::default();
    s.background = V3(1.0, 0.0, 0.0);
    let m = s.add_material_with_surface(Material { base_color: V3(0.2, 0.8, 0.2), ..Default::default() }, SurfaceProps { transparency: tr, ..Default::default() });
    quad(&mut s, [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0]], m);
    s.lights.push(Light::Directional { dir: V3(0.0, 0.0, -1.0), color: V3(1.0, 1.0, 1.0), intensity: 2.0 });
    (s, Camera { pos: V3(0.0, 0.0, 4.0), target: V3(0.0, 0.0, 0.0), up: V3(0.0, 1.0, 0.0), fov_y_deg: 30.0 })
}

#[test]
fn transparent_part_shows_background() {
    let st = set(16, 16, 0);
    let c = |tr| { let (s, cam) = panel(tr); px(&go(&s, &cam, &st), 8, 8) };
    let (opaque, half, clear) = (c(0.0), c(0.5), c(1.0));
    assert!(opaque.1 > opaque.0 + 0.2, "{opaque:?}");
    assert!((clear.0 - 1.0).abs() < 1e-3 && clear.1 < 1e-3, "{clear:?}");
    assert!(half.0 > 0.3 && half.0 < 0.7 && half.1 > 0.05, "{half:?}");
}

fn shadow_scene(cast: bool) -> (Scene, Camera) {
    let mut s = Scene::default();
    let floor = s.add_material(Material { base_color: V3(0.8, 0.8, 0.8), roughness: 0.9, ..Default::default() });
    let boxm = s.add_material_with_surface(Material::default(), SurfaceProps { cast_shadow: cast, ..Default::default() });
    quad(&mut s, [[-6.0, 0.0, -6.0], [-6.0, 0.0, 6.0], [6.0, 0.0, 6.0], [6.0, 0.0, -6.0]], floor);
    cube(&mut s, [0.0, 2.0, 0.0], 0.5, boxm);
    s.lights.push(Light::Directional { dir: V3(1.0, -1.0, 0.0).norm(), color: V3(1.0, 1.0, 1.0), intensity: 2.0 });
    (s, Camera { pos: V3(0.0, 10.0, 0.0), target: V3(0.0, 0.0, 0.0), up: V3(0.0, 0.0, -1.0), fov_y_deg: 60.0 })
}

#[test]
fn cast_shadow_false_has_no_shadow() {
    let st = set(64, 1, 0);
    let (a, ca) = shadow_scene(true);
    let (b, cb) = shadow_scene(false);
    let (ia, ib) = (go(&a, &ca, &st), go(&b, &cb, &st));
    // World (2, 0, 0) projects to about pixel (43, 32); (20, 32) is open floor.
    let (sa, sb, open) = (px(&ia, 43, 32), px(&ib, 43, 32), px(&ib, 20, 32));
    assert!(sa.0 < 0.1, "shadow expected: {sa:?}");
    assert!((sb.0 - open.0).abs() < 0.01 && sb.0 > 0.2, "no shadow expected: {sb:?} vs {open:?}");
}

fn lens(glass: Option<bool>) -> (Scene, Camera) {
    let mut s = Scene::default();
    let red = s.add_material(Material { base_color: V3::default(), emission: V3(1.0, 0.0, 0.0), ..Default::default() });
    let blue = s.add_material(Material { base_color: V3::default(), emission: V3(0.0, 0.0, 1.0), ..Default::default() });
    quad(&mut s, [[-8.0, -8.0, -3.0], [0.0, -8.0, -3.0], [0.0, 8.0, -3.0], [-8.0, 8.0, -3.0]], red);
    quad(&mut s, [[0.0, -8.0, -3.0], [8.0, -8.0, -3.0], [8.0, 8.0, -3.0], [0.0, 8.0, -3.0]], blue);
    if let Some(g) = glass {
        let sp = if g { SurfaceProps { transparency: 1.0, glass: true, ..Default::default() } } else { SurfaceProps::default() };
        let m = s.add_material_with_surface(Material { base_color: V3(1.0, 1.0, 1.0), roughness: 0.5, ..Default::default() }, sp);
        sphere(&mut s, 1.0, m);
    }
    s.ambient = V3(0.2, 0.2, 0.2);
    (s, Camera { pos: V3(0.0, 0.0, 6.0), target: V3(0.0, 0.0, 0.0), up: V3(0.0, 1.0, 0.0), fov_y_deg: 30.0 })
}

fn mean(i: &RenderImage) -> f32 { i.rgba.iter().sum::<f32>() / i.rgba.len() as f32 }

#[test]
fn glass_sphere_inverts_and_conserves_energy() {
    let st = set(48, 16, 0);
    let render_of = |g| { let (s, c) = lens(g); go(&s, &c, &st) };
    let (none, opaque, glass) = (render_of(None), render_of(Some(false)), render_of(Some(true)));
    // Sphere spans about +-0.5*48/ (6*tan15)/... ~ pixels 15..33; sample inside left of center.
    let l = px(&glass, 20, 24);
    let r = px(&glass, 28, 24);
    assert!(l.2 > l.0, "left of the glass ball should show blue (inverted): {l:?}");
    assert!(r.0 > r.2, "right of the glass ball should show red (inverted): {r:?}");
    assert!(px(&none, 20, 24).0 > 0.9);
    let diff: f32 = glass.rgba.iter().zip(&opaque.rgba).map(|(a, b)| (a - b).abs()).sum();
    assert!(diff > 10.0);
    let (mn, mg) = (mean(&none), mean(&glass));
    assert!(mg <= mn * 1.05 && mg >= mn * 0.7, "energy: glass {mg} vs none {mn}");
}

#[test]
fn deterministic_with_transparency_and_glass() {
    let (s, c) = lens(Some(true));
    let o = TraceOptions::default();
    let no = AtomicBool::new(false);
    let a = render_with(&s, &c, &set(24, 4, 1), &o, &no, &|_, _| {}).unwrap();
    let b = render_with(&s, &c, &set(24, 4, 3), &o, &no, &|_, _| {}).unwrap();
    assert_eq!(a.rgba, b.rgba);
}

#[test]
fn reflectance_and_visible_area_light() {
    // Mirror floor reflects an emissive panel; area light facing the camera is visible.
    let mut s = Scene::default();
    let m = s.add_material_with_surface(Material { base_color: V3(0.0, 0.0, 0.0), ..Default::default() }, SurfaceProps { reflectance: 1.0, ..Default::default() });
    quad(&mut s, [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0]], m);
    s.lights.push(Light::Area { corner: V3(-5.0, -5.0, 5.0), edge_u: V3(0.0, 10.0, 0.0), edge_v: V3(10.0, 0.0, 0.0), color: V3(0.0, 1.0, 0.0), intensity: 1.0 });
    let cam = Camera { pos: V3(0.0, 0.0, 3.0), target: V3(0.0, 0.0, 0.0), up: V3(0.0, 1.0, 0.0), fov_y_deg: 30.0 };
    let img = go(&s, &cam, &set(16, 1, 0));
    // The camera sits in front of the light (z = 3 < 5): the mirror shows the light's emitting side.
    assert!(px(&img, 8, 8).1 > 0.9, "{:?}", px(&img, 8, 8));
}
