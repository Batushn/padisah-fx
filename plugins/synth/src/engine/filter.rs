//! The filter models. One [`Filter`] is stereo and can be any of them; it
//! takes a short block at a time and glides its corner across it.

use super::shaper::{sat, sin_turn};
use crate::names::FilterKind;
use padisah_fx_dsp::undenormal;
use std::f32::consts::PI;

/// Longest delay the comb types reach, in samples (a power of two).
const LINE: usize = 8192;

/// Settings for one block.
#[derive(Clone, Copy, Debug)]
pub struct FilterSet {
    pub kind: FilterKind,
    /// Corner of each channel in Hz.
    pub hz: [f32; 2],
    /// All 0..1.
    pub reso: f32,
    pub drive: f32,
    pub var: f32,
    pub mix: f32,
    /// Gain at the output.
    pub level: f32,
}

/// A trapezoidal state-variable filter. `fat` damps loud resonance.
#[derive(Clone, Copy, Default, Debug)]
struct Svf {
    a: f32,
    b: f32,
}

/// Low, band (peak 1/k) and high outputs.
type Lbh = [f32; 3];

impl Svf {
    #[inline(always)]
    fn tick(&mut self, x: f32, g: f32, k: f32, fat: f32) -> Lbh {
        // even a clean one gives a little when it rings loudly
        let k = k + (fat + 0.015) * (self.a * self.a).min(8.0);
        let d = 1.0 / (1.0 + g * (g + k));
        let v3 = x - self.b;
        let bp = d * (self.a + g * v3);
        let lp = self.b + g * bp;
        self.a = undenormal(2.0 * bp - self.a);
        self.b = undenormal(2.0 * lp - self.b);
        [lp, bp, x - k * bp - lp]
    }
}

/// A one-pole: low out, high is the rest.
#[derive(Clone, Copy, Default, Debug)]
struct Pole {
    s: f32,
}

impl Pole {
    #[inline(always)]
    fn low(&mut self, x: f32, g: f32) -> f32 {
        let v = (x - self.s) * g / (1.0 + g);
        let y = v + self.s;
        self.s = undenormal(y + v);
        y
    }

    /// First-order all-pass around the same corner.
    #[inline(always)]
    fn turn(&mut self, x: f32, g: f32) -> f32 {
        2.0 * self.low(x, g) - x
    }
}

/// Four poles in a ring, the clean way: solved without a delay.
#[inline(always)]
fn ladder(s: &mut [f32; 5], x: f32, g: f32, k: f32, fat: f32) -> [f32; 4] {
    let h = g / (1.0 + g);
    let i = 1.0 / (1.0 + g);
    let back = ((s[0] * h + s[1]) * h + s[2]) * h * i + s[3] * i;
    let h4 = h * h * h * h;
    // the input grows with the resonance so the lows keep their level
    let mut u = (x * (1.0 + k) - k * back) / (1.0 + k * h4);
    if fat > 0.0 {
        let soft = sat(u * 0.7) / 0.7;
        u += (soft - u) * fat;
    } else {
        // nothing rings forever
        u = u.clamp(-16.0, 16.0);
    }
    let mut out = [0.0; 4];
    for n in 0..4 {
        let v = (u - s[n]) * h;
        u = v + s[n];
        s[n] = undenormal(u + v);
        out[n] = u;
    }
    out
}

/// A transistor ladder: every stage bends.
#[inline(always)]
fn transistor(s: &mut [f32; 5], x: f32, g: f32, k: f32, hot: f32) -> f32 {
    let bend = |v: f32| {
        let v = v * hot;
        // tanh(v) / v
        if v.abs() < 1e-3 {
            1.0
        } else {
            sat(v) / v
        }
    };
    let u = x * (1.0 + 0.5 * k) - k * s[4];
    let t = [bend(u), bend(s[0]), bend(s[1]), bend(s[2]), bend(s[3])];
    // each stage: y = s + g (t_in * in - t_y * y), linear in y
    let d = [1.0 / (1.0 + g * t[1]), 1.0 / (1.0 + g * t[2]), 1.0 / (1.0 + g * t[3]), 1.0 / (1.0 + g * t[4])];
    let f = [g * t[0] * d[0], g * t[1] * d[1], g * t[2] * d[2], g * t[3] * d[3]];
    // y4 = a + b * input, with input = x' - k y4
    let a = (((s[0] * d[0]) * f[1] + s[1] * d[1]) * f[2] + s[2] * d[2]) * f[3] + s[3] * d[3];
    let b = f[0] * f[1] * f[2] * f[3];
    let y4 = (a + b * x * (1.0 + 0.5 * k)) / (1.0 + k * b);
    let mut v = x * (1.0 + 0.5 * k) - k * y4;
    for n in 0..4 {
        let y = s[n] * d[n] + f[n] * v;
        s[n] = undenormal(2.0 * y - s[n]);
        v = y;
    }
    s[4] = y4;
    v
}

