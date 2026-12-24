//! One voice: its envelopes, LFOs, oscillators and filters, and what the
//! matrix does to them.

use super::env::{Env, EnvSet};
use super::filter::{Filter, FilterSet};
use super::lfo::{synced_beats, Lfo, LfoSet};
use super::osc::{Cross, Noise, Osc, OscTick, Sub};
use super::MAX_BLOCK;
use crate::names::*;
use crate::patch::{bent, Src};
use crate::program::{look, Fast, Program, Route, Target};
use crate::spec::{self, e, f, g, l, n, o, r, s, x, z, ENVS, EXTRA, FILTERS, LFOS, MACRO, MACROS, NOISE, OSCS, SOURCES, SUB, ZONES};

/// What each source of the matrix is worth right now.
pub type Sources = [f32; Src::COUNT];

/// The stereo sums a voice adds to: main, direct, bus 1, bus 2.
pub type Mix = [[[f32; MAX_BLOCK]; 2]; 4];

pub const MAIN: usize = 0;
pub const DIRECT: usize = 1;
pub const BUS1: usize = 2;

/// Things every voice of the engine shares during a tick.
pub struct Shared<'a> {
    pub program: &'a Program,
    /// The knobs, smoothed, as values and as knob positions.
    pub base: &'a [f32],
    pub norm: &'a [f32],
    /// Wheel, macros and the like, already in their places.
    pub sources: &'a Sources,
    pub mono_lfos: &'a [Lfo; LFOS],
    /// Phases of the free-running LFOs.
    pub free: &'a [f32; LFOS],
    pub tempo: f32,
    /// The engine's rate and this tick's length in samples.
    pub rate: f32,
    pub n: usize,
    pub channel: &'a [Channel; 16],
    /// Semitones each note of the octave moves to make the chord pure.
    pub pure: &'a [f32; 12],
}

/// Per-channel controls.
#[derive(Clone, Copy, Debug, Default)]
pub struct Channel {
    /// -1..1
    pub bend: f32,
    pub pressure: f32,
    pub slide: f32,
}

pub struct Voice {
    pub active: bool,
    pub held: bool,
    pub key: u8,
    pub channel: u8,
    pub id: i32,
    /// Counts up with every note, for finding the oldest.
    pub age: u64,
    pub velocity: f32,
    pub release_velocity: f32,
    /// Per-note expression from the host: pitch in semitones, pan, gain,
    /// pressure, brightness.
    pub tuning: f32,
    pub pan: f32,
    pub gain: f32,
    pub pressure: f32,
    pub bright: f32,
    /// The pitch that glides, and its way.
    note: f32,
    glide_from: f32,
    glide_at: f32,
    amp: Env,
    envs: [Env; ENVS],
    lfos: [Lfo; LFOS],
    pub oscs: [Osc; OSCS],
    noise: Noise,
    sub: Sub,
    filters: [Filter; FILTERS],
    filter_mono: [[f32; MAX_BLOCK]; FILTERS],
    /// The parameters as this voice hears them.
    pub values: Vec<f32>,
    pub sources: Sources,
    slews: [f32; spec::SLOTS],
    luck: [f32; 6],
    /// How this voice differs from the others, always, and what makes it
    /// wander: where it is, on the way, and where to.
    card: [f32; 6],
    drift: [[f32; 3]; 4],
    /// Semitones to the pure chord, eased.
    pure: f32,
    rng: u32,
    was_amp: f32,
    /// The same without envelope 1's shape, and what is left of its release.
    was_open: [f32; 2],
    /// How much of each source went where: the filters, then the four sums.
    gains: [[f32; 6]; SOURCES],
    /// Fading out quickly to make room; samples left.
    kill: f32,
    first: bool,
}

/// Signals that swing both ways instead of 0..1.
fn signed(s: Src) -> bool {
    matches!(s.0, 20 | 33 | 34 | 49..=54)
}

/// The contribution of a line of the matrix, before its amount.
fn route_value(route: &Route, src: &Sources) -> f32 {
    route_with(route, src[route.src.0 as usize], src[route.aux.0 as usize])
}

#[inline]
fn route_with(route: &Route, x: f32, y: f32) -> f32 {
    let shaped = |x: f32, bend: f32, shape: &[f32]| {
        let (sign, a) = (if x < 0.0 { -1.0 } else { 1.0 }, x.abs().min(1.0));
        sign * if !shape.is_empty() {
            look(shape, a)
        } else if bend != 0.0 {
            bent(a, bend)
        } else {
            a
        }
    };
    let x = shaped(x, route.curve, &route.shape);
    let x = match (signed(route.src), route.bipolar) {
        (true, true) => x * 0.5,
        (false, true) => x - 0.5,
        _ => x,
    };
    if route.aux == Src::NONE {
        return x;
    }
    let y = shaped(y, route.aux_curve, &route.aux_shape);
    x * if route.aux_inverted { 1.0 - y } else { y }
}

