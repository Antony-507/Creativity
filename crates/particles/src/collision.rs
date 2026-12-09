use crate::math::Vec3;
use crate::mesh::TriMesh;
use crate::particle::Particle;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ColliderShape {
    Plane { point: Vec3, normal: Vec3 },
    Mesh(TriMesh),
}

/// Collision object (H04).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Collider {
    pub name: String,
    pub shape: ColliderShape,
    /// Normal velocity kept after bounce (0 = stick, 1 = perfect bounce).
    pub restitution: f32,
    /// Tangential velocity loss in [0,1].
    pub friction: f32,
    /// Kill the particle on impact (e.g. a drop that splashes).
    pub kill: bool,
}

impl Collider {
    pub fn plane(name: &str, point: Vec3, normal: Vec3, restitution: f32) -> Self {
        Self {
            name: name.into(),
            shape: ColliderShape::Plane { point, normal: normal.normalize() },
            restitution,
            friction: 0.0,
            kill: false,
        }
    }
    /// Earliest hit along p0→p1: (t, normal facing p0).
    pub fn hit(&self, p0: Vec3, p1: Vec3) -> Option<(f32, Vec3)> {
        match &self.shape {
            ColliderShape::Plane { point, normal } => {
                let d0 = (p0 - *point).dot(*normal);
                let d1 = (p1 - *point).dot(*normal);
                if d0 >= 0.0 && d1 < 0.0 {
                    Some((d0 / (d0 - d1), *normal))
                } else {
                    None
                }
            }
            ColliderShape::Mesh(m) => m.segment_hit(p0, p1).map(|(t, f)| {
                let n = m.face_normal(f);
                (t, if n.dot(p1 - p0) > 0.0 { -n } else { n })
            }),
        }
    }
}

/// Collision record: point, normal, time and object (H04).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CollisionEvent {
    pub particle_id: u64,
    pub point: Vec3,
    pub normal: Vec3,
    pub time: f32,
    pub step: u64,
    pub object: String,
    pub impact_speed: f32,
}

/// Splash / secondary particles spawned at each collision event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SecondaryEmission {
    pub count: usize,
    pub speed: f32,
    pub life: f32,
    pub size: f32,
    /// Only primary particles spawn children (prevents cascades) when false.
    pub recursive: bool,
}

/// Resolve the earliest collision of `p` moving from `prev`; mutates the particle.
pub fn resolve(p: &mut Particle, prev: Vec3, colliders: &[Collider], t0: f32, dt: f32, step: u64) -> Option<(CollisionEvent, bool)> {
    let mut best: Option<(f32, Vec3, usize)> = None;
    for (i, c) in colliders.iter().enumerate() {
        if let Some((t, n)) = c.hit(prev, p.position) {
            if best.is_none_or(|(bt, _, _)| t < bt) {
                best = Some((t, n, i));
            }
        }
    }
    let (t, n, i) = best?;
    let c = &colliders[i];
    let point = prev.lerp(p.position, t);
    let vn = p.velocity.dot(n);
    let normal_v = n * vn;
    let tangent_v = p.velocity - normal_v;
    p.velocity = tangent_v * (1.0 - c.friction) - normal_v * c.restitution;
    // Use the remaining fraction of the step along the reflected velocity.
    p.position = point + n * 1e-4 + p.velocity * (dt * (1.0 - t));
    if (p.position - point).dot(n) < 0.0 {
        p.position = point + n * 1e-4;
    }
    let ev = CollisionEvent {
        particle_id: p.id,
        point,
        normal: n,
        time: t0 + t * dt,
        step,
        object: c.name.clone(),
        impact_speed: -vn,
    };
    Some((ev, c.kill))
}

/// Resolve up to `max_bounces` successive collisions within one step (corners, narrow gaps).
/// Returns every event in order and whether any collider killed the particle.
pub fn resolve_multi(p: &mut Particle, prev: Vec3, colliders: &[Collider], t0: f32, dt: f32, step: u64, max_bounces: u32) -> (Vec<CollisionEvent>, bool) {
    let mut events = Vec::new();
    let mut start = prev;
    let (mut t_start, mut remaining) = (t0, dt);
    for _ in 0..max_bounces.max(1) {
        let Some((ev, kill)) = resolve(p, start, colliders, t_start, remaining, step) else { break };
        let used = (ev.time - t_start).max(0.0);
        t_start = ev.time;
        remaining = (remaining - used).max(0.0);
        start = ev.point + ev.normal * 1e-4;
        events.push(ev);
        if kill {
            return (events, true);
        }
        if remaining <= 1e-9 {
            break;
        }
    }
    (events, false)
}