/// A diode ladder: neighbours load each other. `first` weighs the first
/// capacitor, `end` ties the last stage down.
#[inline(always)]
fn diode(s: &mut [f32; 5], hp: &mut Pole, x: f32, g: f32, k: f32, first: f32, end: f32, ghp: f32) -> f32 {
    // resonance is fed back with its lows removed
    let fb = s[3] - hp.low(s[3], ghp);
    let u = sat(x - k * fb);
    // (1 + 2g) y - g (left + right) = s, solved top to bottom
    let g1 = g * first;
    let b = [1.0 + 2.0 * g1, 1.0 + 2.0 * g, 1.0 + 2.0 * g, 1.0 + g * (1.0 + end)];
    let r0 = s[0] + g1 * u;
    let c0 = -g1 / b[0];
    let d0 = r0 / b[0];
    let m1 = 1.0 / (b[1] + g * c0);
    let c1 = -g * m1;
    let d1 = (s[1] + g * d0) * m1;
    let m2 = 1.0 / (b[2] + g * c1);
    let c2 = -g * m2;
    let d2 = (s[2] + g * d1) * m2;
    let m3 = 1.0 / (b[3] + g * c2);
    let y3 = (s[3] + g * d2) * m3;
    let y2 = d2 - c2 * y3;
    let y1 = d1 - c1 * y2;
    let y0 = d0 - c0 * y1;
    for (s, y) in s.iter_mut().zip([y0, y1, y2, y3]) {
        *s = undenormal(2.0 * y - *s).clamp(-8.0, 8.0);
    }
    y3
}

#[derive(Clone, Copy, Default)]
struct Chan {
    svf: [Svf; 4],
    pole: [Pole; 16],
    lad: [f32; 5],
    /// Phases, held samples, feedback memories.
    x: [f32; 4],
}

/// A stereo pair of delay lines, made only where a filter may need one.
struct Lines {
    buf: [Vec<f32>; 2],
    at: usize,
}

impl Lines {
    #[inline(always)]
    fn read(&self, c: usize, d: f32) -> f32 {
        let d = d.clamp(1.0, (LINE - 4) as f32);
        let i = d as usize;
        let t = d - i as f32;
        let p = self.at.wrapping_sub(i);
        let b = &self.buf[c];
        let get = |k: usize| b[k & (LINE - 1)];
        // a neighbour that isn't written yet is never asked for: d >= 1
        let (x0, x1, x2) = (get(p), get(p.wrapping_sub(1)), get(p.wrapping_sub(2)));
        let xm = if i >= 2 { get(p.wrapping_add(1)) } else { x0 };
        let c1 = 0.5 * (x1 - xm);
        let c2 = xm - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
        let c3 = 0.5 * (x2 - xm) + 1.5 * (x0 - x1);
        ((c3 * t + c2) * t + c1) * t + x0
    }
}

pub struct Filter {
    rate: f32,
    kind: FilterKind,
    /// How many samples may share settings while they move.
    often: usize,
    ch: [Chan; 2],
    lines: Lines,
    /// Where the last block ended.
    last: Option<Last>,
}

#[derive(Clone, Copy)]
struct Last {
    hz: [f32; 2],
    reso: f32,
    var: f32,
    gain: f32,
    mix: f32,
    level: f32,
}

/// Damping of a second-order filter at a resonance of 0..1.
#[inline]
fn damping(r: f32) -> f32 {
    1.42 * (1.0 - r).max(0.0).powf(1.5) + 0.028
}

/// The drive knob is a plain gain: +7.6 dB at a quarter, +16 dB at the top.
#[inline]
pub fn drive_gain(d: f32) -> f32 {
    if d <= 0.0 {
        1.0
    } else {
        10f32.powf(16.0 / 20.0 * d.powf(0.537))
    }
}

/// Three formants of the vowels the formant filters move through.
const VOWELS: [[f32; 3]; 8] = [
    [270.0, 2290.0, 3010.0],
    [390.0, 1990.0, 2550.0],
    [530.0, 1840.0, 2480.0],
    [660.0, 1720.0, 2410.0],
    [730.0, 1090.0, 2440.0],
    [570.0, 840.0, 2410.0],
    [440.0, 1020.0, 2240.0],
    [300.0, 870.0, 2240.0],
];

/// Steps this many samples apart are above hearing.
fn often(rate: f32) -> usize {
    if rate > 150_000.0 {
        8
    } else if rate > 70_000.0 {
        4
    } else {
        2
    }
}

impl Filter {
    pub fn new(rate: f32) -> Self {
        Self { rate, often: often(rate), kind: FilterKind::MgL12, ch: Default::default(), lines: Lines { buf: [vec![0.0; LINE], vec![0.0; LINE]], at: 0 }, last: None }
    }

    pub fn set_rate(&mut self, rate: f32) {
        self.rate = rate;
        self.often = often(rate);
        self.reset();
    }

    /// Forgets everything. Cheap unless the delay lines were in use.
    pub fn reset(&mut self) {
        self.ch = Default::default();
        if self.lines.at != 0 {
            self.lines.buf.iter_mut().for_each(|b| b.fill(0.0));
            self.lines.at = 0;
        }
        self.last = None;
    }

    pub fn process(&mut self, s: &FilterSet, l: &mut [f32], r: &mut [f32]) {
        self.pushed(s, None, l, r)
    }

