use creativity_particles::flipbook::decode_stored_png;
use creativity_particles::*;
use creativity_particles::sim::step_state;

fn burst_sim() -> Simulation {
    let mut c = SimConfig::new(3, 1.0 / 30.0).with_field(ForceField::new(vec![Force::Gravity(Vec3::new(0.0, -2.0, 0.0))]));
    let mut e = Emitter::point(Vec3::ZERO, Vec3::Y, 200.0);
    e.speed = 1.0;
    e.spread = 0.5;
    e.life = 1.0;
    c.emitters.push(e);
    c.emit_until_step = Some(5);
    Simulation::new(c)
}

#[test]
fn h12_flipbook_particles_atlas_png_playback() {
    let mut sim = burst_sim();
    let cam = ParticleCamera { axis: ViewAxis::Front, center: Vec3::new(0.0, 0.5, 0.0), half_extent: 2.0, width: 64, height: 64 };
    let frames = capture_particles(&mut sim, 16, 2, &cam);
    assert!(frames.iter().any(|f| f.alpha_sum() > 0));
    let s = FlipbookSettings { layout: FlipbookLayout::Grid4x4, atlas_size: 256, padding: 2, edge_alpha_threshold: 8 };
    let fb = Flipbook::build(&frames, s).unwrap();
    assert_eq!((fb.atlas.width, fb.atlas.height, fb.frame_count, fb.cell_inner), (256, 256, 16, 60));
    // Padding stays transparent.
    for n in 0..16u32 {
        let (x, y) = ((n % 4) * 64, (n / 4) * 64);
        assert_eq!(fb.atlas.get(x, y)[3], 0);
        assert_eq!(fb.atlas.get(x + 63, y + 63)[3], 0);
    }
    // Playback.
    assert_eq!(fb.cell_at(0.0, 1.0, true), 0);
    assert_eq!(fb.cell_at(0.99, 1.0, true), 15);
    assert_eq!(fb.cell_at(1.25, 1.0, true), 4);
    assert_eq!(fb.cell_at(5.0, 1.0, false), 15);
    assert_eq!(fb.frame_at(0.0, 1.0, true).width, 60);
    let uv = fb.cell_uv(5);
    assert!((uv[0] - 66.0 / 256.0).abs() < 1e-6 && (uv[1] - 66.0 / 256.0).abs() < 1e-6);
    // PNG round-trip.
    let png = fb.to_png();
    assert_eq!(&png[1..4], b"PNG");
    assert_eq!(decode_stored_png(&png).unwrap(), fb.atlas);
}

#[test]
fn h12_layouts_limits_and_edge_warnings() {
    assert_eq!(FlipbookLayout::for_frames(3), Some(FlipbookLayout::Grid2x2));
    assert_eq!(FlipbookLayout::for_frames(40), Some(FlipbookLayout::Grid8x8));
    assert_eq!(FlipbookLayout::for_frames(65), None);
    let mut full = RgbaImage::new(8, 8);
    full.pixels.iter_mut().for_each(|p| *p = 255);
    let s = FlipbookSettings { layout: FlipbookLayout::Grid2x2, atlas_size: 2048, ..Default::default() };
    assert!(matches!(Flipbook::build(&[full.clone()], s), Err(FlipbookError::InvalidAtlasSize(2048))));
    let s = FlipbookSettings { layout: FlipbookLayout::Grid8x8, atlas_size: 32, padding: 2, edge_alpha_threshold: 8 };
    assert!(matches!(Flipbook::build(&[full.clone()], s), Err(FlipbookError::PaddingTooLarge { .. })));
    let s = FlipbookSettings { layout: FlipbookLayout::Grid2x2, atlas_size: 64, padding: 1, edge_alpha_threshold: 8 };
    let mut clean = RgbaImage::new(8, 8);
    clean.set(4, 4, [255; 4]);
    let fb = Flipbook::build(&[clean, full], s).unwrap();
    assert_eq!(fb.warnings.len(), 1);
    assert_eq!(fb.warnings[0].cell, 1);
    // More frames than cells are resampled.
    let many: Vec<RgbaImage> = (0..10).map(|_| RgbaImage::new(4, 4)).collect();
    assert_eq!(Flipbook::build(&many, s).unwrap().frame_count, 4);
}

