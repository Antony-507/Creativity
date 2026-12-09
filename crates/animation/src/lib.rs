//! Rig animation (plan §7): clips over Motor6D and Bone rigs, layers,
//! constraints, retargeting, several rigs, bake and Roblox data. No GUI toolkit here.

pub mod clip;
pub mod diagnose;
pub mod ease;
pub mod eval;
pub mod export;
pub mod fit;
pub mod flow;
pub mod ik;
pub mod mix;
pub mod ops;
pub mod retarget;
pub mod studio;
pub mod template;

pub use clip::{Bound, Clip, Key, Kind, Track};
