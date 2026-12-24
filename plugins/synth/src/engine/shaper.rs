//! Waveshapers, shared by the oscillators' distortion warps and the
//! distortion effect.

use crate::names::{DistMode, Warp};
use std::f32::consts::PI;

/// A cheap, close `tanh`.
#[inline(always)]
pub fn sat(x: f32) -> f32 {
    let x = x.clamp(-4.97, 4.97);
    let s = x * x;
    x * (135135.0 + s * (17325.0 + s * (378.0 + s))) / (135135.0 + s * (62370.0 + s * (3150.0 + s * 28.0)))
}

/// `sin` of `x` turns, any range.
#[inline(always)]
pub fn sin_turn(x: f32) -> f32 {
    let x = x - (x + 0.5).floor();
    // to a quarter and back, where few terms do
    let z = (0.25 - (x.abs() - 0.25).abs()).copysign(x) * std::f32::consts::TAU;
    let z2 = z * z;
    z * (0.999_996_6 + z2 * (-0.166_648_24 + z2 * (0.008_306_29 - z2 * 0.000_183_63)))
}

#[inline(always)]
fn fold_linear(x: f32) -> f32 {
    let t = (x + 1.0) * 0.25;
    let t = t - t.floor();
    1.0 - (t * 4.0 - 2.0).abs()
}

/// The shaper behind a distortion warp.
pub fn of_warp(w: Warp) -> Option<DistMode> {
    Some(match w {
        Warp::Tube => DistMode::Tube,
        Warp::SoftClip => DistMode::SoftClip,
        Warp::HardClip => DistMode::HardClip,
        Warp::Diode1 => DistMode::Diode1,
        Warp::Diode2 => DistMode::Diode2,
        Warp::LinFold => DistMode::LinFold,
        Warp::SinFold => DistMode::SinFold,
        Warp::ZeroSquare => DistMode::ZeroSquare,
        Warp::Asym => DistMode::Asym,
        Warp::Rectify => DistMode::Rectify,
        Warp::SineShaper => DistMode::SineShaper,
        Warp::StompBox => DistMode::StompBox,
        Warp::TapeSat => DistMode::TapeSat,
        Warp::SoftSat => DistMode::SoftSat,
        _ => return None,
    })
}

/// How hard a mode drives its curve at a knob position (0..1).
#[inline]
pub fn drive(mode: DistMode, d: f32) -> f32 {
    let d = d.clamp(0.0, 1.0);
    match mode {
        DistMode::HardClip => 1.0 + 4.0 * d * d * d,
        DistMode::LinFold | DistMode::SinFold | DistMode::SineShaper => 1.0 + 11.0 * d,
        DistMode::Rectify | DistMode::ZeroSquare | DistMode::Asym => 1.0 + 9.0 * d,
        DistMode::Diode1 | DistMode::Diode2 => 1.0 + 7.0 * d * d,
        DistMode::StompBox | DistMode::Overdrive => 1.0 + 30.0 * d * d,
        DistMode::TapeSat | DistMode::SoftSat => 1.0 + 5.0 * d,
        _ => 1.0 + 12.0 * d * d,
    }
}

/// One sample through a curve. `g` is [`drive`], `d` the knob itself.
#[inline]
pub fn shape(mode: DistMode, x: f32, g: f32, d: f32) -> f32 {
    match mode {
        DistMode::Tube => {
            // softer on top than below
            let u = x * g;
            if u >= 0.0 {
                sat(u)
            } else {
                let v = u * (1.0 - 0.35 * d);
                v / (1.0 + v * v).sqrt() * (1.0 - 0.1 * d)
            }
        }
        DistMode::SoftClip => {
            let u = (x * g * 0.75).clamp(-1.0, 1.0);
            1.5 * u - 0.5 * u * u * u
        }
        DistMode::HardClip => (x * g).clamp(-1.0, 1.0),
        DistMode::Diode1 => {
            let u = x * g;
            let a = u.abs();
            u.signum() * (1.0 - (-2.2 * a).exp())
        }
        DistMode::Diode2 => {
            let u = (x * g).clamp(-1.0, 1.0);
            (u * PI * 0.5).sin()
        }
        DistMode::LinFold => fold_linear(x * g),
        DistMode::SinFold => (x * g * PI * 0.5).sin(),
        DistMode::ZeroSquare => {
            let u = x * g;
            let gate = 0.18 * d;
            let a = (u.abs() - gate).max(0.0);
            u.signum() * sat(a * (1.0 + 5.0 * d))
        }
        DistMode::Asym => {
            let u = x * g;
            if u > 0.0 {
                sat(u * (1.0 + d))
            } else {
                u / (1.0 - 0.7 * u)
            }
        }
        DistMode::Rectify => {
            let u = sat(x * g);
            // the lower half turns up as the drive opens
            if u < 0.0 {
                u * (1.0 - 2.0 * d)
            } else {
                u
            }
        }
        DistMode::SineShaper => {
            let s = sin_turn(x * (0.25 + d));
            x + (s - x) * (4.0 * d).min(1.0)
        }
        DistMode::StompBox => {
            let u = x * g + 0.12 * d;
            u / (1.0 + u.abs()) * 1.3 - 0.1 * d
        }
        DistMode::TapeSat => {
            let u = x * g * 0.8;
            let y = sat(u);
            y - 0.06 * y * y * d
        }
        DistMode::SoftSat => {
            let u = x * g * 0.7;
            u / (1.0 + u * u).sqrt()
        }
        DistMode::Overdrive => {
            let u = x * g;
            let a = u.abs();
            let y = if a < 1.0 / 3.0 {
                2.0 * a
            } else if a < 2.0 / 3.0 {
                (3.0 - (2.0 - 3.0 * a) * (2.0 - 3.0 * a)) / 3.0
            } else {
                1.0
            };
            u.signum() * y
        }
        // these work on time or on drawn curves; the effect handles them
        DistMode::Downsample | DistMode::XShaper | DistMode::XShaperAsym => x,
    }
}

