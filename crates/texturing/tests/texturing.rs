#![allow(clippy::type_complexity)]
use creativity_texturing::*;
use creativity_texturing::masks::MaskContext;

fn ctx() -> MaskContext {
    MaskContext { coord: [0.3, 0.7, 0.0], normal: [0.0, 1.0, 0.0], curvature: 0.0, occlusion: 1.0, material_id: 0 }
}
fn approx(a: f32, b: f32, e: f32) { assert!((a - b).abs() <= e, "{a} != {b}"); }

fn quad(x0: f32, x1: f32, z: f32, u0: f32, u1: f32) -> (Vec<[f32; 3]>, Vec<[f32; 2]>) {
    (vec![[x0, 0.0, z], [x1, 0.0, z], [x1, 1.0, z], [x0, 1.0, z]], vec![[u0, 0.0], [u1, 0.0], [u1, 1.0], [u0, 1.0]])
}
fn mesh_from(quads: &[(Vec<[f32; 3]>, Vec<[f32; 2]>)]) -> Mesh {
    let mut m = Mesh::default();
    for (p, uv) in quads {
        let b = m.positions.len() as u32;
        m.positions.extend(p);
        m.uvs.extend(uv);
        m.indices.extend([b, b + 1, b + 2, b, b + 2, b + 3]);
    }
    m
}

fn metal_paint_dust() -> Recipe {
    let mut r = Recipe::new("armadura");
    r.push(Layer::new("metal", Surface { base_color: [0.8, 0.8, 0.8], roughness: 0.2, metallic: 1.0, height: 0.5, normal: [0.0, 0.0, 1.0] }));
    let mut paint = Layer::new("pintura", Surface { base_color: [1.0, 0.0, 0.0], roughness: 0.6, metallic: 0.0, height: 0.6, normal: [0.0, 0.0, 1.0] });
    paint.opacity.set(Channel::Roughness, 0.5);
    r.push(paint);
    r.push(Layer::new("polvo", Surface { base_color: [0.0, 0.0, 1.0], roughness: 1.0, metallic: 0.0, height: 0.4, normal: [0.0, 0.0, 1.0] }));
    r
}

#[test]
fn m01_stack_order_opacity_isolation() {
    let mut r = metal_paint_dust();
    r.layers[2].opacity = ChannelOpacity::uniform(0.0);
    let s = r.evaluate(&ctx());
    // paint over metal: color replaced, roughness half way 0.2 -> 0.6.
    approx(s.base_color[0], 1.0, 1e-4);
    approx(s.roughness, 0.4, 1e-5);
    approx(s.metallic, 0.0, 1e-6);
    // reorder: metal on top hides everything.
    r.move_layer(0, 2).unwrap();
    let s = r.evaluate(&ctx());
    approx(s.metallic, 1.0, 1e-6);
    approx(s.roughness, 0.2, 1e-6);
    // isolation ignores the other layers.
    let mut r = metal_paint_dust();
    r.isolate(Some(1)).unwrap();
    let s = r.evaluate(&ctx());
    approx(s.roughness, 0.55, 1e-5); // 0.5 neutral -> 0.6 at 50%
    assert!(r.isolate(Some(9)).is_err());
    // color mixes in linear space: 50% white over black in linear = 0.5 linear.
    let mut r = Recipe::new("x");
    r.push(Layer::new("negro", Surface { base_color: [0.0; 3], ..Default::default() }));
    let mut l = Layer::new("blanco", Surface { base_color: [1.0; 3], ..Default::default() });
    l.opacity.base_color = 0.5;
    r.push(l);
    approx(r.evaluate(&ctx()).base_color[0], 0.7354, 1e-3);
    // serde round trip
    let j = serde_json::to_string(&metal_paint_dust()).unwrap();
    assert_eq!(serde_json::from_str::<Recipe>(&j).unwrap(), metal_paint_dust());
}

