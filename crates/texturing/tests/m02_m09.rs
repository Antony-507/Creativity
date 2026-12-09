use creativity_texturing::bvh::closest_hit_brute;
use creativity_texturing::masks::MaskContext;
use creativity_texturing::*;

fn approx(a: f32, b: f32, e: f32) { assert!((a - b).abs() <= e, "{a} != {b}"); }

/// Unit quad in XY (z = 0) with UV = (x, y).
fn plane() -> Mesh {
    Mesh {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
        uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        indices: vec![0, 1, 2, 0, 2, 3],
        ..Default::default()
    }
}

fn base_recipe() -> Recipe {
    let mut r = Recipe::new("pintado");
    r.push(Layer::new("base", Surface { base_color: [0.2, 0.2, 0.2], roughness: 0.3, metallic: 0.0, height: 0.5, normal: [0.0, 0.0, 1.0] }));
    r
}

fn stroke() -> PaintStroke {
    let brush = Brush { radius: 0.1, hardness: 1.0, spacing: 0.25, flow: 1.0, seed: 7, jitter: 0.0 };
    let ch = PaintChannels { base_color: Some([1.0, 0.0, 0.0]), roughness: Some(0.9), metallic: None, height: Some(0.8) };
    PaintStroke::new(brush, ch, vec![StrokePoint { uv: [0.2, 0.5], pressure: 1.0 }, StrokePoint { uv: [0.8, 0.5], pressure: 1.0 }])
}

fn at(r: &Recipe, uv: [f32; 2]) -> Surface {
    r.sample(&GeometrySample { position: [uv[0], uv[1], 0.0], uv, ..Default::default() })
}

#[test]
fn m02_stroke_changes_several_channels_and_undo_redo() {
    let mut r = base_recipe();
    r.paint_stroke(stroke());
    let on = at(&r, [0.5, 0.5]);
    approx(on.base_color[0], 1.0, 1e-3);
    approx(on.base_color[1], 0.0, 1e-3);
    approx(on.roughness, 0.9, 1e-4);
    approx(on.height, 0.8, 1e-4);
    approx(on.metallic, 0.0, 1e-6); // untouched channel
    let off = at(&r, [0.5, 0.9]);
    approx(off.roughness, 0.3, 1e-6);
    // Dab spacing: 0.6 length / (0.25 * 0.1) = 24 steps + first dab.
    assert_eq!(stroke().dabs().len(), 25);
    // Undo / redo per stroke.
    assert!(r.undo_stroke());
    approx(at(&r, [0.5, 0.5]).roughness, 0.3, 1e-6);
    assert!(!r.undo_stroke());
    assert!(r.redo_stroke());
    approx(at(&r, [0.5, 0.5]).roughness, 0.9, 1e-4);
    assert!(!r.redo_stroke());
    // A new stroke clears redo.
    r.undo_stroke();
    r.paint_stroke(stroke());
    assert!(!r.redo_stroke());
    // Serialized in the recipe and reproducible.
    let back: Recipe = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
    assert_eq!(back, r);
    assert_eq!(at(&back, [0.37, 0.52]), at(&r, [0.37, 0.52]));
    // Old recipes without `paint`/`export` still load.
    let mut v: serde_json::Value = serde_json::to_value(base_recipe()).unwrap();
    v.as_object_mut().unwrap().remove("paint");
    v.as_object_mut().unwrap().remove("export");
    let old: Recipe = serde_json::from_value(v).unwrap();
    assert!(old.paint.is_empty() && old.export.is_none());
}

#[test]
fn m02_pressure_hardness_jitter() {
    let mut s = stroke();
    s.brush.hardness = 0.0;
    s.points = vec![StrokePoint { uv: [0.5, 0.5], pressure: 0.5 }];
    // Soft single dab, pressure 0.5: center strength 0.5, radius 0.075.
    approx(s.coverage([0.5, 0.5]), 0.5, 1e-5);
    approx(s.coverage([0.5 + 0.08, 0.5]), 0.0, 1e-6);
    assert!(s.coverage([0.53, 0.5]) < 0.5 && s.coverage([0.53, 0.5]) > 0.0);
    // Jitter is seeded: same seed same dabs, other seed different.
    let mut a = stroke();
    a.brush.jitter = 0.5;
    let mut b = a.clone();
    assert_eq!(a.dabs(), b.dabs());
    b.brush.seed = 8;
    assert_ne!(a.dabs(), b.dabs());
    for d in a.dabs() { assert!((d.uv[1] - 0.5).abs() <= 0.05 + 1e-6); }
    // Points on the mesh map to UV.
    let st = PaintStroke::from_mesh_points(&plane(), a.brush, a.channels, &[([0.25, 0.75, 0.3], 1.0)]);
    approx(st.points[0].uv[0], 0.25, 1e-5);
    approx(st.points[0].uv[1], 0.75, 1e-5);
}