/// Runs the matrix: `values` are the knobs, moved in place; what aims at
/// effects lands in `fx`.
pub fn modulate(p: &Program, base: &[f32], norm: &[f32], src: &mut Sources, slews: &mut [f32; spec::SLOTS], dt: f32, first: bool, values: &mut [f32], mut fx: Option<&mut [f32]>) {
    values.copy_from_slice(base);
    let specs = spec::specs();
    let mut moved = [0.0f32; spec::SLOTS];
    let mut stage = 0;
    // knob positions on the way to a corner of the morph pad
    let mut mixed = [0.0f32; spec::COUNT];
    let mut away = false;
    let mut commit = |stage: u8, moved: &mut [f32; spec::SLOTS], values: &mut [f32], src: &mut Sources| {
        for (k, t) in p.targets.iter().enumerate() {
            if crate::program::stage(*t) == stage && moved[k] != 0.0 {
                values[*t] = specs[*t].value(if away { mixed[*t] } else { norm[*t] } + moved[k]);
                if (MACRO..MACRO + MACROS).contains(t) {
                    src[Src::makro(t - MACRO).0 as usize] = values[*t] / 100.0;
                }
            }
        }
        if let (0, Some(m)) = (stage, &p.morph) {
            let w = m.weights(values[EXTRA + x::MORPH_X] / 100.0, values[EXTRA + x::MORPH_Y] / 100.0);
            if w[4] < 1.0 {
                away = true;
                mixed.copy_from_slice(norm);
                m.blend(&w, norm, &mut mixed, values);
            }
        }
    };
    for route in p.routes.iter().filter(|r| r.fast.is_none()) {
        while stage < route.stage {
            commit(stage, &mut moved, values, src);
            stage += 1;
        }
        let mut x = route_value(route, src);
        if route.rise > 0.0 || route.fall > 0.0 {
            let y = &mut slews[route.slot];
            let t = if x > *y { route.rise } else { route.fall };
            *y = if first || t <= 0.0 { x } else { x + (*y - x) * (-dt * 4.0 / t).exp() };
            x = *y;
        }
        x *= values[spec::AMOUNT + route.slot] / 100.0;
        match route.to {
            Target::Param(k) => moved[k] += x,
            Target::Fx(k) => {
                if let Some(v) = fx.as_deref_mut().and_then(|f| f.get_mut(k)) {
                    *v += x;
                }
            }
        }
    }
    while stage <= 2 {
        commit(stage, &mut moved, values, src);
        stage += 1;
    }
}

/// An LFO's settings from the parameters.
pub fn lfo_set(v: &[f32], i: usize, tempo: f32, free: f32) -> LfoSet {
    let b = spec::lfo(i, 0);
    let scale = v[g::LFO_TIME] / 100.0;
    let hz = if v[b + l::SYNC] > 0.5 {
        let mut beats = synced_beats((v[b + l::RATE] / 100.0).max(0.0).sqrt().sqrt());
        if v[b + l::DOTTED] > 0.5 {
            beats *= 1.5;
        }
        if v[b + l::TRIPLET] > 0.5 {
            beats *= 2.0 / 3.0;
        }
        tempo / 60.0 / beats
    } else {
        v[b + l::RATE] * if v[b + l::X10] > 0.5 { 10.0 } else { 1.0 }
    };
    let mode = LfoMode::at(v[b + l::MODE]);
    LfoSet {
        kind: LfoKind::at(v[b + l::KIND]),
        mode,
        hz: hz * scale,
        phase: v[b + l::PHASE] / 360.0,
        delay: v[b + l::DELAY],
        rise: v[b + l::RISE],
        smooth: v[b + l::SMOOTH] / 100.0,
        song: (mode == LfoMode::Free).then_some(free),
    }
}

