//! The Padisah FX family. Every effect has its own colour and its own
//! mascot; the poster layout is shared.
//!
//! | Effect     | Colour     | Mascot                                   |
//! |------------|------------|------------------------------------------|
//! | Saturator  | tomato     | Pep, a habanero                           |
//! | EQ         | teal       | (planned) a tuning-fork bird              |
//! | Compressor | grape      | (planned) a squishy accordion             |
//! | Limiter    | navy       | (planned) a stout little wall             |
//! | Reverb     | sky        | (planned) a cloud that echoes              |
//! | Delay      | mint       | (planned) a snail that repeats itself     |

use crate::Palette;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Bone: type on the posters.
pub const BONE: [u8; 3] = [246, 240, 230];
/// Ink: near black with a little warmth, for drawn lines.
pub const INK: [u8; 3] = [28, 20, 24];

/// Saturator: tomato, with a shade per model.
pub const TOMATO: Palette = Palette::new([232, 72, 47], BONE, INK);
pub const TOMATO_DEEP: Palette = Palette::new([206, 52, 58], BONE, INK);
pub const TOMATO_BRICK: Palette = Palette::new([186, 74, 50], BONE, INK);
pub const TOMATO_HOT: Palette = Palette::new([242, 92, 34], BONE, INK);

pub const TEAL: Palette = Palette::new([18, 140, 138], BONE, INK);
pub const GRAPE: Palette = Palette::new([110, 62, 184], BONE, INK);
pub const NAVY: Palette = Palette::new([30, 46, 110], BONE, INK);
/// Reverb: sky, with a shade per mode.
pub const SKY: Palette = Palette::new([62, 140, 228], BONE, INK);
pub const SKY_DEEP: Palette = Palette::new([44, 108, 204], BONE, INK);
pub const SKY_STEEL: Palette = Palette::new([72, 118, 168], BONE, INK);
pub const SKY_LILAC: Palette = Palette::new([116, 128, 226], BONE, INK);
pub const MINT: Palette = Palette::new([70, 190, 140], INK, INK);
