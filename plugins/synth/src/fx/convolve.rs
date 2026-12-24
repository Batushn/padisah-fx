//! Convolution with an impulse response: the first moment in short blocks
//! for a prompt start, the long tail in large ones.

use super::spec::conv;
use super::{FxTick, Unit};
use crate::library;
use crate::patch::Module;
use crate::wave::fft;
use padisah_fx_dsp::db_to_gain;
use padisah_fx_dsp::delay::Delay;
use padisah_fx_dsp::filter::{OnePole, Svf, SvfMode};
use rustfft::num_complex::Complex32;
use rustfft::Fft;
use std::sync::Arc;

const SHORT: usize = 128;
const LONG: usize = 2048;
/// Where the long blocks take over: they need twice their length to answer.
const HEAD: usize = 2 * LONG;

/// One partition size: a ring of past spectra against the impulse's.
struct Stage {
    size: usize,
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    /// Spectra of the impulse, left and right packed as real and imaginary
    /// parts of one signal would mix, so each has its own.
    ir: [Vec<Complex32>; 2],
    parts: usize,
    past: [Vec<Complex32>; 2],
    at: usize,
    input: [Vec<f32>; 2],
    output: [Vec<f32>; 2],
    fill: usize,
    work: Vec<Complex32>,
    sum: Vec<Complex32>,
    scratch: Vec<Complex32>,
}

impl Stage {
    fn new(size: usize, ir: [&[f32]; 2]) -> Self {
        let n = size * 2;
        let (forward, inverse) = (fft(n, false), fft(n, true));
        let parts = ir[0].len().div_ceil(size);
        let mut spectra: [Vec<Complex32>; 2] = Default::default();
        for (c, s) in spectra.iter_mut().enumerate() {
            for p in 0..parts {
                let mut b = vec![Complex32::default(); n];
                for (i, b) in b[..size].iter_mut().enumerate() {
                    b.re = ir[c].get(p * size + i).copied().unwrap_or(0.0) / n as f32;
                }
                forward.process(&mut b);
                s.extend(&b[..=size]);
            }
        }
        let scratch = forward.get_inplace_scratch_len().max(inverse.get_inplace_scratch_len());
        let blank = || vec![Complex32::default(); parts * (size + 1)];
        Self {
            size,
            forward,
            inverse,
            ir: spectra,
            parts,
            past: [blank(), blank()],
            at: 0,
            input: [vec![0.0; n], vec![0.0; n]],
            output: [vec![0.0; size], vec![0.0; size]],
            fill: 0,
            work: vec![Complex32::default(); n],
            sum: vec![Complex32::default(); size + 1],
            scratch: vec![Complex32::default(); scratch],
        }
    }

    /// Takes a sample, returns the one computed a block ago.
    #[inline]
    fn push(&mut self, x: [f32; 2]) -> [f32; 2] {
        if self.parts == 0 {
            return [0.0; 2];
        }
        let i = self.fill;
        let y = [self.output[0][i], self.output[1][i]];
        for c in 0..2 {
            self.input[c][self.size + i] = x[c];
        }
        self.fill += 1;
        if self.fill == self.size {
            self.fill = 0;
            self.block();
        }
        y
    }

    fn block(&mut self) {
        let (n, bins) = (self.size * 2, self.size + 1);
        self.at = (self.at + self.parts - 1) % self.parts;
        // both channels in one transform, then pulled apart
        for i in 0..n {
            self.work[i] = Complex32::new(self.input[0][i], self.input[1][i]);
        }
        self.forward.process_with_scratch(&mut self.work, &mut self.scratch);
        for k in 0..bins {
            let (a, b) = (self.work[k], self.work[(n - k) % n].conj());
            self.past[0][self.at * bins + k] = (a + b) * 0.5;
            let d = (a - b) * 0.5;
            self.past[1][self.at * bins + k] = Complex32::new(d.im, -d.re);
        }
        for c in 0..2 {
            self.sum.fill(Complex32::default());
            for p in 0..self.parts {
                let q = (self.at + p) % self.parts;
                let x = &self.past[c][q * bins..(q + 1) * bins];
                let h = &self.ir[c][p * bins..(p + 1) * bins];
                for ((s, x), h) in self.sum.iter_mut().zip(x).zip(h) {
                    s.re += x.re * h.re - x.im * h.im;
                    s.im += x.re * h.im + x.im * h.re;
                }
            }
            for k in 0..bins {
                let v = self.sum[k];
                if c == 0 {
                    self.work[k] = v;
                    if k > 0 && k < self.size {
                        self.work[n - k] = v.conj();
                    }
                } else {
                    // times i, added: comes out as the imaginary part
                    self.work[k] += Complex32::new(-v.im, v.re);
                    if k > 0 && k < self.size {
                        let w = v.conj();
                        self.work[n - k] += Complex32::new(-w.im, w.re);
                    }
                }
            }
        }
        self.inverse.process_with_scratch(&mut self.work, &mut self.scratch);
        for i in 0..self.size {
            self.output[0][i] = self.work[self.size + i].re;
            self.output[1][i] = self.work[self.size + i].im;
        }
        for c in &mut self.input {
            c.copy_within(self.size.., 0);
        }
    }

