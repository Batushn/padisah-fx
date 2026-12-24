//! The oscillators. Every engine (wavetable, sample, multisample, granular,
//! spectral) plays up to sixteen unison voices and writes a stereo block
//! plus the mono signal other oscillators modulate with.

use super::edges::{Corners, Tail};
use super::shaper::{self, sin_turn};
use super::spectral::{Ask, Round, Spectral};
use super::MAX_BLOCK;
use crate::names::*;
use crate::patch::Multi;
use crate::sample::{MultiSet, Sample};
use crate::spec::{self, o};
use crate::wave::{Cycle, Wavetable, TOP_HZ};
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
    /// The spectral filter's curve in as many points, or nothing.
    pub mask: Vec<f32>,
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
    /// The gains the last block ended with, to glide from.
    was: [[f32; 2]; MAX_UNISON],
    moving: bool,
}

/// How much louder or quieter a stack of voices is than one, in dB.
fn stack_db(n: usize) -> f32 {
    [0.0, -1.7, -2.8, -0.9, -1.0, 0.0, 0.0, 0.8, 1.0, 1.2, 1.3, 1.4, 1.4, 1.4, 1.4, 1.4][n.clamp(1, 16) - 1]
}

impl Spread {
    fn new() -> Self {
        Self { key: [f32::NAN; 9], count: 1, ratio: [1.0; MAX_UNISON], left: [1.0; MAX_UNISON], right: [1.0; MAX_UNISON], at: [0.0; MAX_UNISON], mono: 1.0, was: [[1.0; 2]; MAX_UNISON], moving: false }
    }

    /// Left and right gain of voice `u`, and what each sample of a block of
    /// `n` adds to them.
    #[inline(always)]
    fn gains(&self, u: usize, n: usize) -> ([f32; 2], [f32; 2]) {
        let (a, b) = (self.was[u], [self.left[u], self.right[u]]);
        if self.moving {
            (a, [(b[0] - a[0]) / n as f32, (b[1] - a[1]) / n as f32])
        } else {
            (b, [0.0; 2])
        }
    }

    fn update(&mut self, v: &[f32], pan: f32, dice: &[f32; MAX_UNISON], fresh: bool) {
        for u in 0..self.count {
            self.was[u] = [self.left[u], self.right[u]];
        }
        let before = self.count;
        self.moving = self.set(v, pan, dice);
        // voices that weren't there have nothing to glide from
        for u in if fresh { 0 } else { before }..self.count {
            self.was[u] = [self.left[u], self.right[u]];
        }
    }