impl Voice {
    pub fn new(rate: f32) -> Self {
        Self {
            active: false,
            held: false,
            key: 0,
            channel: 0,
            id: -1,
            age: 0,
            velocity: 0.0,
            release_velocity: 0.0,
            tuning: 0.0,
            pan: 0.0,
            gain: 1.0,
            pressure: 0.0,
            bright: 0.0,
            note: 60.0,
            glide_from: 60.0,
            glide_at: 1.0,
            amp: Env::default(),
            envs: Default::default(),
            lfos: Default::default(),
            oscs: Default::default(),
            noise: Noise::default(),
            sub: Sub::default(),
            filters: std::array::from_fn(|_| Filter::new(rate)),
            filter_mono: [[0.0; MAX_BLOCK]; FILTERS],
            values: spec::defaults(),
            sources: [0.0; Src::COUNT],
            slews: [0.0; spec::SLOTS],
            luck: [0.5; 6],
            card: [0.0; 6],
            drift: [[0.0; 3]; 4],
            pure: 0.0,
            rng: 1,
            was_amp: 0.0,
            was_open: [0.0; 2],
            gains: [[0.0; 6]; SOURCES],
            kill: 0.0,
            first: true,
        }
    }

    /// Which of the voices it is: no two are built quite alike.
    pub fn set_card(&mut self, i: usize) {
        let mut x = (i as u32 + 1).wrapping_mul(0x9e37_79b9);
        for c in &mut self.card {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *c = x as f32 / u32::MAX as f32 * 2.0 - 1.0;
        }
    }

    /// How far it has wandered, in cents, for the editor.
    pub fn wandered(&self) -> f32 {
        self.astray(0) * 100.0
    }

    /// Semitones an oscillator (or the sub, 3) is off by itself.
    fn astray(&self, i: usize) -> f32 {
        self.values[EXTRA + x::ALIVE] / 100.0 * (0.03 * self.card[i] + 0.05 * self.drift[i][0])
    }

    /// For another rate; the voice must be silent.
    pub fn set_rate(&mut self, rate: f32) {
        self.filters.iter_mut().for_each(|f| f.set_rate(rate));
    }

    fn roll(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng as f32 / u32::MAX as f32
    }

    pub fn is_dying(&self) -> bool {
        self.kill > 0.0
    }

    pub fn is_releasing(&self) -> bool {
        self.amp.is_releasing()
    }

    /// How loud the voice is, for choosing one to give up.
    pub fn loudness(&self) -> f32 {
        self.was_amp
    }

    /// Where its LFOs are, for the editor.
    pub fn lfo_positions(&self, sh: &Shared) -> [f32; LFOS] {
        std::array::from_fn(|i| self.lfos[i].position(&lfo_set(&self.values, i, sh.tempo, sh.free[i])))
    }

    pub fn osc_positions(&self) -> [f32; OSCS] {
        std::array::from_fn(|i| self.oscs[i].at)
    }

    /// A new sound from silence. `from` is the pitch to glide from.
    #[allow(clippy::too_many_arguments)]
    pub fn start(&mut self, sh: &Shared, key: u8, channel: u8, id: i32, velocity: f32, from: Option<f32>, age: u64, turn: u32) {
        self.amp.reset();
        self.envs.iter_mut().for_each(|e| e.reset());
        self.filters.iter_mut().for_each(|f| f.reset());
        self.filter_mono = [[0.0; MAX_BLOCK]; FILTERS];
        self.was_amp = 0.0;
        self.kill = 0.0;
        self.rng = (age as u32).wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995;
        self.slews = [0.0; spec::SLOTS];
        self.tuning = 0.0;
        self.pan = 0.0;
        self.gain = 1.0;
        self.pressure = 0.0;
        self.bright = 0.0;
        self.active = true;
        self.key(key, channel, id, velocity, from, age);
        self.trigger(sh, turn);
        for k in 0..self.drift.len() {
            self.drift[k] = [self.roll() * 2.0 - 1.0; 3];
        }
        self.pure = sh.pure[key as usize % 12];
        // the matrix speaks before the oscillators choose where to begin
        self.values.copy_from_slice(sh.base);
        self.advance(sh, 0.0);
        let v = &self.values;
        let seeds: [u32; 4] = std::array::from_fn(|k| self.rng.wrapping_add(0x6d2b_79f5u32.wrapping_mul(k as u32 + 1)));
        for i in 0..OSCS {
            let b = spec::osc(i, 0);
            self.oscs[i].start(&v[b..b + o::LEN], &sh.program.oscs[i], key as f32, velocity, turn, seeds[i]);
        }
        self.noise.start(&v[NOISE..NOISE + n::LEN], sh.program.noise.as_deref(), seeds[3]);
        self.sub.start();
        self.first = true;
    }

