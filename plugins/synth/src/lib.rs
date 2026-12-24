//! Padisah Synth: three oscillators that play wavetables, samples,
//! multisampled instruments, grains and spectra, two filters, ten LFOs, a
//! 64-line matrix, an arpeggiator and three effect racks with every Padisah
//! FX effect in them. It opens Serum 2 presets.
//!
//! [`engine`] is the sound; it plays a [`program::Program`] made from a
//! [`patch::Patch`]. [`serum`] reads Serum's files into patches. Build with
//! `default-features = false` to use only that. The `plugin` feature adds
//! the CLAP/VST3 instrument and its editor.

// nih_export_vst3!'s expansion trips this lint upstream
#![allow(semicolon_in_expressions_from_non_local_macros)]

pub mod engine;
pub mod files;
pub mod fx;
pub mod instruments;
pub mod library;
pub mod link;
pub mod names;
pub mod patch;
pub mod presets;
pub mod program;
pub mod sample;
pub mod serum;
pub mod spec;
pub mod tweak;
pub mod vary;
pub mod wave;

#[cfg(feature = "plugin")]
mod editor;
#[cfg(feature = "plugin")]
mod plugin;

#[cfg(feature = "plugin")]
pub use plugin::PadisahSynth;
