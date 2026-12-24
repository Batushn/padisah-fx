//! The oscillators. Every engine (wavetable, sample, multisample, granular,
//! spectral) plays up to sixteen unison voices and writes a stereo block
//! plus the mono signal other oscillators modulate with.

use super::shaper::{self, sin_turn};
use super::MAX_BLOCK;
use crate::names::*;
use crate::patch::Multi;
use crate::sample::{MultiSet, Sample};
use crate::spec::o;
use crate::wave::Wavetable;
use std::sync::Arc;

pub const MAX_UNISON: usize = 16;
const GRAINS: usize = 48;

/// What an oscillator plays, shared by all voices.
pub struct OscSource {
    pub table: Arc<Wavetable>,
    pub sample: Option<Arc<Sample>>,
    pub set: Option<Arc<MultiSet>>,
    pub multi: Multi,
    /// The drawn remap curves as lookups of 257 points.
    pub remap: [Vec<f32>; 2],
}

/// The other signals an oscillator may be modulated with, one block each.
pub struct Cross<'a> {
    pub next: &'a [f32; MAX_BLOCK],
    pub other: &'a [f32; MAX_BLOCK],
    pub noise: &'a [f32; MAX_BLOCK],
    pub sub: &'a [f32; MAX_BLOCK],
    pub filter: [&'a [f32; MAX_BLOCK]; 2],
}

impl Cross<'_> {
    fn get(&self, s: CrossSource) -> &[f32; MAX_BLOCK] {
        match s {
            CrossSource::Next => self.next,
            CrossSource::Other => self.other,
            CrossSource::Noise => self.noise,
            CrossSource::Sub => self.sub,
            CrossSource::Filter1 => self.filter[0],
            CrossSource::Filter2 => self.filter[1],
        }
    }
}

/// How the unison voices are spread, worked out again only when a knob moves.
#[derive(Clone, Copy)]
struct Spread {
    key: [f32; 9],
    count: usize,
    /// Pitch ratio, left and right gain of each voice, and where it sits
    /// between the outermost ones (-1..1).
    ratio: [f32; MAX_UNISON],
    left: [f32; MAX_UNISON],
    right: [f32; MAX_UNISON],
    at: [f32; MAX_UNISON],
    /// Gain of the mono signal per voice.
    mono: f32,
}

/// How much louder or quieter a stack of voices is than one, in dB.
fn stack_db(n: usize) -> f32 {
    [0.0, -1.7, -2.8, -0.9, -1.0, 0.0, 0.0, 0.8, 1.0, 1.2, 1.3, 1.4, 1.4, 1.4, 1.4, 1.4][n.clamp(1, 16) - 1]
}

impl Spread {
    fn new() -> Self {
        Self { key: [f32::NAN; 9], count: 1, ratio: [1.0; MAX_UNISON], left: [1.0; MAX_UNISON], right: [1.0; MAX_UNISON], at: [0.0; MAX_UNISON], mono: 1.0 }
    }

    fn update(&mut self, v: &[f32], pan: f32, dice: &[f32; MAX_UNISON]) {
        let key = [v[o::UNISON], v[o::DETUNE], v[o::RANGE], v[o::MODE], v[o::STACK], v[o::BLEND], v[o::WIDTH], pan, dice[0]];
        if key == self.key {
            return;
        }
        self.key = key;
        let n = (v[o::UNISON].round() as usize).clamp(1, MAX_UNISON);
        self.count = n;
        let mode = UniMode::at(v[o::MODE]);
        let stack = UniStack::at(v[o::STACK]);
        let semis = v[o::DETUNE] * v[o::RANGE];
        let width = v[o::WIDTH] / 100.0;
        // the voice in the middle (or the two around it) against the others
        let blend = v[o::BLEND] / 100.0;
        let (mid, side) = if n <= 2 {
            (1.0, 1.0)
        } else if blend < 0.75 {
            (1.0, blend / 0.75)
        } else {
            (1.0 - (blend - 0.75) / 0.25 * 0.8, 1.0)
        };
        let mut power = 0.0;
        let mut gains = [0.0f32; MAX_UNISON];
        for i in 0..n {
            let x = if n == 1 { 0.0 } else { i as f32 / (n - 1) as f32 * 2.0 - 1.0 };
            let a = x.abs();
            let bent = match mode {
                UniMode::Linear => a,
                UniMode::Super => a * (0.86 + 0.14 * a) + if n > 2 && a < 0.99 { 0.045 * ((i * 5 % 3) as f32 - 1.0) } else { 0.0 },
                UniMode::Exp => a.powf(1.55),
                UniMode::Inv => 1.0 - (1.0 - a).powf(1.9),
                UniMode::Random => dice[i].abs(),
            };
            let sign = if mode == UniMode::Random { dice[i].signum() } else { x.signum() };
            let central = n % 2 == 1 && i == n / 2 || n % 2 == 0 && (i == n / 2 || i + 1 == n / 2);
            let add = match stack {
                UniStack::Off => 0.0,
                UniStack::Oct1 | UniStack::Oct2 | UniStack::Oct3 => {
                    let up = stack.index() - UniStack::Oct1.index() + 1;
                    12.0 * (i % (up + 1)) as f32
                }
                UniStack::Fifth1 | UniStack::Fifth2 | UniStack::Fifth3 => {
                    let up = stack.index() - UniStack::Fifth1.index() + 1;
                    let k = i % (2 * up + 1);
                    12.0 * (k / 2) as f32 + if k % 2 == 1 { 7.0 } else { 0.0 }
                }
                UniStack::Center12 => if central { -12.0 } else { 0.0 },
                UniStack::Center24 => if central { -24.0 } else { 0.0 },
            };
            self.ratio[i] = 2f32.powf((sign * bent * semis + add) / 12.0);
            self.at[i] = x;
            let g = if central { mid } else { side };
            gains[i] = g;
            power += g * g;
        }
        let total = 10f32.powf(stack_db(n) / 20.0) / power.max(1e-6).sqrt();
        for i in 0..n {
            // voices take turns left and right, the outer ones furthest out
            let turn = if self.at[i] == 0.0 { 0.0 } else { self.at[i].abs().max(0.35) * if i % 2 == 0 { -1.0 } else { 1.0 } };
            let p = (turn * width + pan).clamp(-1.0, 1.0);
            let (l, r) = pan_gains(p);
            self.left[i] = l * gains[i] * total;
            self.right[i] = r * gains[i] * total;
        }
        self.mono = 1.0 / (n as f32).sqrt();
    }
}