#[test]
fn m03_masks() {
    let n = Mask::Noise { seed: 7, scale: 4.0, octaves: 3 };
    let a = n.evaluate(&ctx());
    assert_eq!(a, n.evaluate(&ctx()));
    assert!((0.0..=1.0).contains(&a));
    let other = Mask::Noise { seed: 8, scale: 4.0, octaves: 3 }.evaluate(&ctx());
    assert_ne!(a, other);
    let slope = Mask::Slope { min_deg: 30.0, max_deg: 60.0 };
    approx(slope.evaluate(&ctx()), 0.0, 1e-6);
    let mut c = ctx();
    c.normal = [1.0, 1.0, 0.0]; // 45 degrees
    approx(slope.evaluate(&c), 0.5, 1e-4);
    c.occlusion = 0.25;
    approx(Mask::Occlusion { min: 0.5, max: 1.0 }.evaluate(&c), 0.5, 1e-6);
    c.curvature = 2.0;
    approx(Mask::Curvature { min: 0.0, max: 4.0 }.evaluate(&c), 0.5, 1e-6);
    c.material_id = 3;
    let mat = Mask::Material { ids: vec![3] };
    let combo = Mask::Combine { op: CombineOp::Multiply, a: Box::new(mat.clone()), b: Box::new(Mask::Slope { min_deg: 30.0, max_deg: 60.0 }) };
    approx(combo.evaluate(&c), 0.5, 1e-4);
    c.material_id = 1;
    approx(combo.evaluate(&c), 0.0, 1e-6);
    let scr = Mask::Combine { op: CombineOp::Screen, a: Box::new(Mask::Constant(0.5)), b: Box::new(Mask::Constant(0.5)) };
    approx(scr.evaluate(&c), 0.75, 1e-6);
}

#[test]
fn m04_height_blend_and_relief_normals() {
    let hb = HeightBlend { threshold: 0.3, transition: 0.2 };
    approx(hb.factor(0.0), 1.0, 1e-6);
    approx(hb.factor(0.3), 0.5, 1e-6);
    approx(hb.factor(0.5), 0.0, 1e-6);
    let mut r = Recipe::new("barro");
    r.push(Layer::new("roca", Surface { height: 0.1, ..Default::default() }));
    let mut mud = Layer::new("barro", Surface { roughness: 1.0, height: 0.35, ..Default::default() });
    mud.height_blend = Some(hb);
    r.push(mud);
    approx(r.evaluate(&ctx()).roughness, 1.0, 1e-6); // crack filled
    r.layers[0].surface.height = 0.9;
    approx(r.evaluate(&ctx()).roughness, 0.5, 1e-6); // peak untouched
    // Ramp in +x tilts normals toward -x.
    let mut h = Map::new(8, 8, 0.0f32);
    for y in 0..8 { for x in 0..8 { h.set(x, y, x as f32 * 0.1); } }
    let n = normals_from_height(&h, 1.0);
    let c = n.get(4, 4);
    approx(c[0], -0.1 / (1.01f32).sqrt(), 1e-5);
    approx(c[1], 0.0, 1e-6);
    let flat = normals_from_height(&Map::new(4, 4, 0.5), 1.0);
    assert_eq!(flat.get(2, 2), [0.0, 0.0, 1.0]);
}

#[test]
fn m05_projection_and_margin() {
    let mut r = Recipe::new("ruido");
    let mut l = Layer::new("blanco", Surface { base_color: [1.0; 3], ..Default::default() });
    l.mask = Some(Mask::Noise { seed: 1, scale: 3.0, octaves: 2 });
    r.push(l);
    // Same point on both sides of a UV seam.
    let a = GeometrySample { position: [0.2, 0.4, 0.6], normal: [0.0, 0.0, 1.0], uv: [0.99, 0.5], ..Default::default() };
    let b = GeometrySample { uv: [0.01, 0.5], ..a };
    assert_ne!(r.sample(&a), r.sample(&b));
    r.projection = Projection::Triplanar { scale: 3.0, sharpness: 4.0 };
    assert_eq!(r.sample(&a), r.sample(&b));
    // Bake left half of UV space with margin 2.
    let mesh = mesh_from(&[quad(0.0, 0.5, 0.0, 0.0, 0.5)]);
    let mut r = Recipe::new("rojo");
    r.push(Layer::new("rojo", Surface { base_color: [1.0, 0.0, 0.0], roughness: 0.8, ..Default::default() }));
    let t = bake_recipe(&r, &mesh, None, None, &BakeSettings { width: 16, height: 16, margin: 2 }).unwrap();
    assert!(t.coverage.get(7, 5) && !t.coverage.get(8, 5));
    approx(t.roughness.get(9, 5), 0.8, 1e-6); // dilated
    approx(t.roughness.get(10, 5), 0.0, 1e-6); // beyond margin
    approx(t.base_color.get(3, 3)[0], 1.0, 1e-5);
    approx(t.base_color.get(3, 3)[1], 0.0, 1e-6);
    assert!(bake_recipe(&r, &mesh, None, None, &BakeSettings { width: 0, height: 4, margin: 0 }).is_err());
}

