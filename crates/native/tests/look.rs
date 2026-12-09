//! Environment light, depth of field, passes and the filmic curve.

use creativity_native::look::{Develop, Environment, ToneMap};
use creativity_native::render::*;
use std::sync::atomic::AtomicBool;

/// A grey floor, a near box and a far box, lit only by what surrounds them.
fn yard() -> (Scene, Camera) {
    let mut s = Scene::default();
    s.background = V3(0.0, 0.0, 0.0);
    let grey = s.add_material(Material { base_color: V3(0.7, 0.7, 0.7), roughness: 0.9, ..Default::default() });
    let white = s.add_material(Material { base_color: V3(0.9, 0.9, 0.9), roughness: 0.9, ..Default::default() });
    s.add_mesh(&[[-20.0, 0.0, -20.0], [20.0, 0.0, -20.0], [20.0, 0.0, 20.0], [-20.0, 0.0, 20.0]], &[[0, 2, 1], [0, 3, 2]], grey);
    let cube = |s: &mut Scene, c: [f32; 3], r: f32, m| {
        let p: Vec<[f32; 3]> = (0..8).map(|i| [c[0] + if i & 1 == 0 { -r } else { r }, c[1] + if i & 2 == 0 { -r } else { r }, c[2] + if i & 4 == 0 { -r } else { r }]).collect();
        let t = [[0, 2, 3], [0, 3, 1], [4, 5, 7], [4, 7, 6], [0, 1, 5], [0, 5, 4], [2, 6, 7], [2, 7, 3], [0, 4, 6], [0, 6, 2], [1, 3, 7], [1, 7, 5]];
        s.add_mesh(&p, &t, m);
    };
    cube(&mut s, [-0.6, 0.5, 2.0], 0.5, white);
    cube(&mut s, [1.2, 0.5, -6.0], 0.5, white);
    (s, Camera { pos: V3(0.0, 1.0, 6.0), target: V3(-0.6, 0.5, 2.0), up: V3(0.0, 1.0, 0.0), fov_y_deg: 40.0 })
}

fn settings(samples: u32) -> RenderSettings {
    RenderSettings { width: 48, height: 32, samples, seed: 3, tile: 8, threads: 0 }
}

fn mean(img: &RenderImage) -> f32 {
    img.rgba.as_chunks::<4>().0.iter().map(|p| p[0] + p[1] + p[2]).sum::<f32>() / (img.rgba.len() / 4) as f32
}

#[test]
fn a_sky_lights_the_scene_and_a_map_turns_with_its_rotation() {
    let (mut s, cam) = yard();
    let no = AtomicBool::new(false);
    let o = TraceOptions { bounces: 2, ..Default::default() };
    let dark = render_with(&s, &cam, &settings(8), &o, &no, &|_, _| {}).unwrap();
    s.environment = Some(Environment::day());
    let lit = render_with(&s, &cam, &settings(8), &o, &no, &|_, _| {}).unwrap();
    assert!(mean(&lit) > mean(&dark) + 0.1, "the sky lights what has no lamp: {} vs {}", mean(&lit), mean(&dark));
    let sky = Environment::day();
    assert!(sky.radiance(V3(0.0, 1.0, 0.0)).2 > sky.radiance(V3(0.0, -1.0, 0.0)).2, "blue above, ground below");
    // A map half red (left of the picture) and half blue.
    let texels = (0..8).map(|i| if i % 4 < 2 { V3(1.0, 0.0, 0.0) } else { V3(0.0, 0.0, 1.0) }).collect();
    let map = |rotation| Environment::Map { width: 4, height: 2, texels: Vec::clone(&texels), intensity: 2.0, rotation };
    let look = V3(-1.0, 0.0, 0.0);
    let a = map(0.0).radiance(look);
    let b = map(std::f32::consts::PI).radiance(look);
    assert!((a.0 > a.2) != (b.0 > b.2), "half a turn swaps the sides: {a:?} {b:?}");
    assert!(a.0.max(a.2) > 1.5, "intensity scales the light");
}

/// Pixel where a world point lands.
fn project(cam: &Camera, set: &RenderSettings, p: V3) -> (usize, usize) {
    let fwd = (cam.target - cam.pos).norm();
    let right = fwd.cross(cam.up).norm();
    let up = right.cross(fwd);
    let half = (cam.fov_y_deg.to_radians() * 0.5).tan();
    let d = p - cam.pos;
    let (z, x, y) = (d.dot(fwd), d.dot(right), d.dot(up));
    let aspect = set.width as f32 / set.height as f32;
    let px = (x / z / (half * aspect) + 1.0) / 2.0 * set.width as f32;
    let py = (1.0 - y / z / half) / 2.0 * set.height as f32;
    (px as usize, py as usize)
}