/// Constant power, 0 dB in the middle.
#[inline]
pub fn pan_gains(p: f32) -> (f32, f32) {
    let a = (p.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    (a.cos() * std::f32::consts::SQRT_2, a.sin() * std::f32::consts::SQRT_2)
}

#[derive(Clone, Copy, Default)]
struct Grain {
    /// Samples left and in total.
    left: f32,
    len: f32,
    pos: f64,
    step: f32,
    gain: [f32; 2],
    level: u8,
}

/// Memories of one unison voice's warps.
#[derive(Clone, Copy, Default)]
struct WarpState {
    svf: [f32; 2],
    last: f32,
}

/// The part of a voice that belongs to one oscillator.
pub struct Osc {
    phase: [f32; MAX_UNISON],
    dice: [f32; MAX_UNISON],
    spread: Spread,
    warp: [[WarpState; 2]; MAX_UNISON],
    /// Position in the sample, one per layer and unison voice.
    pos: [[f64; MAX_UNISON]; 4],
    /// Playing backwards at the moment (ping-pong).
    back: [[bool; MAX_UNISON]; 4],
    ended: [[bool; MAX_UNISON]; 4],
    regions: [Option<usize>; 4],
    region_env: [super::env::Env; 4],
    grains: Box<[Grain; GRAINS]>,
    grain_wait: f32,
    scan: f64,
    rng: u32,
    fresh: bool,
    released: bool,
    /// Last block's values, to glide from.
    was: Glide,
    pub left: [f32; MAX_BLOCK],
    pub right: [f32; MAX_BLOCK],
    /// Before the level knob, for the other oscillators.
    pub mono: [f32; MAX_BLOCK],
    /// Where the sound is read, 0..1, for drawing.
    pub at: f32,
}

#[derive(Clone, Copy, Default)]
struct Glide {
    pos: f32,
    amt: [f32; 2],
    level: f32,
}

/// What a voice tells its oscillators for a block.
pub struct OscTick<'a> {
    /// The oscillator's parameters, modulated ([`o`] offsets).
    pub v: &'a [f32],
    pub hz: f32,
    /// The played note, bends and all, for samples.
    pub note: f32,
    pub velocity: f32,
    pub pan: f32,
    pub rate: f32,
    pub n: usize,
}

impl Default for Osc {
    fn default() -> Self {
        Self::new()
    }
}

#[inline]
fn bias(t: f32, c: f32) -> f32 {
    // 0..1 to 0..1; above 1 it lingers at the start and rushes at the end
    t / (t + c * (1.0 - t))
}

impl Osc {
    pub fn new() -> Self {
        Self {
            phase: [0.0; MAX_UNISON],
            dice: [0.5; MAX_UNISON],
            spread: Spread::new(),
            warp: Default::default(),
            pos: [[0.0; MAX_UNISON]; 4],
            back: [[false; MAX_UNISON]; 4],
            ended: [[false; MAX_UNISON]; 4],
            regions: [None; 4],
            region_env: Default::default(),
            grains: Box::new([Grain::default(); GRAINS]),
            grain_wait: 0.0,
            scan: 0.0,
            rng: 1,
            fresh: true,
            released: false,
            was: Glide::default(),
            left: [0.0; MAX_BLOCK],
            right: [0.0; MAX_BLOCK],
            mono: [0.0; MAX_BLOCK],
            at: 0.0,
        }
    }

    fn roll(&mut self) -> f32 {
        let mut x = self.rng.max(1);
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x as f32 / u32::MAX as f32
    }

    /// A new note. `turn` counts notes, for round robins.
    pub fn start(&mut self, v: &[f32], src: &OscSource, note: f32, velocity: f32, turn: u32, seed: u32) {
        self.rng = seed | 1;
        self.fresh = true;
        self.released = false;
        self.warp = Default::default();
        let base = v[o::PHASE] / 360.0;
        let rand = v[o::RAND] / 100.0;
        for u in 0..MAX_UNISON {
            self.phase[u] = (base + self.roll() * rand).fract();
            self.dice[u] = self.roll() * 2.0 - 1.0;
        }
        self.back = Default::default();
        self.ended = Default::default();
        self.grains.iter_mut().for_each(|g| g.left = 0.0);
        self.grain_wait = 0.0;
        self.scan = 0.0;
        self.regions = [None; 4];
        let start = (v[o::START] / 100.0).clamp(0.0, 1.0);
        let end = (v[o::END] / 100.0).clamp(start, 1.0);
        match OscKind::at(v[o::KIND]) {
            OscKind::Multisample => {
                if let Some(set) = &src.set {
                    let luck = self.roll();
                    set.pick(note + src.multi.timbre, velocity, turn, luck, &mut self.regions);
                    for l in 0..4 {
                        let Some(r) = self.regions[l].map(|i| &set.regions[i]) else { continue };
                        self.region_env[l].reset();
                        self.region_env[l].trigger();
                        for u in 0..MAX_UNISON {
                            let late = self.roll() * v[o::UNI_START] / 100.0 * r.sample.rate * 0.05;
                            self.pos[l][u] = (r.offset + late) as f64;
                        }
                    }
                }
            }
            OscKind::Sample => {
                if let Some(s) = &src.sample {
                    let n = s.frames() as f32;
                    let back = v[o::REVERSE] > 0.5;
                    for u in 0..MAX_UNISON {
                        let late = self.roll() * rand + self.roll() * v[o::UNI_START] / 100.0;
                        let x = start + (end - start) * if back { 1.0 - late.min(1.0) } else { late.min(1.0) };
                        self.pos[0][u] = (x * n) as f64;
                        self.back[0][u] = back;
                    }
                }
            }
            _ => {}
        }
    }

