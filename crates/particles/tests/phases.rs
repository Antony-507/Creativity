use creativity_particles::*;

fn drop_cfg(seed: u64) -> SimConfig {
    let mut c = SimConfig::new(seed, 1.0 / 60.0).with_field(ForceField::new(vec![Force::Gravity(Vec3::new(0.0, -9.81, 0.0))]));
    let mut e = Emitter::point(Vec3::new(0.0, 2.0, 0.0), Vec3::Y, 120.0);
    e.spread = 0.5;
    c.emitters.push(e);
    c.colliders.push(Collider::plane("suelo", Vec3::ZERO, Vec3::Y, 0.5));
    c
}

#[test]
fn h01_determinism_and_density() {
    let mut a = Simulation::new(drop_cfg(7));
    let mut b = Simulation::new(drop_cfg(7));
    a.run(90);
    b.run(90);
    assert_eq!(a.state, b.state);
    let mut c = Simulation::new(drop_cfg(8));
    c.run(90);
    assert_ne!(a.state.particles, c.state.particles);
    // Surface density per area: plane 2x2 = area 4, density 50 → ~200/s.
    let e = Emitter::with_shape(EmitterShape::Surface { mesh: TriMesh::plane(2.0, 4), faces: None }, 50.0);
    assert!((e.expected_count(1.0) - 200.0).abs() < 1e-3);
    let mut cfg = SimConfig::new(1, 0.1);
    cfg.emitters.push(e);
    let mut s = Simulation::new(cfg);
    s.run(10);
    let n = s.state.particles.len() as f32;
    assert!((n - 200.0).abs() < 40.0, "{n}");
    // Mask with zero weight emits nothing.
    let m = TriMesh::plane(2.0, 1);
    let mask = Emitter::with_shape(EmitterShape::Mask { weights: vec![0.0; m.indices.len()], mesh: m }, 100.0);
    assert_eq!(mask.expected_count(1.0), 0.0);
}

#[test]
fn h02_stable_ids_and_inspection() {
    let mut s = Simulation::new(drop_cfg(3));
    s.run(5);
    let id = s.state.particles[0].id;
    let track = s.track(id, 10);
    assert_eq!(track.len(), 10);
    assert!(track.iter().all(|i| i.particle.id == id));
    assert!(track.windows(2).all(|w| w[1].time > w[0].time && w[1].particle.age > w[0].particle.age));
    assert!(s.edit_particle(id, |p| p.size = 3.0));
    assert_eq!(s.inspect(id).unwrap().particle.size, 3.0);
}

#[test]
fn h03_forces_and_field() {
    let f = ForceField::new(vec![Force::Gravity(Vec3::new(0.0, -10.0, 0.0)), Force::Drag(0.5)]);
    let a = f.acceleration(Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0));
    assert!((a.x + 1.0).abs() < 1e-6 && (a.y + 10.0).abs() < 1e-6);
    let w = Force::Wind { velocity: Vec3::new(5.0, 0.0, 0.0), strength: 1.0 };
    assert!((w.acceleration(Vec3::ZERO, Vec3::ZERO).x - 5.0).abs() < 1e-6);
    let v = Force::Vortex { center: Vec3::ZERO, axis: Vec3::Y, strength: 1.0, radius: 10.0 };
    let acc = v.acceleration(Vec3::new(1.0, 0.0, 0.0), Vec3::ZERO);
    assert!(acc.dot(Vec3::new(1.0, 0.0, 0.0)).abs() < 1e-6 && acc.length() > 0.5);
    assert_eq!(f.sample_grid(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), [3, 2, 2], Vec3::ZERO).len(), 12);
    let t = ForceField::new(vec![Force::Gravity(Vec3::new(0.0, -10.0, 0.0))]).trajectory(Vec3::ZERO, Vec3::ZERO, 0.01, 100);
    assert!((t[100].y + 5.0).abs() < 0.1);
}

