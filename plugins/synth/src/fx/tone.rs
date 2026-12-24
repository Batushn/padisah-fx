//! Effects on level and tone: distortion, EQ, filter, utility.

use super::spec::{dist, eq, filt, util};
use super::{FxTick, Unit};
use crate::engine::filter::{Filter, FilterSet};
use crate::engine::shaper;
use crate::names::{DistMode, FilterKind};
use crate::patch::Curve;
use crate::program::look;
use crate::spec::cutoff_hz;
use padisah_fx_dsp::delay::Delay;
use padisah_fx_dsp::filter::{OnePole, Svf, SvfMode};
use padisah_fx_dsp::oversample::{Oversampler, MAX_FACTOR};

pub struct Distortion {
    rate: f32,
    over: [Oversampler; 2],
    dry: [Delay; 2],
    band: [Svf; 2],
    curves: [Vec<f32>; 2],
    /// Sample and hold of the rate reducer.
    hold: [f32; 2],
    count: f32,
    block: [OnePole; 2],
    was: Option<(f32, f32)>,
}

impl Distortion {
    pub fn new(rate: f32, shapers: &[Curve; 2]) -> Self {
        let over = Oversampler::new(if rate > 80000.0 { 4 } else { 8 });
        let mut dry = [Delay::new(256), Delay::new(256)];
        dry.iter_mut().for_each(|d| d.set_len(over.latency()));
        // made on first use otherwise, which would be on the audio thread
        shaper::makeup(DistMode::Tube, 0.5);
        Self { rate, over: [over.clone(), over], dry, band: Default::default(), curves: std::array::from_fn(|i| shapers[i].table(256)), hold: [0.0; 2], count: 1.0, block: [OnePole::new(8.0, rate); 2], was: None }
    }

    /// The low-to-high filter around the shaper.
    fn filter(&mut self, v: &[f32], l: &mut [f32], r: &mut [f32]) {
        let q = 8.0 / v[dist::BW].max(0.1);
        let q = q.clamp(0.6, 40.0);
        let t = v[dist::TYPE] / 100.0;
        let hz = cutoff_hz(v[dist::FREQ]).min(self.rate * 0.45);
        for (c, x) in [l, r].into_iter().enumerate() {
            // band out; low and high follow from it and the state
            self.band[c].set(SvfMode::BandpassNorm, hz, q.min(4.0), 0.0, self.rate);
            let mut low = self.low(c, hz);
            for x in x.iter_mut() {
                let b = self.band[c].process(*x);
                let lo = low.lowpass(*x - b);
                let hi = *x - b - lo;
                let (a, z) = ((1.0 - 2.0 * t).max(0.0), (2.0 * t - 1.0).max(0.0));
                *x = b + lo * a + hi * z;
            }
            self.hold_low(c, low);
        }
    }

    fn low(&mut self, c: usize, hz: f32) -> OnePole {
        let mut p = self.lows()[c];
        p.set(hz, self.rate);
        p
    }

    fn lows(&mut self) -> &mut [OnePole; 2] {
        &mut self.block
    }

    fn hold_low(&mut self, c: usize, p: OnePole) {
        self.lows()[c] = p;
    }
}

