//! Verification of the engine's external wire and generated TypeScript contracts.

#[cfg(feature = "ts")]
mod typescript;
#[cfg(feature = "wire")]
mod wire;
