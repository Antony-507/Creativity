//! Optional local inference (plan §9.2, C022).
//!
//! * A model is a *package*: `model.onnx` plus `model.json` with checksum,
//!   licence, origin, pre/post-processing and the input/output schema.
//! * Nothing runs until the user enables assistance ([`Settings`]); nothing is
//!   ever downloaded by this crate.
//! * Inference is pure Rust ([tract](https://github.com/sonos/tract)) on the
//!   CPU, tile by tile, so a job can be cancelled between tiles.
//! * A result is a [`Suggestion`]: it records which resource, model and
//!   parameters produced it and changes the document only when accepted,
//!   through ordinary (undoable) commands.

mod package;
mod run;
mod sample;
mod suggest;

pub use package::{ModelManifest, ModelPackage, ModelReport, Preprocess, Registry, Settings, Task, MANIFEST, MODEL};
pub use run::{apply_mask, segment, MAX_SIDE};
pub use sample::{sample_model, write_sample_package, SAMPLE_ID};
pub use suggest::{accept_command, Status, Suggestion, Suggestions, SUGGESTIONS};

/// Version of the inference runtime, recorded in reports and suggestions.
pub const RUNTIME: &str = "tract-onnx 0.23 (CPU)";

/// Error shown when assistance is used while disabled.
pub const DISABLED: &str = "La asistencia local está desactivada; actívala para usar modelos ONNX";