impl Unit for Distortion {
    fn process(&mut self, t: &FxTick, l: &mut [f32], r: &mut [f32]) {
        let v = t.v;
        let mode = DistMode::at(v[dist::MODE]);
        let d = v[dist::DRIVE] / 100.0;
        let place = v[dist::FILTER].round() as usize;
        if place == 1 {
            self.filter(v, l, r);
        }
        let n = l.len();
        let g1 = shaper::drive(mode, d);
        let m1 = shaper::makeup(mode, d);
        let (g0, m0) = self.was.unwrap_or((g1, m1));
        self.was = Some((g1, m1));
        if mode == DistMode::Downsample {
            // from the full rate down to a few hundred Hz
            let step = 2f32.powf(-7.0 * d);
            for i in 0..n {
                self.count += step;
                if self.count >= 1.0 {
                    self.count -= 1.0;
                    self.hold = [l[i], r[i]];
                }
                l[i] = self.hold[0];
                r[i] = self.hold[1];
            }
            // keep in step with the dry signal's delay
            for (c, x) in [&mut *l, &mut *r].into_iter().enumerate() {
                for x in x.iter_mut() {
                    let mut b = [0.0; MAX_FACTOR];
                    self.over[c].up(*x, &mut b);
                    *x = self.over[c].down(&mut b);
                }
            }
        } else {
            let factor = self.over[0].factor();
            let stages = if mode == DistMode::Overdrive { (v[dist::STAGES].round() as usize).clamp(1, 16) } else { 1 };
            for (c, x) in [&mut *l, &mut *r].into_iter().enumerate() {
                for (i, x) in x.iter_mut().enumerate() {
                    let e = (i + 1) as f32 / n as f32;
                    let (g, m) = (g0 + (g1 - g0) * e, m0 + (m1 - m0) * e);
                    let mut b = [0.0; MAX_FACTOR];
                    self.over[c].up(*x, &mut b);
                    for y in &mut b[..factor] {
                        *y = match mode {
                            DistMode::XShaper | DistMode::XShaperAsym => {
                                let at = |t: &[f32]| {
                                    if mode == DistMode::XShaper {
                                        y.signum() * look(t, y.abs())
                                    } else {
                                        look(t, *y * 0.5 + 0.5) * 2.0 - 1.0
                                    }
                                };
                                let (p, q) = (at(&self.curves[0]), at(&self.curves[1]));
                                (p + (q - p) * d) * 0.5
                            }
                            DistMode::Overdrive if stages > 2 => {
                                let mut z = *y;
                                // each stage a gentle one
                                let g = 1.0 + (g - 1.0) / stages as f32;
                                for _ in 0..stages {
                                    z = shaper::shape(mode, z, g, d);
                                }
                                z * m
                            }
                            _ => shaper::shape(mode, *y, g, d) * m,
                        };
                    }
                    *x = self.over[c].down(&mut b);
                }
            }
        }
        if place == 2 {
            self.filter(v, l, r);
        }
    }

    fn align(&mut self, l: &mut [f32], r: &mut [f32]) {
        l.iter_mut().for_each(|x| *x = self.dry[0].process(*x));
        r.iter_mut().for_each(|x| *x = self.dry[1].process(*x));
    }

    fn reset(&mut self) {
        self.over.iter_mut().for_each(|o| o.reset());
        self.dry.iter_mut().for_each(|d| d.reset());
        self.band.iter_mut().for_each(|b| b.reset());
        self.block.iter_mut().for_each(|b| b.reset());
    }
}

pub struct Eq {
    rate: f32,
    band: [[Svf; 2]; 2],
}

/// The Q of an EQ resonance knob in percent.
pub fn eq_q(r: f32) -> f32 {
    0.3 * 2f32.powf(r / 100.0 * 5.4)
}

impl Eq {
    pub fn new(rate: f32) -> Self {
        Self { rate, band: Default::default() }
    }
}

impl Unit for Eq {
    fn process(&mut self, t: &FxTick, l: &mut [f32], r: &mut [f32]) {
        let v = t.v;
        for (b, (hz, q, gain, kind)) in [(eq::FREQ1, eq::Q1, eq::GAIN1, eq::TYPE1), (eq::FREQ2, eq::Q2, eq::GAIN2, eq::TYPE2)].into_iter().enumerate() {
            let mode = match (v[kind].round() as usize, b) {
                (0, 0) => SvfMode::LowShelf,
                (0, _) => SvfMode::HighShelf,
                (1, _) => SvfMode::Bell,
                (_, 0) => SvfMode::Highpass,
                _ => SvfMode::Lowpass,
            };
            let q = if v[kind].round() == 0.0 { eq_q(v[q]).min(1.6) } else { eq_q(v[q]) };
            for (c, x) in [&mut *l, &mut *r].into_iter().enumerate() {
                let f = &mut self.band[b][c];
                f.set(mode, v[hz].min(self.rate * 0.45), q, v[gain], self.rate);
                x.iter_mut().for_each(|x| *x = f.process(*x));
            }
        }
    }

