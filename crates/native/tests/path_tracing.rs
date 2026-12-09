use creativity_core::{CFrame, Color3, ProjectId, Value, Vector3};
use creativity_document::{Document, Node};
use creativity_graphics::render::Images;
use creativity_native::render::*;
use creativity_scene::scene::{Ctx, Meshes};
use std::sync::atomic::AtomicBool;

fn cornell() -> (Scene, Camera) {
    let mut s = Scene::default();
    s.background = V3(0.0, 0.0, 0.0);
    let white = s.add_material(Material { base_color: V3(0.75, 0.75, 0.75), roughness: 0.9, ..Default::default() });
    let red = s.add_material(Material { base_color: V3(0.75, 0.1, 0.1), roughness: 0.9, ..Default::default() });
    let glow = s.add_material(Material { emission: V3(4.0, 4.0, 4.0), ..Default::default() });
    let q = |s: &mut Scene, p: [[f32; 3]; 4], m| s.add_mesh(&p, &[[0, 1, 2], [0, 2, 3]], m);
    q(&mut s, [[-1.0, 0.0, -1.0], [1.0, 0.0, -1.0], [1.0, 0.0, 1.0], [-1.0, 0.0, 1.0]], white);
    q(&mut s, [[-1.0, 2.0, -1.0], [1.0, 2.0, -1.0], [1.0, 2.0, 1.0], [-1.0, 2.0, 1.0]], white);
    q(&mut s, [[-1.0, 0.0, -1.0], [1.0, 0.0, -1.0], [1.0, 2.0, -1.0], [-1.0, 2.0, -1.0]], white);
    q(&mut s, [[-1.0, 0.0, -1.0], [-1.0, 2.0, -1.0], [-1.0, 2.0, 1.0], [-1.0, 0.0, 1.0]], red);
    q(&mut s, [[-0.3, 1.99, -0.3], [0.3, 1.99, -0.3], [0.3, 1.99, 0.3], [-0.3, 1.99, 0.3]], glow);
    s.lights.push(Light::Area { corner: V3(-0.3, 1.98, -0.3), edge_u: V3(0.0, 0.0, 0.6), edge_v: V3(0.6, 0.0, 0.0), color: V3(1.0, 1.0, 1.0), intensity: 4.0 });
    s.lights.push(Light::Sphere { pos: V3(0.5, 1.5, 0.5), radius: 0.2, color: V3(1.0, 0.9, 0.8), intensity: 0.5 });
    // Smooth, textured ball-ish quad with normals and UVs.
    let tex = s.add_texture(Texture::from_rgba8(2, 2, &[255, 255, 255, 255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 255], true).unwrap());
    let checker = s.add_material_with_maps(Material::default(), MaterialMaps { color: Some(tex), ..Default::default() });
    s.add_mesh_ref(MeshRef {
        positions: &[[-0.4, 0.3, 0.0], [0.4, 0.3, 0.0], [0.4, 0.9, 0.0], [-0.4, 0.9, 0.0]],
        normals: &[[-0.3, 0.0, 1.0], [0.3, 0.0, 1.0], [0.3, 0.0, 1.0], [-0.3, 0.0, 1.0]],
        uvs: &[[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        triangles: &[[0, 1, 2], [0, 2, 3]],
        material: checker,
    });
    (s, Camera { pos: V3(0.0, 1.0, 3.2), target: V3(0.0, 1.0, 0.0), up: V3(0.0, 1.0, 0.0), fov_y_deg: 45.0 })
}

fn mse(a: &RenderImage, b: &RenderImage) -> f64 {
    a.rgba.iter().zip(&b.rgba).map(|(x, y)| ((x - y) as f64).powi(2)).sum::<f64>() / a.rgba.len() as f64
}

fn set(samples: u32, seed: u64, threads: usize) -> RenderSettings {
    RenderSettings { width: 40, height: 32, samples, seed, tile: 8, threads }
}

#[test]
fn more_samples_converge() {
    let (s, cam) = cornell();
    let no = AtomicBool::new(false);
    let o = TraceOptions { bounces: 3, ..Default::default() };
    let r = |n, seed| render_with(&s, &cam, &set(n, seed, 0), &o, &no, &|_, _| {}).unwrap();
    let reference = r(256, 99);
    let low = (mse(&r(2, 1), &reference) + mse(&r(2, 2), &reference)) / 2.0;
    let high = (mse(&r(32, 1), &reference) + mse(&r(32, 2), &reference)) / 2.0;
    assert!(high < low * 0.5, "low={low} high={high}");
    // Indirect light brightens the scene compared with direct only.
    let d = render_with(&s, &cam, &set(16, 1, 0), &TraceOptions { bounces: 0, ..Default::default() }, &no, &|_, _| {}).unwrap();
    let sum = |i: &RenderImage| i.rgba.iter().sum::<f32>();
    assert!(sum(&reference) > sum(&d));
}

#[test]
fn deterministic_across_threads_and_progressive() {
    let (s, cam) = cornell();
    let no = AtomicBool::new(false);
    let o = TraceOptions { bounces: 2, pass_samples: 2, ..Default::default() };
    let mut seen = Vec::new();
    let a = render_progressive(&s, &cam, &set(6, 5, 1), &o, &no, &|_, _| {}, &mut |img, n| { seen.push((n, img.clone())); true }).unwrap();
    let b = render_progressive(&s, &cam, &set(6, 5, 4), &o, &no, &|_, _| {}, &mut |_, _| true).unwrap();
    assert_eq!(a, b);
    assert_eq!(seen.iter().map(|(n, _)| *n).collect::<Vec<_>>(), vec![2, 4]);
    // Early stop returns the intermediate image.
    let c = render_progressive(&s, &cam, &set(6, 5, 3), &o, &no, &|_, _| {}, &mut |_, _| false).unwrap();
    assert_eq!(c, seen[0].1);
    let w1 = render_with(&s, &cam, &set(4, 3, 1), &o, &no, &|_, _| {}).unwrap();
    let w8 = render_with(&s, &cam, &set(4, 3, 8), &o, &no, &|_, _| {}).unwrap();
    assert_eq!(w1, w8);
}

#[test]
fn denoiser_reduces_noise() {
    let (s, cam) = cornell();
    let no = AtomicBool::new(false);
    let o = TraceOptions { bounces: 2, ..Default::default() };
    let reference = render_with(&s, &cam, &set(256, 7, 0), &o, &no, &|_, _| {}).unwrap();
    let noisy = render_with(&s, &cam, &set(4, 1, 0), &o, &no, &|_, _| {}).unwrap();
    let clean = render_with(&s, &cam, &set(4, 1, 0), &TraceOptions { denoise: true, ..o }, &no, &|_, _| {}).unwrap();
    assert!(mse(&clean, &reference) < mse(&noisy, &reference));
}

#[test]
fn texture_bilinear() {
    let t = Texture::from_rgba8(2, 1, &[0, 0, 0, 255, 255, 255, 255, 255], false).unwrap();
    let mid = t.sample([0.5, 0.5]);
    assert!((mid[0] - 0.5).abs() < 1e-5);
    assert_eq!(t.sample([0.25, 0.5])[0], 0.0);
}

fn part(class: &str, name: &str, shape: &str, pos: [f32; 3], size: [f32; 3], rgb: (u8, u8, u8), material: &str) -> Node {
    let mut n = Node::new(class, name)
        .prop("CFrame", Value::CFrame(CFrame { x: pos[0], y: pos[1], z: pos[2], qx: 0.0, qy: 0.0, qz: 0.0, qw: 1.0 }))
        .prop("Size", Value::Vector3(Vector3::new(size[0], size[1], size[2])))
        .prop("Color", Value::Color3(Color3::rgb8(rgb.0, rgb.1, rgb.2)))
        .prop("Material", Value::enum_item("Material", material));
    if !shape.is_empty() { n = n.prop("Shape", Value::enum_item("PartType", shape)); }
    n
}

#[test]
fn creativity_scene_renders() {
    let mut d = Document::new_scene(ProjectId::new(), "Escena");
    let parts = [
        part("Part", "suelo", "Block", [0.0, -0.5, 0.0], [20.0, 1.0, 20.0], (120, 120, 120), "Plastic"),
        part("Part", "bola", "Ball", [-2.0, 1.0, 0.0], [2.0, 2.0, 2.0], (230, 30, 30), "SmoothPlastic"),
        part("Part", "cilindro", "Cylinder", [2.0, 1.0, 0.0], [2.0, 2.0, 2.0], (30, 30, 230), "Metal"),
        part("Part", "cuña", "Wedge", [0.0, 1.0, -2.0], [2.0, 2.0, 2.0], (30, 200, 30), "Neon"),
    ];
    for p in parts { d.insert(p, None, None).unwrap(); }
    let (images, meshes) = (Images::default(), Meshes::default());
    let ctx = Ctx { project: None, images: &images, meshes: &meshes };
    let cs = scene_from_creativity(&d, &ctx, &[]);
    assert_eq!(cs.parts, 4);
    assert!(!cs.camera_from_document);
    assert!(cs.scene.triangle_count() > 100);
    let no = AtomicBool::new(false);
    let img = render_with(&cs.scene, &cs.camera, &set(4, 1, 0), &TraceOptions::default(), &no, &|_, _| {}).unwrap();
    let bg = cs.scene.background;
    let differs = img.rgba.chunks(4).filter(|p| (p[0] - bg.0).abs() + (p[1] - bg.1).abs() + (p[2] - bg.2).abs() > 0.05).count();
    assert!(differs > img.rgba.len() / 4 / 4, "only {differs} pixels show geometry");
    // Red ball shows up as reddish pixels.
    assert!(img.rgba.chunks(4).any(|p| p[0] > 2.0 * p[2] && p[0] > 0.1));
}
