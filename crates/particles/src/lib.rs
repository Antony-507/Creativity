//! Partículas y simulación (fases H01–H11): deterministic CPU simulation.

pub mod math;
pub mod mesh;
pub mod emitter;
pub mod particle;
pub mod forces;
pub mod collision;
pub mod sim;
pub mod graph;
pub mod scatter;
pub mod constraints;
pub mod volume;
pub mod fracture;
pub mod variants;
pub mod cache;
pub mod flipbook;

pub use cache::{CachedSimulation, InvalidationReport};
pub use collision::{Collider, ColliderShape, CollisionEvent, SecondaryEmission};
pub use constraints::{Constraint, ExportMode, PbdPoint, PbdSystem};
pub use emitter::{Emitter, EmitterShape};
pub use forces::{Force, ForceField, ForceKey, FieldSample};
pub use fracture::{mesh_volume, point_in_mesh, voronoi_fracture, voronoi_fracture_mesh, Fragment, FractureResult, SimplifiedFragment};
pub use graph::{Graph, GraphError, GraphRun, Node, NodeKind, PortType};
pub use math::{Rng, Vec3};
pub use mesh::TriMesh;
pub use particle::{Particle, ParticleInspection};
pub use scatter::{estimate_cost, poisson_on_mesh, to_instances, CostEstimate, Instance, ScatterPoint};
pub use sim::{SimConfig, SimState, Simulation};
pub use variants::{ChosenVariant, VariantParams, VariantResult, VariantSweep};
pub use volume::{atlas, OrthoCamera, PerspectiveCamera, SmokeCamera, RgbaImage, SmokeGrid, ViewAxis};
pub use flipbook::{
    capture_particles, capture_smoke, composite_over, encode_png, render_particles, EdgeWarning, Flipbook, FlipbookError,
    FlipbookLayout, FlipbookSettings, ParticleCamera, STUDIO_MAX_ATLAS,
};
pub use collision::resolve_multi;
