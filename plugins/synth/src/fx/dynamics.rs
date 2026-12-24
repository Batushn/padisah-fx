//! The compressor, single and three-band.

use super::spec::comp;
use super::{FxTick, Unit};
use padisah_fx_dsp::filter::{Svf, SvfMode};
use padisah_fx_dsp::{db_to_gain, gain_to_db};

/// Threshold knob and its dB.
const THRESHOLD: [(f32, f32); 22] = [
    (0.0, 0.0),
    (0.048, -1.3),
    (0.096, -2.6),
    (0.145, -4.1),
    (0.193, -5.6),
    (0.241, -7.2),
    (0.289, -8.9),
    (0.338, -10.7),
    (0.386, -12.7),
    (0.434, -14.8),
    (0.482, -17.2),
    (0.531, -19.7),
    (0.579, -22.5),
    (0.627, -25.7),
    (0.675, -29.3),
    (0.724, -33.5),
    (0.772, -38.5),
    (0.82, -44.7),
    (0.868, -52.8),
    (0.917, -64.7),
    (0.965, -87.1),
    (1.0, -120.0),
];

pub fn threshold_db(k: f32) -> f32 {
    let i = THRESHOLD.iter().rposition(|t| k >= t.0).unwrap_or(0).min(THRESHOLD.len() - 2);
    let (a, b) = (THRESHOLD[i], THRESHOLD[i + 1]);
    a.1 + (b.1 - a.1) * ((k - a.0) / (b.0 - a.0)).clamp(0.0, 1.0)
}

pub struct Comp {
    rate: f32,
    level: [f32; 3],
    split: [[[Svf; 2]; 2]; 4],
    turn: [[Svf; 2]; 2],
    /// The gain reduction right now, in dB.
    pub now: f32,
}

impl Comp {
    pub fn new(rate: f32) -> Self {
        Self { rate, level: [0.0; 3], split: Default::default(), turn: Default::default(), now: 0.0 }
    }
}

impl Unit for Comp {
    fn process(&mut self, t: &FxTick, l: &mut [f32], r: &mut [f32]) {
        let v = t.v;
        let threshold = threshold_db(v[comp::THRESH]);
        let slope = v[comp::RATIO].clamp(0.0, 1.0);
        let coef = |ms: f32| 1.0 - (-1000.0 / (ms.max(0.05) * self.rate)).exp();
        let (up, down) = (coef(v[comp::ATTACK]), coef(v[comp::RELEASE]));
        let makeup = v[comp::GAIN];
        if v[comp::MULTI] < 0.5 {
            for i in 0..l.len() {
                let x = l[i].abs().max(r[i].abs());
                let e = &mut self.level[0];
                *e += (x - *e) * if x > *e { up } else { down };
                let db = gain_to_db(*e + 1e-7);
                let g = -slope * (db - threshold).max(0.0);
                self.now = g;
                let g = db_to_gain(g) * makeup;
                l[i] *= g;
                r[i] *= g;
            }
            return;
        }
        let q = std::f32::consts::FRAC_1_SQRT_2;
        let hz = [v[comp::X_LOW], v[comp::X_HIGH].max(v[comp::X_LOW] * 1.5)];
        for (k, hz) in hz.into_iter().enumerate() {
            for (m, mode) in [SvfMode::Lowpass, SvfMode::Highpass].into_iter().enumerate() {
                self.split[2 * k + m].iter_mut().flatten().for_each(|s| s.set(mode, hz, q, 0.0, self.rate));
                if k == 1 {
                    self.turn.iter_mut().for_each(|t| t[m].set(mode, hz, q, 0.0, self.rate));
                }
            }
        }
        // squeezed from both sides: loud parts down, quiet ones up
        let below = 0.25 + 0.55 * v[comp::BELOW];
        let trim = [v[comp::LOW] - 1.5, v[comp::MID] - 3.5, v[comp::HIGH] + 1.5].map(|d| db_to_gain(d + 3.0) * makeup);
        for i in 0..l.len() {
            let x = [l[i], r[i]];
            let mut bands = [[0.0f32; 2]; 3];
            for c in 0..2 {
                let mut run = |k: usize, x: f32| {
                    let [a, b] = &mut self.split[k][c];
                    b.process(a.process(x))
                };
                let (low, high) = (run(0, x[c]), run(1, x[c]));
                bands[1][c] = run(2, high);
                bands[2][c] = run(3, high);
                let [a, b] = &mut self.turn[c];
                bands[0][c] = a.process(low) + b.process(low);
            }
            let mut out = [0.0f32; 2];
            for (b, y) in bands.iter().enumerate() {
                let x = y[0].abs().max(y[1].abs());
                let e = &mut self.level[b];
                *e += (x - *e) * if x > *e { up } else { down };
                let db = gain_to_db(*e + 1e-7);
                let over = (db - threshold).max(0.0);
                let under = (threshold - 5.0 - db).max(0.0);
                // what is nearly silent stays that way
                let lift = (under * below).min(12.0) * ((db + 80.0) / 20.0).clamp(0.0, 1.0);
                let g = lift - slope * over;
                if b == 1 {
                    self.now = g;
                }
                let g = db_to_gain(g) * trim[b];
                out[0] += y[0] * g;
                out[1] += y[1] * g;
            }
            l[i] = out[0];
            r[i] = out[1];
        }
    }

    fn reset(&mut self) {
        self.level = [0.0; 3];
        self.split.iter_mut().flatten().flatten().for_each(|s| s.reset());
        self.turn.iter_mut().flatten().for_each(|s| s.reset());
    }
}