#[test]
fn a_wide_aperture_blurs_what_is_out_of_focus() {
    let (mut s, cam) = yard();
    // Dark floor, bright boxes: their outlines are what blurs.
    s.materials[0].base_color = V3(0.05, 0.05, 0.05);
    s.lights.push(Light::Directional { dir: V3(-0.3, -1.0, -0.5).norm(), color: V3(1.0, 1.0, 1.0), intensity: 3.0 });
    s.ambient = V3(0.3, 0.3, 0.3);
    let no = AtomicBool::new(false);
    let sharp = TraceOptions { bounces: 0, ..Default::default() };
    let lens = TraceOptions { aperture: 0.3, ..sharp };
    let set = RenderSettings { width: 96, height: 64, ..settings(64) };
    let pin = render_with(&s, &cam, &set, &sharp, &no, &|_, _| {}).unwrap();
    let dof = render_with(&s, &cam, &set, &lens, &no, &|_, _| {}).unwrap();
    // How far the lens moves each box's pixels from the pinhole picture.
    let change = |c: V3| {
        let (x, y) = project(&cam, &set, c);
        let mut sum = 0.0;
        for yy in y.saturating_sub(8)..(y + 8).min(64) {
            for xx in x.saturating_sub(8)..(x + 8).min(96) {
                let i = (yy * 96 + xx) * 4;
                sum += (0..3).map(|k| (pin.rgba[i + k] - dof.rgba[i + k]).abs()).sum::<f32>();
            }
        }
        sum
    };
    // Windows on each box's top front corner, where its outline meets the floor behind.
    let (near_corner, far_corner) = (V3(-1.1, 1.0, 2.5), V3(0.7, 1.0, -5.5));
    let (far, near) = (change(far_corner), change(near_corner));
    assert!(far > near * 2.0, "the far box blurs, the one in focus stays: far {far}, near {near}");
    // A focus distance on the far box swaps them.
    let refocus = TraceOptions { focus: (V3(1.2, 0.5, -6.0) - cam.pos).len(), ..lens };
    let dof = render_with(&s, &cam, &set, &refocus, &no, &|_, _| {}).unwrap();
    let diff = |c: V3| {
        let (x, y) = project(&cam, &set, c);
        let mut sum = 0.0;
        for yy in y.saturating_sub(8)..(y + 8).min(64) {
            for xx in x.saturating_sub(8)..(x + 8).min(96) {
                let i = (yy * 96 + xx) * 4;
                sum += (0..3).map(|k| (pin.rgba[i + k] - dof.rgba[i + k]).abs()).sum::<f32>();
            }
        }
        sum
    };
    let (far2, near2) = (diff(far_corner), diff(near_corner));
    assert!(near2 > far2 * 2.0, "focused far, the near box blurs: near {near2}, far {far2}");
}

#[test]
fn passes_give_depth_normals_and_colour() {
    let (s, cam) = yard();
    let no = AtomicBool::new(false);
    let (img, p) = render_passes(&s, &cam, &settings(4), &TraceOptions::direct(), &no, &|_, _| {}, &mut |_, _| true).unwrap();
    assert_eq!(p.depth.len(), (img.width * img.height) as usize);
    let w = img.width as usize;
    // Top rows see the empty sky, bottom rows the floor near the camera.
    assert!(p.depth[2 * w + 2].is_infinite() && p.depth[(img.height as usize - 1) * w + w / 2].is_finite());
    let d = p.depth_image(img.width, img.height);
    assert!(d.rgba[((img.height as usize - 1) * w + w / 2) * 4] > 0.5, "the floor at our feet is near, so light");
    // The floor faces up: green (y) channel of the normal pass is high.
    let n = &p.normal.rgba[((img.height as usize - 1) * w + w / 2) * 4..][..3];
    assert!(n[1] > 0.9 && (n[0] - 0.5).abs() < 0.1, "{n:?}");
    let a = &p.albedo.rgba[((img.height as usize - 1) * w + w / 2) * 4..][..3];
    assert!((a[0] - 0.7).abs() < 0.05, "the floor's own colour, without light: {a:?}");
}

#[test]
fn the_filmic_curve_keeps_highlights_that_standard_clips() {
    let img = RenderImage { width: 3, height: 1, rgba: vec![0.18, 0.18, 0.18, 1.0, 3.0, 3.0, 3.0, 1.0, 8.0, 2.0, 1.0, 1.0] };
    let std = img.developed(Develop { exposure: 0.0, tone: ToneMap::Standard });
    let film = img.developed(Develop { exposure: 0.0, tone: ToneMap::Filmic });
    assert_eq!(&std[4..7], &[255, 255, 255], "standard clips a bright grey to white");
    assert!(film[4] < 255, "filmic keeps it below white");
    assert!(film[8] > film[9] && film[9] > film[10], "a bright orange stays orange, not white: {:?}", &film[8..11]);
    let brighter = img.developed(Develop { exposure: 1.0, tone: ToneMap::Filmic });
    assert!(brighter[0] > film[0], "one stop more is brighter");
}