#[test]
fn h04_bounce_events_secondary() {
    let mut c = SimConfig::new(1, 0.01).with_field(ForceField::new(vec![Force::Gravity(Vec3::new(0.0, -10.0, 0.0))]));
    let mut e = Emitter::point(Vec3::new(0.0, 1.0, 0.0), -Vec3::Y, 100.0);
    e.speed = 0.0;
    c.emitters.push(e);
    c.emit_until_step = Some(1);
    c.colliders.push(Collider::plane("suelo", Vec3::ZERO, Vec3::Y, 0.5));
    c.secondary = Some(SecondaryEmission { count: 3, speed: 1.0, life: 0.5, size: 0.01, recursive: false });
    let mut s = Simulation::new(c.clone());
    s.run(60);
    let ev = &s.event_log[0];
    assert_eq!(ev.object, "suelo");
    assert!(ev.point.y.abs() < 1e-4 && (ev.normal.y - 1.0).abs() < 1e-6);
    assert!((ev.time - (0.2f32).sqrt()).abs() < 0.02, "{}", ev.time);
    let p = s.state.find(0).unwrap();
    assert!(p.position.y >= 0.0);
    assert!(s.state.particles.iter().any(|p| p.generation == 1));
    // Restitution: after bounce, upward speed ~ 0.5 × impact.
    let mut s2 = Simulation::new(SimConfig { secondary: None, ..c });
    let mut up = None;
    for _ in 0..100 {
        s2.step();
        if !s2.state.events.is_empty() {
            up = Some((s2.state.events[0].impact_speed, s2.state.particles[0].velocity.y));
            break;
        }
    }
    let (imp, vy) = up.unwrap();
    assert!((vy / imp - 0.5).abs() < 0.1, "{imp} {vy}");
    // Mesh collider.
    let col = Collider { name: "malla".into(), shape: ColliderShape::Mesh(TriMesh::plane(4.0, 2)), restitution: 1.0, friction: 0.0, kill: false };
    let (t, n) = col.hit(Vec3::new(0.1, 1.0, 0.1), Vec3::new(0.1, -1.0, 0.1)).unwrap();
    assert!((t - 0.5).abs() < 1e-5 && n.y > 0.99);
}