    pub fn release(&mut self) {
        self.released = true;
        self.region_env.iter_mut().for_each(|e| e.release());
    }

    /// Fills [`Osc::left`], [`Osc::right`] and [`Osc::mono`].
    pub fn render(&mut self, t: &OscTick, src: &OscSource, x: &Cross) {
        let n = t.n;
        self.left[..n].fill(0.0);
        self.right[..n].fill(0.0);
        self.mono[..n].fill(0.0);
        self.spread.update(t.v, t.pan, &self.dice);
        let now = Glide { pos: t.v[o::POS], amt: [t.v[o::AMT1], t.v[o::AMT2]], level: t.v[o::LEVEL] * t.v[o::LEVEL] };
        if self.fresh {
            self.was = now;
        }
        match OscKind::at(t.v[o::KIND]) {
            OscKind::Wavetable => self.wavetable(t, src, x, &now),
            OscKind::Sample => self.sampled(t, src),
            OscKind::Multisample => self.multisampled(t, src),
            OscKind::Granular => self.granular(t, src, false),
            OscKind::Spectral => self.granular(t, src, true),
        }
        if OscKind::at(t.v[o::KIND]) != OscKind::Wavetable {
            self.shape_whole(t, x, &now);
        }
        let (a, b) = (self.was.level, now.level);
        for i in 0..n {
            let g = a + (b - a) * (i + 1) as f32 / n as f32;
            self.left[i] *= g;
            self.right[i] *= g;
        }
        self.was = now;
        self.fresh = false;
    }

    // ------------------------------------------------------- wavetable

    fn wavetable(&mut self, t: &OscTick, src: &OscSource, x: &Cross, now: &Glide) {
        let n = t.n;
        let v = t.v;
        let table = &*src.table;
        let warps = [Warp::at(v[o::WARP1]), Warp::at(v[o::WARP2])];
        let vars = [v[o::VAR1], v[o::VAR2]];
        let spreads = [v[o::SPREAD1] / 100.0, v[o::SPREAD2] / 100.0];
        let smooth = v[o::SMOOTH] > 0.5;
        let last = (table.frames - 1) as f32;
        let count = self.spread.count;
        self.at = now.pos / 256.0;
        let ramp = 1.0 / n as f32;
        for u in 0..count {
            let side = self.spread.at[u];
            let step = (t.hz / t.rate * self.spread.ratio[u]).min(0.49);
            let amount = |k: usize, glide: &Glide| (glide.amt[k] + spreads[k] * side * 0.5).clamp(0.0, 1.0);
            // the phase of every sample, before any warp
            let mut ph = [0.0f32; MAX_BLOCK];
            let mut p = self.phase[u];
            let speed = (0..2).find_map(|k| match warps[k].cross() {
                Some((c @ (CrossKind::FmExp | CrossKind::FmLinear), s)) => Some((k, c, s)),
                _ => None,
            });
            if let Some((k, c, s)) = speed {
                let m = x.get(s);
                let (a, b) = (amount(k, &self.was), amount(k, now));
                for i in 0..n {
                    ph[i] = p;
                    let w = a + (b - a) * i as f32 * ramp;
                    let by = if c == CrossKind::FmExp { 2f32.powf((m[i] * w * 5.0).clamp(-8.0, 8.0)) } else { (1.0 + m[i] * w * 8.0).max(0.0) };
                    p += (step * by).min(0.49);
                    p -= p.floor();
                }
            } else {
                for q in ph[..n].iter_mut() {
                    *q = p;
                    p += step;
                    if p >= 1.0 {
                        p -= 1.0;
                    }
                }
            }
            self.phase[u] = p;

            // warps that move the read position
            let mut gain = [1.0f32; MAX_BLOCK];
            let mut stretch = 1.0f32;
            for k in 0..2 {
                if !warps[k].is_phase() {
                    continue;
                }
                let (a, b) = (amount(k, &self.was), amount(k, now));
                stretch *= bend_phase(warps[k], a, b, vars[k], &mut ph[..n], &mut gain[..n], &src.remap[k], x);
            }

            // which frame, and how far towards the next
            let level = Wavetable::level_for(step * stretch, 0.75);
            let span = v[o::SPAN] / 100.0 * side * 128.0;
            let f0 = ((self.was.pos + span) / 256.0).clamp(0.0, 1.0) * last;
            let f1 = ((now.pos + span) / 256.0).clamp(0.0, 1.0) * last;
            let (a, b, m0, m1) = if smooth {
                let i = f1.floor().min((last - 1.0).max(0.0));
                (i, (i + 1.0).min(last), (f0 - i).clamp(0.0, 1.0), (f1 - i).clamp(0.0, 1.0))
            } else {
                (f0.floor(), f1.floor(), 0.0, 1.0)
            };
            let (ca, cb) = (table.cycle(level, a as usize), table.cycle(level, b as usize));
            let mut y = [0.0f32; MAX_BLOCK];
            let selfpd = (0..2).find(|k| matches!(warps[*k], Warp::SelfPd | Warp::Dlm));
            let odd = (0..2).find(|k| warps[*k] == Warp::OddEven);
            if let Some(k) = selfpd {
                let (w0, w1) = (amount(k, &self.was), amount(k, now));
                let st = &mut self.warp[u][k];
                for i in 0..n {
                    let w = w0 + (w1 - w0) * i as f32 * ramp;
                    // the wave bends its own reading; DLM hears itself late
                    let m = if warps[k] == Warp::SelfPd { cb.read(ph[i]) } else { st.last };
                    let q = ph[i] + m * w * if warps[k] == Warp::SelfPd { 0.75 } else { 0.35 };
                    y[i] = cb.read(q - q.floor());
                    st.last = 0.5 * (st.last + y[i]);
                }
            } else if a == b || (m0 == 1.0 && m1 == 1.0) {
                for i in 0..n {
                    y[i] = cb.read(ph[i]);
                }
            } else if m0 == 0.0 && m1 == 0.0 {
                for i in 0..n {
                    y[i] = ca.read(ph[i]);
                }
            } else {
                for i in 0..n {
                    let (p, q) = (ca.read(ph[i]), cb.read(ph[i]));
                    y[i] = p + (q - p) * (m0 + (m1 - m0) * (i + 1) as f32 * ramp);
                }
            }
            if let Some(k) = odd {
                let (w0, w1) = (amount(k, &self.was), amount(k, now));
                for i in 0..n {
                    let w = w0 + (w1 - w0) * i as f32 * ramp;
                    let q = ph[i] + 0.5;
                    let z = cb.read(q - q.floor());
                    let (o, e) = ((y[i] - z) * 0.5, (y[i] + z) * 0.5);
                    y[i] = o * (2.0 - 2.0 * w).min(1.0) + e * (2.0 * w).min(1.0);
                }
            }
            if stretch != 1.0 || warps.contains(&Warp::Flip) {
                for i in 0..n {
                    y[i] *= gain[i];
                }
            }

            // warps that shape the wave
            for k in 0..2 {
                let (a, b) = (amount(k, &self.was), amount(k, now));
                shape_wave(warps[k], a, b, vars[k], &mut y[..n], &mut self.warp[u][k], x, t.rate);
            }
            let (gl, gr) = (self.spread.left[u], self.spread.right[u]);
            for i in 0..n {
                self.left[i] += y[i] * gl;
                self.right[i] += y[i] * gr;
                self.mono[i] += y[i] * self.spread.mono;
            }
        }
    }