#[test]
fn m06_piece_sets() {
    let p = TextureProject {
        recipe: metal_paint_dust(),
        sets: vec![
            PieceSet { name: "torso".into(), meshes: vec!["Torso".into()], width: 8, height: 8, margin: 1, overrides: vec![] },
            PieceSet { name: "placas".into(), meshes: vec!["Placa1".into()], width: 4, height: 4, margin: 0,
                overrides: vec![LayerOverride { layer: "polvo".into(), visible: Some(false), opacity: None, surface: None }] },
        ],
    };
    let c = ctx();
    approx(p.resolve_recipe("torso").unwrap().evaluate(&c).roughness, 1.0, 1e-6);
    approx(p.resolve_recipe("placas").unwrap().evaluate(&c).roughness, 0.4, 1e-5);
    let mesh = mesh_from(&[quad(0.0, 1.0, 0.0, 0.0, 1.0)]);
    assert_eq!(p.bake_set("placas", &mesh).unwrap().roughness.width, 4);
    assert_eq!(p.bake_set("torso", &mesh).unwrap().roughness.width, 8);
    assert!(p.resolve_recipe("nada").is_err());
    assert_eq!(TextureProject::from_json(&p.to_json().unwrap()).unwrap(), p);
}

#[test]
fn m07_detail_bake_reports_misses() {
    let low = mesh_from(&[quad(0.0, 0.5, 0.0, 0.0, 0.5), quad(0.5, 1.0, 0.0, 0.5, 1.0)]);
    let high = mesh_from(&[quad(-0.1, 0.5, 0.05, 0.0, 1.0)]);
    let s = DetailBakeSettings { width: 16, height: 16, max_distance: 0.1, ao_rays: 16, ao_distance: 1.0, margin: 0 };
    let d = bake_from_detail(&low, &high, &s).unwrap();
    assert_eq!(d.faces.len(), 4);
    assert_eq!(d.faces[0].misses + d.faces[1].misses, 0);
    let bad = d.faces_with_misses();
    assert_eq!(bad.iter().map(|f| f.face).collect::<Vec<_>>(), vec![2, 3]);
    assert!(bad.iter().all(|f| f.misses == f.texels && f.texels > 0));
    let n = d.normal.get(3, 8);
    approx(n[2], 1.0, 1e-5);
    approx(d.occlusion.get(3, 8), 1.0, 1e-6);
    approx(d.curvature.get(3, 8), 0.0, 1e-5);
    // Position x normalized to high bounds [-0.1, 0.5].
    let p = d.position.get(3, 8);
    approx(p[0], ((3.5 / 16.0) + 0.1) / 0.6, 1e-4);
    assert!(!d.hit.get(12, 8));
}

#[test]
fn m07_occlusion_and_curvature() {
    // Floor with a wall in front: floor hit is partially occluded.
    let mut high = mesh_from(&[quad(-1.0, 1.0, 0.0, 0.0, 1.0)]);
    for p in &mut high.positions { p[1] = p[1] * 2.0 - 1.0; }
    let b = high.positions.len() as u32;
    high.positions.extend([[0.1, -1.0, 0.0], [0.1, 1.0, 0.0], [0.1, 1.0, 2.0], [0.1, -1.0, 2.0]]);
    high.uvs.extend([[0.0; 2]; 4]);
    high.indices.extend([b, b + 1, b + 2, b, b + 2, b + 3]);
    high.normals = vec![[0.0, 0.0, 1.0]; 4].into_iter().chain(vec![[-1.0, 0.0, 0.0]; 4]).collect();
    let low = mesh_from(&[quad(-0.05, 0.05, 0.0, 0.0, 1.0)]);
    let s = DetailBakeSettings { width: 2, height: 2, max_distance: 0.1, ao_rays: 64, ao_distance: 5.0, margin: 0 };
    let d = bake_from_detail(&low, &high, &s).unwrap();
    let ao = d.occlusion.get(0, 0);
    assert!(ao > 0.35 && ao < 0.8, "ao={ao}");
    // Sphere curvature ~ 1/R.
    let mut sphere = Mesh::default();
    let (st, sl) = (24, 48);
    for i in 0..=st { for j in 0..=sl {
        let th = std::f32::consts::PI * i as f32 / st as f32;
        let ph = std::f32::consts::TAU * j as f32 / sl as f32;
        sphere.positions.push([2.0 * th.sin() * ph.cos(), 2.0 * th.cos(), 2.0 * th.sin() * ph.sin()]);
    } }
    for i in 0..st { for j in 0..sl {
        let a = (i * (sl + 1) + j) as u32; let b = a + sl as u32 + 1;
        sphere.indices.extend([a, b, a + 1, a + 1, b, b + 1]);
    } }
    sphere.normals = sphere.positions.iter().map(|p| [p[0] / 2.0, p[1] / 2.0, p[2] / 2.0]).collect();
    let k = sphere.vertex_curvature();
    approx(k[12 * (sl + 1) + 5], 0.5, 0.02);
}

