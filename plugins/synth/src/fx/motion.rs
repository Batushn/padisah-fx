//! Effects that move: chorus, flanger, phaser, hyper.

use super::line::{rate_hz, wave, Line, Sweep};
use super::spec::{chorus, flanger, hyper, phaser};
use super::{FxTick, Unit};
use crate::engine::shaper::sat;
use padisah_fx_dsp::filter::OnePole;
use padisah_fx_dsp::undenormal;

pub struct Flanger {
    rate: f32,
    line: [Line; 2],
    sweep: Sweep,
    back: [f32; 2],
}

impl Flanger {
    pub fn new(rate: f32) -> Self {
        Self { rate, line: std::array::from_fn(|_| Line::new((0.03 * rate) as usize)), sweep: Sweep::default(), back: [0.0; 2] }
    }
}

impl Unit for Flanger {
    fn process(&mut self, t: &FxTick, l: &mut [f32], r: &mut [f32]) {
        let v = t.v;
        let hz = rate_hz(v[flanger::RATE], v[flanger::SYNC] > 0.5, t.tempo);
        let (from, inc) = self.sweep.run(hz, l.len(), self.rate);
        let deep = v[flanger::DEPTH] / 100.0;
        let feed = v[flanger::FEED] / 100.0 * 0.96;
        for (c, x) in [l, r].into_iter().enumerate() {
            let off = if c == 1 { v[flanger::PHASE] / 360.0 } else { 0.0 };
            for (i, x) in x.iter_mut().enumerate() {
                // from its rest length down towards nothing, evenly to the ear
                let w = wave(from + inc * i as f32 + off);
                let ms = 16.0 * (-deep * w * 4.2).exp();
                let y = self.line[c].read(ms * 0.001 * self.rate);
                self.line[c].write(*x + sat(y * feed));
                *x = y;
            }
        }
    }

    fn reset(&mut self) {
        self.line.iter_mut().for_each(|l| l.clear());
        self.back = [0.0; 2];
    }
}

pub struct Phaser {
    rate: f32,
    state: [[f32; 36]; 2],
    back: [f32; 2],
    sweep: Sweep,
}

impl Phaser {
    pub fn new(rate: f32) -> Self {
        Self { rate, state: [[0.0; 36]; 2], back: [0.0; 2], sweep: Sweep::default() }
    }
}

impl Unit for Phaser {
    fn process(&mut self, t: &FxTick, l: &mut [f32], r: &mut [f32]) {
        let v = t.v;
        let hz = rate_hz(v[phaser::RATE], v[phaser::SYNC] > 0.5, t.tempo);
        let n = l.len();
        let (from, inc) = self.sweep.run(hz, n, self.rate);
        let octaves = v[phaser::DEPTH] / 100.0 * (1.0 + 6.0 * v[phaser::DEPTH2]);
        let feed = v[phaser::FEED] / 100.0 * 0.97;
        let stages = (v[phaser::POLES].round() as usize).clamp(1, 18) * 2;
        for (c, x) in [l, r].into_iter().enumerate() {
            let off = if c == 1 { v[phaser::PHASE] / 360.0 } else { 0.0 };
            let g = |i: usize| {
                let w = wave(from + inc * i as f32 + off) * 2.0 - 1.0;
                let hz = (v[phaser::FREQ] * 2f32.powf(octaves * 0.5 * w)).clamp(15.0, self.rate * 0.45);
                let g = (std::f32::consts::PI * hz / self.rate).tan();
                g / (1.0 + g)
            };
            let (g0, g1) = (g(0), g(n));
            for (i, x) in x.iter_mut().enumerate() {
                let g = g0 + (g1 - g0) * i as f32 / n as f32;
                let mut y = *x + sat(self.back[c] * feed);
                for s in self.state[c][..stages].iter_mut() {
                    let d = (y - *s) * g;
                    let low = d + *s;
                    *s = undenormal(low + d);
                    y = 2.0 * low - y;
                }
                self.back[c] = y;
                *x = y;
            }
        }
    }

    fn reset(&mut self) {
        self.state = [[0.0; 36]; 2];
        self.back = [0.0; 2];
    }
}

pub struct Chorus {
    rate: f32,
    line: [Line; 2],
    sweep: Sweep,
    tone: [OnePole; 2],
    /// Below this the voices stay out: a bass that swims has no floor.
    floor: [[OnePole; 2]; 2],
    still: [[OnePole; 2]; 2],
    back: [f32; 2],
}

impl Chorus {
    pub fn new(rate: f32) -> Self {
        Self { rate, line: std::array::from_fn(|_| Line::new((0.06 * rate) as usize)), sweep: Sweep::default(), tone: [OnePole::new(1000.0, rate); 2], floor: [[OnePole::new(100.0, rate); 2]; 2], still: [[OnePole::new(100.0, rate); 2]; 2], back: [0.0; 2] }
    }
}

/// What is above two gentle cuts in a row.
#[inline(always)]
fn above(p: &mut [OnePole; 2], x: f32) -> f32 {
    let once = p[0].highpass(x);
    p[1].highpass(once)
}

