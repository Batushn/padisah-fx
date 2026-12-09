//! Padisah Limiter: a look-ahead brickwall limiter with true peak and a
//! loudness meter.
//!
//! [`dsp`] is the sound with no dependencies beyond `padisah-fx-dsp`; build
//! with `default-features = false` to use only that. The `plugin` feature
//! adds the CLAP/VST3 plugin and its editor. [`brick`] draws Brick, the
//! mascot.

// nih_export_vst3!'s expansion trips this lint upstream
#![allow(semicolon_in_expressions_from_non_local_macros)]

pub mod dsp;
pub mod presets;
pub mod brick;

#[cfg(feature = "plugin")]
mod editor;
#[cfg(feature = "plugin")]
mod mascot;
#[cfg(feature = "plugin")]
mod plugin;

#[cfg(feature = "plugin")]
pub use plugin::Limiter;