#[test]
fn h12_smoke_flipbook_perspective() {
    let mut g = SmokeGrid::new([12, 16, 12], 0.25, Vec3::ZERO);
    g.pressure_iterations = 40;
    g.add_source([5, 1, 5], [7, 3, 7], 4.0, 2.0, Vec3::ZERO);
    let cam = SmokeCamera::Perspective(PerspectiveCamera {
        eye: Vec3::new(1.5, 2.0, 8.0), target: Vec3::new(1.5, 2.0, 1.5), up: Vec3::Y,
        fov_y_deg: 50.0, width: 30, height: 30, opacity: 2.0, steps: 48,
    });
    let frames = capture_smoke(&mut g, 0.05, 4, 2, &cam);
    assert!(frames.iter().all(|f| f.alpha_sum() > 0));
    let fb = Flipbook::build(&frames, FlipbookSettings { layout: FlipbookLayout::Grid2x2, atlas_size: 64, padding: 1, edge_alpha_threshold: 8 }).unwrap();
    assert_eq!(fb.frame_count, 4);
    // Smoke is centered: no border warnings.
    assert!(fb.warnings.is_empty(), "{:?}", fb.warnings);
    // Perspective: farther camera → smaller footprint.
    let near = g.capture_perspective(&PerspectiveCamera { eye: Vec3::new(1.5, 2.0, 6.0), ..match cam { SmokeCamera::Perspective(c) => c, _ => unreachable!() } });
    let far = g.capture_perspective(&PerspectiveCamera { eye: Vec3::new(1.5, 2.0, 14.0), ..match cam { SmokeCamera::Perspective(c) => c, _ => unreachable!() } });
    let cover = |i: &RgbaImage| i.pixels.chunks(4).filter(|c| c[3] > 4).count();
    assert!(cover(&near) > cover(&far));
}

#[test]
fn smoke_projection_low_divergence() {
    let mut g = SmokeGrid::new([12, 12, 12], 0.1, Vec3::ZERO);
    let mut rng = Rng::new(9);
    for v in g.velocity.iter_mut() {
        *v = rng.unit_vector();
    }
    let (before, after) = g.project(300);
    assert!(after < before * 0.01, "{before} -> {after}");
    // Buoyant plume stays nearly divergence-free with projection on.
    let mut a = SmokeGrid::new([10, 14, 10], 0.1, Vec3::ZERO);
    let mut b = a.clone();
    b.pressure_iterations = 80;
    for s in [&mut a, &mut b] {
        s.add_source([4, 1, 4], [6, 3, 6], 3.0, 2.0, Vec3::ZERO);
        for _ in 0..10 {
            s.step(0.05);
        }
    }
    assert!(b.max_divergence() < a.max_divergence() * 0.5, "{} vs {}", b.max_divergence(), a.max_divergence());
}

fn cube(c: Vec3, h: f32) -> TriMesh {
    let p = |x: f32, y: f32, z: f32| Vec3::new(c.x + x * h, c.y + y * h, c.z + z * h);
    let positions = vec![
        p(-1., -1., -1.), p(1., -1., -1.), p(1., 1., -1.), p(-1., 1., -1.),
        p(-1., -1., 1.), p(1., -1., 1.), p(1., 1., 1.), p(-1., 1., 1.),
    ];
    let indices = vec![
        [0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4],
        [3, 6, 2], [3, 7, 6], [0, 4, 7], [0, 7, 3], [1, 2, 6], [1, 6, 5],
    ];
    TriMesh { positions, indices }
}

/// Concave L-shaped solid: union of three unit cubes, built as a closed mesh via merged cubes.
fn l_shape() -> TriMesh {
    // Extruded L profile in XY, depth along Z.
    let prof = [(0., 0.), (2., 0.), (2., 1.), (1., 1.), (1., 2.), (0., 2.)];
    let mut positions = Vec::new();
    for z in [0.0f32, 1.0] {
        for (x, y) in prof {
            positions.push(Vec3::new(x, y, z));
        }
    }
    let mut indices: Vec<[u32; 3]> = Vec::new();
    // Caps (profile is CCW seen from +Z): triangulate concave L manually.
    let tris = [[0u32, 1, 2], [0, 2, 3], [0, 3, 4], [0, 4, 5]];
    for t in tris {
        indices.push([t[0], t[2], t[1]]); // back face z=0 (outward -Z)
        indices.push([t[0] + 6, t[1] + 6, t[2] + 6]);
    }
    for i in 0..6u32 {
        let j = (i + 1) % 6;
        indices.push([i, j, j + 6]);
        indices.push([i, j + 6, i + 6]);
    }
    TriMesh { positions, indices }
}