    /// The shaping warps over a finished block, for the engines that don't
    /// read a cycle.
    fn shape_whole(&mut self, t: &OscTick, x: &Cross, now: &Glide) {
        for k in 0..2 {
            let w = Warp::at(t.v[[o::WARP1, o::WARP2][k]]);
            if w == Warp::Off || w.is_phase() {
                continue;
            }
            let var = t.v[[o::VAR1, o::VAR2][k]];
            let (a, b) = (self.was.amt[k], now.amt[k]);
            let [s0, s1, ..] = &mut self.warp;
            shape_wave(w, a, b, var, &mut self.left[..t.n], &mut s0[k], x, t.rate);
            shape_wave(w, a, b, var, &mut self.right[..t.n], &mut s1[k], x, t.rate);
            for i in 0..t.n {
                self.mono[i] = 0.5 * (self.left[i] + self.right[i]);
            }
        }
    }

    // ---------------------------------------------------------- samples

    fn sampled(&mut self, t: &OscTick, src: &OscSource) {
        let Some(s) = &src.sample else { return };
        let v = t.v;
        let n = s.frames() as f32;
        let (start, end) = (v[o::START] / 100.0 * n, (v[o::END] / 100.0 * n).max(1.0));
        let mode = LoopMode::at(v[o::LOOP]);
        let (ls, le) = {
            let (a, b) = (v[o::LOOP_START] / 100.0 * n, v[o::LOOP_END] / 100.0 * n);
            (a.min(b), b.max(a + 16.0).min(n))
        };
        let looping = match mode {
            LoopMode::Off => false,
            LoopMode::Tailed => !self.released,
            _ => true,
        };
        let fade = v[o::LOOP_FADE] / 100.0 * (le - ls) * 0.5;
        let base = s.rate / t.rate * 2f32.powf((t.note - s.root.unwrap_or(60.0)) / 12.0) * (v[o::SCAN] / 100.0).abs();
        for u in 0..self.spread.count {
            if self.ended[0][u] {
                continue;
            }
            let step = base * self.spread.ratio[u];
            let level = Sample::level_for(step);
            let (gl, gr) = (self.spread.left[u], self.spread.right[u]);
            let mut p = self.pos[0][u];
            let mut back = self.back[0][u];
            for i in 0..t.n {
                let mut y = s.read(level, p);
                if looping && fade > 1.0 && !back && p as f32 > le - fade && mode != LoopMode::PingPong {
                    // the end of the loop dissolves into what leads to its start
                    let m = ((p as f32 - (le - fade)) / fade).min(1.0);
                    let z = s.read(level, p - (le - ls) as f64);
                    y = [y[0] + (z[0] - y[0]) * m, y[1] + (z[1] - y[1]) * m];
                }
                // no click where a cut begins or ends
                let edge = if looping { 1.0 } else { ((if back { p as f32 - start } else { end - p as f32 }) / (64.0 * step)).clamp(0.0, 1.0) };
                self.left[i] += y[0] * gl * edge;
                self.right[i] += y[1] * gr * edge;
                self.mono[i] += (y[0] + y[1]) * 0.5 * self.spread.mono * edge;
                p += if back { -step as f64 } else { step as f64 };
                if looping {
                    if !back && p as f32 >= le {
                        match mode {
                            LoopMode::PingPong => {
                                p = 2.0 * le as f64 - p;
                                back = true;
                            }
                            LoopMode::Reverse => back = true,
                            _ => p -= (le - ls) as f64,
                        }
                    } else if back && p as f32 <= ls {
                        match mode {
                            LoopMode::PingPong => {
                                p = 2.0 * ls as f64 - p;
                                back = false;
                            }
                            _ => p += (le - ls) as f64,
                        }
                    }
                } else if p as f32 >= end || (p as f32) < start {
                    self.ended[0][u] = true;
                    break;
                }
            }
            self.pos[0][u] = p;
            self.back[0][u] = back;
        }
        self.at = (self.pos[0][0] / n.max(1.0) as f64) as f32;
    }

