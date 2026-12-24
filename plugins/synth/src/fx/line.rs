//! A delay line with a smooth fractional read, and the slow oscillator the
//! moving effects share.

use padisah_fx_dsp::undenormal;

/// Points a fractional read looks at, and the fractions kept ready.
const TAPS: usize = 12;
const PHASES: usize = 128;

type Sinc = [[f32; TAPS]; PHASES + 1];

/// The weights of the neighbours, oldest first, that come closest to a delay
/// of every fraction, the lows weighing most: within -80 dB up to 8 kHz and
/// -48 dB at 15 kHz, where a cubic is 12 dB off and makes moving delays dull.
fn sinc() -> &'static Sinc {
    static T: std::sync::OnceLock<Box<Sinc>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        const BANDS: usize = 80;
        let mut t = Box::new([[0.0; TAPS]; PHASES + 1]);
        for (k, row) in t.iter_mut().enumerate() {
            let f = k as f64 / PHASES as f64;
            // where each sample lies from the point asked for
            let x: [f64; TAPS] = std::array::from_fn(|j| f - (TAPS as f64 / 2.0 - j as f64));
            // least squares over frequency, as a set of linear equations
            let mut a = [[0.0f64; TAPS + 1]; TAPS];
            for b in 0..BANDS {
                let w = std::f64::consts::PI * 17.0 / 24.0 * b as f64 / (BANDS - 1) as f64;
                let g = (0.001 + (w / 2.2).powi(4)).powi(-2);
                for i in 0..TAPS {
                    for j in 0..TAPS {
                        a[i][j] += g * (w * (x[i] - x[j])).cos();
                    }
                    a[i][TAPS] += g * (w * x[i]).cos();
                }
            }
            for i in 0..TAPS {
                let top = (i..TAPS).max_by(|p, q| a[*p][i].abs().total_cmp(&a[*q][i].abs())).unwrap();
                a.swap(i, top);
                let line = a[i];
                for r in a.iter_mut().skip(i + 1) {
                    let m = r[i] / line[i];
                    r.iter_mut().zip(line).for_each(|(v, l)| *v -= m * l);
                }
            }
            let mut c = [0.0f64; TAPS];
            for i in (0..TAPS).rev() {
                let known: f64 = (i + 1..TAPS).map(|j| a[i][j] * c[j]).sum();
                c[i] = (a[i][TAPS] - known) / a[i][i];
            }
            let sum: f64 = c.iter().sum();
            row.iter_mut().zip(c).for_each(|(r, c)| *r = (c / sum) as f32);
        }
        t
    })
}

pub struct Line {
    sinc: &'static Sinc,
    buf: Vec<f32>,
    mask: usize,
    pos: usize,
}

impl Line {
    pub fn new(max: usize) -> Self {
        let n = (max + 2 * TAPS).next_power_of_two();
        Self { sinc: sinc(), buf: vec![0.0; n], mask: n - 1, pos: 0 }
    }

    pub fn max(&self) -> f32 {
        (self.mask - TAPS) as f32
    }

    #[inline(always)]
    pub fn write(&mut self, x: f32) {
        self.buf[self.pos] = undenormal(x);
        self.pos = (self.pos + 1) & self.mask;
    }

    /// What was written `d` samples ago (1 is the newest, 6 the least).
    #[inline(always)]
    pub fn read(&self, d: f32) -> f32 {
        let d = d.clamp(TAPS as f32 / 2.0, self.max());
        let i = d as usize;
        let x = (d - i as f32) * PHASES as f32;
        let k = (x as usize).min(PHASES - 1);
        let t = x - k as f32;
        let (a, b) = (&self.sinc[k], &self.sinc[k + 1]);
        let from = self.pos.wrapping_sub(i + TAPS / 2) & self.mask;
        let mut y = [0.0f32; TAPS];
        if from + TAPS <= self.buf.len() {
            y.copy_from_slice(&self.buf[from..from + TAPS]);
        } else {
            for (j, y) in y.iter_mut().enumerate() {
                *y = self.buf[(from + j) & self.mask];
            }
        }
        let mut sum = 0.0;
        for j in 0..TAPS {
            sum += y[j] * (a[j] + (b[j] - a[j]) * t);
        }
        sum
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A sine read between the samples keeps its level and its shape.
    #[test]
    fn fractional_reads_are_clean() {
        for (hz, most) in [(100.0f32, -90.0), (1000.0, -90.0), (8000.0, -72.0), (15000.0, -45.0)] {
            let w = std::f32::consts::TAU * hz / 48000.0;
            let mut l = Line::new(64);
            (0..200).for_each(|i| l.write((w * i as f32).sin()));
            let mut worst = 0.0f32;
            for k in 0..997 {
                let d = 6.0 + k as f32 * 0.01;
                // the newest is one sample ago
                let want = (w * (200.0 - d)).sin();
                worst = worst.max((l.read(d) - want).abs());
            }
            assert!(20.0 * worst.log10() < most, "{hz} Hz: {} dB", 20.0 * worst.log10());
        }
    }
}