    /// The same with the corner moved at every sample, by parts of the
    /// cutoff knob.
    pub fn pushed(&mut self, s: &FilterSet, push: Option<&[f32]>, l: &mut [f32], r: &mut [f32]) {
        if s.kind != self.kind {
            self.kind = s.kind;
            self.reset();
        }
        let now = Last { hz: s.hz.map(|h| h.clamp(8.0, self.rate * 0.45)), reso: s.reso.clamp(0.0, 1.0), var: s.var.clamp(0.0, 1.0), gain: drive_gain(s.drive), mix: s.mix, level: s.level };
        let was = self.last.unwrap_or(now);
        self.last = Some(now);
        let n = l.len();
        let step = 1.0 / n as f32;
        let mut x = [l, r];
        let mut dry = [[0.0f32; super::MAX_BLOCK]; 2];
        for (x, dry) in x.iter_mut().zip(&mut dry) {
            dry[..n].copy_from_slice(x);
            // the drive ramps in with the signal
            for (i, v) in x.iter_mut().enumerate() {
                *v *= was.gain + (now.gain - was.gain) * ((i + 1) as f32 * step);
            }
        }
        // a moving filter takes its settings anew so often that the steps
        // are too fast to hear
        let moves = was.hz != now.hz || was.reso != now.reso || was.var != now.var || was.gain != now.gain;
        let some = if push.is_some() {
            1
        } else if moves {
            self.often
        } else {
            n
        };
        let mut from = was;
        let mut at = 0;
        let up = [0, 1].map(|c| (now.hz[c] / was.hz[c]).ln() * step);
        while at < n {
            let end = (at + some).min(n);
            let t = end as f32 * step;
            let mut to = if end == n { now } else { Last { hz: [0, 1].map(|c| was.hz[c] * (up[c] * end as f32).exp()), reso: was.reso + (now.reso - was.reso) * t, var: was.var + (now.var - was.var) * t, gain: was.gain + (now.gain - was.gain) * t, ..now } };
            if let Some(p) = push {
                let k = crate::spec::cutoff_ratio(p[at]);
                to.hz = to.hz.map(|h| (h * k).clamp(8.0, self.rate * 0.45));
            }
            for (c, x) in x.iter_mut().enumerate() {
                self.run(c, &mut x[at..end], &from, &to);
            }
            if self.uses_lines() {
                self.lines.at += end - at;
            }
            from = to;
            at = end;
        }
        for (x, dry) in x.iter_mut().zip(&dry) {
            for (i, v) in x.iter_mut().enumerate() {
                let t = (i + 1) as f32 * step;
                let m = was.mix + (now.mix - was.mix) * t;
                let g = was.level + (now.level - was.level) * t;
                let y = if v.is_finite() { *v } else { 0.0 };
                *v = (dry[i] + (y - dry[i]) * m) * g;
            }
        }
        if self.ch.iter().any(|c| !c.svf[0].a.is_finite() || !c.lad[0].is_finite()) {
            self.reset();
        }
    }

    fn uses_lines(&self) -> bool {
        use FilterKind::*;
        matches!(self.kind as u8, k if k >= CombP as u8 && k <= FlangePhase as u8) || matches!(self.kind, Combs | Allpasses | Reverb | DistComb1Lp | DistComb1Bp | DistComb2Lp | DistComb2Bp | Diffuser | Comb2)
    }