    /// Takes a key without starting over (legato).
    pub fn key(&mut self, key: u8, channel: u8, id: i32, velocity: f32, from: Option<f32>, age: u64) {
        self.key = key;
        self.channel = channel;
        self.id = id;
        self.velocity = velocity;
        self.held = true;
        self.age = age;
        match from {
            Some(p) => {
                self.glide_from = p;
                self.note = p;
                self.glide_at = 0.0;
            }
            None => {
                self.note = key as f32;
                self.glide_at = 1.0;
            }
        }
    }

    /// Restarts envelopes and LFOs.
    pub fn trigger(&mut self, sh: &Shared, turn: u32) {
        self.amp.trigger();
        self.envs.iter_mut().for_each(|e| e.trigger());
        for i in 0..self.luck.len() {
            self.luck[i] = self.roll();
        }
        let v = sh.base;
        for i in 0..LFOS {
            let seed = self.roll();
            let set = lfo_set(v, i, sh.tempo, sh.free[i]);
            self.lfos[i].trigger(&set, seed);
        }
        let alt = (turn % 2) as f32;
        self.sources[Src::ALT1.0 as usize] = alt;
        self.sources[Src::ALT2.0 as usize] = 1.0 - alt;
        self.sources[Src::RANDOM_STEP.0 as usize] = self.luck[5];
    }

    pub fn release(&mut self, velocity: f32) {
        self.held = false;
        self.release_velocity = velocity;
        self.amp.release();
        self.envs.iter_mut().for_each(|e| e.release());
        self.oscs.iter_mut().for_each(|o| o.release());
    }

    /// Fades out within a few milliseconds.
    pub fn kill(&mut self, rate: f32) {
        if self.active && self.kill == 0.0 {
            self.kill = rate * 0.004;
            self.held = false;
        }
    }

    /// The pitch right now, for the next note to glide from.
    pub fn pitch(&self) -> f32 {
        self.note
    }

