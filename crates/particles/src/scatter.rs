//! Poisson-disk scattering on meshes and instance conversion (H06).
use crate::math::{Rng, Vec3};
use crate::mesh::TriMesh;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScatterPoint {
    pub position: Vec3,
    pub normal: Vec3,
    pub face: usize,
}

/// Dart throwing with a minimum distance; deterministic per seed.
/// Stops after `max_points` or `max_attempts` consecutive rejections.
pub fn poisson_on_mesh(mesh: &TriMesh, min_dist: f32, max_points: usize, max_attempts: usize, seed: u64) -> Vec<ScatterPoint> {
    let mut rng = Rng::new(seed);
    let mut pts: Vec<ScatterPoint> = Vec::new();
    let mut fails = 0;
    let r2 = min_dist * min_dist;
    // Uniform hash grid to keep it near-linear.
    let cell = min_dist.max(1e-6);
    let mut grid: std::collections::HashMap<(i32, i32, i32), Vec<usize>> = Default::default();
    let key = |p: Vec3| ((p.x / cell).floor() as i32, (p.y / cell).floor() as i32, (p.z / cell).floor() as i32);
    while pts.len() < max_points && fails < max_attempts {
        let Some(f) = mesh.pick_face(None, &mut rng) else { break };
        let p = mesh.sample_face(f, &mut rng);
        let (kx, ky, kz) = key(p);
        let mut ok = true;
        'outer: for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if let Some(list) = grid.get(&(kx + dx, ky + dy, kz + dz)) {
                        if list.iter().any(|&i| {
                            let d = pts[i].position - p;
                            d.dot(d) < r2
                        }) {
                            ok = false;
                            break 'outer;
                        }
                    }
                }
            }
        }
        if ok {
            grid.entry((kx, ky, kz)).or_default().push(pts.len());
            pts.push(ScatterPoint { position: p, normal: mesh.face_normal(f), face: f });
            fails = 0;
        } else {
            fails += 1;
        }
    }
    pts
}

/// Editable instance produced from a scatter selection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Instance {
    pub id: String,
    pub prototype: String,
    pub position: Vec3,
    /// Up axis aligned with the surface normal.
    pub up: Vec3,
    /// Rotation around `up` (radians).
    pub yaw: f32,
    pub scale: f32,
}

/// Convert selected scatter points (by index) into instances with seeded yaw/scale jitter.
pub fn to_instances(points: &[ScatterPoint], selection: &[usize], prototype: &str, scale_range: (f32, f32), seed: u64) -> Vec<Instance> {
    selection
        .iter()
        .filter_map(|&i| points.get(i).map(|p| (i, p)))
        .map(|(i, p)| {
            let mut rng = Rng::derive(&[seed, i as u64]);
            Instance {
                id: format!("{prototype}_{i}"),
                prototype: prototype.into(),
                position: p.position,
                up: p.normal,
                yaw: rng.range(0.0, std::f32::consts::TAU),
                scale: rng.range(scale_range.0, scale_range.1),
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CostEstimate {
    pub instances: usize,
    pub triangles: u64,
    /// Rough memory if instances were baked as unique meshes.
    pub baked_bytes: u64,
    /// Rough memory if kept as instances of a shared prototype.
    pub instanced_bytes: u64,
}

/// Cost estimate for `instances` of a prototype with given triangle/vertex counts.
pub fn estimate_cost(instances: usize, proto_triangles: u64, proto_vertices: u64) -> CostEstimate {
    let n = instances as u64;
    let mesh_bytes = proto_vertices * 32 + proto_triangles * 12;
    CostEstimate {
        instances,
        triangles: n * proto_triangles,
        baked_bytes: n * mesh_bytes,
        instanced_bytes: mesh_bytes + n * 64,
    }
}
