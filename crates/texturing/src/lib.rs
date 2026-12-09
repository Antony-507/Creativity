//! Layered PBR texturing evaluated on the CPU (Parte C: M01-M10).

pub mod bake;
pub mod bvh;
pub mod detail;
pub mod export;
pub mod graph;
pub mod inspector;
pub mod layers;
pub mod library;
pub mod masks;
pub mod math;
pub mod mesh;
pub mod paint;
pub mod png;
pub mod sets;

pub use bake::{bake_recipe, dilate, normals_from_height, BakeSettings, BakedTextures, Map};
pub use bvh::Bvh;
pub use detail::{bake_from_detail, DetailBake, DetailBakeSettings, FaceRayReport};
pub use export::{export_maps, export_recipe, write_exports, ChannelSource, ColorSpace, ExportPreset, ExportTarget, ExportedMap, PackedMap};
pub use inspector::{inspect, normal_lighting, ChannelInspector, ColorView, NormalConvention};
pub use layers::{
    Channel, ChannelOpacity, GeometrySample, HeightBlend, Layer, Projection, Recipe, Surface,
};
pub use library::{render_thumbnail, MaterialEntry, MaterialLibrary, Origin, Provenance, Thumbnail};
pub use masks::{CombineOp, Mask, MaskContext};
pub use mesh::Mesh;
pub use paint::{surface_uv, Brush, Dab, PaintChannels, PaintLayer, PaintStroke, StrokePoint};
pub use self::png::{decode_png, decode_png_rgba, encode_png, encode_png_with, write_png, DecodedPng, PngColor};
pub use sets::{LayerOverride, PieceSet, TextureProject};

/// User-facing errors (messages in Spanish).
#[derive(Debug, thiserror::Error)]
pub enum TexturingError {
    #[error("índice de capa fuera de rango: {0}")]
    LayerIndex(usize),
    #[error("no existe una capa llamada «{0}»")]
    LayerName(String),
    #[error("no existe el conjunto «{0}»")]
    SetName(String),
    #[error("resolución no válida: {0}x{1}")]
    Resolution(u32, u32),
    #[error("la malla no es válida: {0}")]
    Mesh(String),
    #[error("identificador de material no válido: «{0}»")]
    MaterialId(String),
    #[error("no se encontró el material «{0}» en la biblioteca")]
    MaterialMissing(String),
    #[error("error de lectura/escritura: {0}")]
    Io(#[from] std::io::Error),
    #[error("error de formato JSON: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, TexturingError>;