    fn multisampled(&mut self, t: &OscTick, src: &OscSource) {
        let Some(set) = &src.set else { return };
        for l in 0..4 {
            let Some(r) = self.regions[l].and_then(|i| set.regions.get(i)) else { continue };
            let pick = |k: usize| match src.multi.env[k] {
                Some(x) if src.multi.env_wins => x,
                _ => r.env[k],
            };
            let env = super::env::EnvSet { attack: pick(0).max(0.0005), hold: pick(1), decay: pick(2).max(0.001), sustain: pick(3), release: pick(4).max(0.003), bend: [0.0, 0.2, 0.2] };
            let e0 = self.region_env[l].value;
            let e1 = self.region_env[l].advance(t.n as f32 / t.rate, &env);
            if e0 == 0.0 && e1 == 0.0 {
                continue;
            }
            let follow = src.multi.velocity.map_or(r.velocity, |v| v / 100.0);
            let soft = 1.0 - follow.abs() * (1.0 - if follow >= 0.0 { t.velocity * t.velocity } else { 1.0 - t.velocity * t.velocity });
            let gain = r.gain * soft;
            let (pl, pr) = pan_gains(r.pan);
            let s = &r.sample;
            let n = s.frames() as f32;
            let base = s.rate / t.rate * 2f32.powf(((t.note - r.root) * r.track + r.tune) / 12.0);
            for u in 0..self.spread.count {
                if self.ended[l][u] {
                    continue;
                }
                let step = (base * self.spread.ratio[u]) as f64;
                let level = Sample::level_for(step as f32);
                let (gl, gr) = (self.spread.left[u] * pl * gain, self.spread.right[u] * pr * gain);
                let mut p = self.pos[l][u];
                for i in 0..t.n {
                    let mut y = s.read(level, p);
                    if let Some((ls, le)) = r.looped {
                        let fade = (r.fade * s.rate).min((le - ls) * 0.5).min(ls);
                        if fade > 1.0 && p as f32 > le - fade {
                            let m = ((p as f32 - (le - fade)) / fade).min(1.0);
                            let z = s.read(level, p - (le - ls) as f64);
                            y = [y[0] + (z[0] - y[0]) * m, y[1] + (z[1] - y[1]) * m];
                        }
                        p += step;
                        if p as f32 >= le {
                            p -= (le - ls) as f64;
                        }
                    } else {
                        p += step;
                        if p as f32 >= n {
                            self.ended[l][u] = true;
                            break;
                        }
                    }
                    let e = e0 + (e1 - e0) * i as f32 / t.n as f32;
                    self.left[i] += y[0] * gl * e;
                    self.right[i] += y[1] * gr * e;
                    self.mono[i] += (y[0] + y[1]) * 0.5 * self.spread.mono * e * gain;
                }
                self.pos[l][u] = p;
            }
            self.at = (self.pos[l][0] / n.max(1.0) as f64) as f32;
        }
    }

    // ---------------------------------------------------------- grains

    /// Clouds of short windows. The spectral oscillator is the same with
    /// evenly spaced, overlapping ones: time stands apart from pitch.
    fn granular(&mut self, t: &OscTick, src: &OscSource, even: bool) {
        let Some(s) = &src.sample else { return };
        let v = t.v;
        let n = s.frames() as f32;
        let (start, end) = (v[o::START] / 100.0, (v[o::END] / 100.0).max(v[o::START] / 100.0 + 0.001));
        let secs = n / s.rate;
        let len = if even { 0.075 } else { v[o::GRAIN].clamp(0.002, 10.0) };
        let every = t.rate / if even { 4.0 / len } else { v[o::DENSITY].clamp(0.05, 800.0) };
        let key = if v[o::SCAN_KEY] > 0.5 { 2f32.powf((t.note - 60.0) / 12.0) } else { 1.0 };
        let speed = v[o::SCAN] / 100.0 * key / secs.max(0.001) / t.rate;
        let looping = LoopMode::at(v[o::LOOP]) != LoopMode::Off;
        let window = if even { GrainWindow::Hann } else { GrainWindow::at(v[o::WINDOW]) };
        let (shape, skew) = (v[o::WINDOW_AMT] / 100.0, if even { 0.0 } else { v[o::WINDOW_SKEW] / 100.0 });
        let base = s.rate / t.rate * 2f32.powf((t.note - s.root.unwrap_or(60.0)) / 12.0);
        // overlapping grains add up like noise
        let overlap = (len * t.rate / every).max(1.0);
        let level = if even { 0.5 } else { 1.0 / overlap.sqrt() };
        self.grain_wait -= t.n as f32;
        while self.grain_wait <= 0.0 {
            self.grain_wait += every.max(8.0);
            let at = v[o::SCAN_POS] / 100.0 + self.scan as f32 + (self.roll() - 0.5) * v[o::R_OFFSET] / 100.0;
            let at = if looping { at.rem_euclid(1.0) } else { at };
            if !(0.0..=1.0).contains(&at) && v[o::R_OFFSET] == 0.0 {
                continue;
            }
            let at = start + (end - start) * at.clamp(0.0, 1.0);
            let u = if self.spread.count > 1 { (self.roll() * self.spread.count as f32) as usize % self.spread.count } else { 0 };
            let bend = (self.roll() * 2.0 - 1.0) * v[o::R_PITCH] / 12.0;
            let mut step = base * self.spread.ratio[u] * 2f32.powf(bend);
            let back = v[o::REVERSE] > 0.5;
            if (self.roll() < v[o::R_DIR] / 200.0) != back {
                step = -step;
            }
            let size = (len * t.rate * (1.0 - self.roll() * v[o::R_LENGTH] / 100.0)).max(16.0);
            let pan = (self.roll() * 2.0 - 1.0) * v[o::R_PAN] / 100.0;
            let (pl, pr) = pan_gains(pan);
            let g = level * (1.0 - self.roll() * v[o::R_GAIN] / 100.0) * if self.spread.count > 1 { (self.spread.count as f32).sqrt() } else { 1.0 };
            let gain = [self.spread.left[u] * pl * g, self.spread.right[u] * pr * g];
            // the quietest slot gives way when all are busy
            let slot = (0..GRAINS).min_by(|a, b| self.grains[*a].left.total_cmp(&self.grains[*b].left)).unwrap();
            self.grains[slot] = Grain { left: size, len: size, pos: (at * n) as f64, step, gain, level: Sample::level_for(step) as u8 };
        }
        self.scan += speed as f64 * t.n as f64;
        if looping {
            self.scan = self.scan.rem_euclid(1.0);
        }
        self.at = (start + (end - start) * (v[o::SCAN_POS] / 100.0 + self.scan as f32)).clamp(0.0, 1.0);
        for g in self.grains.iter_mut().filter(|g| g.left > 0.0) {
            for i in 0..t.n {
                let x = 1.0 - g.left / g.len;
                let w = grain_window(window, x, shape, skew);
                let y = s.read(g.level as usize, g.pos);
                self.left[i] += y[0] * w * g.gain[0];
                self.right[i] += y[1] * w * g.gain[1];
                g.pos += g.step as f64;
                g.left -= 1.0;
                if g.left <= 0.0 {
                    break;
                }
            }
        }
        for i in 0..t.n {
            self.mono[i] = 0.5 * (self.left[i] + self.right[i]);
        }
    }
}