#[test]
fn m08_inspector() {
    let mesh = mesh_from(&[quad(0.0, 1.0, 0.0, 0.0, 1.0)]);
    let mut r = Recipe::new("i");
    r.push(Layer::new("l", Surface { base_color: [0.5, 0.5, 0.5], roughness: 0.5, normal: [0.0, 0.6, 0.8], ..Default::default() }));
    let t = bake_recipe(&r, &mesh, None, None, &BakeSettings { width: 2, height: 2, margin: 0 }).unwrap();
    let insp = |channel, view, convention, light| inspect(&t, &ChannelInspector { channel, view, convention, light }).get(0, 0);
    assert_eq!(insp(Channel::BaseColor, ColorView::Srgb, NormalConvention::OpenGl, None)[0], 128);
    assert_eq!(insp(Channel::BaseColor, ColorView::Linear, NormalConvention::OpenGl, None)[0], 55);
    assert_eq!(insp(Channel::Roughness, ColorView::Linear, NormalConvention::OpenGl, None)[0], 128);
    let gl = insp(Channel::Normal, ColorView::Linear, NormalConvention::OpenGl, None);
    let dx = insp(Channel::Normal, ColorView::Linear, NormalConvention::DirectX, None);
    assert_eq!(gl[1], 204); // 0.6*0.5+0.5
    assert_eq!(dx[1], 51);
    // Lighting is consistent across conventions.
    let lit_gl = insp(Channel::Normal, ColorView::Linear, NormalConvention::OpenGl, Some([0.0, 1.0, 0.0]));
    let lit_dx = insp(Channel::Normal, ColorView::Linear, NormalConvention::DirectX, Some([0.0, 1.0, 0.0]));
    assert_eq!(lit_gl, lit_dx);
    assert_eq!(lit_gl[0], 153);
    approx(normal_lighting([0.0, -0.6, 0.8], NormalConvention::DirectX, [0.0, 1.0, 0.0]), 0.6, 1e-5);
    assert!(Channel::BaseColor.is_srgb() && !Channel::Height.is_srgb());
}

#[test]
fn m10_library() {
    let dir = std::env::temp_dir().join(format!("texlib-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let lib = MaterialLibrary::open(&dir).unwrap();
    let recipe = metal_paint_dust();
    let thumb = render_thumbnail(&recipe, 16);
    assert_eq!(thumb.rgba.len(), 16 * 16 * 4);
    assert_eq!(thumb.rgba[3], 0); // corner outside sphere
    let entry = MaterialEntry {
        id: "armadura-polvo".into(), name: "Armadura con polvo".into(), recipe: recipe.clone(),
        parameters: [("desgaste".to_string(), 0.3)].into_iter().collect(),
        provenance: Provenance { author: "yo".into(), origin: Origin::External { source: "banco".into(), license: "CC0".into(), conditions: "ninguna".into() }, created: "2026-12-06".into() },
        required_files: vec!["detalle.png".into(), "../fuera.png".into()],
    };
    let p = lib.save(&entry, &thumb).unwrap();
    assert!(p.join("thumbnail.ppm").exists());
    assert_eq!(lib.list().unwrap(), vec!["armadura-polvo".to_string()]);
    assert_eq!(lib.load("armadura-polvo").unwrap(), entry);
    assert_eq!(lib.missing_files("armadura-polvo").unwrap().len(), 2);
    std::fs::write(p.join("detalle.png"), b"x").unwrap();
    assert_eq!(lib.missing_files("armadura-polvo").unwrap(), vec!["../fuera.png".to_string()]);
    assert_eq!(lib.external_resources().unwrap().len(), 1);
    assert!(lib.load("../x").is_err());
    let e = lib.load("nada").unwrap_err().to_string();
    assert!(e.contains("no se encontró"));
    let _ = std::fs::remove_dir_all(&dir);
}