    fn reset(&mut self) {
        self.past.iter_mut().for_each(|p| p.fill(Complex32::default()));
        self.input.iter_mut().for_each(|p| p.fill(0.0));
        self.output.iter_mut().for_each(|p| p.fill(0.0));
        self.fill = 0;
    }
}

pub struct Convolver {
    head: Stage,
    tail: Stage,
    late: [Delay; 2],
    dry: [Delay; 2],
}

/// A hall made of noise, for modules without a file.
fn hall(rate: f32) -> [Vec<f32>; 2] {
    let n = (2.4 * rate) as usize;
    let mut s = 0x9d2c_5681u32;
    let mut out = [Vec::with_capacity(n), Vec::with_capacity(n)];
    for c in &mut out {
        let mut lp = OnePole::new(9000.0, rate);
        for i in 0..n {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            let t = i as f32 / rate;
            if i % 64 == 0 {
                lp.set(9000.0 * (-t * 1.4).exp() + 500.0, rate);
            }
            let bloom = 1.0 - (-t * 60.0).exp();
            c.push(lp.lowpass(s as f32 / u32::MAX as f32 * 2.0 - 1.0) * (-t * 3.0).exp() * bloom);
        }
    }
    out
}

/// The impulse a module ends up with: stretched, faded, damped, levelled.
fn impulse(rate: f32, m: &Module) -> [Vec<f32>; 2] {
    let v = &m.values;
    let size = (v[conv::SIZE] / 100.0).clamp(0.1, 10.0);
    let max = (6.0 * rate) as usize;
    let found = if m.impulse.is_empty() { None } else { library::sample(&m.impulse).filter(|f| f.missing.is_none()) };
    let stands_in = found.is_none() && !m.impulse.is_empty();
    let mut ir = match found {
        Some(f) => {
            let step = f.item.rate as f64 / rate as f64 / size as f64;
            let n = ((f.item.frames() as f64 / step) as usize).clamp(1, max);
            let level = crate::sample::Sample::level_for(step as f32);
            let mut out = [Vec::with_capacity(n), Vec::with_capacity(n)];
            for i in 0..n {
                let y = f.item.read(level, i as f64 * step);
                out[0].push(y[0]);
                out[1].push(y[1]);
            }
            out
        }
        None => {
            let src = hall(rate);
            let n = ((src[0].len() as f32 * size) as usize).clamp(1, max);
            src.map(|s| {
                (0..n)
                    .map(|i| {
                        let p = i as f32 / size;
                        let k = p as usize;
                        let t = p - k as f32;
                        let at = |j: usize| s.get(j).copied().unwrap_or(0.0);
                        at(k) + (at(k + 1) - at(k)) * t
                    })
                    .collect()
            })
        }
    };
    let decay = v[conv::DECAY];
    let damp = v[conv::DAMP] / 100.0;
    let tone = v[conv::TONE] / 100.0;
    for c in &mut ir {
        let mut lp = OnePole::new(20000.0, rate);
        let mut shelf = Svf::new(SvfMode::HighShelf, 2500.0, 0.6, tone * 12.0, rate);
        let mut low = Svf::new(SvfMode::LowShelf, 300.0, 0.6, -tone * 8.0, rate);
        for (i, x) in c.iter_mut().enumerate() {
            let t = i as f32 / rate;
            if damp > 0.0 {
                if i % 32 == 0 {
                    lp.set((20000.0 * (-t * damp * 6.0).exp()).max(200.0), rate);
                }
                *x = lp.lowpass(*x);
            }
            *x = low.process(shelf.process(*x));
            if decay < 39.0 {
                *x *= (-6.9 * t / decay.max(0.02)).exp();
            }
        }
        // the last stretch of a cut-off tail fades
        let n = c.len();
        let f = (n / 8).min(2000);
        for i in 0..f {
            c[n - 1 - i] *= i as f32 / f as f32;
        }
    }
    // a steady level whatever the file: the energy of the louder channel
    let e = ir.iter().map(|c| c.iter().map(|x| x * x).sum::<f32>()).fold(1e-9f32, f32::max).sqrt();
    // a trim made for a file that isn't here says nothing about the hall
    let g = 0.7 / e * if stands_in { 1.0 } else { db_to_gain(v[conv::GAIN]) };
    let wait = (v[conv::PRE] * rate) as usize;
    ir.map(|c| {
        let mut out = vec![0.0; wait.min(max)];
        out.extend(c.iter().map(|x| x * g));
        out
    })
}

