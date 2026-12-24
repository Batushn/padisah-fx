//! The Padisah FX family. Every effect has its own colour and its own
//! mascot; the poster layout is shared.
//!
//! | Effect     | Colour     | Mascot                                   |
//! |------------|------------|------------------------------------------|
//! | Saturator  | tomato     | Pep, a habanero                           |
//! | EQ         | teal       | Trill, a bird with a tuning-fork tail     |
//! | Compressor | grape      | Squeeze, an accordion that squeezes       |
//! | Limiter    | navy       | Brick, a stout little wall                |
//! | Reverb     | sky        | Puff, a cloud that echoes                 |
//! | Delay      | mint       | Loop, a snail that repeats itself         |
//! | Synth      | marigold   | Tweak, an octopus with eight knobs        |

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
pub const TEAL_DESK: Palette = Palette::new([20, 118, 140], BONE, INK);
pub const TEAL_VALVE: Palette = Palette::new([44, 124, 104], BONE, INK);
/// Compressor: grape, with a shade per character.
pub const GRAPE: Palette = Palette::new([110, 62, 184], BONE, INK);
pub const GRAPE_SOFT: Palette = Palette::new([126, 82, 178], BONE, INK);
pub const GRAPE_HOT: Palette = Palette::new([150, 46, 152], BONE, INK);
pub const GRAPE_DEEP: Palette = Palette::new([82, 56, 162], BONE, INK);
pub const NAVY: Palette = Palette::new([30, 46, 110], BONE, INK);
pub const NAVY_PUNCH: Palette = Palette::new([52, 40, 122], BONE, INK);
pub const NAVY_LOUD: Palette = Palette::new([22, 58, 102], BONE, INK);
/// Reverb: sky, with a shade per mode.
pub const SKY: Palette = Palette::new([62, 140, 228], BONE, INK);
pub const SKY_DEEP: Palette = Palette::new([44, 108, 204], BONE, INK);
pub const SKY_STEEL: Palette = Palette::new([72, 118, 168], BONE, INK);
pub const SKY_LILAC: Palette = Palette::new([116, 128, 226], BONE, INK);
/// Delay: mint, with a shade per mode.
pub const MINT: Palette = Palette::new([40, 160, 118], BONE, INK);
pub const MINT_TAPE: Palette = Palette::new([74, 146, 92], BONE, INK);
pub const MINT_DEEP: Palette = Palette::new([24, 128, 108], BONE, INK);
pub const MINT_DUB: Palette = Palette::new([22, 104, 118], BONE, INK);
/// Synth: marigold, printed in ink instead of bone, with red for whatever
/// moves.
pub const MARIGOLD: Palette = Palette::new([244, 182, 50], INK, [190, 38, 30]);