/// A grain's loudness along its life.
#[inline]
pub fn grain_window(w: GrainWindow, x: f32, shape: f32, skew: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let x = if skew != 0.0 { bias(x, 2f32.powf(-3.0 * skew)) } else { x };
    let c = 2.0 * x - 1.0;
    let hann = 0.5 - 0.5 * super::shaper::sin_turn(x + 0.25);
    match w {
        GrainWindow::Hann => hann,
        GrainWindow::Welch => 1.0 - c * c,
        GrainWindow::Gaussian => (-c * c * (2.0 + 10.0 * shape)).exp() * (1.0 - c.abs().powi(8)),
        GrainWindow::Blackman => hann * hann * (0.9 + 0.1 * hann),
        GrainWindow::Sinc => {
            let p = c * std::f32::consts::PI * (1.0 + (shape * 4.0).round());
            if p.abs() < 1e-3 {
                1.0
            } else {
                p.sin() / p
            }
        }
        GrainWindow::Tukey | GrainWindow::Trapezoid => {
            let edge = (0.02 + 0.48 * shape).min(0.5);
            let t = (x.min(1.0 - x) / edge).min(1.0);
            if w == GrainWindow::Tukey {
                0.5 - 0.5 * super::shaper::sin_turn(t * 0.5 + 0.25)
            } else {
                t
            }
        }
        GrainWindow::Triangle => 1.0 - c.abs(),
        GrainWindow::ExpDec => (-x * (2.0 + 8.0 * shape)).exp() * (x * 200.0).min(1.0) * ((1.0 - x) * 20.0).min(1.0),
        GrainWindow::ExpDecRev => (-(1.0 - x) * (2.0 + 8.0 * shape)).exp() * (x * 20.0).min(1.0) * ((1.0 - x) * 200.0).min(1.0),
    }
}

/// Moves the read positions of a block. `a` to `b` is the amount across it.
/// Returns how much faster than the note the wave may now be read.
#[allow(clippy::too_many_arguments)]
fn bend_phase(w: Warp, a: f32, b: f32, var: f32, ph: &mut [f32], gain: &mut [f32], remap: &[f32], x: &Cross) -> f32 {
    let n = ph.len();
    let d = (b - a) / n as f32;
    let at = |i: usize| a + d * (i + 1) as f32;
    // both ways around the middle of the knob
    let two = |v: f32| 2f32.powf((v - 0.5) * 7.0);
    let one = |v: f32| 2f32.powf(v * 4.5);
    match w {
        Warp::Sync => {
            let (r0, r1) = (16f32.powf(a), 16f32.powf(b));
            for i in 0..n {
                let r = r0 + (r1 - r0) * (i + 1) as f32 / n as f32;
                let p = ph[i];
                if var > 0.0 && p > 1.0 - var {
                    // a soft reset: the end of the cycle fades out
                    let t = (1.0 - p) / var;
                    gain[i] *= t * t * (3.0 - 2.0 * t);
                }
                let q = p * r;
                ph[i] = q - q.floor();
            }
            r0.max(r1)
        }
        Warp::BendPos | Warp::BendNeg | Warp::BendBoth => {
            let c = |v: f32| match w {
                Warp::BendPos => one(v),
                Warp::BendNeg => 1.0 / one(v),
                _ => two(v),
            };
            let (c0, c1) = (c(a), c(b));
            for i in 0..n {
                let c = c0 + (c1 - c0) * (i + 1) as f32 / n as f32;
                let p = ph[i];
                ph[i] = if p < 0.5 { 0.5 * bias(2.0 * p, c) } else { 1.0 - 0.5 * bias(2.0 - 2.0 * p, c) };
            }
            c1.max(1.0 / c1).sqrt()
        }
        Warp::AsymPos | Warp::AsymNeg | Warp::AsymBoth => {
            let c = |v: f32| match w {
                Warp::AsymPos => one(v),
                Warp::AsymNeg => 1.0 / one(v),
                _ => two(v),
            };
            let (c0, c1) = (c(a), c(b));
            for i in 0..n {
                ph[i] = bias(ph[i], c0 + (c1 - c0) * (i + 1) as f32 / n as f32);
            }
            c1.max(1.0 / c1).sqrt()
        }
        Warp::Pwm => {
            for i in 0..n {
                let k = 1.0 - 0.97 * at(i);
                ph[i] = (ph[i] / k).min(0.99999);
            }
            1.0 / (1.0 - 0.97 * b)
        }
        Warp::Flip => {
            for i in 0..n {
                if ph[i] >= 1.0 - at(i) {
                    gain[i] = -gain[i];
                }
            }
            1.0
        }
        Warp::Mirror => {
            for i in 0..n {
                let c = two(at(i));
                let p = ph[i];
                ph[i] = if p < 0.5 { bias(2.0 * p, c) } else { bias(2.0 - 2.0 * p, c) }.min(0.99999);
            }
            2.0 * two(b).max(1.0 / two(b)).sqrt()
        }
        Warp::Remap1 | Warp::Remap2 | Warp::Remap4 | Warp::Remap3 => {
            let map = |p: f32| {
                let q = p.clamp(0.0, 1.0) * 256.0;
                let k = (q as usize).min(255);
                remap[k] + (remap[k + 1] - remap[k]) * (q - k as f32)
            };
            for i in 0..n {
                let p = ph[i];
                let y = match w {
                    Warp::Remap1 => map(p),
                    Warp::Remap2 => {
                        if p < 0.5 {
                            0.5 * map(2.0 * p)
                        } else {
                            1.0 - 0.5 * map(2.0 - 2.0 * p)
                        }
                    }
                    Warp::Remap4 => {
                        let q = p * 4.0;
                        (q.floor() + map(q - q.floor())) * 0.25
                    }
                    _ => 0.5 - 0.5 * sin_turn(p * 0.5 + 0.25),
                };
                ph[i] = (p + (y - p) * at(i)).clamp(0.0, 0.99999);
            }
            1.0 + b
        }
        Warp::Quantize => {
            for i in 0..n {
                let w = at(i);
                if w > 0.0 {
                    let s = 2f32.powf(1.0 + 7.0 * (1.0 - w));
                    ph[i] = (ph[i] * s).floor() / s;
                }
            }
            1.0
        }
        _ => {
            let Some((kind, s)) = w.cross() else { return 1.0 };
            let deep = match kind {
                CrossKind::Fm => |w: f32| 2.0 * w.powf(1.3),
                CrossKind::Pd => |w: f32| w,
                _ => return 1.0,
            };
            let m = x.get(s);
            let (d0, d1) = (deep(a), deep(b));
            for i in 0..n {
                let q = ph[i] + m[i] * (d0 + (d1 - d0) * (i + 1) as f32 / n as f32);
                ph[i] = q - q.floor();
            }
            1.0 + 3.0 * d1
        }
    }
}