    /// Moves envelopes and LFOs on and runs the matrix.
    fn advance(&mut self, sh: &Shared, dt: f32) {
        let v = &self.values;
        let time = v[g::ENV_TIME] / 100.0 * 2f32.powf((self.luck[2] * 2.0 - 1.0) * v[g::R_ENV] / 100.0 + self.card[4] * 0.2 * v[EXTRA + x::ALIVE] / 100.0);
        let env = |i: usize, square: bool| {
            let b = spec::env(i, 0);
            let sus = v[b + e::SUSTAIN];
            EnvSet {
                attack: v[b + e::ATTACK] * time,
                hold: v[b + e::HOLD] * time,
                decay: v[b + e::DECAY] * time,
                sustain: if square { sus * sus } else { sus },
                release: v[b + e::RELEASE] * time,
                bend: [v[b + e::CURVE_A] / 100.0 - 0.5, v[b + e::CURVE_D] / 100.0 - 0.5, v[b + e::CURVE_R] / 100.0 - 0.5],
            }
        };
        let sets: [EnvSet; ENVS] = std::array::from_fn(|i| env(i, false));
        let amp = env(0, true);
        self.amp.advance(dt, &amp);
        for (e, s) in self.envs.iter_mut().zip(&sets) {
            e.advance(dt, s);
        }
        let lfos: [LfoSet; LFOS] = std::array::from_fn(|i| lfo_set(v, i, sh.tempo, sh.free[i]));
        let mono: [bool; LFOS] = std::array::from_fn(|i| v[spec::lfo(i, l::MONO)] > 0.5);
        let mut rng = self.rng;
        for i in 0..LFOS {
            if mono[i] {
                self.lfos[i] = sh.mono_lfos[i];
                continue;
            }
            self.lfos[i].advance(dt, &lfos[i], &sh.program.lfos[i], &mut || {
                rng ^= rng << 13;
                rng ^= rng >> 17;
                rng ^= rng << 5;
                rng as f32 / u32::MAX as f32
            });
        }
        // each voice wanders by itself, slowly
        let mut dice = || {
            rng ^= rng << 13;
            rng ^= rng >> 17;
            rng ^= rng << 5;
            rng as f32 / u32::MAX as f32
        };
        for [at, way, to] in &mut self.drift {
            if dice() < dt / 0.6 {
                *to = dice() * 2.0 - 1.0;
            }
            *way += (*to - *way) * (dt * 2.0).min(1.0);
            *at += (*way - *at) * (dt * 3.0).min(1.0);
        }
        self.rng = rng;
        self.pure += (sh.pure[self.key as usize % 12] - self.pure) * (1.0 - (-dt / 0.03).exp());

        // glide
        if self.glide_at < 1.0 {
            let to = self.key as f32;
            let mut secs = v[g::GLIDE];
            if v[g::GLIDE_SCALED] > 0.5 {
                secs *= (to - self.glide_from).abs() / 12.0;
            }
            self.glide_at = if secs < 1e-4 { 1.0 } else { (self.glide_at + dt / secs).min(1.0) };
            self.note = self.glide_from + (to - self.glide_from) * bent(self.glide_at, v[g::GLIDE_CURVE] / 200.0);
        }

        let p = sh.program;
        let own = self.sources;
        self.sources = *sh.sources;
        let src = &mut self.sources;
        for k in [Src::ALT1, Src::ALT2, Src::RANDOM_STEP] {
            src[k.0 as usize] = own[k.0 as usize];
        }
        for i in 0..ENVS {
            src[Src::env(i).0 as usize] = self.envs[i].value;
        }
        for i in 0..LFOS {
            src[Src::lfo(i).0 as usize] = self.lfos[i].value;
            src[Src::lfo_y(i).0 as usize] = self.lfos[i].y;
        }
        let ch = sh.channel[(self.channel & 15) as usize];
        src[Src::VELOCITY.0 as usize] = look(&p.velocity, self.velocity);
        src[Src::NOTE.0 as usize] = look(&p.keys, self.note / 127.0);
        src[Src::POLY_AT.0 as usize] = self.pressure;
        src[Src::RAND1.0 as usize] = self.luck[0];
        src[Src::RAND2.0 as usize] = self.luck[1];
        src[Src::EXPR_X.0 as usize] = (ch.bend + self.tuning / 48.0).clamp(-1.0, 1.0);
        src[Src::EXPR_Y.0 as usize] = ch.slide.max(self.bright);
        src[Src::EXPR_Z.0 as usize] = ch.pressure.max(self.pressure);
        src[Src::BEND.0 as usize] = ch.bend;
        src[Src::RELEASE_VEL.0 as usize] = self.release_velocity;
        src[Src::FIXED.0 as usize] = 1.0;
        src[Src::VOICE_MOD1.0 as usize] = self.luck[3];
        src[Src::VOICE_MOD1.0 as usize + 1] = self.luck[4];
        src[Src::VOICE_INDEX.0 as usize] = own[Src::VOICE_INDEX.0 as usize];
        src[Src::NOISE.0 as usize] = self.noise.mono[0];
        for i in 0..OSCS {
            src[Src::OSC_A.0 as usize + i] = self.oscs[i].mono[0].clamp(-1.0, 1.0);
        }
        src[Src::SUB.0 as usize] = self.sub.mono[0];
        for i in 0..FILTERS {
            src[Src::FILTER1.0 as usize + i] = self.filter_mono[i][0].clamp(-1.0, 1.0);
        }
        modulate(p, sh.base, sh.norm, src, &mut self.slews, dt, dt == 0.0, &mut self.values, None);
    }

    pub fn set_index(&mut self, i: f32) {
        self.sources[Src::VOICE_INDEX.0 as usize] = i;
    }

    /// What the sounds in the matrix add to a target at every sample, in
    /// parts of its knob.
    fn push(&self, p: &Program, to: impl Fn(Fast) -> Option<f32>, n: usize) -> Option<[f32; MAX_BLOCK]> {
        let mut out: Option<[f32; MAX_BLOCK]> = None;
        for r in &p.routes {
            let Some(scale) = r.fast.and_then(&to) else { continue };
            let k = r.src.0 as usize;
            let x = match k {
                20 => &self.noise.mono,
                49..=51 => &self.oscs[k - 49].mono,
                52 => &self.sub.mono,
                _ => &self.filter_mono[k - 53],
            };
            let gain = scale * self.values[spec::AMOUNT + r.slot] / 100.0;
            let aux = self.sources[r.aux.0 as usize];
            for (o, x) in out.get_or_insert([0.0; MAX_BLOCK])[..n].iter_mut().zip(x) {
                *o += route_with(r, *x, aux) * gain;
            }
        }
        out
    }

