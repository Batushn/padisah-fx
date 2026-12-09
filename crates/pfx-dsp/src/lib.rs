//! Shared DSP building blocks of the Padisah FX plugins.
//!
//! Nothing here allocates after construction, so every type can run on an
//! audio thread. The plugins build on these and are usable without a plugin
//! host too (Padisah links them directly).

pub mod delay;
pub mod effect;
pub mod filter;
pub mod oversample;
pub mod preset;
pub mod smooth;

/// Decibels to linear gain.
#[inline]
pub fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db * 0.05)
}

/// Linear gain to decibels, floored at -120 dB.
#[inline]
pub fn gain_to_db(g: f32) -> f32 {
    20.0 * g.max(1e-6).log10()
}

/// Flush values too small to matter to zero, so feedback paths never fall
/// into slow denormal arithmetic.
#[inline]
pub fn undenormal(x: f32) -> f32 {
    if x.abs() < 1e-20 {
        0.0
    } else {
        x
    }
}
