//! Graphic documents (plan §6): vector shapes, text, images, brush paint,
//! linked outputs and atlases. No GUI toolkit here.

pub mod brush;
pub mod derive;
pub mod develop;
pub mod editorial;
pub mod effects;
pub mod eps;
pub mod from_ui;
pub mod geom;
pub mod ops;
pub mod pdf;
pub mod presets;
pub mod render;
pub mod schema;
pub mod spatial;
pub mod svg;
pub mod temporal;
pub mod text;
pub mod trace;

pub use vello_cpu::kurbo;
