//! The delay and the frequency shifter.

use super::line::Line;
use super::spec::{bode, delay};
use super::{FxTick, Unit};
use crate::engine::shaper::{sat, sin_turn};
use padisah_fx_dsp::filter::{Svf, SvfMode};
use padisah_fx_dsp::undenormal;

/// Longest echo: four bars at 60 with a dotted offset would be more, but
/// nobody waits that long.
const MAX_SECS: f32 = 12.0;

pub struct Echo {
    rate: f32,
    line: [Line; 2],
    /// Delay times gliding to where they should be, in samples.
    time: [f32; 2],
    band: [[Svf; 2]; 2],
    fresh: bool,
}

/// Beats of a synced time knob, stored as seconds.
pub fn echo_beats(secs: f32) -> f32 {
    [(0.007, 0.0625), (0.014, 0.125), (0.0295, 0.25), (0.065, 0.5), (0.11, 1.0), (0.1795, 2.0), (0.27, 4.0), (0.41, 8.0)].iter().find(|d| secs < d.0).map_or(16.0, |d| d.1)
}

/// The name of that division.
pub fn echo_name(secs: f32) -> &'static str {
    match echo_beats(secs) {
        b if b < 0.1 => "1/64",
        b if b < 0.2 => "1/32",
        b if b < 0.4 => "1/16",
        b if b < 0.8 => "1/8",
        b if b < 1.5 => "1/4",
        b if b < 3.0 => "1/2",
        b if b < 6.0 => "1 bar",
        b if b < 12.0 => "2 bars",
        _ => "4 bars",
    }
}

impl Echo {
    pub fn new(rate: f32) -> Self {
        Self { rate, line: std::array::from_fn(|_| Line::new((MAX_SECS * rate) as usize)), time: [0.0; 2], band: Default::default(), fresh: true }
    }
}

impl Unit for Echo {
    fn process(&mut self, t: &FxTick, l: &mut [f32], r: &mut [f32]) {
        let v = t.v;
        let secs = |time: f32, off: f32| if v[delay::SYNC] > 0.5 { echo_beats(time) * 60.0 / t.tempo * off } else { time * off };
        let a = secs(v[delay::LEFT], v[delay::OFF_L]);
        let b = if v[delay::LINK] > 0.5 { a } else { secs(v[delay::RIGHT], v[delay::OFF_R]) };
        let want = [a, b].map(|s| (s * self.rate).clamp(2.0, self.line[0].max()));
        if self.fresh {
            self.time = want;
            self.fresh = false;
        }
        // the band is centred on the frequency and as wide as the knob
        // says, in octaves
        let half = 2f32.powf(v[delay::BW] * 0.5);
        for band in &mut self.band {
            band[0].set(SvfMode::Highpass, (v[delay::FREQ] / half).max(5.0), 0.707, 0.0, self.rate);
            band[1].set(SvfMode::Lowpass, (v[delay::FREQ] * half).min(self.rate * 0.45), 0.707, 0.0, self.rate);
        }
        let feed = v[delay::FEED] / 100.0;
        let mode = v[delay::MODE].round() as usize;
        for i in 0..l.len() {
            for (now, want) in self.time.iter_mut().zip(want) {
                *now += (want - *now) * (3.0 / self.rate * 4.0).min(1.0);
            }
            let x = [l[i], r[i]];
            let mut y: [f32; 2] = std::array::from_fn(|c| self.line[c].read(self.time[c]));
            for (y, band) in y.iter_mut().zip(&mut self.band) {
                let up = band[0].process(*y);
                *y = band[1].process(up);
            }
            let soft = |v: f32| if v.abs() > 1.0 { sat(v * 0.5) * 2.0 } else { v };
            match mode {
                1 => {
                    // left first, then across and back
                    self.line[0].write(soft((x[0] + x[1]) * 0.5 + y[1] * feed));
                    self.line[1].write(soft(y[0]));
                }
                2 => {
                    self.line[0].write((x[0] + x[1]) * 0.5);
                    self.line[1].write(soft((x[0] + x[1]) * 0.5 * feed + y[1] * feed));
                }
                _ => {
                    self.line[0].write(soft(x[0] + y[0] * feed));
                    self.line[1].write(soft(x[1] + y[1] * feed));
                }
            }
            l[i] = y[0];
            r[i] = y[1];
        }
    }

