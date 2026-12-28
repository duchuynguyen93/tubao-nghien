//! The open workbook without a window. Nothing here knows about GPUI.
//!
//! Lengths are screen pixels (96 dpi pixels times the sheet's zoom), as `f64` until something
//! is positioned relative to the window.

pub mod agent;
pub mod book;
pub mod bridge;
pub mod cells;
mod copy;
pub mod draft;
mod edit;
mod errors;
mod external;
pub mod gate;
pub mod geometry;
mod look;
pub mod merges;
pub mod missing;
pub mod navigate;
pub mod offsets;
pub mod recovery;
pub mod save;
pub mod settings;
pub mod shift;
pub mod stats;
mod text;
mod values;

pub use agent::AgentReply;
pub use book::Book;
pub use copy::CopyJob;
pub use draft::Draft;