impl Convolver {
    pub fn new(rate: f32, m: &Module) -> Self {
        let ir = impulse(rate, m);
        let cut = HEAD.min(ir[0].len());
        let mut s = Self { head: Stage::new(SHORT, [&ir[0][..cut], &ir[1][..cut]]), tail: Stage::new(LONG, [&ir[0][cut..], &ir[1][cut..]]), late: [Delay::new(HEAD), Delay::new(HEAD)], dry: [Delay::new(SHORT), Delay::new(SHORT)] };
        // the tail starts HEAD in and its block answers LONG late, while the
        // head answers SHORT late
        s.late.iter_mut().for_each(|d| d.set_len(HEAD - LONG + SHORT));
        s.dry.iter_mut().for_each(|d| d.set_len(SHORT));
        s
    }
}

impl Unit for Convolver {
    fn process(&mut self, _: &FxTick, l: &mut [f32], r: &mut [f32]) {
        for (l, r) in l.iter_mut().zip(r) {
            let a = self.head.push([*l, *r]);
            let b = self.tail.push([*l, *r]);
            *l = a[0] + self.late[0].process(b[0]);
            *r = a[1] + self.late[1].process(b[1]);
        }
    }

    fn align(&mut self, l: &mut [f32], r: &mut [f32]) {
        l.iter_mut().for_each(|x| *x = self.dry[0].process(*x));
        r.iter_mut().for_each(|x| *x = self.dry[1].process(*x));
    }

    fn reset(&mut self) {
        self.head.reset();
        self.tail.reset();
        self.late.iter_mut().chain(&mut self.dry).for_each(|d| d.reset());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equals_the_plain_sum() {
        // an impulse long enough to need both stages
        let n = 9000;
        let ir: Vec<f32> = (0..n).map(|i| ((i * 7919 % 1013) as f32 / 506.0 - 1.0) * (-(i as f32) / 3000.0).exp()).collect();
        let cut = HEAD;
        let mut c = Convolver { head: Stage::new(SHORT, [&ir[..cut], &ir[..cut]]), tail: Stage::new(LONG, [&ir[cut..], &ir[cut..]]), late: [Delay::new(HEAD), Delay::new(HEAD)], dry: [Delay::new(SHORT), Delay::new(SHORT)] };
        c.late.iter_mut().for_each(|d| d.set_len(HEAD - LONG + SHORT));
        let x: Vec<f32> = (0..14000).map(|i| if i % 3001 == 5 { 1.0 } else if i == 700 { -0.5 } else { 0.0 }).collect();
        let t = FxTick { v: &[], tempo: 120.0, note: 60.0, retrig: false };
        let mut y = Vec::new();
        for b in x.chunks(16) {
            let mut l = b.to_vec();
            let mut r = b.iter().map(|v| v * 0.5).collect::<Vec<_>>();
            c.process(&t, &mut l, &mut r);
            for (a, b) in l.iter().zip(&r) {
                assert!((a * 0.5 - b).abs() < 1e-3, "the channels stay apart");
            }
            y.extend(l);
        }
        for i in (SHORT..13000).step_by(37) {
            let want: f32 = x.iter().enumerate().filter(|(_, v)| **v != 0.0).filter_map(|(k, v)| (i - SHORT).checked_sub(k).and_then(|d| ir.get(d)).map(|h| h * v)).sum();
            assert!((y[i] - want).abs() < 2e-3, "{i}: {} {want}", y[i]);
        }
    }
}