    /// Renders one tick into the mix.
    pub fn render(&mut self, sh: &Shared, mix: &mut Mix) {
        let len = sh.n;
        let first = std::mem::take(&mut self.first);
        self.advance(sh, len as f32 / sh.rate);
        let p = sh.program;
        // a wave between two frames breathes along
        for i in 0..OSCS {
            let alive = self.values[EXTRA + x::ALIVE] / 100.0;
            if alive > 0.0 && self.values[spec::osc(i, o::SMOOTH)] > 0.5 {
                let pos = &mut self.values[spec::osc(i, o::POS)];
                *pos = (*pos + alive * 5.0 * self.drift[(i + 1) % 4][0]).clamp(0.0, 256.0);
            }
        }
        let v = &self.values;
        let ch = sh.channel[(self.channel & 15) as usize];
        // where the key is, in tune with the others
        let tuned = self.note + self.pure;
        let bend = if ch.bend >= 0.0 { ch.bend * v[g::BEND_UP] } else { ch.bend * v[g::BEND_DOWN] };
        let shared = v[g::TRANSPOSE] + v[EXTRA + x::PITCH] + bend + self.tuning;
        let hz = |note: f32| v[g::TUNING] * 2f32.powf((note - 69.0) / 12.0);

        // which signals others listen to
        let mut wanted = [false; OSCS + 4];
        let other = |i: usize, s: CrossSource| match s {
            CrossSource::Next => [1, 0, 0][i],
            CrossSource::Other => [2, 2, 1][i],
            CrossSource::Noise => 3,
            CrossSource::Sub => 4,
            CrossSource::Filter1 => 5,
            CrossSource::Filter2 => 6,
        };
        // who answers this key at this velocity
        let (key, hit) = (self.key as f32, (self.velocity * 127.0).round());
        let answers: [bool; ZONES] = std::array::from_fn(|i| {
            let b = &v[spec::zone(i, 0)..spec::zone(i, z::LEN)];
            (b[z::KEY_LO]..=b[z::KEY_HI]).contains(&key) && (b[z::VEL_LO]..=b[z::VEL_HI]).contains(&hit)
        });
        let on: [bool; OSCS] = std::array::from_fn(|i| answers[i] && v[spec::osc(i, o::ON)] > 0.5);
        let mut deps = [[false; OSCS]; OSCS];
        for i in 0..OSCS {
            if !on[i] {
                continue;
            }
            for w in [o::WARP1, o::WARP2] {
                if let Some(s) = Warp::at(v[spec::osc(i, w)]).source() {
                    let k = other(i, s);
                    wanted[k] = true;
                    if k < OSCS {
                        deps[i][k] = true;
                    }
                }
            }
        }
        for r in &p.routes {
            if let (Some(Fast::Level(i) | Fast::Pitch(i, _)), 49..=51) = (r.fast, r.src.0) {
                deps[i][r.src.0 as usize - 49] = true;
            }
            for s in [r.src.0, r.aux.0] {
                match s {
                    49..=51 => wanted[s as usize - 49] = true,
                    20 => wanted[3] = true,
                    52 => wanted[4] = true,
                    _ => {}
                }
            }
        }

        let noise_on = answers[OSCS] && v[NOISE + n::ON] > 0.5 && (v[NOISE + n::LEVEL] > 0.0 || wanted[3]);
        if noise_on {
            self.noise.render(&v[NOISE..NOISE + n::LEN], p.noise.as_deref(), self.note + shared, sh.rate, len);
        } else if wanted[3] {
            self.noise.mono = [0.0; MAX_BLOCK];
        }
        let sub_on = answers[OSCS + 1] && v[SUB + s::ON] > 0.5 && (v[SUB + s::LEVEL] > 0.0 || wanted[4]);
        if sub_on {
            let note = if v[SUB + s::TRACK] > 0.5 { tuned } else { 60.0 } + shared + 12.0 * v[SUB + s::OCT] + v[SUB + s::COARSE] + self.astray(3);
            self.sub.render(&v[SUB..SUB + s::LEN], &p.sub, hz(note), sh.rate, len);
        } else if wanted[4] {
            self.sub.mono = [0.0; MAX_BLOCK];
        }

        // oscillators, the modulating ones first
        let mut done = [false; OSCS];
        let mut sounds = [false; OSCS];
        for pass in 0..OSCS + 1 {
            for i in 0..OSCS {
                if done[i] || (0..OSCS).any(|k| deps[i][k] && on[k] && !done[k] && k != i) && pass < OSCS {
                    continue;
                }
                done[i] = true;
                let b = spec::osc(i, 0);
                let ov = &v[b..b + o::LEN];
                let level = self.push(p, |f| (f == Fast::Level(i)).then_some(1.0), len);
                if !on[i] || (ov[o::LEVEL] <= 0.0 && !wanted[i] && level.is_none()) {
                    if wanted[i] {
                        self.oscs[i].mono = [0.0; MAX_BLOCK];
                    }
                    continue;
                }
                sounds[i] = true;
                let (next, second) = (other(i, CrossSource::Next), other(i, CrossSource::Other));
                let (m1, m2) = (self.oscs[next].mono, self.oscs[second].mono);
                let x = Cross { next: &m1, other: &m2, noise: &self.noise.mono, sub: &self.sub.mono, filter: [&self.filter_mono[0], &self.filter_mono[1]] };
                // the panel's spread: a little out of tune, a little to the side
                let k = (self.luck[(i + 3) % 6] * 2.0 - 1.0, self.luck[(i + 1) % 6] * 2.0 - 1.0);
                let add = shared + 12.0 * ov[o::OCT] + ov[o::SEMI] + ov[o::FINE] / 100.0 + ov[o::COARSE] + k.0 * v[g::R_DETUNE] / 100.0 * 0.25 + self.astray(i);
                let mut note = if ov[o::TRACK] > 0.5 { tuned } else { 60.0 } + add;
                if ov[o::HZ] != 0.0 {
                    note = 69.0 + 12.0 * ((hz(note) + ov[o::HZ]).abs().max(0.01) / v[g::TUNING]).log2();
                }
                let pitch = self.push(p, |f| if let Fast::Pitch(k, range) = f { (k == i).then_some(range) } else { None }, len);
                let tick = OscTick { level: level.as_ref(), pitch: pitch.as_ref(), v: ov, hz: hz(note), note, velocity: self.velocity, pan: ov[o::PAN] / 50.0 + k.1 * v[g::R_PAN] / 100.0 + self.pan, rate: sh.rate, n: len };
                self.oscs[i].render(&tick, &p.oscs[i], &x);
            }
        }

        // the voice's loudness across the tick
        let loud = v[g::AMP] * self.gain;
        let target = self.amp.value * loud;
        let open = [loud, self.amp.hold()];
        if first {
            self.was_open = open;
        }
        let mut env = [0.0f32; MAX_BLOCK];
        // for what doesn't go through envelope 1
        let mut free = [[0.0f32; MAX_BLOCK]; 2];
        for i in 0..len {
            let t = (i + 1) as f32 / len as f32;
            env[i] = self.was_amp + (target - self.was_amp) * t;
            for k in 0..2 {
                free[k][i] = self.was_open[k] + (open[k] - self.was_open[k]) * t;
            }
        }
        self.was_amp = target;
        self.was_open = open;
        if self.kill > 0.0 {
            let whole = sh.rate * 0.004;
            for (e, f) in env[..len].iter_mut().zip(&mut free[0]) {
                let k = (self.kill / whole).max(0.0);
                *e *= k;
                *f *= k;
                self.kill -= 1.0;
            }
            if self.kill <= 0.0 {
                self.kill = 0.0;
                self.active = false;
            }
        }

        // to the filters and the outputs
        let filter_on: [bool; FILTERS] = std::array::from_fn(|i| v[spec::filter(i, f::ON)] > 0.5);
        let mut into = [[[0.0f32; MAX_BLOCK]; 2]; FILTERS];
        let route = |i: usize, field: usize| v[spec::route(i, field)];
        let ramp = 1.0 / len as f32;
        // what keeps sounding by an envelope of its own when it isn't tied to
        // envelope 1; everything else lets go with it
        let own: [bool; OSCS] = std::array::from_fn(|i| OscKind::at(v[spec::osc(i, o::KIND)]) == OscKind::Multisample);
        let tied: [bool; SOURCES] = std::array::from_fn(|i| route(i, r::ENV) > 0.5);
        let mut gate = free[0];
        gate.iter_mut().zip(&free[1]).for_each(|(g, k)| *g *= k);
        let mut gains = std::mem::take(&mut self.gains);
        let mut send = |mix: &mut Mix, into: &mut [[[f32; MAX_BLOCK]; 2]; FILTERS], i: usize, x: [&[f32; MAX_BLOCK]; 2]| {
            // the filters, then main, direct and the buses
            let mut now = [0.0f32; 6];
            match RouteTo::at(route(i, r::TO)) {
                RouteTo::Filter => {
                    let parts = if i < OSCS + 2 {
                        let b = (route(i, r::BALANCE) / 100.0).clamp(0.0, 1.0);
                        [(2.0 - 2.0 * b).min(1.0), (2.0 * b).min(1.0)]
                    } else {
                        // one filter into the other
                        [(i == OSCS + 3) as u8 as f32, (i == OSCS + 2) as u8 as f32]
                    };
                    for (k, part) in parts.into_iter().enumerate() {
                        // a filter that is off lets everything by
                        now[if filter_on[k] { k } else { 2 + MAIN }] += part;
                    }
                }
                RouteTo::Main => now[2 + MAIN] = 1.0,
                RouteTo::Direct => now[2 + DIRECT] = 1.0,
                RouteTo::None => {}
            }
            now[2 + BUS1] = route(i, r::BUS1) / 100.0;
            now[3 + BUS1] = route(i, r::BUS2) / 100.0;
            let was = if first { now } else { gains[i] };
            gains[i] = now;
            for (to, (a, b)) in was.into_iter().zip(now).enumerate() {
                if a == 0.0 && b == 0.0 {
                    continue;
                }
                let by = (b - a) * ramp;
                let owned = i >= OSCS + 2 || i < OSCS && own[i];
                let env = if tied[i] {
                    &env
                } else if owned {
                    &free[0]
                } else {
                    &gate
                };
                for c in 0..2 {
                    if to < FILTERS {
                        if tied[OSCS + 2 + to] || owned {
                            for (j, (m, x)) in into[to][c][..len].iter_mut().zip(x[c]).enumerate() {
                                *m += x * (a + by * (j + 1) as f32);
                            }
                        } else {
                            // no envelope waits behind the filter
                            for (j, ((m, x), k)) in into[to][c][..len].iter_mut().zip(x[c]).zip(&free[1]).enumerate() {
                                *m += x * k * (a + by * (j + 1) as f32);
                            }
                        }
                    } else {
                        for (j, ((m, x), e)) in mix[to - FILTERS][c][..len].iter_mut().zip(x[c]).zip(env).enumerate() {
                            *m += x * e * (a + by * (j + 1) as f32);
                        }
                    }
                }
            }
        };
        for i in 0..OSCS {
            if sounds[i] {
                send(mix, &mut into, i, [&self.oscs[i].left, &self.oscs[i].right]);
            }
        }
        if noise_on {
            send(mix, &mut into, 3, [&self.noise.left, &self.noise.right]);
        }
        if sub_on {
            send(mix, &mut into, 4, [&self.sub.left, &self.sub.right]);
        }
        // filter 2 into filter 1 runs the other way round
        let turned = RouteTo::at(route(6, r::TO)) == RouteTo::Filter && RouteTo::at(route(5, r::TO)) != RouteTo::Filter;
        for k in if turned { [1, 0] } else { [0, 1] } {
            if !filter_on[k] {
                self.filter_mono[k] = [0.0; MAX_BLOCK];
                continue;
            }
            let b = spec::filter(k, 0);
            let fv = &v[b..b + f::LEN];
            let mut cut = fv[f::CUTOFF] + (self.luck[4 - k] * 2.0 - 1.0) * v[g::R_CUTOFF] / 100.0 * 0.12;
            cut += v[EXTRA + x::ALIVE] / 100.0 * (0.012 * self.card[5] + 0.014 * self.drift[3 - k][0]);
            if fv[f::TRACK] > 0.5 {
                cut += spec::follow(self.note + shared);
            }
            let off = (50.0 - fv[f::PAN]) / 50.0 * 0.25;
            let set = FilterSet {
                kind: FilterKind::at(fv[f::KIND]),
                hz: [spec::cutoff_hz((cut + off).clamp(0.0, 1.0)), spec::cutoff_hz((cut - off).clamp(0.0, 1.0))],
                reso: fv[f::RESO] / 100.0,
                drive: fv[f::DRIVE] / 100.0,
                var: fv[f::VAR] / 100.0,
                mix: fv[f::MIX] / 100.0,
                level: fv[f::LEVEL] * fv[f::LEVEL] * 4.0,
            };
            let mut x = into[k];
            let [xl, xr] = &mut x;
            let push = self.push(p, |f| (f == Fast::Cutoff(k)).then_some(1.0), len);
            self.filters[k].pushed(&set, push.as_ref().map(|p| &p[..len]), &mut xl[..len], &mut xr[..len]);
            for i in 0..len {
                self.filter_mono[k][i] = 0.5 * (xl[i] + xr[i]);
            }
            send(mix, &mut into, OSCS + 2 + k, [&x[0], &x[1]]);
        }
        self.gains = gains;
        const _: () = assert!(OSCS + 2 + FILTERS == SOURCES);
        if self.amp.is_idle() && self.kill == 0.0 {
            let filters = (0..FILTERS).any(|k| filter_on[k] && !tied[OSCS + 2 + k]);
            self.active = (0..OSCS).any(|i| own[i] && sounds[i] && (!tied[i] || filters) && self.oscs[i].rings());
        }
    }
}