    fn reset(&mut self) {
        self.band.iter_mut().flatten().for_each(|b| b.reset());
    }
}

pub struct FilterUnit {
    f: Filter,
}

impl FilterUnit {
    pub fn new(rate: f32) -> Self {
        Self { f: Filter::new(rate) }
    }
}

impl Unit for FilterUnit {
    fn process(&mut self, t: &FxTick, l: &mut [f32], r: &mut [f32]) {
        let v = t.v;
        let cut = v[filt::CUTOFF] + if v[filt::TRACK] > 0.5 { crate::spec::follow(t.note) } else { 0.0 };
        let off = (50.0 - v[filt::PAN]) / 50.0 * 0.25;
        let set = FilterSet {
            kind: FilterKind::at(v[filt::KIND]),
            hz: [cutoff_hz((cut + off).clamp(0.0, 1.0)), cutoff_hz((cut - off).clamp(0.0, 1.0))],
            reso: v[filt::RESO] / 100.0,
            drive: v[filt::DRIVE] / 100.0,
            var: v[filt::VAR] / 100.0,
            mix: 1.0,
            level: 1.0,
        };
        self.f.process(&set, l, r);
    }

    fn reset(&mut self) {
        self.f.reset();
    }
}

pub struct Utility {
    rate: f32,
    cut: [[Svf; 2]; 2],
    mono: [Svf; 2],
}

impl Utility {
    pub fn new(rate: f32) -> Self {
        Self { rate, cut: Default::default(), mono: Default::default() }
    }
}

impl Unit for Utility {
    fn process(&mut self, t: &FxTick, l: &mut [f32], r: &mut [f32]) {
        let v = t.v;
        let q = std::f32::consts::FRAC_1_SQRT_2;
        let (hpf, lpf) = (v[util::HPF], v[util::LPF]);
        for c in 0..2 {
            self.cut[c][0].set(SvfMode::Highpass, hpf.max(1.0), q, 0.0, self.rate);
            self.cut[c][1].set(SvfMode::Lowpass, lpf.min(self.rate * 0.45), q, 0.0, self.rate);
        }
        for m in &mut self.mono {
            m.set(SvfMode::Highpass, v[util::X_MONO], q, 0.0, self.rate);
        }
        let width = v[util::WIDTH] / 100.0;
        let bal = v[util::BALANCE] / 100.0;
        let (gl, gr) = ((1.0 - bal).min(1.0), (1.0 + bal).min(1.0));
        // at the ends of their knobs the cuts are out of the way, and come in
        // from there without a jump
        let (hp, lp) = ((hpf / 20.0).min(1.0), ((20000.0 - lpf) / 2000.0).min(1.0));
        let flip = [v[util::FLIP_L], v[util::FLIP_R]].map(|f| if f > 0.5 { -1.0 } else { 1.0 });
        for (l, r) in l.iter_mut().zip(r) {
            let mut x = [*l * flip[0], *r * flip[1]];
            for (x, cut) in x.iter_mut().zip(&mut self.cut) {
                *x += (cut[0].process(*x) - *x) * hp;
                *x += (cut[1].process(*x) - *x) * lp;
            }
            let m = 0.5 * (x[0] + x[1]);
            let mut s = 0.5 * (x[0] - x[1]) * width;
            if v[util::MONO] > 0.5 {
                // below the crossover the side signal goes
                let once = self.mono[0].process(s);
                s = self.mono[1].process(once);
            }
            *l = (m + s) * gl;
            *r = (m - s) * gr;
        }
    }

    fn reset(&mut self) {
        self.cut.iter_mut().flatten().for_each(|b| b.reset());
        self.mono.iter_mut().for_each(|b| b.reset());
    }
}