    /// Whether anything changed.
    fn set(&mut self, v: &[f32], pan: f32, dice: &[f32; MAX_UNISON]) -> bool {
        let key = [v[o::UNISON], v[o::DETUNE], v[o::RANGE], v[o::MODE], v[o::STACK], v[o::BLEND], v[o::WIDTH], pan, dice[0]];
        if key == self.key {
            return false;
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
        true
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
    /// What went into a shaper, newest first.
    before: [f32; 3],
}

/// How one unison voice of a wavetable moved last, to find the corners
/// between two blocks.
#[derive(Clone, Copy, Default)]
struct Moved {
    step: f32,
    /// Where the second warp was asked to read.
    second: f32,
    tail: Tail,
}

/// What modulation at audio rate does to the reading of a sample, whose
/// cycle is one of its root note.
pub struct Push {
    pub speed: [f32; MAX_BLOCK],
    /// Cycles ahead, and as many times the last sample ahead of that.
    pub off: [f32; MAX_BLOCK],
    pub own: [f32; MAX_BLOCK],
}

impl Push {
    /// `amounts` before the block and at its end. None if no warp moves the
    /// reading.
    fn new(warps: [Warp; 2], amounts: impl Fn(usize) -> (f32, f32), n: usize, x: &Cross) -> Option<Self> {
        let mut p: Option<Self> = None;
        for (k, w) in warps.into_iter().enumerate() {
            let own = matches!(w, Warp::SelfPd | Warp::Dlm);
            let cross = w.cross().filter(|(c, _)| !matches!(c, CrossKind::Am | CrossKind::Rm));
            if !own && cross.is_none() {
                continue;
            }
            let p = p.get_or_insert(Self { speed: [1.0; MAX_BLOCK], off: [0.0; MAX_BLOCK], own: [0.0; MAX_BLOCK] });
            let (a, b) = amounts(k);
            for i in 0..n {
                let w = a + (b - a) * (i + 1) as f32 / n as f32;
                match cross.map(|(c, s)| (c, x.get(s)[i])) {
                    None => p.own[i] += w * 0.75,
                    Some((CrossKind::FmExp, m)) => p.speed[i] *= 2f32.powf((m * w * 5.0).clamp(-8.0, 8.0)),
                    Some((CrossKind::FmLinear, m)) => p.speed[i] *= (1.0 + m * w * 8.0).max(0.0),
                    Some((CrossKind::Fm, m)) => p.off[i] += m * 2.0 * w.powf(1.3),
                    Some((_, m)) => p.off[i] += m * w,
                }
            }
        }
        p
    }
}

/// The part of a voice that belongs to one oscillator.
pub struct Osc {
    phase: [f32; MAX_UNISON],
    dice: [f32; MAX_UNISON],
    spread: Spread,
    warp: [[WarpState; 2]; MAX_UNISON],
    moved: [Moved; MAX_UNISON],
    /// Position in the sample, one per layer and unison voice.
    pos: [[f64; MAX_UNISON]; 4],
    /// Playing backwards at the moment (ping-pong).
    back: [[bool; MAX_UNISON]; 4],
    ended: [[bool; MAX_UNISON]; 4],
    /// The last sample of each, for warps that listen to themselves.
    heard: [[f32; MAX_UNISON]; 4],
    /// How often it came to an end of the loop, up to 255.
    turns: [u8; MAX_UNISON],
    /// Which copy of the sample the spectral engine reads.
    level: usize,
    /// Lent while a note needs it.
    pub spectral: Option<Box<Spectral>>,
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
    /// Sounds that move the level (in parts of the knob) and the pitch (in
    /// semitones) at every sample.
    pub level: Option<&'a [f32; MAX_BLOCK]>,
    pub pitch: Option<&'a [f32; MAX_BLOCK]>,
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
            moved: Default::default(),
            pos: [[0.0; MAX_UNISON]; 4],
            back: [[false; MAX_UNISON]; 4],
            ended: [[false; MAX_UNISON]; 4],
            heard: [[0.0; MAX_UNISON]; 4],
            turns: [0; MAX_UNISON],
            level: 0,
            spectral: None,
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
        self.moved = Default::default();
        let base = v[o::PHASE] / 360.0;
        let rand = v[o::RAND] / 100.0;
        for u in 0..MAX_UNISON {
            self.phase[u] = (base + self.roll() * rand).fract();
            self.dice[u] = self.roll() * 2.0 - 1.0;
        }
        self.back = Default::default();
        self.ended = Default::default();
        self.heard = Default::default();
        self.turns = Default::default();
        self.grains.iter_mut().for_each(|g| g.left = 0.0);
        self.grain_wait = 0.0;
        self.scan = 0.0;
        self.regions = [None; 4];
        let start = (v[o::START] / 100.0).clamp(0.0, 1.0);
        let end = (v[o::END] / 100.0).clamp(start, 1.0);
        // where a unison voice starts against the others
        let count = v[o::UNISON].round().clamp(1.0, MAX_UNISON as f32);
        let span = |u: usize| if count > 1.0 { (u as f32 / (count - 1.0) - 0.5) * v[o::SPAN] / 100.0 } else { 0.0 };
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
                            // within a cycle, and within 50 ms
                            let late = self.roll() * rand * r.sample.rate / 440.0 * 2f32.powf((69.0 - r.root) / 12.0) + self.roll() * v[o::UNI_START] / 100.0 * r.sample.rate * 0.05;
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
                        let late = (late + span(u)).clamp(0.0, 1.0);
                        let x = start + (end - start) * if back { 1.0 - late } else { late };
                        self.pos[0][u] = (x * n) as f64;
                        self.back[0][u] = back;
                    }
                }
            }
            OscKind::Spectral => {
                // kept from the start marker and the position knob, in parts
                // of the whole sample
                let back = (v[o::REVERSE] > 0.5) != (v[o::SCAN] < 0.0);
                for u in 0..MAX_UNISON {
                    let late = self.roll() * v[o::UNI_START] / 100.0 + span(u);
                    let x = if back && v[o::SCAN_POS] <= 0.0 { 1.0 - late } else { late };
                    self.pos[0][u] = (x * (end - start)) as f64;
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
        self.spread.update(t.v, t.pan, &self.dice, self.fresh);
        let now = Glide { pos: t.v[o::POS], amt: [t.v[o::AMT1], t.v[o::AMT2]], level: t.v[o::LEVEL] * t.v[o::LEVEL] };
        if self.fresh {
            self.was = now;
        }
        match OscKind::at(t.v[o::KIND]) {
            OscKind::Wavetable => self.wavetable(t, src, x, &now),
            OscKind::Sample => self.sampled(t, src, x, &now),
            OscKind::Multisample => self.multisampled(t, src, x, &now),
            OscKind::Granular => self.granular(t, src, x, &now),
            OscKind::Spectral => self.partials(t, src, x, &now),
        }
        if OscKind::at(t.v[o::KIND]) != OscKind::Wavetable {
            self.shape_whole(t, x, &now);
        }
        let (a, b) = (self.was.level, now.level);
        for i in 0..n {
            let mut g = a + (b - a) * (i + 1) as f32 / n as f32;
            if let Some(m) = t.level {
                g = (g.sqrt() + m[i]).clamp(0.0, 1.0);
                g *= g;
            }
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
            // how far it came since the sample before, if that changes
            let mut by: Option<[f32; MAX_BLOCK]> = None;
            if speed.is_some() || t.pitch.is_some() {
                // the modulator, how it works and how far it goes
                let m = speed.map(|(k, c, s)| (x.get(s), c, amount(k, &self.was), amount(k, now)));
                let by = by.insert([0.0; MAX_BLOCK]);
                let mut came = self.moved[u].step;
                for i in 0..n {
                    ph[i] = p;
                    by[i] = came;
                    let mut k = t.pitch.map_or(1.0, |p| 2f32.powf(p[i] / 12.0));
                    if let Some((m, c, a, b)) = m {
                        let w = a + (b - a) * i as f32 * ramp;
                        k *= if c == CrossKind::FmExp { 2f32.powf((m[i] * w * 5.0).clamp(-8.0, 8.0)) } else { (1.0 + m[i] * w * 8.0).max(0.0) };
                    }
                    came = (step * k).min(0.49);
                    p += came;
                    p -= p.floor();
                }
                self.moved[u].step = came;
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
            let bends: [Option<Bend>; 2] = std::array::from_fn(|k| Bend::new(warps[k], amount(k, &self.was), amount(k, now), n, vars[k], &src.remap[k], x));
            let bent = bends.iter().any(|b| b.is_some());
            let first = ph;
            let mut middle: Option<Bent> = None;
            let mut gain: Option<[f32; MAX_BLOCK]> = None;
            // how much faster than the note each sample is read
            let mut fast: Option<[f32; MAX_BLOCK]> = None;
            let mut stretch = 1.0f32;
            for (k, bend) in bends.iter().enumerate() {
                let Some(bend) = bend else { continue };
                if k == 1 {
                    middle = Some(Bent { ph, gain: gain.unwrap_or([1.0; MAX_BLOCK]), fast: fast.unwrap_or([1.0; MAX_BLOCK]) });
                }
                if bend.varies() {
                    let fast = fast.get_or_insert([1.0; MAX_BLOCK]);
                    (0..n).for_each(|i| fast[i] *= bend.slope(ph[i], i));
                } else {
                    stretch *= bend.speed();
                }
                if bend.fades() {
                    let gain = gain.get_or_insert([1.0; MAX_BLOCK]);
                    (0..n).for_each(|i| gain[i] *= bend.at(ph[i], i).1);
                }
                bend.block(&mut ph[..n]);
            }

            // which frame, and how far towards the next
            let span = v[o::SPAN] / 100.0 * side * 128.0;
            let f0 = ((self.was.pos + span) / 256.0).clamp(0.0, 1.0) * last;
            let f1 = ((now.pos + span) / 256.0).clamp(0.0, 1.0) * last;
            let (a, b, m0, m1) = if smooth {
                let i = f1.floor().min((last - 1.0).max(0.0));
                (i, (i + 1.0).min(last), (f0 - i).clamp(0.0, 1.0), (f1 - i).clamp(0.0, 1.0))
            } else {
                (f0.floor(), f1.floor(), 0.0, 1.0)
            };
            let (m0, m1) = if a == b { (0.0, 0.0) } else { (m0, m1) };
            let top = (TOP_HZ / t.rate).min(0.45);
            let read = Read::new(table, [a as usize, b as usize], step * stretch / top, m0, (m1 - m0) * ramp);
            let mut y = [0.0f32; MAX_BLOCK];
            let own = (0..2).find(|k| matches!(warps[*k], Warp::SelfPd | Warp::Dlm));
            let odd = (0..2).find(|k| warps[*k] == Warp::OddEven);
            // the amount of such a warp at a sample
            let was = self.was;
            let w = |k: usize, i: usize| {
                let (a, b) = (amount(k, &was), amount(k, now));
                a + (b - a) * i as f32 * ramp
            };
            // the wave bends its own reading
            let itself = |k: usize, q: f32, i: usize| {
                let q = q + read.at(q, i) * w(k, i) * 0.75;
                read.at(q - q.floor(), i)
            };
            // half a cycle away the odd harmonics are upside down
            let parted = |k: usize, y: f32, q: f32, i: usize| {
                let q = q + 0.5;
                let z = read.at(q - q.floor(), i);
                let w = w(k, i);
                (y - z) * 0.5 * (2.0 - 2.0 * w).min(1.0) + (y + z) * 0.5 * (2.0 * w).min(1.0)
            };
            match (own, &fast) {
                (Some(k), _) if warps[k] == Warp::SelfPd => (0..n).for_each(|i| y[i] = itself(k, ph[i], i)),
                (Some(k), _) => {
                    // DLM hears itself late
                    let st = &mut self.warp[u][k];
                    for i in 0..n {
                        let q = ph[i] + st.last * w(k, i) * 0.35;
                        y[i] = read.at(q - q.floor(), i);
                        st.last = 0.5 * (st.last + y[i]);
                    }
                }
                (None, Some(fast)) => (0..n).for_each(|i| y[i] = read.paced(ph[i], i, fast[i])),
                (None, None) => read.block(&ph[..n], &mut y[..n]),
            }
            if let Some(k) = odd {
                for i in 0..n {
                    y[i] = parted(k, y[i], ph[i], i);
                }
            }
            if let Some(gain) = &gain {
                (0..n).for_each(|i| y[i] *= gain[i]);
            }

            // the corners those warps cut
            if bent && own.is_none_or(|k| warps[k] == Warp::SelfPd) {
                let mut corners = Corners::new();
                // the wave where warp `k` is asked for `p`
                let value = |k: usize, p: f32, i: usize| {
                    let (mut q, mut g, mut f) = (p - p.floor(), 1.0, 1.0);
                    if let (1, Some(m)) = (k, &middle) {
                        (g, f) = (m.gain[i], m.fast[i]);
                    }
                    for bend in bends[k..].iter().flatten() {
                        if bend.varies() {
                            f *= bend.slope(q, i);
                        }
                        let (to, by) = bend.at(q, i);
                        q = to;
                        g *= by;
                    }
                    let y = match own {
                        Some(k) => itself(k, q, i),
                        None if fast.is_some() => read.paced(q, i, f),
                        None => read.at(q, i),
                    };
                    g * odd.map_or(y, |k| parted(k, y, q, i))
                };
                // `d` samples before sample `i` the read position, moving by
                // `step` a sample, was at `p`
                let mut corner = |k: usize, p: f32, step: f32, d: f32, i: usize| {
                    const NEAR: f32 = 0.1;
                    let e = 1e-6f32.copysign(step);
                    let (b1, b0) = (value(k, p - step * NEAR, i), value(k, p - e, i));
                    let (a0, a1) = (value(k, p + e, i), value(k, p + step * NEAR, i));
                    corners.add(i, d, a0 - b0, (a1 - a0 - b0 + b1) / NEAR);
                };
                let mut cut = 0u32;
                if let Some(bend) = &bends[0] {
                    bend.corners(&first[..n], step, by.as_ref(), |p, step, d, i| {
                        cut |= 1 << i;
                        corner(0, p, step, d, i);
                    });
                }
                if let (Some(bend), Some(m)) = (&bends[1], &middle) {
                    let mut last = if self.fresh { m.ph[0] } else { self.moved[u].second };
                    for i in 0..n {
                        let step = m.ph[i] - last;
                        let step = step - step.round();
                        last = m.ph[i];
                        // where the first warp cut, both have been seen to
                        if cut >> i & 1 == 0 && step != 0.0 {
                            bend.crossed(last, step, i, |p, step, d| corner(1, p, step, d, i));
                        }
                    }
                    self.moved[u].second = last;
                }
                self.moved[u].tail.round(&mut y[..n], &corners);
            } else {
                self.moved[u].tail.wait(&mut y[..n]);
            }

            // warps that shape the wave
            for k in 0..2 {
                let (a, b) = (amount(k, &self.was), amount(k, now));
                shape_wave(warps[k], a, b, vars[k], &mut y[..n], &mut self.warp[u][k], x, t.rate);
            }
            let ([mut gl, mut gr], by) = self.spread.gains(u, n);
            for i in 0..n {
                gl += by[0];
                gr += by[1];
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
            if w == Warp::Off || w.is_phase() || w.is_spectral() {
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

    /// The amounts of the warps for a unison voice, before the block and at
    /// its end.
    fn amounts(&self, u: usize, v: &[f32], now: &Glide) -> [(f32, f32); 2] {
        std::array::from_fn(|k| {
            let side = self.spread.at[u] * v[[o::SPREAD1, o::SPREAD2][k]] / 200.0;
            ((self.was.amt[k] + side).clamp(0.0, 1.0), (now.amt[k] + side).clamp(0.0, 1.0))
        })
    }

    fn push(&self, u: usize, t: &OscTick, x: &Cross, now: &Glide) -> Option<Push> {
        let a = self.amounts(u, t.v, now);
        Push::new([Warp::at(t.v[o::WARP1]), Warp::at(t.v[o::WARP2])], |k| a[k], t.n, x)
    }

    fn sampled(&mut self, t: &OscTick, src: &OscSource, x: &Cross, now: &Glide) {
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
            let ([mut gl, mut gr], by) = self.spread.gains(u, t.n);
            let mut p = self.pos[0][u];
            let mut back = self.back[0][u];
            let push = self.push(u, t, x, now);
            let cycle = s.cycle();
            for i in 0..t.n {
                let (mut step, mut q) = (step, p);
                if let Some(push) = &push {
                    step *= push.speed[i];
                    q += ((push.off[i] + push.own[i] * self.heard[0][u]) * cycle) as f64;
                    if looping && self.turns[u] > 0 && q < ls as f64 {
                        q += (le - ls) as f64;
                    }
                }
                let mut y = s.read(level, q);
                if looping && fade > 1.0 && !back && p as f32 > le - fade && mode != LoopMode::PingPong {
                    // the end of the loop dissolves into what leads to its start
                    let m = ((p as f32 - (le - fade)) / fade).min(1.0);
                    let z = s.read(level, q - (le - ls) as f64);
                    y = [y[0] + (z[0] - y[0]) * m, y[1] + (z[1] - y[1]) * m];
                }
                // no click where a cut begins or ends
                gl += by[0];
                gr += by[1];
                let edge = if looping { 1.0 } else { ((if back { p as f32 - start } else { end - p as f32 }) / (64.0 * step)).clamp(0.0, 1.0) };
                self.left[i] += y[0] * gl * edge;
                self.right[i] += y[1] * gr * edge;
                self.mono[i] += (y[0] + y[1]) * 0.5 * self.spread.mono * edge;
                self.heard[0][u] = (y[0] + y[1]) * 0.5;
                p += if back { -step as f64 } else { step as f64 };
                if looping {
                    if !back && p as f32 >= le {
                        self.turns[u] = self.turns[u].saturating_add(1);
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

    /// Whether a sampled instrument still sounds, by its own envelopes.
    pub fn rings(&self) -> bool {
        (0..4).any(|l| self.regions[l].is_some() && !self.region_env[l].is_idle() && self.ended[l][..self.spread.count.max(1)].iter().any(|e| !e))
    }

    fn multisampled(&mut self, t: &OscTick, src: &OscSource, x: &Cross, now: &Glide) {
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
                let ([mut gl, mut gr], by) = self.spread.gains(u, t.n);
                let (pl, pr) = (pl * gain, pr * gain);
                let mut p = self.pos[l][u];
                let push = self.push(u, t, x, now);
                let cycle = s.rate / (440.0 * 2f32.powf((r.root - 69.0) / 12.0));
                for i in 0..t.n {
                    let (mut step, mut q) = (step, p);
                    if let Some(push) = &push {
                        step *= push.speed[i] as f64;
                        q += ((push.off[i] + push.own[i] * self.heard[l][u]) * cycle) as f64;
                    }
                    let mut y = s.read(level, q);
                    if let Some((ls, le)) = r.looped {
                        let fade = (r.fade * s.rate).min((le - ls) * 0.5).min(ls);
                        if fade > 1.0 && p as f32 > le - fade {
                            let m = ((p as f32 - (le - fade)) / fade).min(1.0);
                            let z = s.read(level, q - (le - ls) as f64);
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
                    gl += by[0];
                    gr += by[1];
                    self.left[i] += y[0] * gl * pl * e;
                    self.right[i] += y[1] * gr * pr * e;
                    self.mono[i] += (y[0] + y[1]) * 0.5 * self.spread.mono * e * gain;
                    self.heard[l][u] = (y[0] + y[1]) * 0.5;
                }
                self.pos[l][u] = p;
            }
            self.at = (self.pos[l][0] / n.max(1.0) as f64) as f32;
        }
    }

    // ---------------------------------------------------------- grains

    /// Clouds of short windows.
    fn granular(&mut self, t: &OscTick, src: &OscSource, x: &Cross, now: &Glide) {
        let Some(s) = &src.sample else { return };
        let v = t.v;
        let n = s.frames() as f32;
        let (start, end) = (v[o::START] / 100.0, (v[o::END] / 100.0).max(v[o::START] / 100.0 + 0.001));
        let secs = n / s.rate;
        let len = v[o::GRAIN].clamp(0.002, 10.0);
        // no closer together than there is room for
        let every = (t.rate / v[o::DENSITY].clamp(0.05, 1000.0)).max(len * t.rate / GRAINS as f32);
        let key = if v[o::SCAN_KEY] > 0.5 { 2f32.powf((t.note - 60.0) / 12.0) } else { 1.0 };
        let speed = v[o::SCAN] / 100.0 * key / secs.max(0.001) / t.rate;
        let looping = LoopMode::at(v[o::LOOP]) != LoopMode::Off;
        let window = GrainWindow::at(v[o::WINDOW]);
        let (shape, skew) = (v[o::WINDOW_AMT] / 100.0, v[o::WINDOW_SKEW] / 100.0);
        let base = s.rate / t.rate * 2f32.powf((t.note - s.root.unwrap_or(60.0)) / 12.0);
        // overlapping grains add up like noise
        let overlap = (len * t.rate / every).max(1.0);
        let level = 1.0 / overlap.sqrt();
        self.grain_wait -= t.n as f32;
        while self.grain_wait <= 0.0 {
            self.grain_wait += every.max(8.0);
            let at = v[o::SCAN_POS] / 100.0 + self.scan as f32 + (self.roll() - 0.5) * v[o::R_OFFSET] / 100.0;
            let at = if looping { at.rem_euclid(1.0) } else { at };
            if !(0.0..=1.0).contains(&at) && v[o::R_OFFSET] == 0.0 {
                continue;
            }
            let u = if self.spread.count > 1 { (self.roll() * self.spread.count as f32) as usize % self.spread.count } else { 0 };
            let at = start + (end - start) * (at + self.spread.at[u] * v[o::SPAN] / 200.0).clamp(0.0, 1.0);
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
        let push = self.push(0, t, x, now);
        let cycle = s.cycle();
        for g in self.grains.iter_mut().filter(|g| g.left > 0.0) {
            for i in 0..t.n {
                let x = 1.0 - g.left / g.len;
                let w = grain_window(window, x, shape, skew);
                let (mut speed, mut q) = (1.0, g.pos);
                if let Some(push) = &push {
                    speed = push.speed[i];
                    q += ((push.off[i] + push.own[i] * self.heard[0][0]) * cycle) as f64;
                }
                let y = s.read(g.level as usize, q);
                self.left[i] += y[0] * w * g.gain[0];
                self.right[i] += y[1] * w * g.gain[1];
                g.pos += (g.step * speed) as f64;
                g.left -= 1.0;
                if g.left <= 0.0 {
                    break;
                }
            }
        }
        for i in 0..t.n {
            self.mono[i] = 0.5 * (self.left[i] + self.right[i]);
        }
        self.heard[0][0] = self.mono[t.n.max(1) - 1];
    }

    // -------------------------------------------------------- partials

    /// The spectral engine: pitch, time and every partial by themselves.
    fn partials(&mut self, t: &OscTick, src: &OscSource, x: &Cross, now: &Glide) {
        let Some(s) = src.sample.as_ref().filter(|s| s.frames() > 0) else { return };
        let Some(mut engine) = self.spectral.take() else { return };
        let v = t.v;
        let bend = 2f32.powf((t.note - s.root.unwrap_or(60.0)) / 12.0);
        if self.fresh {
            // a frame should last about as long whatever the pitch
            self.level = Sample::level_for(s.rate / 44100.0) + Sample::level_for(s.rate / t.rate * bend * self.spread.ratio[0] / 1.5);
        }
        let (level, data) = s.level(self.level);
        let shrink = 1.0 / (1u32 << level) as f32;
        let rate = s.rate * shrink;
        let n = s.frames() as f32 * shrink;
        let (start, end) = (v[o::START] / 100.0 * n, (v[o::END] / 100.0 * n).max(v[o::START] / 100.0 * n + 16.0));
        let mode = LoopMode::at(v[o::LOOP]);
        let (a, b) = (v[o::LOOP_START] / 100.0 * n, v[o::LOOP_END] / 100.0 * n);
        let (ls, le) = (a.min(b).floor(), b.max(a).floor().max(a.min(b).floor() + 64.0));
        let looping = match mode {
            LoopMode::Off => false,
            LoopMode::Tailed => !self.released,
            _ => true,
        };
        let key = if v[o::SCAN_KEY] > 0.5 { 2f32.powf((t.note - 60.0) / 12.0) } else { 1.0 };
        let scan = (rate / t.rate * v[o::SCAN] / 100.0 * key * if v[o::REVERSE] > 0.5 { -1.0 } else { 1.0 }) as f64;
        let knob = v[o::SCAN_POS] / 100.0 * (end - start);
        let warps = [Warp::at(v[o::WARP1]), Warp::at(v[o::WARP2])];
        for (k, w) in warps.iter().enumerate() {
            if let Some((_, s)) = w.listens() {
                engine.listen(k, &x.get(s)[..t.n]);
            }
        }
        let mut out = [[0.0f32; 2]; MAX_BLOCK];
        for u in 0..self.spread.count {
            let amounts = self.amounts(u, v, now);
            let back = self.back[0][u];
            let scan = if back { -scan } else { scan };
            // kept in parts of the sample, so the knobs can move it
            let from = (start + knob) as f64;
            let mut at = from + self.pos[0][u] * n as f64;
            let ask = Ask {
                data,
                rate,
                tone: rate / (s.cycle() * shrink),
                range: [start as isize, end.ceil() as isize],
                round: looping.then_some(Round {
                    from: ls as isize,
                    to: le as isize,
                    fade: v[o::LOOP_FADE] / 100.0 * (le - ls) * 0.5,
                    wrapped: self.turns[u] > 0,
                    bounce: [mode == LoopMode::PingPong, mode == LoopMode::PingPong || mode == LoopMode::Reverse && self.turns[u] < 2],
                }),
                warps: std::array::from_fn(|k| (warps[k], amounts[k].1)),
                band: [if v[o::FREQ_LO] > 0.001 { spec::cutoff_hz(v[o::FREQ_LO]) } else { 0.0 }, if v[o::FREQ_HI] < 0.999 { spec::cutoff_hz(v[o::FREQ_HI]) } else { 1e6 }],
                soft: v[o::BAND_SOFT] > 0.5,
                late: v[o::BAND_LATE] > 0.5,
                mask: &src.mask,
                shift: v[o::SFLT_SHIFT] / 100.0,
                mix: v[o::SFLT_MIX] / 100.0,
                step: (rate / t.rate * bend * self.spread.ratio[u]).clamp(1e-3, 64.0),
                at,
                scan,
                back: scan < 0.0,
            };
            engine.play(u, &ask, self.push(u, t, x, now).as_ref(), &mut out[..t.n]);
            let ([mut gl, mut gr], by) = self.spread.gains(u, t.n);
            for (i, y) in out[..t.n].iter().enumerate() {
                gl += by[0];
                gr += by[1];
                self.left[i] += y[0] * gl;
                self.right[i] += y[1] * gr;
                self.mono[i] += (y[0] + y[1]) * 0.5 * self.spread.mono;
            }
            at += scan * t.n as f64;
            if looping {
                let (ls, le) = (ls as f64, le as f64);
                let len = le - ls;
                if scan > 0.0 && at >= le {
                    self.turns[u] = self.turns[u].saturating_add(1);
                    match mode {
                        LoopMode::PingPong | LoopMode::Reverse => {
                            at = (2.0 * le - at).max(ls);
                            self.back[0][u] = !back;
                        }
                        _ => at = ls + (at - ls).rem_euclid(len),
                    }
                } else if scan < 0.0 && at <= ls {
                    self.turns[u] = self.turns[u].saturating_add(1);
                    if mode == LoopMode::PingPong {
                        at = (2.0 * ls - at).min(le);
                        self.back[0][u] = !back;
                    } else {
                        at = ls + (at - ls).rem_euclid(len);
                    }
                }
            } else {
                // past either end nothing comes any more
                at = at.clamp(start as f64 - 1e4, end as f64 + 1e4);
            }
            self.pos[0][u] = (at - from) / n as f64;
            if u == 0 {
                self.at = (at / n as f64).clamp(0.0, 1.0) as f32;
            }
        }
        engine.passed(t.n);
        self.spectral = Some(engine);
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

/// What the second warp gets from the first.
struct Bent {
    ph: [f32; MAX_BLOCK],
    gain: [f32; MAX_BLOCK],
    fast: [f32; MAX_BLOCK],
}

/// Two neighbouring frames, and the way from one to the other in a block.
struct Read<'a> {
    table: &'a Wavetable,
    frames: [usize; 2],
    /// Cycles per sample against the most a harmonic may have.
    pace: f32,
    a: Cycle<'a>,
    b: Cycle<'a>,
    from: f32,
    by: f32,
}

impl<'a> Read<'a> {
    fn new(table: &'a Wavetable, frames: [usize; 2], pace: f32, from: f32, by: f32) -> Self {
        let level = Wavetable::level_for(pace, 1.0);
        Self { table, frames, pace, a: table.cycle(level, frames[0]), b: table.cycle(level, frames[1]), from, by }
    }

    #[inline(always)]
    fn mix(&self, i: usize) -> f32 {
        self.from + self.by * (i + 1) as f32
    }

    #[inline(always)]
    fn at(&self, q: f32, i: usize) -> f32 {
        let (p, q) = (self.a.read(q), self.b.read(q));
        p + (q - p) * self.mix(i)
    }

    /// Read `fast` times as fast here: with the harmonics that allows, and
    /// no steps between one set of harmonics and the next.
    #[inline]
    fn paced(&self, q: f32, i: usize, fast: f32) -> f32 {
        let (l, t) = Wavetable::between_levels(self.pace * fast);
        let one = |l: usize| {
            let a = self.table.cycle(l, self.frames[0]).read(q);
            let m = self.mix(i);
            if m == 0.0 {
                a
            } else {
                a + (self.table.cycle(l, self.frames[1]).read(q) - a) * m
            }
        };
        let a = one(l);
        a + (one(l + 1) - a) * t
    }

    fn block(&self, ph: &[f32], y: &mut [f32]) {
        if self.by == 0.0 && (self.from == 0.0 || self.from == 1.0) {
            let c = if self.from == 0.0 { self.a } else { self.b };
            y.iter_mut().zip(ph).for_each(|(y, q)| *y = c.read(*q));
        } else {
            y.iter_mut().zip(ph).enumerate().for_each(|(i, (y, q))| *y = self.at(*q, i));
        }
    }
}

/// A warp that moves the read position, over one block.
struct Bend<'a> {
    w: Warp,
    /// What the knob means to the warp, before the block and at its end.
    c0: f32,
    c1: f32,
    ramp: f32,
    var: f32,
    map: &'a [f32],
    /// The signal it is modulated with.
    m: Option<&'a [f32; MAX_BLOCK]>,
}

impl<'a> Bend<'a> {
    fn new(w: Warp, a: f32, b: f32, n: usize, var: f32, map: &'a [f32], x: &'a Cross) -> Option<Self> {
        use Warp::*;
        let m = w.cross().map(|(_, s)| x.get(s));
        let c = |v: f32| {
            Some(match w {
                Sync => 16f32.powf(v),
                BendPos | AsymPos => 2f32.powf(4.5 * v),
                BendNeg | AsymNeg => 2f32.powf(-4.5 * v),
                // both ways around the middle of the knob
                BendBoth | AsymBoth | Mirror => 2f32.powf((v - 0.5) * 7.0),
                Pwm => 1.0 - 0.97 * v,
                Quantize => 2f32.powf(8.0 - 7.0 * v),
                Flip | Remap1 | Remap2 | Remap3 | Remap4 => v,
                _ => match w.cross()?.0 {
                    CrossKind::Fm => 2.0 * v.powf(1.3),
                    CrossKind::Pd => v,
                    _ => return None,
                },
            })
        };
        Some(Self { w, c0: c(a)?, c1: c(b)?, ramp: 1.0 / n as f32, var, map, m })
    }

    /// How much faster than the note it reads, if that is one speed.
    fn speed(&self) -> f32 {
        use Warp::*;
        let c = self.c1;
        match self.w {
            Sync => c.max(self.c0),
            Pwm => 1.0 / c.min(self.c0),
            Quantize | Flip => 1.0,
            _ => 1.0 + 3.0 * c,
        }
    }

    /// Whether it reads parts of a cycle faster than others.
    fn varies(&self) -> bool {
        use Warp::*;
        matches!(self.w, BendPos | BendNeg | BendBoth | AsymPos | AsymNeg | AsymBoth | Mirror | Remap1 | Remap2 | Remap3 | Remap4)
    }

    /// How fast it reads at `p`.
    #[inline]
    fn slope(&self, p: f32, i: usize) -> f32 {
        let c = self.c(i);
        let bias = |t: f32| {
            let d = t + c * (1.0 - t);
            c / (d * d)
        };
        let half = if p < 0.5 { 2.0 * p } else { 2.0 - 2.0 * p };
        let map = |q: f32| {
            let k = ((q * 256.0) as usize).min(255);
            (self.map[k + 1] - self.map[k]) * 256.0
        };
        let towards = |s: f32| (1.0 + (s - 1.0) * c).abs();
        match self.w {
            Warp::BendPos | Warp::BendNeg | Warp::BendBoth => bias(half),
            Warp::AsymPos | Warp::AsymNeg | Warp::AsymBoth => bias(p),
            Warp::Mirror => 2.0 * bias(half),
            Warp::Remap1 => towards(map(p)),
            Warp::Remap2 => towards(map(half)),
            Warp::Remap4 => towards(map((p * 4.0).fract())),
            // half a cosine
            _ => towards(1.571 * sin_turn(p * 0.5)),
        }
    }

    /// Whether it changes the level as well.
    fn fades(&self) -> bool {
        self.w == Warp::Flip || self.w == Warp::Sync && self.var > 0.0
    }

    #[inline(always)]
    fn c(&self, i: usize) -> f32 {
        self.c0 + (self.c1 - self.c0) * (i + 1) as f32 * self.ramp
    }

    /// Where to read instead of `p` at sample `i`, and how loud.
    #[inline(always)]
    fn at(&self, p: f32, i: usize) -> (f32, f32) {
        self.of(self.w, p, i)
    }

    #[inline(always)]
    fn of(&self, w: Warp, p: f32, i: usize) -> (f32, f32) {
        let c = self.c(i);
        let map = |p: f32| {
            let q = p.clamp(0.0, 1.0) * 256.0;
            let k = (q as usize).min(255);
            self.map[k] + (self.map[k + 1] - self.map[k]) * (q - k as f32)
        };
        let towards = |y: f32| (p + (y - p) * c).clamp(0.0, 0.99999);
        let q = match w {
            Warp::Sync => {
                let q = p * c;
                // a soft reset: the end of the cycle fades out
                let t = ((1.0 - p) / self.var.max(1e-9)).min(1.0);
                return (q - q.floor(), t * t * (3.0 - 2.0 * t));
            }
            Warp::BendPos | Warp::BendNeg | Warp::BendBoth => {
                if p < 0.5 {
                    0.5 * bias(2.0 * p, c)
                } else {
                    1.0 - 0.5 * bias(2.0 - 2.0 * p, c)
                }
            }
            Warp::AsymPos | Warp::AsymNeg | Warp::AsymBoth => bias(p, c),
            Warp::Pwm => (p / c).min(0.99999),
            Warp::Flip => return (p, if p >= 1.0 - c { -1.0 } else { 1.0 }),
            Warp::Mirror => bias(if p < 0.5 { 2.0 * p } else { 2.0 - 2.0 * p }, c).min(0.99999),
            Warp::Remap1 => towards(map(p)),
            Warp::Remap2 => towards(if p < 0.5 { 0.5 * map(2.0 * p) } else { 1.0 - 0.5 * map(2.0 - 2.0 * p) }),
            Warp::Remap3 => towards(0.5 - 0.5 * sin_turn(p * 0.5 + 0.25)),
            Warp::Remap4 => {
                let q = p * 4.0;
                towards((q.floor() + map(q - q.floor())) * 0.25)
            }
            // the finest steps are none at all
            Warp::Quantize if c > 255.9 => p,
            Warp::Quantize => (p * c).floor() / c,
            _ => {
                let q = p + self.m.map_or(0.0, |m| m[i]) * c;
                q - q.floor()
            }
        };
        (q, 1.0)
    }

    fn block(&self, ph: &mut [f32]) {
        // a loop of its own for every warp
        macro_rules! each {
            ($($w:ident)*) => {
                match self.w {
                    $(Warp::$w => ph.iter_mut().enumerate().for_each(|(i, p)| *p = self.of(Warp::$w, *p, i).0),)*
                    // a signal pushes it
                    _ => ph.iter_mut().enumerate().for_each(|(i, p)| *p = self.of(Warp::FmA, *p, i).0),
                }
            };
        }
        each!(Sync BendPos BendNeg BendBoth AsymPos AsymNeg AsymBoth Pwm Flip Mirror Remap1 Remap2 Remap3 Remap4 Quantize)
    }

    /// The `j`th corner of the cycle at a knob value.
    #[inline]
    fn corner(&self, j: usize, c: f32) -> Option<f32> {
        match (self.w, j) {
            (Warp::Sync | Warp::AsymPos | Warp::AsymNeg | Warp::AsymBoth | Warp::Remap1, 0) => Some(0.0),
            (Warp::Mirror | Warp::Remap2, 0 | 1) => Some(j as f32 * 0.5),
            (Warp::Remap4, 0..=3) => Some(j as f32 * 0.25),
            (Warp::Pwm | Warp::Flip | Warp::Quantize, 0) => Some(0.0),
            (Warp::Pwm, 1) => Some(c),
            (Warp::Flip, 1) => Some(1.0 - c),
            _ => None,
        }
    }

    /// Whether corner `j`, which may move too, lies on the last `step`
    /// before `p`: where, how fast it went by and how many samples ago.
    #[inline]
    fn passed(&self, j: usize, p: f32, step: f32, i: usize) -> Option<(f32, f32, f32)> {
        let c = self.c(i);
        let at = self.corner(j, c)?;
        let step = step - (at - self.corner(j, c - (self.c1 - self.c0) * self.ramp)?);
        let back = if step > 0.0 { p - at } else { at - p };
        let back = if back < 0.0 { back + 1.0 } else { back };
        (back < step.abs()).then(|| (at, step, back / step.abs()))
    }

    /// Finds the corners on the last `step` before `p`.
    #[inline]
    fn crossed(&self, p: f32, step: f32, i: usize, mut found: impl FnMut(f32, f32, f32)) {
        for j in 0..4 {
            if let Some((at, step, d)) = self.passed(j, p, step, i) {
                found(at, step, d);
            }
        }
        let c = self.c(i);
        if self.w == Warp::Quantize && c <= 255.9 {
            // the last few steps behind
            let k = (p * c).floor() + if step < 0.0 { 1.0 } else { 0.0 };
            for j in 0..((step.abs() * c) as usize + 1).min(4) {
                let at = (k - j as f32 * step.signum()) / c;
                let back = (p - at) / step;
                if at > 0.0 && at < 1.0 && (0.0..1.0).contains(&back) {
                    found(at, step, back);
                }
            }
        }
    }

    /// Finds the corners of a block that moves by `step`, or by `by`:
    /// where, how fast, how many samples before which sample.
    fn corners(&self, ph: &[f32], step: f32, by: Option<&[f32; MAX_BLOCK]>, mut found: impl FnMut(f32, f32, f32, usize)) {
        if self.corner(0, 0.5).is_none() {
            return;
        }
        if by.is_some() || self.w == Warp::Quantize || step > 0.12 {
            for (i, p) in ph.iter().enumerate() {
                self.crossed(*p, by.map_or(step, |b| b[i]), i, |at, step, d| found(at, step, d, i));
            }
            return;
        }
        // at one speed it is known where to look
        let round = 1.0 / step;
        for j in 0..4 {
            let Some(at) = self.corner(j, 0.5 * (self.c0 + self.c1)) else { break };
            let ahead = at - ph[0] + 3.0 * step;
            // samples from three before the first
            let mut t = (ahead - ahead.floor()) * round;
            while t < (ph.len() + 4) as f32 {
                let i = t as usize;
                for i in i.saturating_sub(3)..i.min(ph.len()) {
                    if let Some((at, step, d)) = self.passed(j, ph[i], step, i) {
                        found(at, step, d, i);
                        break;
                    }
                }
                t += round;
            }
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
            let (g, w) = (g0 + (g1 - g0) * t, a + (b - a) * t);
            // the average of the curve on the way from the last sample but
            // one to the next, most of it in the middle, folds far less
            // than the curve at the samples
            let [x2, x1, x0] = st.before;
            let x3 = std::mem::replace(v, 0.0);
            st.before = [x3, x2, x1];
            let c1 = 0.5 * (x2 - x0);
            let c2 = x0 - 2.5 * x1 + 2.0 * x2 - 0.5 * x3;
            let c3 = 0.5 * (x3 - x0) + 1.5 * (x1 - x2);
            let far = (x2 - x1).abs() * g;
            let parts = if far < 0.3 { 1 } else if far < 2.0 { 2 } else { 4 };
            let (mut all, mut late) = (0.0, 0.0);
            for k in 0..parts {
                // two points give the area under a cubic
                for t in [0.211_324_87, 0.788_675_13] {
                    let t = (k as f32 + t) / parts as f32;
                    let y = shaper::shape(mode, ((c3 * t + c2) * t + c1) * t + x1, g, w);
                    all += y;
                    late += y * t;
                }
            }
            let share = 0.5 / parts as f32;
            *v = st.last + (all - late) * share;
            st.last = late * share;
        }
        return;
    }
    match w {
        Warp::LowPass | Warp::HighPass => {
            let low = w == Warp::LowPass;
            // the amount is the cutoff, so a low-pass is open at the top
            let hz = |v: f32| 20.0 * 1000f32.powf(v);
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
    /// Level and pan at the end of the last block.
    was: [f32; 3],
    fresh: bool,
    pub left: [f32; MAX_BLOCK],
    pub right: [f32; MAX_BLOCK],
    pub mono: [f32; MAX_BLOCK],
}

impl Default for Noise {
    fn default() -> Self {
        Self { rng: 1, pink: Default::default(), brown: [0.0; 2], tilt: [0.0; 2], pos: 0.0, done: false, was: [0.0; 3], fresh: true, left: [0.0; MAX_BLOCK], right: [0.0; MAX_BLOCK], mono: [0.0; MAX_BLOCK] }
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
        let (gl, gr) = pan_gains(v[n::PAN] / 50.0);
        let now = [v[n::LEVEL] * v[n::LEVEL], gl, gr];
        if self.fresh {
            self.was = now;
            self.fresh = false;
        }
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
                    // one for each side: noise that comes from everywhere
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
            let e = (i + 1) as f32 / len as f32;
            let [g, gl, gr]: [f32; 3] = std::array::from_fn(|k| self.was[k] + (now[k] - self.was[k]) * e);
            self.left[i] = y[0] * g * gl;
            self.right[i] = y[1] * g * gr;
        }
        self.was = now;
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
    was: [f32; 3],
    fresh: bool,
    pub left: [f32; MAX_BLOCK],
    pub right: [f32; MAX_BLOCK],
    pub mono: [f32; MAX_BLOCK],
}

impl Default for Sub {
    fn default() -> Self {
        Self { phase: 0.0, was: [0.0; 3], fresh: true, left: [0.0; MAX_BLOCK], right: [0.0; MAX_BLOCK], mono: [0.0; MAX_BLOCK] }
    }
}

impl Sub {
    pub fn start(&mut self) {
        self.phase = 0.0;
        self.fresh = true;
    }

    pub fn render(&mut self, v: &[f32], table: &Wavetable, hz: f32, rate: f32, len: usize) {
        use crate::spec::s;
        let (gl, gr) = pan_gains(v[s::PAN] / 50.0);
        let now = [v[s::LEVEL] * v[s::LEVEL], gl, gr];
        if self.fresh {
            self.was = now;
            self.fresh = false;
        }
        let step = (hz / rate).min(0.49);
        let c = table.cycle(Wavetable::level_for(step, (TOP_HZ / rate).min(0.45)), v[s::SHAPE].round().max(0.0) as usize);
        for i in 0..len {
            let y = c.read(self.phase);
            self.phase += step;
            if self.phase >= 1.0 {
                self.phase -= 1.0;
            }
            self.mono[i] = y;
            let e = (i + 1) as f32 / len as f32;
            let [g, gl, gr]: [f32; 3] = std::array::from_fn(|k| self.was[k] + (now[k] - self.was[k]) * e);
            self.left[i] = y * g * gl;
            self.right[i] = y * g * gr;
        }
        self.was = now;
    }
}
