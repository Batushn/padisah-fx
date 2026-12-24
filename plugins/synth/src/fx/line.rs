//! A delay line with a smooth fractional read, and the slow oscillator the
//! moving effects share.

use padisah_fx_dsp::undenormal;

pub struct Line {
    buf: Vec<f32>,
    mask: usize,
    pos: usize,
}

impl Line {
    pub fn new(max: usize) -> Self {
        let n = (max + 8).next_power_of_two();
        Self { buf: vec![0.0; n], mask: n - 1, pos: 0 }
    }

    pub fn max(&self) -> f32 {
        (self.mask - 4) as f32
    }

    #[inline(always)]
    pub fn write(&mut self, x: f32) {
        self.buf[self.pos] = undenormal(x);
        self.pos = (self.pos + 1) & self.mask;
    }

    /// What was written `d` samples ago (1 is the newest).
    #[inline(always)]
    pub fn read(&self, d: f32) -> f32 {
        let d = d.clamp(2.0, self.max());
        let i = d as usize;
        let t = d - i as f32;
        let at = |k: usize| self.buf[self.pos.wrapping_sub(k) & self.mask];
        let (a, b, c, e) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        let c1 = 0.5 * (c - a);
        let c2 = a - 2.5 * b + 2.0 * c - 0.5 * e;
        let c3 = 0.5 * (e - a) + 1.5 * (b - c);
        ((c3 * t + c2) * t + c1) * t + b
    }

    pub fn clear(&mut self) {
        self.buf.fill(0.0);
    }
}

/// Phases of a rate knob, tempo-synced or not.
#[derive(Default, Clone, Copy)]
pub struct Sweep {
    pub phase: f32,
}

/// First knob step and length in beats of every synced rate.
const RATES: &[(u32, f32)] = &[
    (4, 96.0),
    (12, 128.0 * 2.0 / 3.0),
    (19, 64.0),
    (27, 48.0),
    (35, 64.0 * 2.0 / 3.0),
    (42, 32.0),
    (50, 24.0),
    (57, 32.0 * 2.0 / 3.0),
    (65, 16.0),
    (73, 12.0),
    (80, 16.0 * 2.0 / 3.0),
    (88, 8.0),
    (95, 6.0),
    (103, 8.0 * 2.0 / 3.0),
    (111, 4.0),
    (118, 3.0),
    (126, 4.0 * 2.0 / 3.0),
    (133, 2.0),
    (141, 1.5),
    (149, 2.0 * 2.0 / 3.0),
    (156, 1.0),
    (164, 0.75),
    (171, 2.0 / 3.0),
    (179, 0.5),
    (187, 0.375),
    (194, 1.0 / 3.0),
    (202, 0.25),
    (209, 0.1875),
    (217, 0.5 / 3.0),
    (225, 0.125),
];

/// Cycles per second of a rate knob.
pub fn rate_hz(hz: f32, sync: bool, tempo: f32) -> f32 {
    if !sync {
        return hz;
    }
    let step = ((hz / 20.0).max(0.0).powf(0.25) * 228.0).round() as u32;
    RATES.iter().rev().find(|r| step >= r.0).map_or(0.0, |r| tempo / 60.0 / r.1)
}

impl Sweep {
    /// Moves on by `n` samples and returns where it was and how far it goes
    /// in each.
    pub fn run(&mut self, hz: f32, n: usize, rate: f32) -> (f32, f32) {
        let from = self.phase;
        let inc = hz / rate;
        self.phase = (from + inc * n as f32).fract();
        (from, inc)
    }
}

/// A sine of `x` turns as 0..1.
#[inline(always)]
pub fn wave(x: f32) -> f32 {
    0.5 + 0.5 * crate::engine::shaper::sin_turn(x)
}
