use creativity_native::render::*;
use creativity_native::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[test]
fn abi_version_matches() {
    assert_eq!(abi_version(), ffi::CR_ABI_VERSION);
}

#[test]
fn asm_and_scalar_lerp_agree() {
    #[cfg(all(target_arch = "x86_64", not(target_env = "msvc")))]
    assert_eq!(Impl::best(), Impl::Sse, "asm path not selected");
    for n in [0usize, 1, 3, 4, 7, 1023, 4099] {
        let a: Vec<f32> = (0..n).map(|i| (i as f32 * 0.37).sin() * 3.0).collect();
        let b: Vec<f32> = (0..n).map(|i| (i as f32 * 1.13).cos() * 7.0).collect();
        let mut s = a.clone();
        lerp(&mut s, &b, 0.3141, Impl::Scalar).unwrap();
        let mut auto = a.clone();
        lerp(&mut auto, &b, 0.3141, Impl::Auto).unwrap();
        assert_eq!(s, auto);
        if Impl::best() == Impl::Sse {
            let mut v = a.clone();
            lerp(&mut v, &b, 0.3141, Impl::Sse).unwrap();
            let bits = |x: &[f32]| x.iter().map(|f| f.to_bits()).collect::<Vec<_>>();
            assert_eq!(bits(&s), bits(&v), "n={n}");
        }
    }
    assert!(lerp(&mut [0.0; 2], &[0.0; 3], 0.5, Impl::Scalar).is_err());
}

#[test]
fn srgb_roundtrip_and_image_ops() {
    let mut v: Vec<f32> = (0..=255).map(|i| i as f32 / 255.0).collect();
    let orig = v.clone();
    srgb_to_linear(&mut v);
    linear_to_srgb(&mut v);
    for (a, b) in v.iter().zip(&orig) {
        assert!((a - b).abs() < 1e-4);
    }
    let mut img = Image::new(8, 8).unwrap();
    img.pixels_mut()[(4 * 8 + 4) * 4] = 9.0;
    img.box_blur(1).unwrap();
    let sum: f32 = img.pixels().iter().step_by(4).sum();
    assert!((sum - 9.0).abs() < 1e-4);
    let mut src = Image::new(8, 8).unwrap();
    src.pixels_mut().chunks_mut(4).for_each(|p| p.copy_from_slice(&[1.0, 0.0, 0.0, 1.0]));
    img.blend_over(&src).unwrap();
    assert_eq!(&img.pixels()[..4], &[1.0, 0.0, 0.0, 1.0]);
    assert!(Image::new(0, 4).is_err());
    let mut pts = [[1.0, 2.0, 3.0]];
    let mut m = [0.0f32; 16];
    m[0] = 1.0; m[5] = 1.0; m[10] = 1.0; m[15] = 1.0; m[12] = 10.0;
    transform_points(&m, &mut pts);
    assert_eq!(pts[0], [11.0, 2.0, 3.0]);
}

fn scene() -> (Scene, Camera) {
    let mut s = Scene::default();
    s.ambient = V3(0.03, 0.03, 0.04);
    s.background = V3(0.1, 0.12, 0.2);
    let floor = s.add_material(Material { base_color: V3(0.7, 0.7, 0.7), ..Default::default() });
    let gold = s.add_material(Material { base_color: V3(1.0, 0.76, 0.33), metallic: 1.0, roughness: 0.3, ..Default::default() });
    s.add_mesh(&[[-5.0, 0.0, -5.0], [5.0, 0.0, -5.0], [5.0, 0.0, 5.0], [-5.0, 0.0, 5.0]], &[[0, 2, 1], [0, 3, 2]], floor);
    // Cube.
    let p: Vec<[f32; 3]> = (0..8).map(|i| [if i & 1 == 0 { -0.5 } else { 0.5 }, if i & 2 == 0 { 0.0 } else { 1.0 }, if i & 4 == 0 { -0.5 } else { 0.5 }]).collect();
    let t = [[0, 1, 3], [0, 3, 2], [4, 6, 7], [4, 7, 5], [0, 4, 5], [0, 5, 1], [2, 3, 7], [2, 7, 6], [0, 2, 6], [0, 6, 4], [1, 5, 7], [1, 7, 3]];
    s.add_mesh(&p, &t, gold);
    s.lights.push(Light::Directional { dir: V3(-0.4, -1.0, -0.3), color: V3(1.0, 1.0, 1.0), intensity: 2.5 });
    s.lights.push(Light::Point { pos: V3(2.0, 2.0, 2.0), color: V3(1.0, 0.8, 0.6), intensity: 6.0 });
    (s, Camera { pos: V3(2.5, 2.0, 3.0), target: V3(0.0, 0.4, 0.0), up: V3(0.0, 1.0, 0.0), fov_y_deg: 45.0 })
}

#[test]
fn render_is_nonempty_and_deterministic() {
    let (s, cam) = scene();
    let no = AtomicBool::new(false);
    let calls = AtomicUsize::new(0);
    let set = RenderSettings { width: 96, height: 64, samples: 2, seed: 7, tile: 16, threads: 4 };
    let a = render(&s, &cam, &set, &no, &|_, _| { calls.fetch_add(1, Ordering::Relaxed); }).unwrap();
    assert_eq!(calls.load(Ordering::Relaxed), 6 * 4);
    let b = render(&s, &cam, &RenderSettings { threads: 1, ..set }, &no, &|_, _| {}).unwrap();
    assert_eq!(a, b);
    let px = a.to_srgb8();
    let first = &px[..4];
    assert!(px.chunks(4).any(|p| p != first), "image is uniform");
    let png = a.png_bytes().unwrap();
    assert_eq!(&png[1..4], b"PNG");
    let out = std::env::temp_dir().join("creativity_native_test.png");
    a.save_png(&out).unwrap();
}

#[test]
fn render_cancels() {
    let (s, cam) = scene();
    let cancel = AtomicBool::new(false);
    let set = RenderSettings { width: 128, height: 128, samples: 1, seed: 1, tile: 8, threads: 2 };
    let r = render(&s, &cam, &set, &cancel, &|done, _| { if done >= 2 { cancel.store(true, Ordering::Relaxed); } });
    assert_eq!(r, Err(RenderError::Cancelled));
}