/// Level out against level in, in dB, for a saw at -17 dBFS RMS with the
/// drive at 0, 25, 50, 66, 75 and 100%: how loud each mode is meant to be.
fn target(mode: DistMode) -> Option<[f32; 6]> {
    Some(match mode {
        DistMode::Tube => [-6.0, -4.3, -2.0, -0.1, 1.1, 7.3],
        DistMode::SoftClip => [-6.0, -5.6, -3.3, -0.7, 0.8, 4.3],
        DistMode::HardClip => [-6.0, -5.5, -2.5, 0.6, 2.5, 6.0],
        DistMode::Diode1 => [5.0, 5.1, 5.9, 6.5, 6.7, 7.3],
        DistMode::Diode2 => [5.6, 5.6, 5.4, 5.1, 5.0, 4.8],
        DistMode::ZeroSquare => [-6.1, 0.7, 4.6, 6.1, 6.8, 7.6],
        DistMode::Asym => [-4.4, 1.1, 5.2, 6.2, 6.4, 6.7],
        DistMode::Rectify => [-6.0, 1.0, 6.4, 7.1, 7.4, 7.7],
        DistMode::StompBox | DistMode::Overdrive => [-6.0, 2.5, 4.5, 5.0, 5.1, 5.5],
        DistMode::TapeSat | DistMode::SoftSat => [-6.0, -1.2, 1.6, 2.5, 2.8, 3.5],
        DistMode::LinFold | DistMode::SinFold | DistMode::SineShaper => [-6.0, 3.0, 3.5, 3.5, 3.5, 3.5],
        DistMode::Downsample | DistMode::XShaper | DistMode::XShaperAsym => return None,
    })
}

const KNOBS: [f32; 6] = [0.0, 0.25, 0.5, 0.66, 0.75, 1.0];

/// The gain after a mode's curve that puts it at its intended level.
pub fn makeup(mode: DistMode, d: f32) -> f32 {
    use std::sync::OnceLock;
    static TABLE: OnceLock<Vec<[f32; 6]>> = OnceLock::new();
    let t = TABLE.get_or_init(|| {
        DistMode::ALL
            .iter()
            .map(|m| {
                let Some(want) = target(*m) else { return [-6.0; 6] };
                std::array::from_fn(|i| {
                    // a saw of -17 dBFS RMS
                    let peak = 10f32.powf(-17.0 / 20.0) * 3f32.sqrt();
                    let g = drive(*m, KNOBS[i]);
                    let n = 512;
                    let y: Vec<f32> = (0..n).map(|k| shape(*m, (k as f32 / n as f32 * 2.0 - 1.0) * peak, g, KNOBS[i])).collect();
                    let mean = y.iter().sum::<f32>() / n as f32;
                    let rms = (y.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / n as f32).sqrt();
                    want[i] - 17.0 - 20.0 * rms.max(1e-6).log10()
                })
            })
            .collect()
    });
    let t = &t[mode.index()];
    let d = d.clamp(0.0, 1.0);
    let i = KNOBS.iter().rposition(|k| d >= *k).unwrap_or(0).min(4);
    let f = (d - KNOBS[i]) / (KNOBS[i + 1] - KNOBS[i]);
    10f32.powf((t[i] + (t[i + 1] - t[i]) * f) / 20.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_stay_finite_and_close_to_their_reference() {
        for i in -400..400 {
            let x = i as f32 / 40.0;
            assert!((sat(x) - x.tanh()).abs() < 2e-3, "{x}");
            assert!((sin_turn(x) - (x * std::f32::consts::TAU).sin()).abs() < 2e-5, "{x}");
        }
        for m in DistMode::ALL {
            for k in 0..=10 {
                let d = k as f32 / 10.0;
                let g = drive(*m, d);
                for i in -100..=100 {
                    let y = shape(*m, i as f32 / 25.0, g, d);
                    assert!(y.is_finite() && y.abs() <= 4.6, "{m:?} {d} {i}: {y}");
                }
                assert!(makeup(*m, d).is_finite());
            }
        }
    }
}
