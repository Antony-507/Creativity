//! EPS for Creativity.
//!
//! Adapted from `craft-eps` and `craft-ps` of craft-libs (MIT OR Apache-2.0,
//! commit 4844c8b): the container (DOS header, DSC comments, previews), the
//! PostScript interpreter, and the writer. The interpreter's PDF output was
//! replaced by [`read::out`], which keeps what the program paints as shapes.

#![allow(clippy::all, dead_code)]

pub mod container;
pub mod read;
pub mod write;
