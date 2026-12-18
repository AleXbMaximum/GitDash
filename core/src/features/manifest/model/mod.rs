//! What a manifest holds, and how it is written down.
//!
//! `tsv` is the file format. `entries` decides which repositories a manifest can describe at
//! all — pure policy with no format in it, because every one of its rules is about what a
//! restore could rebuild rather than about columns.

pub(crate) mod entries;
pub(crate) mod tsv;