/// The warps that act on the finished wave.
#[allow(clippy::too_many_arguments)]
fn shape_wave(w: Warp, a: f32, b: f32, var: f32, y: &mut [f32], st: &mut WarpState, x: &Cross, rate: f32) {
    let n = y.len();
    let at = |i: usize| a + (b - a) * (i + 1) as f32 / n as f32;
    if let Some(mode) = shaper::of_warp(w) {
        let (g0, g1) = (shaper::drive(mode, a), shaper::drive(mode, b));
        for (i, v) in y.iter_mut().enumerate() {
            let t = (i + 1) as f32 / n as f32;
            *v = shaper::shape(mode, *v, g0 + (g1 - g0) * t, a + (b - a) * t);
        }
        return;
    }
    match w {
        Warp::LowPass | Warp::HighPass => {
            let low = w == Warp::LowPass;
            let hz = |v: f32| 20.0 * 1000f32.powf(if low { 1.0 - v } else { v });
            let g = |v: f32| (std::f32::consts::PI * (hz(v) / rate).min(0.45)).tan();
            let (g0, g1) = (g(a), g(b));
            let k = 1.42 * (1.0 - var).powf(1.5) + 0.06;
            for (i, v) in y.iter_mut().enumerate() {
                let g = g0 + (g1 - g0) * (i + 1) as f32 / n as f32;
                let d = 1.0 / (1.0 + g * (g + k));
                let v3 = *v - st.svf[1];
                let bp = d * (st.svf[0] + g * v3);
                let lp = st.svf[1] + g * bp;
                st.svf[0] = padisah_fx_dsp::undenormal(2.0 * bp - st.svf[0]);
                st.svf[1] = padisah_fx_dsp::undenormal(2.0 * lp - st.svf[1]);
                *v = if low { lp } else { *v - k * bp - lp };
            }
        }
        _ => {
            let Some((kind, s)) = w.cross() else { return };
            let m = x.get(s);
            match kind {
                CrossKind::Am => {
                    for (i, v) in y.iter_mut().enumerate() {
                        let w = at(i);
                        *v *= 1.0 - w + w * (1.0 + m[i]) * 0.5 * 1.4;
                    }
                }
                CrossKind::Rm => {
                    for (i, v) in y.iter_mut().enumerate() {
                        let w = at(i);
                        *v *= 1.0 - w + w * m[i] * 1.4;
                    }
                }
                _ => {}
            }
        }
    }
}

// ------------------------------------------------------------------- noise

/// The noise oscillator: generated colours or a recording.
pub struct Noise {
    rng: u32,
    pink: [[f32; 3]; 2],
    brown: [f32; 2],
    tilt: [f32; 2],
    pos: f64,
    done: bool,
    was: f32,
    fresh: bool,
    pub left: [f32; MAX_BLOCK],
    pub right: [f32; MAX_BLOCK],
    pub mono: [f32; MAX_BLOCK],
}

impl Default for Noise {
    fn default() -> Self {
        Self { rng: 1, pink: Default::default(), brown: [0.0; 2], tilt: [0.0; 2], pos: 0.0, done: false, was: 0.0, fresh: true, left: [0.0; MAX_BLOCK], right: [0.0; MAX_BLOCK], mono: [0.0; MAX_BLOCK] }
    }
}

impl Noise {
    #[inline(always)]
    fn white(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng as f32 * (2.0 / u32::MAX as f32) - 1.0
    }

    pub fn start(&mut self, v: &[f32], sample: Option<&Sample>, seed: u32) {
        use crate::spec::n;
        self.rng = seed | 1;
        self.fresh = true;
        self.done = false;
        let luck = self.white() * 0.5 + 0.5;
        let at = (v[n::START] / 100.0 + luck * v[n::RAND] / 100.0).fract();
        self.pos = sample.map_or(0.0, |s| (at * s.frames() as f32) as f64);
    }

