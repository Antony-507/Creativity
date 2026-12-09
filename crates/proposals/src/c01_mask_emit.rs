//! C01: a painted/texture mask drives a particle emitter; budgeted Studio approximation.
use crate::{sample_map, ProposalError, Result};
use creativity_particles::{Emitter, EmitterShape, Rng, TriMesh, Vec3};
use creativity_texturing::{Map, Mask, MaskContext};
use serde::{Deserialize, Serialize};

/// Per-face weights sampled from a UV map at each face's UV centroid.
pub fn face_weights_from_map(mesh: &TriMesh, uvs: &[[f32; 2]], map: &Map<f32>) -> Result<Vec<f32>> {
    if uvs.len() != mesh.positions.len() {
        return Err(ProposalError::Invalid("hace falta una UV por vértice".into()));
    }
    Ok(mesh.indices.iter().map(|t| {
        let c = t.iter().fold([0.0f32; 2], |a, &i| [a[0] + uvs[i as usize][0] / 3.0, a[1] + uvs[i as usize][1] / 3.0]);
        sample_map(map, c).clamp(0.0, 1.0)
    }).collect())
}

/// Per-face weights from a procedural texturing mask evaluated at face centroids.
pub fn face_weights_from_mask(mesh: &TriMesh, mask: &Mask) -> Vec<f32> {
    (0..mesh.indices.len()).map(|f| {
        let (a, b, c) = mesh.tri(f);
        let p = (a + b + c) * (1.0 / 3.0);
        let n = mesh.face_normal(f);
        let ctx = MaskContext { coord: [p.x, p.y, p.z], normal: [n.x, n.y, n.z], curvature: 0.0, occlusion: 1.0, material_id: 0 };
        mask.evaluate(&ctx).clamp(0.0, 1.0)
    }).collect()
}

/// Emitter whose births follow the painted weights.
pub fn mask_emitter(mesh: &TriMesh, weights: Vec<f32>, density: f32, seed: u64) -> Result<Emitter> {
    if weights.len() != mesh.indices.len() {
        return Err(ProposalError::Invalid("hace falta un peso por cara".into()));
    }
    let mut e = Emitter::with_shape(EmitterShape::Mask { mesh: mesh.clone(), weights }, density);
    e.seed = seed;
    Ok(e)
}

/// Fixed emission point for Studio (an Attachment with its own rate).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmissionPoint {
    pub position: Vec3,
    pub normal: Vec3,
    pub face: usize,
    /// Particles per second at this point.
    pub rate: f32,
}

/// Studio approximation: at most `budget` points, systematic weighted sampling (deterministic per seed).
pub fn studio_points(emitter: &Emitter, budget: usize, seed: u64) -> Result<Vec<EmissionPoint>> {
    let EmitterShape::Mask { mesh, weights } = &emitter.shape else {
        return Err(ProposalError::Invalid("el emisor no usa una máscara".into()));
    };
    let w: Vec<f32> = (0..mesh.indices.len()).map(|f| mesh.face_area(f) * weights[f].clamp(0.0, 1.0)).collect();
    let total: f32 = w.iter().sum();
    if budget == 0 || total <= 0.0 { return Ok(vec![]); }
    let rate = emitter.expected_count(1.0) / budget as f32;
    let mut rng = Rng::derive(&[seed, 0xC01]);
    let step = total / budget as f32;
    let mut target = rng.next_f32() * step;
    let (mut acc, mut out) = (0.0f32, Vec::with_capacity(budget));
    for (f, wf) in w.iter().enumerate() {
        acc += wf;
        while target < acc && out.len() < budget {
            let mut prng = Rng::derive(&[seed, f as u64, out.len() as u64]);
            out.push(EmissionPoint { position: mesh.sample_face(f, &mut prng), normal: mesh.face_normal(f), face: f, rate });
            target += step;
        }
    }
    Ok(out)
}
