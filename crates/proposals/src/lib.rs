//! Implementaciones propias que unen texturas, partículas y Studio (Parte D: C01–C03, C05–C08).
pub mod c01_mask_emit;
pub mod c02_wear;
pub mod c03_transfer;
pub mod c04_marker_fx;
pub mod c05_compare;
pub mod c06_provenance;
pub mod c07_reduce;
pub mod c08_operators;

pub use c01_mask_emit::*;
pub use c02_wear::*;
pub use c03_transfer::*;
pub use c04_marker_fx::*;
pub use c05_compare::*;
pub use c06_provenance::*;
pub use c07_reduce::*;
pub use c08_operators::*;

/// User-facing errors (messages in Spanish).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum ProposalError {
    Invalid(String),
    NotFound(String),
    NotAccepted,
}

impl std::fmt::Display for ProposalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProposalError::Invalid(m) => write!(f, "dato no válido: {m}"),
            ProposalError::NotFound(m) => write!(f, "no encontrado: {m}"),
            ProposalError::NotAccepted => write!(f, "la sugerencia aún no ha sido aceptada"),
        }
    }
}
impl std::error::Error for ProposalError {}
pub type Result<T> = std::result::Result<T, ProposalError>;

/// Bilinear-free nearest sample of a UV map (row 0 is v = 1).
pub(crate) fn sample_map(map: &creativity_texturing::Map<f32>, uv: [f32; 2]) -> f32 {
    if map.width == 0 || map.height == 0 { return 0.0; }
    let x = (uv[0].clamp(0.0, 1.0) * (map.width - 1) as f32).round() as u32;
    let y = ((1.0 - uv[1].clamp(0.0, 1.0)) * (map.height - 1) as f32).round() as u32;
    map.get(x, y)
}