    pub fn render(&mut self, v: &[f32], sample: Option<&Sample>, note: f32, rate: f32, len: usize) {
        use crate::spec::n;
        let kind = NoiseKind::at(v[n::KIND]);
        let level = v[n::LEVEL] * v[n::LEVEL];
        if self.fresh {
            self.was = level;
            self.fresh = false;
        }
        let (gl, gr) = pan_gains(v[n::PAN] / 50.0);
        let color = v[n::COLOR];
        // the colour leans the spectrum around 1.2 kHz
        let c = 1.0 - (-std::f32::consts::TAU * 1200.0 / rate).exp();
        let (lo, hi) = (10f32.powf((0.5 - color) * 1.2), 10f32.powf((color - 0.5) * 1.2));
        match (kind, sample) {
            (NoiseKind::Sample, Some(s)) => {
                let bend = v[n::FINE] / 100.0 + if v[n::TRACK] > 0.5 { note - 60.0 } else { 0.0 };
                let step = (s.rate / rate * 2f32.powf(bend / 12.0)) as f64;
                let level = Sample::level_for(step as f32);
                let (a, b) = s.looped.filter(|(a, b)| b - a > 16.0).unwrap_or((0.0, s.frames() as f32));
                let once = v[n::ONE_SHOT] > 0.5;
                for i in 0..len {
                    let y = if self.done { [0.0; 2] } else { s.read(level, self.pos) };
                    self.left[i] = y[0];
                    self.right[i] = y[1];
                    self.pos += step;
                    if self.pos >= b as f64 {
                        if once {
                            self.done = true;
                        } else {
                            self.pos -= (b - a) as f64;
                        }
                    }
                }
            }
            _ => {
                for i in 0..len {
                    let w = [self.white(), self.white()];
                    let y: [f32; 2] = match kind {
                        NoiseKind::Pink => std::array::from_fn(|c| {
                            let p = &mut self.pink[c];
                            p[0] = 0.99765 * p[0] + w[c] * 0.0990460;
                            p[1] = 0.96300 * p[1] + w[c] * 0.2965164;
                            p[2] = 0.57000 * p[2] + w[c] * 1.0526913;
                            (p[0] + p[1] + p[2] + w[c] * 0.1848) * 0.32
                        }),
                        NoiseKind::Brown => std::array::from_fn(|c| {
                            self.brown[c] = self.brown[c] * 0.9985 + w[c] * 0.045;
                            self.brown[c]
                        }),
                        NoiseKind::Geiger => {
                            // rare single clicks, more of them as the colour opens
                            let odds = 1.0 - 2.0 * (4.0 * 2f32.powf(color * 9.0)) / rate;
                            std::array::from_fn(|c| if w[c].abs() > odds { w[c].signum() } else { 0.0 })
                        }
                        _ => w,
                    };
                    self.left[i] = y[0];
                    self.right[i] = y[1];
                }
            }
        }
        for i in 0..len {
            let y = if kind != NoiseKind::Geiger && (color - 0.5).abs() > 0.005 {
                self.tilt[0] += (self.left[i] - self.tilt[0]) * c;
                self.tilt[1] += (self.right[i] - self.tilt[1]) * c;
                [self.tilt[0] * lo + (self.left[i] - self.tilt[0]) * hi, self.tilt[1] * lo + (self.right[i] - self.tilt[1]) * hi]
            } else {
                [self.left[i], self.right[i]]
            };
            self.mono[i] = 0.5 * (y[0] + y[1]);
            let g = self.was + (level - self.was) * (i + 1) as f32 / len as f32;
            self.left[i] = y[0] * g * gl;
            self.right[i] = y[1] * g * gr;
        }
        self.was = level;
    }
}

// --------------------------------------------------------------------- sub

/// The shapes of the sub oscillator as a table, one frame each.
pub fn sub_table() -> Wavetable {
    let shapes = crate::wave::own("Default Shapes").unwrap();
    let mut all = Vec::with_capacity(6 * crate::wave::FRAME);
    for s in SubShape::ALL {
        for i in 0..crate::wave::FRAME {
            let p = i as f32 / crate::wave::FRAME as f32;
            all.push(match s {
                SubShape::Sine => shapes.cycle(0, 1).read(p),
                SubShape::RoundRect => ((std::f32::consts::TAU * p).sin() * 3.2).tanh() * 0.95,
                SubShape::Triangle => shapes.cycle(0, 2).read(p),
                SubShape::Saw => shapes.cycle(0, 0).read(p),
                SubShape::Square => shapes.cycle(0, 4).read(p),
                SubShape::Pulse => shapes.cycle(0, 6).read(p),
            });
        }
    }
    Wavetable::new("Sub", &all)
}

pub struct Sub {
    phase: f32,
    was: f32,
    fresh: bool,
    pub left: [f32; MAX_BLOCK],
    pub right: [f32; MAX_BLOCK],
    pub mono: [f32; MAX_BLOCK],
}

impl Default for Sub {
    fn default() -> Self {
        Self { phase: 0.0, was: 0.0, fresh: true, left: [0.0; MAX_BLOCK], right: [0.0; MAX_BLOCK], mono: [0.0; MAX_BLOCK] }
    }
}

impl Sub {
    pub fn start(&mut self) {
        self.phase = 0.0;
        self.fresh = true;
    }

    pub fn render(&mut self, v: &[f32], table: &Wavetable, hz: f32, rate: f32, len: usize) {
        use crate::spec::s;
        let level = v[s::LEVEL] * v[s::LEVEL];
        if self.fresh {
            self.was = level;
            self.fresh = false;
        }
        let step = (hz / rate).min(0.49);
        let c = table.cycle(Wavetable::level_for(step, 0.75), v[s::SHAPE].round().max(0.0) as usize);
        let (gl, gr) = pan_gains(v[s::PAN] / 50.0);
        for i in 0..len {
            let y = c.read(self.phase);
            self.phase += step;
            if self.phase >= 1.0 {
                self.phase -= 1.0;
            }
            self.mono[i] = y;
            let g = self.was + (level - self.was) * (i + 1) as f32 / len as f32;
            self.left[i] = y * g * gl;
            self.right[i] = y * g * gr;
        }
        self.was = level;
    }
}