    fn reset(&mut self) {
        self.line.iter_mut().for_each(|l| l.clear());
        self.band.iter_mut().flatten().for_each(|b| b.reset());
        self.fresh = true;
    }
}

/// Two chains of all-passes whose outputs stay a quarter turn apart.
#[derive(Clone, Copy, Default)]
struct Quarter {
    a: [[f32; 4]; 4],
    b: [[f32; 4]; 4],
    last: f32,
}

impl Quarter {
    const A: [f32; 4] = [0.692_387_8, 0.936_065_4, 0.988_229_5, 0.998_748_8];
    const B: [f32; 4] = [0.402_192_1, 0.856_171_1, 0.972_291_0, 0.995_288_5];

    #[inline(always)]
    fn chain(s: &mut [[f32; 4]; 4], k: &[f32; 4], mut x: f32) -> f32 {
        for (s, k) in s.iter_mut().zip(k) {
            // y[n] = k² (x[n] + y[n-2]) - x[n-2]
            let y = k * k * (x + s[3]) - s[1];
            *s = [x, s[0], undenormal(y), s[2]];
            x = y;
        }
        x
    }

    /// In phase and a quarter behind.
    #[inline(always)]
    fn process(&mut self, x: f32) -> (f32, f32) {
        let a = Self::chain(&mut self.a, &Self::A, self.last);
        let b = Self::chain(&mut self.b, &Self::B, x);
        self.last = x;
        (a, b)
    }
}

pub struct Bode {
    rate: f32,
    quarter: [Quarter; 2],
    phase: f32,
    line: [Line; 2],
    blur: [[Line; 3]; 2],
    back: [f32; 2],
    time: f32,
}

impl Bode {
    pub fn new(rate: f32) -> Self {
        Self {
            rate,
            quarter: Default::default(),
            phase: 0.0,
            line: std::array::from_fn(|_| Line::new((2.1 * rate) as usize)),
            blur: std::array::from_fn(|_| std::array::from_fn(|_| Line::new((0.05 * rate) as usize))),
            back: [0.0; 2],
            time: 0.0,
        }
    }
}

impl Unit for Bode {
    fn process(&mut self, t: &FxTick, l: &mut [f32], r: &mut [f32]) {
        let v = t.v;
        let hz = v[bode::SHIFT] / 100.0 * v[bode::RANGE];
        let dir = v[bode::DIR] / 100.0;
        let width = v[bode::WIDTH] / 100.0;
        let feed = v[bode::FEED] / 100.0 * 0.97;
        let blur = v[bode::BLUR] / 100.0;
        for i in 0..l.len() {
            self.phase = (self.phase + hz / self.rate).rem_euclid(1.0);
            let (s, c) = (sin_turn(self.phase), sin_turn(self.phase + 0.25));
            self.time += (v[bode::DELAY] * self.rate - self.time) * 0.0005;
            for (k, x) in [&mut l[i], &mut r[i]].into_iter().enumerate() {
                let (p, q) = self.quarter[k].process(*x + sat(self.back[k] * feed));
                let (down, up) = (p * c - q * s, p * c + q * s);
                // the channels can go opposite ways, or one way together
                let own = if k == 0 { up } else { down };
                let same = if dir >= 0.0 { up } else { down };
                let part = dir.abs().max(1.0 - width.max((1.0 - dir.abs()) * 1.0));
                let mut y = own + (same - own) * part;
                if self.time > 2.0 || v[bode::DELAY] > 0.0 {
                    self.line[k].write(y);
                    y = self.line[k].read(self.time);
                }
                {
                    let dry = y;
                    for (m, line) in self.blur[k].iter_mut().enumerate() {
                        let d = line.read([0.0113, 0.0197, 0.0313][m] * self.rate);
                        let w = y + 0.65 * blur * d;
                        line.write(w);
                        y = d - 0.65 * blur * w;
                    }
                    // the diffusers hold the sound back even at rest: the
                    // knob's first tenth fades them in
                    y = dry + (y - dry) * (blur * 10.0).min(1.0);
                }
                self.back[k] = y;
                *x = y;
            }
        }
    }

    fn reset(&mut self) {
        self.quarter = Default::default();
        self.line.iter_mut().for_each(|l| l.clear());
        self.blur.iter_mut().flatten().for_each(|l| l.clear());
        self.back = [0.0; 2];
    }
}
