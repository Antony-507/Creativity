//! UI design on top of the document: layout preview, components, tokens,
//! responsive rehearsal, templates, Luau contract and Figma import. No GUI
//! toolkit here, so the desktop app, the CLI and MCP share it.

pub mod arrange;
pub mod autolayout;
pub mod code;
pub mod figma;
pub mod layout;
pub mod luau;
pub mod merge;
pub mod ops;
pub mod prototype;
pub mod rehearsal;
pub mod templates;