#[test]
fn voronoi_fracture_arbitrary_mesh_keeps_volume() {
    let c = cube(Vec3::new(0.3, 0.1, -0.2), 0.5);
    assert!((mesh_volume(&c) - 1.0).abs() < 1e-4);
    let r = voronoi_fracture_mesh(&c, 8, 2, 4);
    assert_eq!(r.fragments.len(), 8);
    assert!((r.total_volume() - 1.0).abs() < 0.02, "{}", r.total_volume());
    let l = l_shape();
    assert!((mesh_volume(&l) - 3.0).abs() < 1e-4, "{}", mesh_volume(&l));
    assert!(point_in_mesh(&l, Vec3::new(0.5, 1.5, 0.5)) && !point_in_mesh(&l, Vec3::new(1.5, 1.5, 0.5)));
    let r = voronoi_fracture_mesh(&l, 10, 3, 11);
    assert!(r.fragments.len() >= 8);
    assert!((r.total_volume() - 3.0).abs() < 0.06, "{}", r.total_volume());
    assert!(r.fragments.iter().all(|f| f.volume > 0.0));
}

#[test]
fn multi_bounce_in_corner() {
    let mut c = SimConfig::new(1, 0.1);
    c.colliders.push(Collider::plane("suelo", Vec3::ZERO, Vec3::Y, 1.0));
    c.colliders.push(Collider::plane("pared", Vec3::new(1.0, 0.0, 0.0), Vec3::new(-1.0, 0.0, 0.0), 1.0));
    let p = Particle {
        id: 0, position: Vec3::new(0.95, 0.05, 0.0), velocity: Vec3::new(1.0, -1.0, 0.0), age: 0.0, life: 10.0,
        size: 0.1, color: [1.0; 4], generation: 0, emitter: 0,
    };
    let mut s = SimState::default();
    s.particles.push(p);
    s.next_id = 1;
    step_state(&c, &mut s);
    assert_eq!(s.events.len(), 2);
    let q = &s.particles[0].position;
    assert!(q.x < 1.0 && q.y > 0.0, "{q:?}");
    c.max_bounces = 1;
    let mut s1 = SimState::default();
    s1.particles.push(Particle { id: 0, position: Vec3::new(0.95, 0.05, 0.0), velocity: Vec3::new(1.0, -1.0, 0.0), age: 0.0, life: 10.0, size: 0.1, color: [1.0; 4], generation: 0, emitter: 0 });
    step_state(&c, &mut s1);
    assert_eq!(s1.events.len(), 1);
}

#[test]
fn grains_spatial_grid_matches_brute_force() {
    let mut rng = Rng::new(2);
    let pts: Vec<Vec3> = (0..300).map(|_| Vec3::new(rng.range(0.0, 2.0), rng.range(0.0, 2.0), rng.range(0.0, 2.0))).collect();
    let sys = PbdSystem::grains(&pts, 0.05, 0.0);
    let pairs = sys.grain_pairs(0.05);
    for i in 0..pts.len() {
        for j in i + 1..pts.len() {
            if (pts[i] - pts[j]).length() < 0.1 {
                assert!(pairs.binary_search(&(i, j)).is_ok());
            }
        }
    }
    assert!(pairs.len() < pts.len() * pts.len() / 20);
}

#[test]
fn graph_ignores_nodes_not_feeding_output() {
    let mut g = Graph::new(1, 0.02);
    g.add("emit", NodeKind::Emit(Emitter::point(Vec3::ZERO, Vec3::Y, 50.0)))
        .add("int", NodeKind::Integrate)
        .add("out", NodeKind::Output)
        .add("suelto", NodeKind::Force(Force::Wind { velocity: Vec3::new(f32::NAN, 0.0, 0.0), strength: 1.0 }))
        .add("int2", NodeKind::Integrate);
    g.connect("emit", "particles", "int", "particles").unwrap();
    g.connect("int", "particles", "out", "particles").unwrap();
    g.connect("suelto", "field", "int2", "field").unwrap();
    assert_eq!(g.dead_nodes(), vec!["suelto".to_string(), "int2".to_string()]);
    let r = g.run(10).unwrap();
    assert!(!r.particles.is_empty());
}
