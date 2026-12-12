//! Video sequences (plan §7.2): a rational clock shared with the animator,
//! lanes, composition, audio mix, codecs as an external process, cancellable
//! export and what Roblox needs. No GUI toolkit here.

pub mod audio;
pub mod deliver;
pub mod export;
pub mod expr;
pub mod flow;
pub mod media;
pub mod ops;
pub mod otio;
pub mod seq;
pub mod stage;
pub mod time;
pub mod xmeml;

pub use seq::{Item, Prop, Sequence, What};
pub use stage::Stage;
pub use time::{Rate, Ticks, PER_SECOND};