    fn run(&mut self, c: usize, x: &mut [f32], was: &Last, now: &Last) {
        use FilterKind::*;
        let rate = self.rate;
        let warp = |hz: f32| (PI * (hz / rate).min(0.45)).tan();
        let n = x.len();
        let step = 1.0 / n as f32;
        let (g0, g1) = (warp(was.hz[c]), warp(now.hz[c]));
        let r = now.reso;
        let v = now.var;
        // the corner moves in a straight line across the block
        let glide = |i: usize| g0 + (g1 - g0) * (i + 1) as f32 * step;
        let fat = v * v * 3.0;
        let kind = self.kind;
        let ch = &mut self.ch[c];
        let hz = now.hz[c];
        match kind {
            MgL6 | MgL12 | MgL18 | MgL24 => {
                let tap = kind as usize - MgL6 as usize;
                let k0 = 3.96 * was.reso;
                let k1 = 3.96 * r;
                for (i, x) in x.iter_mut().enumerate() {
                    let k = k0 + (k1 - k0) * (i + 1) as f32 * step;
                    *x = ladder(&mut ch.lad, *x, glide(i), k, v)[tap];
                }
            }
            German => {
                for (i, x) in x.iter_mut().enumerate() {
                    *x = ladder(&mut ch.lad, *x, glide(i), 4.0 * r, 0.6)[3];
                }
            }
            Ladder | DirtyMg => {
                let hot = if kind == Ladder { 0.35 } else { 1.0 + 3.0 * v };
                let trim = if kind == Ladder { 1.0 } else { 1.0 / (0.6 + 0.4 * hot) };
                for (i, x) in x.iter_mut().enumerate() {
                    *x = transistor(&mut ch.lad, *x, glide(i), 4.05 * r, hot) * (1.0 + (hot - 1.0).max(0.0) * trim * 0.3);
                }
            }
            AcidLadder | EmsLadder => {
                let acid = kind == AcidLadder;
                let (first, end, top) = if acid { (2.0, 0.0, 21.8) } else { (1.0, 1.0, 40.5) };
                // what the ladder loses at rest, and a part of what the
                // resonance takes from the lows
                let make = if acid { 1.0 } else { 5.0 };
                let q = r.powf(0.7);
                let lift = 1.0 + 0.3 * top * q / make;
                let ghp = warp(if acid { 100.0 } else { 20.0 });
                for (i, x) in x.iter_mut().enumerate() {
                    // the loading lowers the corner; put it back
                    let g = glide(i) * if acid { 0.69 } else { 0.632 };
                    *x = diode(&mut ch.lad, &mut ch.pole[0], *x * lift, g, top * q, first, end, ghp) * make;
                }
            }
            L6 | H6 => {
                for (i, x) in x.iter_mut().enumerate() {
                    let y = ch.pole[0].low(*x, glide(i));
                    *x = if kind == L6 { y } else { *x - y };
                }
            }
            L12 | L18 | L24 | H12 | H18 | H24 | B12 | B24 | P12 | P24 | N12 | N24 => {
                let k = damping(r);
                // a steeper one is the same filter twice, the second calmer
                let k2 = if r < 0.05 { k } else { damping(r * 0.6) };
                for (i, x) in x.iter_mut().enumerate() {
                    let g = glide(i);
                    let i0 = *x;
                    let [lp, bp, hp] = ch.svf[0].tick(i0, g, k, fat);
                    *x = match kind {
                        L12 => lp,
                        L18 => ch.pole[0].low(lp, g),
                        L24 => ch.svf[1].tick(lp, g, k2, 0.0)[0],
                        H12 => hp,
                        H18 => hp - ch.pole[0].low(hp, g),
                        H24 => ch.svf[1].tick(hp, g, k2, 0.0)[2],
                        B12 => bp * k.max(0.35),
                        B24 => ch.svf[1].tick(bp * k.max(0.35), g, k, fat)[1] * k.max(0.35),
                        // a bump over the untouched signal
                        P12 => i0 + bp * (1.0 - 0.5 * k),
                        P24 => {
                            let y = i0 + bp * (1.0 - 0.5 * k);
                            y + ch.svf[1].tick(y, g, k, fat)[1] * (1.0 - 0.5 * k)
                        }
                        N12 => lp + hp,
                        _ => {
                            let [l, _, h] = ch.svf[1].tick(lp + hp, g, k, fat);
                            l + h
                        }
                    };
                }
            }
            LH12 | LB12 | LP12 | LN12 | HB12 | HP12 | HN12 | BP12 | BN12 | PP12 | PN12 | NN12 => {
                let k = damping(r);
                let h1 = warp(crate::spec::cutoff_hz(now.var));
                let h0 = warp(crate::spec::cutoff_hz(was.var));
                // 0 low, 1 band, 2 high, 3 peak, 4 notch
                let (a, b) = match kind {
                    LH12 => (0, 2),
                    LB12 => (0, 1),
                    LP12 => (0, 3),
                    LN12 => (0, 4),
                    HB12 => (2, 1),
                    HP12 => (2, 3),
                    HN12 => (2, 4),
                    BP12 => (1, 3),
                    BN12 => (1, 4),
                    PP12 => (3, 3),
                    PN12 => (3, 4),
                    _ => (4, 4),
                };
                let take = |o: Lbh, x: f32, m: u8| match m {
                    0 => o[0],
                    1 => o[1] * k.max(0.35),
                    2 => o[2],
                    3 => x + o[1] * (1.0 - 0.5 * k),
                    _ => o[0] + o[2],
                };
                for (i, x) in x.iter_mut().enumerate() {
                    let g2 = h0 + (h1 - h0) * (i + 1) as f32 * step;
                    let y = take(ch.svf[0].tick(*x, glide(i), k, 0.0), *x, a);
                    *x = take(ch.svf[1].tick(y, g2, k, 0.0), y, b);
                }
            }
            LBH12 | LBH24 | LPH12 | LPH24 | LNH12 | LNH24 | BPN12 | BPN24 => {
                let k = damping(r);
                let twice = matches!(kind, LBH24 | LPH24 | LNH24 | BPN24);
                let one = |o: Lbh, x: f32, m: f32| {
                    let (l, b, h) = (o[0], o[1] * k.max(0.35), o[2]);
                    let peak = x + o[1] * (1.0 - 0.5 * k);
                    let (p, q, s) = match kind {
                        LBH12 | LBH24 => (l, b, h),
                        LPH12 | LPH24 => (l, peak, h),
                        LNH12 | LNH24 => (l, l + h, h),
                        _ => (b, peak, l + h),
                    };
                    let t = m * 2.0;
                    if t < 1.0 {
                        p + (q - p) * t
                    } else {
                        q + (s - q) * (t - 1.0)
                    }
                };
                for (i, x) in x.iter_mut().enumerate() {
                    let g = glide(i);
                    let m = was.var + (now.var - was.var) * (i + 1) as f32 * step;
                    let mut y = one(ch.svf[0].tick(*x, g, k, 0.0), *x, m);
                    if twice {
                        y = one(ch.svf[1].tick(y, g, k, 0.0), y, m);
                    }
                    *x = y;
                }
            }
            k if (k as u8) >= CombP as u8 && (k as u8) <= FlangePhase as u8 => {
                // the way round the loop: which filter sits in it, which sign
                let j = k as u8 - CombP as u8;
                let flange = j >= 8;
                let j2 = if flange { j - 8 } else { j };
                let (shape, minus) = if k == FlangePhase { (3, false) } else { (j2 / 2, j2 % 2 == 1) };
                let sign = if minus { -1.0 } else { 1.0 };
                let fb = sign * if flange { 0.92 * r } else { 0.985 * r.powf(0.6) };
                let lo = warp((hz * 2f32.powf(1.0 + 6.0 * (1.0 - v))).min(rate * 0.4));
                let hi = warp((hz * 2f32.powf(4.0 * v - 2.0)).min(rate * 0.4));
                let wide = 0.5 + 5.0 * v;
                let (wl, wh) = (warp((hz * 2f32.powf(wide)).min(rate * 0.4)), warp(hz * 2f32.powf(-wide)));
                let d0 = rate / was.hz[c];
                let d1 = rate / hz;
                for (i, x) in x.iter_mut().enumerate() {
                    let d = d0 + (d1 - d0) * (i + 1) as f32 * step;
                    // a negative loop sings an octave down: half the length
                    let d = if minus { d * 0.5 } else { d };
                    self.lines.at += i;
                    let mut y = self.lines.read(c, d);
                    self.lines.at -= i;
                    y = match shape {
                        1 => ch.pole[0].low(y, lo),
                        2 => y - ch.pole[0].low(y, hi),
                        3 => {
                            let z = ch.pole[0].low(y, wl);
                            z - ch.pole[1].low(z, wh)
                        }
                        _ => y,
                    };
                    if k == FlangePhase {
                        for p in ch.pole[2..6].iter_mut() {
                            y = p.turn(y, g1);
                        }
                    }
                    let w = sat((*x + fb * y) * 0.25) * 4.0;
                    let at = (self.lines.at + i) & (LINE - 1);
                    self.lines.buf[c][at] = undenormal(w);
                    *x = if flange { sign * y } else { sign * y * (1.0 + 0.5 * r) };
                }
            }
            k if (k as u8) >= Phase12P as u8 && (k as u8) <= Phase48HLN as u8 => {
                let j = k as u8 - Phase12P as u8;
                let stages = if j < 8 { 2 + (j / 2) as usize * 2 } else { 8 };
                let shape = if j < 8 { 0 } else { (j - 8) / 2 + 1 };
                let fb = if j % 2 == 1 { -0.93 } else { 0.93 } * r;
                let lo = warp((hz * 2f32.powf(1.0 + 6.0 * (1.0 - v))).min(rate * 0.4));
                let hi = warp((hz * 2f32.powf(4.0 * v - 2.0)).min(rate * 0.4));
                let wide = 0.5 + 5.0 * v;
                let (wl, wh) = (warp((hz * 2f32.powf(wide)).min(rate * 0.4)), warp(hz * 2f32.powf(-wide)));
                for (i, x) in x.iter_mut().enumerate() {
                    let g = glide(i);
                    let mut b = ch.x[0];
                    b = match shape {
                        1 => ch.pole[8].low(b, lo),
                        2 => b - ch.pole[8].low(b, hi),
                        3 => {
                            let z = ch.pole[8].low(b, wl);
                            z - ch.pole[9].low(z, wh)
                        }
                        _ => b,
                    };
                    let mut y = *x + fb * b;
                    for p in ch.pole[..stages].iter_mut() {
                        y = p.turn(y, g);
                    }
                    ch.x[0] = y.clamp(-8.0, 8.0);
                    *x = y;
                }
            }
            LowEq6 | LowEq12 | BandEq12 | HighEq6 | HighEq12 => {
                // 0 cuts the band away, 0.5 leaves it, 1 is +18 dB
                let gain = (2.0 * v).powi(3);
                let k = damping(r);
                for (i, x) in x.iter_mut().enumerate() {
                    let g = glide(i);
                    let part = match kind {
                        LowEq6 => ch.pole[0].low(*x, g),
                        HighEq6 => *x - ch.pole[0].low(*x, g),
                        LowEq12 => {
                            let o = ch.svf[0].tick(*x, g, k, 0.0);
                            // low plus half the band sums flat with the rest
                            o[0] + 0.5 * k * o[1]
                        }
                        HighEq12 => {
                            let o = ch.svf[0].tick(*x, g, k, 0.0);
                            o[2] + 0.5 * k * o[1]
                        }
                        _ => ch.svf[0].tick(*x, g, k, 0.0)[1] * k,
                    };
                    *x += (gain - 1.0) * part;
                }
            }
            RingMod | RingMod2 => {
                let inc = hz / rate;
                let inc2 = hz * 2f32.powf(v * 3.0) / rate;
                for x in x.iter_mut() {
                    ch.x[0] += inc;
                    ch.x[0] -= ch.x[0].floor();
                    *x *= sin_turn(ch.x[0]);
                    if kind == RingMod2 {
                        ch.x[1] += inc2;
                        ch.x[1] -= ch.x[1].floor();
                        *x *= sin_turn(ch.x[1]) * 1.4;
                    }
                }
            }
            SampHold | SampHoldN => {
                let inc = (hz / rate).min(1.0);
                for x in x.iter_mut() {
                    ch.x[0] += inc;
                    if ch.x[0] >= 1.0 {
                        ch.x[0] -= 1.0;
                        ch.x[1] = *x;
                    }
                    *x = if kind == SampHold { ch.x[1] } else { *x - ch.x[1] };
                }
            }
            Combs | Allpasses | Reverb | Diffuser => {
                let base = (rate / hz).clamp(2.0, (LINE / 5) as f32);
                let damp = warp(18000.0 * 2f32.powf(-7.0 * v));
                // four stretches of one buffer, each its own line
                const Q: usize = LINE / 4;
                let ratios = if kind == Combs { [1.0, 0.787, 0.659, 0.531] } else { [1.0, 0.713, 0.527, 0.379] };
                let stages = if kind == Diffuser { 1.0 + 3.0 * v } else { 4.0 };
                let at = self.lines.at;
                let buf = &mut self.lines.buf[c];
                let mut line = |k: usize, i: usize, d: f32, put: &mut dyn FnMut(f32) -> f32| -> f32 {
                    let d = d.clamp(1.0, (Q - 3) as f32);
                    let j = d as usize;
                    let t = d - j as f32;
                    let p = at + i;
                    let a = buf[k * Q + (p.wrapping_sub(j) & (Q - 1))];
                    let b = buf[k * Q + (p.wrapping_sub(j + 1) & (Q - 1))];
                    let y = a + (b - a) * t;
                    buf[k * Q + (p & (Q - 1))] = undenormal(put(y));
                    y
                };
                for (i, x) in x.iter_mut().enumerate() {
                    let i0 = *x;
                    if kind == Combs {
                        let mut sum = 0.0;
                        for (k, m) in ratios.iter().enumerate() {
                            let p = &mut ch.pole[k];
                            sum += line(k, i, base * m, &mut |y| i0 + 0.97 * r.powf(0.6) * p.low(y, damp));
                        }
                        *x = sum * 0.4;
                    } else {
                        let gain = if kind == Reverb { 0.62 } else { 0.35 + 0.6 * r };
                        let loop_in = if kind == Reverb { ch.pole[8].low(ch.x[0], damp) * 0.95 * r } else { 0.0 };
                        let mut y = i0 + loop_in;
                        for (k, m) in ratios.iter().enumerate() {
                            let part = (stages - k as f32).clamp(0.0, 1.0);
                            if part == 0.0 {
                                break;
                            }
                            let p = &mut ch.pole[k];
                            let input = y;
                            let mut w = 0.0;
                            let d = line(k, i, base * m, &mut |d| {
                                let d = if kind == Reverb { d } else { p.low(d, damp) };
                                w = input + gain * d;
                                w
                            });
                            y += (d - gain * w - y) * part;
                        }
                        ch.x[0] = y.clamp(-8.0, 8.0);
                        *x = y;
                    }
                }
            }
            French => {
                let k = damping(r * 0.92);
                let k2 = damping(v * 0.95);
                for (i, x) in x.iter_mut().enumerate() {
                    let g = glide(i);
                    let y = ch.svf[0].tick(sat(*x * 1.4), g, k, 0.6)[0];
                    *x = sat(ch.svf[1].tick(y, g * 0.93, k2, 0.4)[0] * 1.1);
                }
            }
            AddBass => {
                let k = damping(r);
                for (i, x) in x.iter_mut().enumerate() {
                    let g = glide(i);
                    let low = sat(ch.svf[0].tick(*x, g, k, 0.0)[0] * 1.5);
                    let once = ch.pole[1].turn(*x, g);
                    let thru = ch.pole[0].turn(once, g);
                    *x = low + thru * v;
                }
            }
            Formant1 | Formant2 | Formant3 => {
                let p = crate::spec::cutoff_knob(hz) * 7.0;
                let j = (p as usize).min(6);
                let t = (p - j as f32).clamp(0.0, 1.0);
                let shift = 2f32.powf((v - 0.0) * 1.6 - if kind == Formant2 { 0.35 } else { 0.0 });
                let k = 0.32 * (1.0 - r).powf(1.3) + 0.03;
                let levels = match kind {
                    Formant1 => [1.0, 0.55, 0.3],
                    Formant2 => [1.0, 0.8, 0.0],
                    _ => [0.9, 0.9, 0.55],
                };
                let g: [f32; 3] = std::array::from_fn(|m| warp((VOWELS[j][m] * (VOWELS[j + 1][m] / VOWELS[j][m]).powf(t) * shift).min(rate * 0.4)));
                for x in x.iter_mut() {
                    let i0 = *x;
                    *x = 0.0;
                    for m in 0..3 {
                        *x += ch.svf[m].tick(i0, g[m], k, 0.0)[1] * k.sqrt() * levels[m] * 1.1;
                    }
                }
            }
            BandReject => {
                let w = 2f32.powf(0.15 + 3.0 * v);
                let (a, b) = (warp(hz / w), warp((hz * w).min(rate * 0.4)));
                let k = damping(r * 0.8);
                for x in x.iter_mut() {
                    let lp = ch.svf[0].tick(*x, a, k, 0.0)[0];
                    let lp = ch.svf[1].tick(lp, a, 1.3, 0.0)[0];
                    let hp = ch.svf[2].tick(*x, b, k, 0.0)[2];
                    let hp = ch.svf[3].tick(hp, b, 1.3, 0.0)[2];
                    *x = lp + hp;
                }
            }
            DistComb1Lp | DistComb1Bp | DistComb2Lp | DistComb2Bp => {
                let band = matches!(kind, DistComb1Bp | DistComb2Bp);
                let sign = if matches!(kind, DistComb2Lp | DistComb2Bp) { -1.0 } else { 1.0 };
                let d = rate / crate::spec::cutoff_hz(v);
                for (i, x) in x.iter_mut().enumerate() {
                    self.lines.at += i;
                    let y = self.lines.read(c, d);
                    self.lines.at -= i;
                    let o = ch.svf[0].tick(sat(*x + sign * 1.05 * r * y), glide(i), 1.0, 0.0);
                    let out = if band { o[1] } else { o[0] };
                    let at = (self.lines.at + i) & (LINE - 1);
                    self.lines.buf[c][at] = undenormal(out);
                    *x = out;
                }
            }
            ScreamLp | ScreamBp => {
                let g2 = warp(crate::spec::cutoff_hz(0.35 + 0.6 * v));
                let k = damping(r);
                let hot = ((now.gain - 1.0) / 5.3).clamp(0.0, 1.0);
                let fb = 6.0 * (hot - 0.45).max(0.0) + r * 1.2;
                for (i, x) in x.iter_mut().enumerate() {
                    // the loop: band-passed at its own corner, squashed, back in
                    let back = sat(ch.svf[1].tick(ch.x[0], g2, 0.7, 0.0)[1] * fb);
                    let o = ch.svf[0].tick(sat(*x * 0.8) + back, glide(i), k, 0.2);
                    let y = if kind == ScreamLp { o[0] } else { o[1] };
                    ch.x[0] = y;
                    *x = y;
                }
            }
            Wasp => {
                let k = damping(r * 0.97);
                for (i, x) in x.iter_mut().enumerate() {
                    // CMOS inverters: lopsided and buzzy
                    let u = *x * 1.6 + 0.08;
                    let u = u / (1.0 + 0.55 * u.abs()) - 0.076;
                    let o = ch.svf[0].tick(u, glide(i), k, 1.2);
                    let bent = |v: f32| if v > 0.0 { sat(v * 1.3) / 1.15 } else { v / (1.0 - 0.35 * v) };
                    let (l, h) = (bent(o[0]), bent(o[2]));
                    let t = v * 2.0;
                    *x = if t < 1.0 { l + h * t } else { l * (2.0 - t) + h };
                }
            }
            DjMixer => {
                let p = crate::spec::cutoff_knob(hz) * 2.0 - 1.0;
                let k = damping(0.12 + r * 0.7);
                let g = if p < 0.0 { warp(20000.0f32.min(rate * 0.42) * 2f32.powf(9.0 * p)) } else { warp(20.0 * 2f32.powf(9.0 * p)) };
                let part = (p.abs() * 20.0).min(1.0);
                for x in x.iter_mut() {
                    let o = ch.svf[0].tick(*x, g, k, 0.0);
                    let o = ch.svf[1].tick(if p < 0.0 { o[0] } else { o[2] }, g, 1.2, 0.0);
                    let y = if p < 0.0 { o[0] } else { o[2] };
                    *x += (y - *x) * part;
                }
            }
            Comb2 => {
                let fb = 0.99 * r.powf(0.5);
                let (d1, d2) = (rate / hz, rate / crate::spec::cutoff_hz(v.max(0.02)));
                for (i, x) in x.iter_mut().enumerate() {
                    self.lines.at += i;
                    let (a, b) = (self.lines.read(c, d1), self.lines.read(c, d2));
                    self.lines.at -= i;
                    let y = 0.5 * (a + b);
                    let at = (self.lines.at + i) & (LINE - 1);
                    self.lines.buf[c][at] = undenormal(sat((*x + fb * (y + 0.35 * (a - b))) * 0.5) * 2.0);
                    *x = *x * 0.5 + y;
                }
            }
            ExpMm | ExpBp => {
                let k = damping(r * 0.98);
                for (i, x) in x.iter_mut().enumerate() {
                    let o = ch.svf[0].tick(sat(*x * 0.9) * 1.1, glide(i), k, 0.7);
                    *x = if kind == ExpBp {
                        o[1] * k.max(0.4)
                    } else {
                        let t = v * 2.0;
                        if t < 1.0 {
                            o[0] + o[2] * t
                        } else {
                            o[0] * (2.0 - t) + o[2]
                        }
                    };
                }
            }
            _ => {
                let k = damping(r);
                for (i, x) in x.iter_mut().enumerate() {
                    *x = ch.svf[0].tick(*x, glide(i), k, 0.0)[0];
                }
            }
        }
    }
}