impl Unit for Chorus {
    fn process(&mut self, t: &FxTick, l: &mut [f32], r: &mut [f32]) {
        let v = t.v;
        let hz = rate_hz(v[chorus::RATE], v[chorus::SYNC] > 0.5, t.tempo);
        let (from, inc) = self.sweep.run(hz, l.len(), self.rate);
        let ms = self.rate * 0.001;
        let feed = v[chorus::FEED] / 100.0 * 0.95;
        let high = v[chorus::HIGH] > 0.5;
        // whatever the mix, dry and wet give the lows back as they were
        let mix = (v[super::spec::MIX] / 100.0).clamp(0.02, 1.0);
        let floor = mix * mix / super::mix_gains(mix).0;
        for p in &mut self.tone {
            p.set(v[chorus::FREQ].min(self.rate * 0.45), self.rate);
        }
        for i in 0..l.len() {
            let x = [l[i], r[i]];
            for c in 0..2 {
                self.line[c].write(x[c] + sat(self.back[c] * feed));
            }
            for (c, o) in [&mut l[i], &mut r[i]].into_iter().enumerate() {
                // two taps a side, the four of them spread over the cycle
                let mut y = 0.0;
                for k in 0..2 {
                    let w = wave(from + inc * i as f32 + 0.25 * c as f32 + 0.5 * k as f32);
                    let d = v[[chorus::DELAY1, chorus::DELAY2][k]] + 1.0 + v[chorus::DEPTH] * w;
                    y += self.line[c].read(d * ms);
                }
                y *= 0.5;
                self.back[c] = y;
                let (lo, hi) = self.tone[c].process(y);
                let moving = above(&mut self.floor[c], if high { hi } else { lo } * 1.41);
                let still = if high { 0.0 } else { (x[c] - above(&mut self.still[c], x[c])) * floor };
                *o = moving + still;
            }
        }
    }

    fn reset(&mut self) {
        self.line.iter_mut().for_each(|l| l.clear());
        self.tone.iter_mut().chain(self.floor.iter_mut().flatten()).chain(self.still.iter_mut().flatten()).for_each(|p| p.reset());
        self.back = [0.0; 2];
    }
}

/// Unison after the fact: every voice reads a delay that keeps shrinking or
/// growing, which shifts its pitch, and fades over when it runs out. After
/// it the widener: short delays that only reach the side signal.
pub struct Hyper {
    rate: f32,
    line: [Line; 2],
    phase: [f32; 7],
    dim: Line,
    sweep: Sweep,
}

impl Hyper {
    pub fn new(rate: f32) -> Self {
        Self { rate, line: std::array::from_fn(|_| Line::new((0.12 * rate) as usize)), phase: std::array::from_fn(|i| i as f32 * 0.381_966 % 1.0), dim: Line::new((0.05 * rate) as usize), sweep: Sweep::default() }
    }
}

impl Unit for Hyper {
    fn process(&mut self, t: &FxTick, l: &mut [f32], r: &mut [f32]) {
        let v = t.v;
        let voices = (v[hyper::VOICES].round() as usize).min(7);
        if t.retrig && v[hyper::RETRIG] > 0.5 {
            self.phase = std::array::from_fn(|i| i as f32 * 0.381_966 % 1.0);
        }
        // up to a third of a semitone, a little restless with the rate
        let cents = v[hyper::DETUNE] * 0.35;
        let wander = 0.15 + v[hyper::RATE] / 100.0;
        let window = 0.045 * self.rate;
        let (from, inc) = self.sweep.run(0.2 + 2.0 * v[hyper::RATE] / 100.0, l.len(), self.rate);
        let g = if voices > 0 { 1.33 / (voices as f32).sqrt() } else { 0.0 };
        let dim = v[hyper::DIM_MIX] / 100.0;
        let size = (0.0015 + 0.02 * v[hyper::DIM_SIZE] / 100.0) * self.rate;
        for i in 0..l.len() {
            let x = [l[i], r[i]];
            self.line[0].write(x[0]);
            self.line[1].write(x[1]);
            let mut y = [0.0f32; 2];
            for k in 0..voices {
                let side = if voices == 1 { 0.0 } else { k as f32 / (voices - 1) as f32 * 2.0 - 1.0 };
                let sway = 1.0 + 0.3 * wander * (wave(from + inc * i as f32 + k as f32 * 0.17) * 2.0 - 1.0);
                let shift = (cents * if voices == 1 { 1.0 } else { side } * sway + 0.4) * std::f32::consts::LN_2 / 1200.0;
                let p = &mut self.phase[k];
                *p -= shift / (window / self.rate) / self.rate;
                *p -= p.floor();
                // two readers half a window apart, one fading as the other
                // jumps back
                let (a, b) = (*p, (*p + 0.5).fract());
                let ga = 1.0 - (2.0 * a - 1.0).abs();
                let c = if k % 2 == 0 { 0 } else { 1 };
                let read = |q: f32| self.line[c].read(q * window + 8.0);
                let s = read(a) * ga.sqrt() + read(b) * (1.0 - ga).sqrt();
                y[c] += s;
                y[1 - c] += s * 0.35;
            }
            // the originals stay in: hyper thickens, it doesn't replace
            let mut out = if voices > 0 { [x[0] * 0.75 + y[0] * g * 0.8, x[1] * 0.75 + y[1] * g * 0.8] } else { x };
            if dim > 0.0 {
                self.dim.write(0.5 * (x[0] + x[1]));
                let w = wave(from * 0.5) * 0.3;
                let s = self.dim.read(size * (1.0 + 0.1 * w)) - self.dim.read(size * (1.57 - 0.1 * w)) + 0.6 * (self.dim.read(size * 0.41) - self.dim.read(size * 0.73));
                let s = s * 0.42 * dim;
                out = [out[0] + s, out[1] - s];
            }
            l[i] = out[0];
            r[i] = out[1];
        }
    }

    fn reset(&mut self) {
        self.line.iter_mut().for_each(|l| l.clear());
        self.dim.clear();
    }
}
