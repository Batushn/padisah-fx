//! Padisah Saturator: a saturator with four characters.
//!
//! [`dsp`] is the sound and has no dependencies beyond `padisah-fx-dsp`; build
//! with `default-features = false` to use only that. The `plugin` feature
//! adds the CLAP/VST3 plugin and its editor.

// nih_export_vst3!'s expansion trips this lint upstream
#![allow(semicolon_in_expressions_from_non_local_macros)]

pub mod dsp;
pub mod presets;
pub mod pep;

#[cfg(feature = "plugin")]
mod editor;
#[cfg(feature = "plugin")]
mod mascot;
#[cfg(feature = "plugin")]
mod plugin;

#[cfg(feature = "plugin")]
pub use plugin::Saturator;