/// The gain of a filter over frequency, measured on the real thing: for
/// drawing. `out` holds dB at frequencies spread evenly over the octaves
/// from 20 Hz to 20 kHz.
pub fn response(s: &FilterSet, out: &mut [f32]) {
    use rustfft::num_complex::Complex32;
    const N: usize = 8192;
    let rate = 88200.0;
    let mut f = Filter::new(rate);
    let mut l = vec![0.0f32; N];
    let mut r = vec![0.0f32; N];
    // quiet, so the curved models show their small-signal shape
    l[0] = 0.01;
    r[0] = 0.01;
    // a settled filter doesn't glide in
    let set = FilterSet { drive: 0.0, ..*s };
    for (a, b) in l.chunks_mut(super::MAX_BLOCK).zip(r.chunks_mut(super::MAX_BLOCK)) {
        f.process(&set, a, b);
    }
    let mut buf: Vec<Complex32> = l.iter().map(|x| Complex32::new(x * 100.0, 0.0)).collect();
    crate::wave::fft(N, false).process(&mut buf);
    let n = out.len();
    for (i, o) in out.iter_mut().enumerate() {
        let hz = 20.0 * 1000f32.powf(i as f32 / (n - 1) as f32);
        let p = hz / rate * N as f32;
        let k = p as usize;
        let t = p - k as f32;
        let m = buf[k].norm() * (1.0 - t) + buf[k + 1].norm() * t;
        *o = 20.0 * m.max(1e-6).log10();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    const RATE: f32 = 96000.0;

    fn set(kind: FilterKind, hz: f32, reso: f32) -> FilterSet {
        FilterSet { kind, hz: [hz; 2], reso, drive: 0.0, var: 0.0, mix: 1.0, level: 1.0 }
    }

    /// Gain in dB of a sine of `amp` through the filter.
    fn gain(s: &FilterSet, hz: f32, amp: f32) -> f32 {
        let mut f = Filter::new(RATE);
        let (mut e, mut n) = (0.0f64, 0);
        let total = 24000;
        let mut i = 0;
        while i < total {
            let mut l = [0.0f32; 32];
            for (k, v) in l.iter_mut().enumerate() {
                *v = amp * (TAU * hz * (i + k) as f32 / RATE).sin();
            }
            let mut r = l;
            f.process(s, &mut l, &mut r);
            if i > total / 2 {
                e += l.iter().map(|v| (*v as f64).powi(2)).sum::<f64>();
                n += 32;
            }
            i += 32;
        }
        10.0 * (e / n as f64 * 2.0 / (amp as f64).powi(2)).max(1e-12).log10() as f32
    }

    #[test]
    fn slopes_are_what_the_names_say() {
        use FilterKind::*;
        for (kind, slope) in [(MgL6, 6.0), (MgL12, 12.0), (MgL18, 18.0), (MgL24, 24.0), (L6, 6.0), (L12, 12.0), (L18, 18.0), (L24, 24.0), (Ladder, 24.0), (German, 24.0)] {
            let s = set(kind, 500.0, 0.0);
            assert!(gain(&s, 40.0, 0.1).abs() < 1.0, "{kind:?} passes the lows");
            let fall = gain(&s, 4000.0, 0.1) - gain(&s, 8000.0, 0.1);
            assert!((fall - slope).abs() < 1.5, "{kind:?} falls {fall} dB an octave");
        }
        for (kind, slope) in [(H6, 6.0), (H12, 12.0), (H18, 18.0), (H24, 24.0)] {
            let s = set(kind, 2000.0, 0.0);
            let fall = gain(&s, 200.0, 0.1) - gain(&s, 100.0, 0.1);
            assert!((fall - slope).abs() < 1.5, "{kind:?} falls {fall} dB an octave");
        }
        let n = set(N12, 1000.0, 0.3);
        assert!(gain(&n, 1000.0, 0.1) < -30.0 && gain(&n, 100.0, 0.1).abs() < 1.0);
    }

    #[test]
    fn resonance_peaks_at_the_corner() {
        use FilterKind::*;
        for kind in [MgL12, MgL24, L12, L24, Ladder, AcidLadder, EmsLadder, German, Wasp, ExpMm] {
            let s = set(kind, 800.0, 0.85);
            let best = [300.0f32, 400.0, 500.0, 600.0, 700.0, 800.0, 900.0, 1000.0, 1150.0, 1300.0, 1600.0].into_iter().max_by(|a, b| gain(&s, *a, 0.02).total_cmp(&gain(&s, *b, 0.02))).unwrap();
            let lift = gain(&s, best, 0.02) - gain(&s, 60.0, 0.02);
            assert!((600.0..=1150.0).contains(&best), "{kind:?} peaks at {best}");
            assert!(lift > 6.0, "{kind:?} rings by {lift} dB");
        }
    }

    /// Every type at every extreme, with a loud noisy input and a jumping
    /// corner: finite, bounded, and quiet again afterwards.
    #[test]
    fn nothing_blows_up() {
        std::thread::scope(|sc| {
            for chunk in FilterKind::ALL.chunks(FilterKind::ALL.len().div_ceil(6)) {
                sc.spawn(move || {
                    for kind in chunk {
                        for (reso, drive, var) in [(0.0, 0.0, 0.0), (1.0, 1.0, 1.0), (1.0, 0.0, 0.5), (0.5, 1.0, 0.0), (0.9, 0.7, 0.9)] {
                            let mut f = Filter::new(RATE);
                            let mut seed = 1u32;
                            let mut loudest = 0.0f32;
                            for b in 0..600 {
                                let hz = [30.0, 18000.0, 700.0, 3000.0][(b / 40) % 4];
                                let s = FilterSet { kind: *kind, hz: [hz, hz * 1.2], reso, drive, var, mix: 1.0, level: 1.0 };
                                let mut l = [0.0f32; 32];
                                if b < 400 {
                                    for v in l.iter_mut() {
                                        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                                        *v = seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
                                    }
                                }
                                let mut r = l;
                                f.process(&s, &mut l, &mut r);
                                for v in l.iter().chain(&r) {
                                    assert!(v.is_finite(), "{kind:?}");
                                    loudest = loudest.max(v.abs());
                                }
                            }
                            assert!(loudest < 300.0, "{kind:?} at {reso} {drive} {var} reaches {loudest}");
                        }
                    }
                });
            }
        });
    }

    #[test]
    fn drive_is_the_measured_gain() {
        assert!((20.0 * drive_gain(0.25).log10() - 7.6).abs() < 0.1);
        assert!((20.0 * drive_gain(1.0).log10() - 16.0).abs() < 0.1);
    }
}