#[test]
fn m02_bake_paint_reaches_height_relief() {
    let mut r = base_recipe();
    r.paint_stroke(stroke());
    let t = bake_recipe(&r, &plane(), None, None, &BakeSettings { width: 32, height: 32, margin: 1 }).unwrap();
    let (x, y) = (16u32, 16u32); // v ~ 0.48
    approx(t.roughness.get(x, y), 0.9, 1e-3);
    approx(t.roughness.get(x, 2), 0.3, 1e-6);
    // Relief appears at the stroke edge (height step).
    let n = t.normal.get(16, 13);
    assert!(n[1].abs() > 0.05, "{n:?}");
}

#[test]
fn m09_studio_and_orm_presets() {
    let mut r = base_recipe();
    r.layers[0].surface.metallic = 1.0;
    r.layers[0].surface.normal = normalize3([0.0, 0.5, 1.0]);
    r.export = Some(ExportPreset::studio(8));
    let t = bake_recipe(&r, &plane(), None, None, &BakeSettings { width: 8, height: 8, margin: 0 }).unwrap();
    let maps = export_maps(&t, r.export.as_ref().unwrap(), "x", None).unwrap();
    let names: Vec<_> = maps.iter().map(|m| m.file_name.as_str()).collect();
    assert_eq!(names, ["x_ColorMap.png", "x_NormalMap.png", "x_RoughnessMap.png", "x_MetalnessMap.png"]);
    assert_eq!(maps[2].pixels[0], (0.3f32 * 255.0 + 0.5) as u8);
    assert_eq!(maps[3].pixels[0], 255);
    let g_ogl = maps[1].pixels[1];
    assert!(g_ogl > 128);
    // DirectX flips green.
    let dx = export_maps(&t, &ExportPreset { normal_convention: NormalConvention::DirectX, ..ExportPreset::studio(8) }, "x", None).unwrap();
    approx(dx[1].pixels[1] as f32, 255.0 - g_ogl as f32, 1.0);
    // Linear color space decodes sRGB.
    let lin = export_maps(&t, &ExportPreset { color_space: ColorSpace::Linear, ..ExportPreset::studio(8) }, "x", None).unwrap();
    assert!(lin[0].pixels[0] < maps[0].pixels[0]);
    // ORM packing.
    let occ = Map::new(8, 8, 0.25f32);
    let orm = export_maps(&t, &ExportPreset::orm(8), "x", Some(&occ)).unwrap();
    let packed = orm.iter().find(|m| m.file_name == "x_ORM.png").unwrap();
    assert_eq!(&packed.pixels[..3], &[64, 77, 255]);
    // Resolution mismatch is rejected.
    assert!(export_maps(&t, &ExportPreset::studio(16), "x", None).is_err());
    // Preset persists in the recipe; files are valid PNGs.
    let back: Recipe = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
    assert_eq!(back.export, r.export);
    let dir = std::env::temp_dir().join(format!("texexport-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let paths = export_recipe(&r, &plane(), None, &dir).unwrap();
    assert_eq!(paths.len(), 4);
    let d = decode_png(&std::fs::read(&paths[2]).unwrap()).unwrap();
    assert_eq!((d.width, d.height, d.color), (8, 8, PngColor::Gray));
    assert_eq!(d.pixels, maps[2].pixels);
    let _ = std::fs::remove_dir_all(&dir);
}

fn normalize3(v: [f32; 3]) -> [f32; 3] { let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt(); [v[0] / l, v[1] / l, v[2] / l] }

#[test]
fn png_round_trip_large() {
    let (w, h) = (300u32, 250u32); // > 65535 bytes: several stored blocks
    let px: Vec<u8> = (0..w * h * 4).map(|i| (i * 7 % 251) as u8).collect();
    let bytes = encode_png(w, h, PngColor::Rgba, &px).unwrap();
    let d = decode_png(&bytes).unwrap();
    assert_eq!((d.width, d.height), (w, h));
    assert_eq!(d.pixels, px);
    assert!(encode_png(2, 2, PngColor::Rgb, &[0; 5]).is_err());
}

#[test]
fn mask_map_bilinear_and_serde() {
    // 2x1 map: left 0, right 1.
    let m = Mask::Map { width: 2, height: 1, data: vec![0.0, 1.0] };
    let c = |u: f32| MaskContext { coord: [u, 0.5, 0.0], normal: [0.0, 1.0, 0.0], curvature: 0.0, occlusion: 1.0, material_id: 0 };
    approx(m.evaluate(&c(0.25)), 0.0, 1e-6);
    approx(m.evaluate(&c(0.75)), 1.0, 1e-6);
    approx(m.evaluate(&c(0.5)), 0.5, 1e-6);
    approx(m.evaluate(&c(1.25)), 0.0, 1e-6); // wraps
    let back: Mask = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
    assert_eq!(back, m);
    // Detail survives a bake: mask from map drives the layer per texel.
    let mut src = Map::new(8, 8, 0.0f32);
    for y in 0..8 { for x in 4..8 { src.set(x, y, 1.0); } }
    let mut r = base_recipe();
    let mut top = Layer::new("desgaste", Surface { roughness: 1.0, ..Default::default() });
    top.opacity = ChannelOpacity { roughness: 1.0, ..ChannelOpacity::uniform(0.0) };
    top.mask = Some(Mask::from_map(&src));
    r.push(top);
    let t = bake_recipe(&r, &plane(), None, None, &BakeSettings { width: 8, height: 8, margin: 0 }).unwrap();
    approx(t.roughness.get(1, 3), 0.3, 1e-5);
    approx(t.roughness.get(6, 3), 1.0, 1e-5);
}

fn sphere(n: u32, r: f32) -> Mesh {
    let mut m = Mesh::default();
    for i in 0..=n {
        for j in 0..=n {
            let (th, ph) = (std::f32::consts::PI * i as f32 / n as f32, std::f32::consts::TAU * j as f32 / n as f32);
            m.positions.push([r * th.sin() * ph.cos(), r * th.cos(), r * th.sin() * ph.sin()]);
            m.uvs.push([j as f32 / n as f32, 1.0 - i as f32 / n as f32]);
        }
    }
    for i in 0..n {
        for j in 0..n {
            let a = i * (n + 1) + j;
            m.indices.extend([a, a + n + 1, a + 1, a + 1, a + n + 1, a + n + 2]);
        }
    }
    m
}

#[test]
fn bvh_matches_brute_force() {
    let m = sphere(24, 1.0);
    let bvh = Bvh::build(&m);
    assert!(bvh.node_count() > 1);
    let mut checked = 0;
    for k in 0..200 {
        let a = k as f32 * 0.37;
        let o = [3.0 * a.cos(), (k as f32 * 0.11).sin() * 2.0, 3.0 * a.sin()];
        let d = normalize3([-o[0] + 0.3 * (k as f32).sin(), -o[1], -o[2]]);
        for target in [0.0, 2.5, 4.0] {
            let b = bvh.closest_to(o, d, 0.0, 10.0, target);
            let r = closest_hit_brute(&m, o, d, 0.0, 10.0, target);
            match (b, r) {
                (Some(x), Some(y)) => { approx(x.1, y.1, 1e-5); checked += 1; }
                (None, None) => {}
                _ => panic!("mismatch {b:?} {r:?}"),
            }
        }
        assert_eq!(bvh.any_hit(o, d, 0.0, 10.0), closest_hit_brute(&m, o, d, 0.0, 10.0, 0.0).is_some());
    }
    assert!(checked > 100);
}

#[test]
fn detail_tangent_space_normals() {
    // Low: plane at z=0 facing +Z. High: plane tilted around X (normal leans to +Y).
    let low = plane();
    let ang = 0.3f32;
    let mut high = plane();
    for p in &mut high.positions { p[2] = -(p[1] - 0.5) * ang.tan(); }
    let s = DetailBakeSettings { width: 8, height: 8, max_distance: 1.0, ao_rays: 0, ao_distance: 0.5, margin: 0 };
    let b = bake_from_detail(&low, &high, &s).unwrap();
    let tn = b.tangent_normal.get(4, 4);
    approx(tn[0], 0.0, 1e-4);
    approx(tn[1], ang.sin(), 1e-4); // +V is +Y here
    approx(tn[2], ang.cos(), 1e-4);
    // Rotate low UVs by 90 degrees: object normal unchanged, tangent normal rotates.
    let mut low2 = plane();
    for uv in &mut low2.uvs { *uv = [uv[1], 1.0 - uv[0]]; }
    let b2 = bake_from_detail(&low2, &high, &s).unwrap();
    let on = b2.normal.get(4, 4);
    approx(on[1], ang.sin(), 1e-4);
    let tn2 = b2.tangent_normal.get(4, 4);
    approx(tn2[0], ang.sin(), 1e-4);
    approx(tn2[1], 0.0, 1e-4);
}

#[test]
fn library_png_thumbnail_keeps_alpha_and_reads_legacy_ppm() {
    let dir = std::env::temp_dir().join(format!("texlibpng-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let lib = MaterialLibrary::open(&dir).unwrap();
    let recipe = base_recipe();
    let thumb = render_thumbnail(&recipe, 16);
    let entry = MaterialEntry {
        id: "m1".into(), name: "M1".into(), recipe, parameters: Default::default(),
        provenance: Provenance { author: "yo".into(), origin: Origin::Own, created: "2026-12-06".into() },
        required_files: vec![],
    };
    let p = lib.save(&entry, &thumb).unwrap();
    assert!(p.join("thumbnail.png").exists());
    let back = lib.load_thumbnail("m1").unwrap();
    assert_eq!(back, thumb);
    assert_eq!(back.rgba[3], 0);
    // Legacy entry with only a PPM.
    std::fs::remove_file(p.join("thumbnail.png")).unwrap();
    let old = lib.load_thumbnail("m1").unwrap();
    assert_eq!(old.size, 16);
    assert_eq!(old.rgba[3], 255);
    let mid = (8 * 16 + 8) * 4;
    assert_eq!(&old.rgba[mid..mid + 3], &thumb.rgba[mid..mid + 3]);
    let _ = std::fs::remove_dir_all(&dir);
}
