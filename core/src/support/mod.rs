//! The bottom layer: generic pieces that depend on no other module in this crate.
//!
//! This is where most of the zero-dependency policy lands — `json` and `pool` are just
//! the small slices of serde_json and rayon we actually use, and writing them ourselves
//! beats dragging in a dependency tree.

pub mod json;
pub mod lock;
pub mod log;
pub mod notify;
pub mod path;
pub mod pool;
pub mod term;
pub mod text;
pub mod time;