#[test]
fn h05_graph_types_and_invalid_node() {
    let mut g = Graph::new(1, 0.02);
    g.add("emit", NodeKind::Emit(Emitter::point(Vec3::new(0.0, 1.0, 0.0), Vec3::Y, 50.0)))
        .add("grav", NodeKind::Force(Force::Gravity(Vec3::new(0.0, -9.8, 0.0))))
        .add("int", NodeKind::Integrate)
        .add("col", NodeKind::Collide(vec![Collider::plane("suelo", Vec3::ZERO, Vec3::Y, 0.3)]))
        .add("out", NodeKind::Output);
    assert!(matches!(g.connect("grav", "field", "int", "particles"), Err(GraphError::TypeMismatch { .. })));
    g.connect("emit", "particles", "int", "particles").unwrap();
    g.connect("grav", "field", "int", "field").unwrap();
    g.connect("int", "particles", "col", "particles").unwrap();
    g.connect("col", "particles", "out", "particles").unwrap();
    let ok = g.run(50).unwrap();
    assert!(!ok.particles.is_empty() && !ok.events.is_empty());
    let back: Graph = serde_json::from_str(&serde_json::to_string(&g).unwrap()).unwrap();
    assert_eq!(back, g);
    g.add("viento", NodeKind::Force(Force::Wind { velocity: Vec3::new(f32::NAN, 0.0, 0.0), strength: 1.0 }));
    g.connect("grav", "field", "viento", "field").unwrap();
    g.connect("viento", "field", "int", "field").unwrap();
    match g.run(5) {
        Err(GraphError::InvalidValue { node, step, .. }) => {
            assert_eq!(node, "viento");
            assert_eq!(step, 0);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn h06_poisson_and_cost() {
    let mesh = TriMesh::plane(10.0, 4);
    let pts = poisson_on_mesh(&mesh, 0.5, 10_000, 500, 42);
    assert!(pts.len() > 100);
    for i in 0..pts.len() {
        for j in i + 1..pts.len() {
            assert!((pts[i].position - pts[j].position).length() >= 0.5 - 1e-5);
        }
    }
    assert_eq!(pts, poisson_on_mesh(&mesh, 0.5, 10_000, 500, 42));
    let inst = to_instances(&pts, &[0, 1, 2, 999_999], "piedra", (0.8, 1.2), 1);
    assert_eq!(inst.len(), 3);
    assert!(inst.iter().all(|i| (0.8..=1.2).contains(&i.scale)));
    let c = estimate_cost(inst.len(), 100, 60);
    assert_eq!(c.triangles, 300);
    assert!(c.instanced_bytes < c.baked_bytes);
}

#[test]
fn h07_pbd_rope_cloth_grains() {
    let mut rope = PbdSystem::rope(Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0), 10, 1.0);
    rope.pin(0);
    for _ in 0..200 {
        rope.step(1.0 / 60.0);
    }
    assert_eq!(rope.points[0].position, Vec3::ZERO);
    assert!(rope.points[10].position.y < -1.0);
    assert!(rope.max_stretch() < 0.05, "{}", rope.max_stretch());
    let mut cloth = PbdSystem::cloth(Vec3::ZERO, 5, 5, 0.25, 1.0);
    cloth.pin(0);
    cloth.pin(4);
    let frames = cloth.bake(1.0 / 60.0, 30);
    assert_eq!(frames.len(), 30);
    assert_eq!(frames[29][4], Vec3::new(1.0, 0.0, 0.0));
    assert_eq!(cloth.export, ExportMode::BakedAnimation);
    let pos: Vec<Vec3> = (0..10).map(|i| Vec3::new(0.0, 0.2 + i as f32 * 0.15, 0.0)).collect();
    let mut g = PbdSystem::grains(&pos, 0.1, 0.0);
    for _ in 0..200 {
        g.step(1.0 / 60.0);
    }
    assert!(g.points.iter().all(|p| p.position.y >= 0.1 - 1e-4));
}

#[test]
fn h08_smoke_fire_capture_atlas() {
    let mut g = SmokeGrid::new([12, 16, 6], 0.1, Vec3::ZERO);
    g.add_source([5, 1, 2], [7, 3, 4], 2.0, 2.5, Vec3::ZERO);
    let low: f32 = (0..g.density.len()).map(|c| g.density[c] * ((c / 12) % 16) as f32).sum::<f32>() / g.total_density();
    let mut frames = Vec::new();
    for _ in 0..10 {
        g.step(0.05);
        assert!(g.density.iter().all(|d| d.is_finite() && *d >= 0.0));
        frames.push(g.capture(&OrthoCamera { axis: ViewAxis::Front, width: 16, height: 16, opacity: 2.0 }));
    }
    let high: f32 = (0..g.density.len()).map(|c| g.density[c] * ((c / 12) % 16) as f32).sum::<f32>() / g.total_density();
    assert!(high > low, "humo debe subir: {low} → {high}");
    assert!(frames[0].alpha_sum() > 0);
    assert_eq!(frames[0].get(0, 0)[3], 0);
    let at = atlas(&frames, 4, 2);
    assert_eq!((at.width, at.height), (4 * 20, 3 * 20));
    assert_eq!(at.get(0, 0)[3], 0);
}

#[test]
fn h09_voronoi_fracture() {
    let r = voronoi_fracture(Vec3::ZERO, Vec3::new(2.0, 1.0, 1.0), 12, 3, 9);
    assert_eq!(r.fragments.len(), 12);
    assert!((r.total_volume() - 2.0).abs() < 1e-2, "{}", r.total_volume());
    for f in &r.fragments {
        let s = f.simplified();
        let d = f.pivot - s.center;
        assert!(d.x.abs() <= s.half_extents.x + 1e-4 && d.y.abs() <= s.half_extents.y + 1e-4);
        assert!(f.group < 3 && f.triangle_count() >= 4);
    }
    assert_eq!(r, voronoi_fracture(Vec3::ZERO, Vec3::new(2.0, 1.0, 1.0), 12, 3, 9));
    assert_eq!((0..3).map(|g| r.group(g).len()).sum::<usize>(), 12);
}

#[test]
fn h10_variant_sweep() {
    let sweep = VariantSweep {
        base: drop_cfg(1),
        seeds: vec![1, 2],
        winds: vec![Vec3::ZERO, Vec3::new(3.0, 0.0, 0.0)],
        density_scales: vec![0.5, 1.0],
        steps: 30,
        thumb_size: 16,
        view_min: Vec3::new(-2.0, -0.5, 0.0),
        view_max: Vec3::new(2.0, 3.5, 0.0),
    };
    let res = sweep.run();
    assert_eq!(res.len(), 8);
    assert!(res[1].cost.particle_steps > res[0].cost.particle_steps);
    assert!(res.iter().all(|r| r.thumbnail.alpha_sum() > 0));
    let chosen = sweep.choose(&res[3]);
    let mut s = Simulation::new(chosen.config.clone());
    s.run(30);
    assert_eq!(s.state.particle_steps, chosen.cost.particle_steps);
    let _: ChosenVariant = serde_json::from_str(&serde_json::to_string(&chosen).unwrap()).unwrap();
}

#[test]
fn h11_cache_invalidation() {
    let cfg = drop_cfg(5);
    let mut cache = CachedSimulation::new(cfg.clone(), 30);
    let s_end = cache.state_at(300);
    assert_eq!(cache.steps_computed, 300);
    assert!(cache.checkpoints.contains_key(&180));
    // Edit force at t = 3 s (step 180).
    let wind = ForceField::new(vec![Force::Gravity(Vec3::new(0.0, -9.81, 0.0)), Force::Wind { velocity: Vec3::new(4.0, 0.0, 0.0), strength: 1.0 }]);
    let rep = cache.edit_force_at(3.0, wind.clone());
    assert_eq!(rep.from_step, 180);
    assert!(rep.removed_checkpoints.iter().all(|k| *k > 180));
    assert_eq!(rep.removed_frames, 120);
    let before = cache.state_at(150);
    assert_eq!(cache.steps_computed, 300, "anterior al cambio debe venir de la caché o del punto de recuperación");
    let _ = before;
    let after = cache.state_at(300);
    assert_eq!(cache.steps_computed, 420);
    assert_ne!(after, s_end);
    let mut fresh_cfg = cfg;
    fresh_cfg.force_keys.push(ForceKey { start_step: 180, field: wind });
    let mut fresh = Simulation::new(fresh_cfg);
    fresh.run(300);
    assert_eq!(fresh.state, after);
    let back: CachedSimulation = serde_json::from_str(&serde_json::to_string(&cache).unwrap()).unwrap();
    assert_eq!(back.checkpoints.len(), cache.checkpoints.len());
}
