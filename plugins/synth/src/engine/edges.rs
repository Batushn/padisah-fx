//! Rounds off the corners a warp cuts into a wave. The tables hold nothing
//! above the audible band, but a jump (Sync starting over, Flip turning the
//! wave) or a kink (Mirror turning round) holds every frequency there is,
//! and what lies above the sample rate folds back as a rasp. Knowing where
//! between two samples a corner falls, the part of it that would fold can
//! be taken off: the difference between the corner and the same corner
//! seen through a cubic B-spline, four samples wide.
//!
//! That takes two samples from before the corner, so the wave comes out
//! [`LATE`] samples late.

use super::MAX_BLOCK;

pub const LATE: usize = 2;

/// What the corners of a block add to it, and to the start of the next.
pub struct Corners([f32; MAX_BLOCK + LATE + 2]);

/// A jump of 1, seen through the spline, `t` samples from it (-1..0).
fn step_near(t: f32) -> f32 {
    0.5 + t * (2.0 / 3.0 - t * t * (1.0 / 3.0 + t * 0.125))
}

/// The same for a bend of 1 per sample.
fn ramp_near(t: f32) -> f32 {
    7.0 / 30.0 + t * (0.5 + t * (1.0 / 3.0 - t * t * (1.0 / 12.0 + t * 0.025)))
}

impl Corners {
    pub fn new() -> Self {
        Self([0.0; MAX_BLOCK + LATE + 2])
    }

    /// A corner `d` samples (0..1) before sample `i`: the wave jumps by
    /// `jump` and turns by `bend` per sample.
    #[inline]
    pub fn add(&mut self, i: usize, d: f32, jump: f32, bend: f32) {
        let e = 1.0 - d;
        let (d4, e4) = (d * d * d * d / 24.0, e * e * e * e / 24.0);
        let c = &mut self.0[i..i + 4];
        c[0] += jump * d4 + bend * d4 * d * 0.2;
        c[1] += jump * step_near(-e) + bend * ramp_near(-e);
        c[2] += -jump * step_near(-d) + bend * ramp_near(-d);
        c[3] += -jump * e4 + bend * e4 * e * 0.2;
    }
}

/// The end of a block, waiting for the corners of the next.
#[derive(Clone, Copy, Default)]
pub struct Tail([f32; LATE + 1]);

impl Tail {
    /// Puts the corners in, and what is left of the last block before it.
    pub fn round(&mut self, y: &mut [f32], corners: &Corners) {
        let n = y.len();
        let mut all = [0.0f32; MAX_BLOCK + LATE + 2];
        all[LATE..LATE + n].copy_from_slice(y);
        for (a, c) in all.iter_mut().zip(&corners.0) {
            *a += c;
        }
        for (a, t) in all.iter_mut().zip(&self.0) {
            *a += t;
        }
        y.copy_from_slice(&all[..n]);
        self.0.copy_from_slice(&all[n..n + LATE + 1]);
    }

    /// The same without corners.
    pub fn wait(&mut self, y: &mut [f32]) {
        let n = y.len();
        if n <= LATE {
            return self.round(y, &Corners::new());
        }
        let [a, b, c] = self.0;
        self.0 = [y[n - 2], y[n - 1], 0.0];
        y.copy_within(..n - LATE, LATE);
        (y[0], y[1]) = (a, b);
        y[2] += c;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    /// The spline's own pieces meet, and a square and a triangle made of
    /// corners lose what folds.
    #[test]
    fn corners_stop_folding() {
        assert!((step_near(-1.0) - 1.0 / 24.0).abs() < 1e-6 && (ramp_near(-1.0) - 1.0 / 120.0).abs() < 1e-6);
        // 63 cycles in 1024 samples: everything that folds lands between the harmonics
        let (n, cycles) = (1024usize, 63.0f64);
        let power = |y: &[f32], k: usize| {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (i, v) in y.iter().enumerate() {
                let a = TAU * (i * k % n) as f64 / n as f64;
                re += *v as f64 * a.cos();
                im += *v as f64 * a.sin();
            }
            re * re + im * im
        };
        for (square, most) in [(true, -62.0), (false, -72.0)] {
            let (mut raw, mut clean) = (Vec::new(), Vec::new());
            let mut tail = Tail::default();
            for b in 0..(2 * n) / 32 {
                let mut y = [0.0f32; 32];
                let mut c = Corners::new();
                for (i, v) in y.iter_mut().enumerate() {
                    let step = cycles / n as f64;
                    let p = ((b * 32 + i) as f64 * step + 0.013).fract();
                    *v = if square { if p < 0.5 { 1.0 } else { -1.0 } } else { 1.0 - 4.0 * (p - 0.5).abs() } as f32;
                    for (at, sign) in [(0.0, 1.0f32), (0.5, -1.0)] {
                        let d = (p - at).rem_euclid(1.0) / step;
                        if d < 1.0 {
                            let (jump, bend) = if square { (2.0 * sign, 0.0) } else { (0.0, 8.0 * step as f32 * sign) };
                            c.add(i, d as f32, jump, bend);
                        }
                    }
                }
                raw.extend(y);
                tail.round(&mut y, &c);
                clean.extend(y);
            }
            // below a fifth of the rate, which is 20 kHz at 96 kHz
            let fold = |y: &[f32]| {
                let y = &y[n..];
                let bad: f64 = (1..n / 5).filter(|k| k % 63 != 0).map(|k| power(y, k)).sum();
                10.0 * (bad / power(y, 63)).log10()
            };
            let (a, b) = (fold(&raw), fold(&clean));
            println!("square {square}: {a:.1} dB, then {b:.1} dB");
            assert!(b < most && b < a - 20.0, "{square}: {a} {b}");
        }
    }
}
