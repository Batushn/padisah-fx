//! The sound engine: takes notes, returns stereo.
//!
//! Voices run at twice the host's rate (unless that is already high) in
//! ticks of at most sixteen host samples; modulation moves once a tick and
//! glides in between. Everything here is safe on an audio thread.

pub mod arp;
pub mod edges;
pub mod env;
pub mod filter;
pub mod lfo;
pub mod osc;
pub mod polish;
pub mod pure;
pub mod shaper;
pub mod spectral;
pub mod voice;

use crate::fx::{self, FxTick};
use crate::names::{LfoMode, OscKind};
use crate::patch::Src;
use crate::program::Program;
use crate::spec::{self, g, l, x, ARP, EXTRA, LFOS, MACRO, MACROS, OSCS};
use arp::{Arp, ArpEvent, Clock};
use lfo::Lfo;
use padisah_fx_dsp::oversample::{Oversampler, MAX_FACTOR};
use polish::Polish;
use voice::{lfo_set, modulate, Channel, Mix, Shared, Sources, Voice, BUS1, DIRECT, MAIN};

/// The longest stretch rendered at once, in samples of the engine's rate.
pub const MAX_BLOCK: usize = 64;
/// And in samples of the host's.
pub const TICK: usize = 16;
/// Voices that may sound; a few more fade out behind them.
pub const MAX_VOICES: usize = 32;
pub const POOL: usize = MAX_VOICES + 8;

/// The song's clock at the start of a block.
#[derive(Clone, Copy, Debug)]
pub struct Transport {
    pub tempo: f32,
    /// In quarter notes.
    pub beat: Option<f64>,
    pub playing: bool,
}

impl Default for Transport {
    fn default() -> Self {
        Self { tempo: 120.0, beat: None, playing: false }
    }
}

/// What the editor shows of a running engine.
#[derive(Clone, Copy, Debug, Default)]
pub struct Glimpse {
    pub voices: usize,
    pub lfo: [f32; LFOS],
    pub osc: [f32; OSCS],
    /// Peaks since the last look.
    pub peak: [f32; 2],
    /// Envelope 1 of the newest voice.
    pub amp: f32,
    /// Semitones each held note of the octave is moved by, if there is one.
    pub pure: [Option<f32>; 12],
    /// Cents the first voices have wandered.
    pub drift: [f32; 8],
    /// What the polish takes away, in dB: two bands and the ceiling.
    pub polish: [f32; 3],
    pub tempo: f32,
}

#[derive(Clone, Copy)]
struct HeldKey {
    key: u8,
    channel: u8,
    id: i32,
    velocity: f32,
}

/// How many times the host's rate the voices run at.
fn factor(rate: f32, fine: bool) -> usize {
    match (rate >= 80000.0, fine) {
        (true, false) => 1,
        (true, true) | (false, false) => 2,
        (false, true) => 4,
    }
}

pub struct Synth {
    rate: f32,
    factor: usize,
    program: Box<Program>,
    /// The knobs: where they are going (as knob positions), where they are,
    /// and the value there.
    aim: Vec<f32>,
    norm: Vec<f32>,
    base: Vec<f32>,
    moving: Vec<u16>,
    voices: Vec<Voice>,
    /// The last one started: the one effects and globals listen to.
    newest: usize,
    notes: u64,
    /// Keys held down, oldest first (for mono and glide).
    keys: Vec<HeldKey>,
    last_pitch: Option<f32>,
    sustain: bool,
    /// Keys let go while the pedal was down.
    pedalled: [bool; 128],
    channels: [Channel; 16],
    shared: Sources,
    mono_lfos: [Lfo; LFOS],
    free: [f32; LFOS],
    global_values: Vec<f32>,
    global_slews: [f32; spec::SLOTS],
    global_sources: Sources,
    fx_moves: Vec<f32>,
    fx_values: Vec<f32>,
    arp: Arp,
    arp_was_on: bool,
    transport: Transport,
    beat: f64,
    mix: Box<Mix>,
    down: [[Oversampler; 2]; 4],
    /// Host samples since something entered a rack, to let it rest.
    silent: [u32; 4],
    retrig: bool,
    rng: u32,
    peak: [f32; 2],
    volume: f32,
    /// Volumes of the direct output and the buses a tick ago.
    levels: [f32; 3],
    /// What the output rests on, taken off below 3 Hz.
    rest: [f32; 2],
    /// Semitones that make the chord pure, and the notes it was found for.
    pure: [f32; 12],
    chord: (u16, usize, f32),
    polish: Polish,
}

impl Synth {
    pub fn new(rate: f32, program: Box<Program>) -> Self {
        let factor = factor(rate, false);
        let specs = spec::specs();
        let base = spec::defaults();
        let norm: Vec<f32> = specs.iter().zip(&base).map(|(s, v)| s.norm(*v)).collect();
        let volume = base[g::VOLUME].powf(1.5);
        let mut voices: Vec<Voice> = (0..POOL).map(|_| Voice::new(rate * factor as f32)).collect();
        voices.iter_mut().enumerate().for_each(|(i, v)| v.set_card(i));
        Self {
            rate,
            factor,
            program,
            aim: norm.clone(),
            norm,
            global_values: base.clone(),
            base,
            moving: Vec::with_capacity(spec::COUNT),
            voices,
            newest: 0,
            notes: 0,
            keys: Vec::with_capacity(128),
            last_pitch: None,
            sustain: false,
            pedalled: [false; 128],
            channels: [Channel::default(); 16],
            shared: [0.0; Src::COUNT],
            mono_lfos: Default::default(),
            free: [0.0; LFOS],
            global_slews: [0.0; spec::SLOTS],
            global_sources: [0.0; Src::COUNT],
            fx_moves: vec![0.0; spec::SLOTS],
            fx_values: vec![0.0; fx::spec::MAX_PARAMS],
            arp: Arp::default(),
            arp_was_on: false,
            transport: Transport::default(),
            beat: 0.0,
            mix: Box::new([[[0.0; MAX_BLOCK]; 2]; 4]),
            down: std::array::from_fn(|_| std::array::from_fn(|_| Oversampler::new(factor))),
            silent: [u32::MAX / 2; 4],
            retrig: false,
            rng: 0x2545_f491,
            peak: [0.0; 2],
            volume,
            levels: [1.0; 3],
            rest: [0.0; 2],
            pure: [0.0; 12],
            chord: (0, 0, 0.0),
            polish: Polish::new(rate),
        }
    }

    /// Runs the voices twice as fast as usual: what warps, drives and
    /// filters fold back gets out of hearing. Ends all sound if that is a
    /// change.
    pub fn set_fine(&mut self, fine: bool) {
        let f = factor(self.rate, fine);
        if f == self.factor {
            return;
        }
        self.silence();
        self.factor = f;
        self.down.iter_mut().flatten().for_each(|d| d.set_factor(f));
        let rate = self.rate * f as f32;
        self.voices.iter_mut().for_each(|v| v.set_rate(rate));
    }

    pub fn rate(&self) -> f32 {
        self.rate
    }

    /// Swaps in a new program and returns the old one, to be dropped
    /// somewhere else. `fresh` starts from silence (another preset).
    pub fn swap(&mut self, mut p: Box<Program>, fresh: bool) -> Box<Program> {
        if fresh {
            self.silence();
        } else {
            p.adopt(&mut self.program);
        }
        let mut old = std::mem::replace(&mut self.program, p);
        // what no voice needs any more goes where it can be dropped
        for o in self.voices.iter_mut().filter(|v| !v.active).flat_map(|v| &mut v.oscs) {
            if old.spectral.len() < old.spectral.capacity() {
                old.spectral.extend(o.spectral.take());
            }
        }
        old
    }

    /// Hands every sounding voice what its spectral oscillators work with.
    fn lend(&mut self) {
        for i in 0..OSCS {
            let b = spec::osc(i, 0);
            let on = self.base[b + spec::o::ON] > 0.5 || self.program.morph.as_ref().is_some_and(|m| m.any_on(b + spec::o::ON));
            if !on || OscKind::at(self.base[b + spec::o::KIND]) != OscKind::Spectral {
                continue;
            }
            for k in 0..POOL {
                if !self.voices[k].active || self.voices[k].oscs[i].spectral.is_some() {
                    continue;
                }
                let mut free = self.program.spectral.pop();
                if free.is_none() {
                    free = self.voices.iter_mut().filter(|v| !v.active).flat_map(|v| &mut v.oscs).find_map(|o| o.spectral.take());
                }
                if let Some(mut s) = free {
                    s.start(self.notes as u32 ^ (k as u32) << 16);
                    self.voices[k].oscs[i].spectral = Some(s);
                }
            }
        }
    }

    pub fn program(&self) -> &Program {
        &self.program
    }

    /// Turns a knob; it glides there unless nothing sounds.
    pub fn set(&mut self, i: usize, value: f32) {
        let s = &spec::specs()[i];
        let n = s.norm(value);
        if n == self.aim[i] {
            return;
        }
        self.aim[i] = n;
        if s.step || !self.voices.iter().any(|v| v.active) {
            self.norm[i] = n;
            self.base[i] = value;
        } else if !self.moving.contains(&(i as u16)) {
            self.moving.push(i as u16);
        }
    }

    /// Sets a knob without a glide.
    pub fn jump(&mut self, i: usize, value: f32) {
        self.aim[i] = spec::specs()[i].norm(value);
        self.norm[i] = self.aim[i];
        self.base[i] = value;
        // the arp reads these before the matrix has run
        self.global_values[i] = value;
        self.moving.retain(|m| *m as usize != i);
    }

    fn smooth(&mut self, n: usize) {
        if self.moving.is_empty() {
            return;
        }
        let specs = spec::specs();
        let k = 1.0 - (-(n as f32) / (self.rate * 0.006)).exp();
        let (norm, aim, base) = (&mut self.norm, &self.aim, &mut self.base);
        self.moving.retain(|i| {
            let i = *i as usize;
            norm[i] += (aim[i] - norm[i]) * k;
            let there = (aim[i] - norm[i]).abs() < 1e-5;
            if there {
                norm[i] = aim[i];
            }
            base[i] = specs[i].value(norm[i]);
            !there
        });
    }

    pub fn set_transport(&mut self, t: Transport) {
        self.transport = Transport { tempo: t.tempo.clamp(10.0, 999.0), ..t };
        if let Some(b) = t.beat {
            self.beat = b;
        }
    }

    // ------------------------------------------------------------- notes

    /// Whether the arpeggiator takes this key.
    fn arpeggiates(&self, key: u8) -> bool {
        let v = &self.base[ARP..ARP + spec::a::LEN];
        v[spec::a::ON] > 0.5 && (v[spec::a::KEY_LO]..=v[spec::a::KEY_HI]).contains(&(key as f32))
    }

    pub fn note_on(&mut self, key: u8, channel: u8, id: i32, velocity: f32) {
        if velocity <= 0.0 {
            return self.note_off(key, channel, id, 0.0);
        }
        self.pedalled[(key & 127) as usize] = false;
        if self.arpeggiates(key) {
            let v = &self.base[ARP..ARP + spec::a::LEN];
            self.arp.note_on(key, velocity, v);
        } else {
            self.play(key, channel, id, velocity);
        }
    }

    pub fn note_off(&mut self, key: u8, channel: u8, id: i32, velocity: f32) {
        if self.sustain {
            self.pedalled[(key & 127) as usize] = true;
            return;
        }
        if self.arpeggiates(key) {
            let v = &self.base[ARP..ARP + spec::a::LEN];
            self.arp.note_off(key, v);
        } else {
            self.stop(key, channel, id, velocity);
        }
    }

    /// The pedal.
    pub fn sustain(&mut self, down: bool) {
        self.sustain = down;
        if !down {
            for k in 0..128u8 {
                if std::mem::take(&mut self.pedalled[k as usize]) {
                    self.note_off(k, 0, -1, 0.0);
                }
            }
        }
    }

    fn play(&mut self, key: u8, channel: u8, id: i32, velocity: f32) {
        self.keys.retain(|k| !(k.key == key && k.channel == channel));
        let legato = !self.keys.is_empty();
        if self.keys.len() < 128 {
            self.keys.push(HeldKey { key, channel, id, velocity });
        }
        self.notes += 1;
        let mono = self.base[g::MONO] > 0.5;
        // where the pitch comes from
        let glides = self.base[g::GLIDE] > 0.0 && (self.base[g::GLIDE_ALWAYS] > 0.5 || legato);
        let from = if glides {
            if self.voices[self.newest].active {
                Some(self.voices[self.newest].pitch())
            } else {
                self.last_pitch
            }
        } else {
            None
        };
        self.last_pitch = Some(key as f32);
        if !legato {
            self.retrig = true;
        }
        let age = self.notes;
        let turn = (self.notes - 1) as u32;
        if mono {
            let i = self.newest;
            if self.voices[i].active && !self.voices[i].is_dying() && legato && self.base[g::LEGATO] > 0.5 {
                self.voices[i].key(key, channel, id, velocity, from, age);
                return;
            }
            let rate = self.rate * self.factor as f32;
            self.voices.iter_mut().for_each(|v| v.kill(rate));
        } else if self.base[g::ONE_PER_NOTE] > 0.5 {
            let rate = self.rate * self.factor as f32;
            self.voices.iter_mut().filter(|v| v.active && v.key == key && v.channel == channel).for_each(|v| v.kill(rate));
        }
        let poly = if mono { 1 } else { (self.base[g::POLY].round() as usize).clamp(1, MAX_VOICES) };
        let rate = self.rate * self.factor as f32;
        let sounding = self.voices.iter().filter(|v| v.active && !v.is_dying()).count();
        if sounding >= poly {
            // the quietest released voice goes, or else the oldest
            let pick = self
                .voices
                .iter()
                .enumerate()
                .filter(|(_, v)| v.active && !v.is_dying())
                .min_by(|(_, a), (_, b)| (a.held, if a.held { a.age as f32 } else { a.loudness() }).partial_cmp(&(b.held, if b.held { b.age as f32 } else { b.loudness() })).unwrap())
                .map(|(i, _)| i);
            if let Some(i) = pick {
                self.voices[i].kill(rate);
            }
        }
        let i = self.voices.iter().position(|v| !v.active).unwrap_or_else(|| (0..POOL).min_by_key(|i| self.voices[*i].age).unwrap());
        self.newest = i;
        self.tune_chord(Some(key));
        self.fill_shared();
        let first = self.voices.iter().filter(|v| v.active).count() == 0 || !legato;
        if first {
            for k in 0..LFOS {
                let set = lfo_set(&self.base, k, self.transport.tempo, self.free[k]);
                let seed = self.roll();
                self.mono_lfos[k].trigger(&set, seed);
            }
        }
        let sh = Shared {
            program: &self.program,
            base: &self.base,
            norm: &self.norm,
            sources: &self.shared,
            mono_lfos: &self.mono_lfos,
            free: &self.free,
            tempo: self.transport.tempo,
            rate,
            n: 0,
            channel: &self.channels,
            pure: &self.pure,
        };
        let v = &mut self.voices[i];
        v.set_index(sounding as f32 / (poly - 1).max(1) as f32);
        v.start(&sh, key, channel, id, velocity, from, age, turn);
    }

    fn roll(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng as f32 / u32::MAX as f32
    }

    fn stop(&mut self, key: u8, channel: u8, id: i32, velocity: f32) {
        self.keys.retain(|k| !(k.key == key && (id < 0 || k.id < 0 || k.id == id)));
        let mono = self.base[g::MONO] > 0.5;
        if mono {
            let v = &self.voices[self.newest];
            if !(v.active && v.held && v.key == key) {
                return;
            }
            // an older key still down takes the pitch back
            if let Some(k) = self.keys.last().copied() {
                let from = (self.base[g::GLIDE] > 0.0).then(|| v.pitch());
                let v = &mut self.voices[self.newest];
                let age = v.age;
                v.key(k.key, k.channel, k.id, k.velocity, from, age);
                if self.base[g::LEGATO] < 0.5 {
                    self.fill_shared();
                    let sh = Shared {
                        program: &self.program,
                        base: &self.base,
                        norm: &self.norm,
                        sources: &self.shared,
                        mono_lfos: &self.mono_lfos,
                        free: &self.free,
                        tempo: self.transport.tempo,
                        rate: self.rate * self.factor as f32,
                        n: 0,
                        channel: &self.channels,
                        pure: &self.pure,
                    };
                    self.voices[self.newest].trigger(&sh, self.notes as u32);
                }
                self.last_pitch = Some(k.key as f32);
                return;
            }
        }
        for v in self.voices.iter_mut().filter(|v| v.active && v.held && v.key == key) {
            if (id < 0 || v.id < 0 || v.id == id) && (id >= 0 || v.channel == channel || channel == 0) {
                v.release(velocity);
            }
        }
    }

    /// Applies something to the voices of a note.
    pub fn expression(&mut self, key: u8, id: i32, mut f: impl FnMut(&mut Voice)) {
        for v in self.voices.iter_mut().filter(|v| v.active && v.key == key && (id < 0 || v.id < 0 || v.id == id)) {
            f(v);
        }
    }

    /// -1..1
    pub fn bend(&mut self, channel: u8, v: f32) {
        self.channels[(channel & 15) as usize].bend = v.clamp(-1.0, 1.0);
    }
    pub fn pressure(&mut self, channel: u8, v: f32) {
        self.channels[(channel & 15) as usize].pressure = v;
        self.shared[Src::AFTERTOUCH.0 as usize] = v;
    }
    pub fn slide(&mut self, channel: u8, v: f32) {
        self.channels[(channel & 15) as usize].slide = v;
    }
    pub fn wheel(&mut self, v: f32) {
        self.shared[Src::WHEEL.0 as usize] = v;
    }

    /// Lets every note go.
    pub fn release_all(&mut self) {
        self.keys.clear();
        self.pedalled = [false; 128];
        self.sustain = false;
        self.arp.clear(&mut |_| {});
        self.voices.iter_mut().filter(|v| v.active).for_each(|v| v.release(0.0));
    }

    /// Stops all sound at once, tails included.
    pub fn silence(&mut self) {
        self.release_all();
        self.voices.iter_mut().for_each(|v| v.active = false);
        self.program.racks.iter_mut().flatten().for_each(|m| m.unit.reset());
        self.down.iter_mut().flatten().for_each(|d| d.reset());
        self.silent = [u32::MAX / 2; 4];
        self.last_pitch = None;
        self.rest = [0.0; 2];
        self.polish.reset();
        self.global_sources = [0.0; Src::COUNT];
    }

    /// Finds the pure intervals for the keys that are down, and for one that
    /// is just being struck. With none down the last chord rings on.
    fn tune_chord(&mut self, new: Option<u8>) {
        let amount = self.global_values[EXTRA + x::PURE] / 100.0;
        let (mut notes, mut low) = (0u16, 255u8);
        for k in self.voices.iter().filter(|v| v.active && v.held).map(|v| v.key).chain(new) {
            notes |= 1 << (k % 12);
            low = low.min(k);
        }
        let chord = (notes, low as usize % 12, amount);
        if notes != 0 && chord != self.chord {
            self.chord = chord;
            self.pure = pure::tune(notes, chord.1).map(|cents| cents * amount / 100.0);
        } else if amount == 0.0 {
            self.pure = [0.0; 12];
        }
    }

    fn fill_shared(&mut self) {
        for i in 0..MACROS {
            self.shared[Src::makro(i).0 as usize] = self.base[MACRO + i] / 100.0;
        }
        let poly = self.base[g::POLY].max(1.0);
        self.shared[Src::VOICES.0 as usize] = (self.voices.iter().filter(|v| v.active).count() as f32 / poly).min(1.0);
        self.shared[Src::FIXED.0 as usize] = 1.0;
    }

    // ------------------------------------------------------------- sound

    /// Adds nothing: writes the sound of the next `l.len()` samples.
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let len = l.len().min(r.len());
        let mut at = 0;
        while at < len {
            let n = (len - at).min(TICK);
            self.tick(&mut l[at..at + n], &mut r[at..at + n]);
            at += n;
        }
    }

    fn tick(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len();
        let dt = n as f32 / self.rate;
        let beats = dt as f64 * self.transport.tempo as f64 / 60.0;
        self.smooth(n);
        self.fill_shared();

        // free LFOs run with the song, or by themselves when it stands
        for i in 0..LFOS {
            let b = spec::lfo(i, 0);
            if LfoMode::at(self.base[b + l::MODE]) != LfoMode::Free {
                continue;
            }
            let hz = lfo_set(&self.global_values, i, self.transport.tempo, 0.0).hz;
            if self.transport.playing && self.base[b + l::SYNC] > 0.5 && self.transport.beat.is_some() {
                let per = self.transport.tempo as f64 / 60.0 / hz.max(1e-6) as f64;
                self.free[i] = (self.beat / per).rem_euclid(1.0) as f32;
            } else {
                self.free[i] = (self.free[i] + hz * dt).fract();
            }
        }

        let arp_on = self.base[ARP + spec::a::ON] > 0.5;
        if arp_on || self.arp_was_on {
            let mut events = [ArpEvent::Off(255); 64];
            let mut k = 0;
            let mut push = |e| {
                if k < 64 {
                    events[k] = e;
                    k += 1;
                }
            };
            if arp_on {
                let clock = Clock { beat: self.beat, playing: self.transport.playing, step: beats };
                // as the matrix left it, so a line can move the rate or the odds
                let v = &self.global_values[ARP..ARP + spec::a::LEN];
                self.arp.tick(v, self.base[g::SWING], &self.program.arp_notes, self.program.arp_beats, &clock, &mut push);
            } else {
                self.arp.clear(&mut push);
            }
            self.arp_was_on = arp_on;
            for e in &events[..k] {
                match *e {
                    ArpEvent::On(note, v) => self.play(note, 0, -1, v),
                    ArpEvent::Off(note) => self.stop(note, 0, -1, 0.0),
                }
            }
        }
        self.beat += beats;

        self.tune_chord(None);
        self.lend();
        let hot = n * self.factor;
        let rate = self.rate * self.factor as f32;
        for c in self.mix.iter_mut().flatten() {
            c[..hot].fill(0.0);
        }
        for i in 0..LFOS {
            let set = lfo_set(&self.global_values, i, self.transport.tempo, self.free[i]);
            let rng = &mut self.rng;
            self.mono_lfos[i].advance(dt, &set, &self.program.lfos[i], &mut || {
                *rng ^= *rng << 13;
                *rng ^= *rng >> 17;
                *rng ^= *rng << 5;
                *rng as f32 / u32::MAX as f32
            });
        }
        let sh = Shared {
            program: &self.program,
            base: &self.base,
            norm: &self.norm,
            sources: &self.shared,
            mono_lfos: &self.mono_lfos,
            free: &self.free,
            tempo: self.transport.tempo,
            rate,
            n: hot,
            channel: &self.channels,
            pure: &self.pure,
        };
        let mut any = false;
        for v in self.voices.iter_mut().filter(|v| v.active) {
            v.render(&sh, &mut self.mix);
            any = true;
        }
        if any && self.voices[self.newest].active {
            self.global_sources = self.voices[self.newest].sources;
        }

        // effects and globals follow the newest voice, but the wheel and the
        // macros even when nothing plays
        let mut src = self.global_sources;
        for k in (25..=32).chain([1, 18, 38, 55]) {
            src[k] = self.shared[k];
        }
        if !any {
            for (k, l) in self.mono_lfos.iter().enumerate() {
                src[Src::lfo(k).0 as usize] = l.value;
            }
        }
        self.fx_moves.fill(0.0);
        modulate(&self.program, &self.base, &self.norm, &mut src, &mut self.global_slews, dt, false, &mut self.global_values, Some(&mut self.fx_moves));
        let v = &self.global_values;
        let place = self.program.morph.as_ref().map_or([0.0, 0.0, 0.0, 0.0, 1.0], |m| m.weights(v[EXTRA + x::MORPH_X] / 100.0, v[EXTRA + x::MORPH_Y] / 100.0));

        // back to the host's rate
        let mut out = [[[0.0f32; TICK]; 2]; 4];
        for (k, bus) in out.iter_mut().enumerate() {
            let quiet = !any || self.mix[k].iter().all(|c| c[..hot].iter().all(|x| *x == 0.0));
            self.silent[k] = if quiet { self.silent[k].saturating_add(n as u32) } else { 0 };
            if self.silent[k] > 512 {
                continue;
            }
            for (c, y) in bus.iter_mut().enumerate() {
                let x = &self.mix[k][c];
                if self.factor == 1 {
                    y[..n].copy_from_slice(&x[..n]);
                } else {
                    let mut b = [0.0f32; MAX_FACTOR];
                    for i in 0..n {
                        b[..self.factor].copy_from_slice(&x[self.factor * i..self.factor * (i + 1)]);
                        y[i] = self.down[k][c].down(&mut b);
                    }
                }
            }
        }

        let tick = FxTick { tempo: self.transport.tempo, note: self.last_pitch.unwrap_or(60.0), retrig: std::mem::take(&mut self.retrig), v: &[] };
        let bus = [(BUS1, 1, v[g::BUS1_TO]), (BUS1 + 1, 2, v[g::BUS2_TO])];
        let levels = [v[g::DIRECT], v[g::BUS1], v[g::BUS2]];
        let was = std::mem::replace(&mut self.levels, levels);
        let level = |k: usize, i: usize| was[k] + (levels[k] - was[k]) * (i + 1) as f32 / n as f32;
        for (k, rack, to) in bus {
            if self.program.racks[rack].is_empty() && self.silent[k] > 512 {
                continue;
            }
            let [mut x, mut y] = out[k];
            fx::run_rack(&mut self.program, rack, &tick, &place, &self.fx_moves, &mut self.fx_values, &mut x[..n], &mut y[..n]);
            let to = match to.round() as usize {
                1 => DIRECT,
                2 if k == BUS1 => BUS1 + 1,
                _ => MAIN,
            };
            for i in 0..n {
                let volume = level(rack, i);
                out[to][0][i] += x[i] * volume;
                out[to][1][i] += y[i] * volume;
            }
        }
        let [mut x, mut y] = out[MAIN];
        fx::run_rack(&mut self.program, 0, &tick, &place, &self.fx_moves, &mut self.fx_values, &mut x[..n], &mut y[..n]);
        let aim = v[g::VOLUME].max(0.0).powf(1.5);
        // lopsided drives and combs leave an offset behind, which only eats
        // headroom and clicks when notes end
        let slow = std::f32::consts::TAU * 3.0 / self.rate;
        for i in 0..n {
            for (c, (o, (a, b))) in [(&mut l[i], (x[i], out[DIRECT][0][i])), (&mut r[i], (y[i], out[DIRECT][1][i]))].into_iter().enumerate() {
                let s = a + b * level(0, i);
                if s.is_finite() {
                    self.rest[c] += (s - self.rest[c]) * slow;
                }
                let s = s - self.rest[c];
                // far beyond full scale something has gone wrong: spare the ears
                *o = if s.is_finite() { s.clamp(-8.0, 8.0) } else { 0.0 };
            }
        }
        self.polish.shape(v[EXTRA + x::POLISH] / 100.0, l, r);
        for i in 0..n {
            let g0 = self.volume + (aim - self.volume) * (i + 1) as f32 / n as f32;
            l[i] *= g0;
            r[i] *= g0;
        }
        self.polish.ceiling(l, r);
        self.volume = aim;
        for (p, c) in self.peak.iter_mut().zip([&*l, &*r]) {
            *p = c.iter().fold(*p, |m, x| m.max(x.abs()));
        }
    }

    /// What the editor wants to know.
    pub fn glimpse(&mut self) -> Glimpse {
        let v = &self.voices[self.newest];
        let sh = Shared {
            program: &self.program,
            base: &self.base,
            norm: &self.norm,
            sources: &self.shared,
            mono_lfos: &self.mono_lfos,
            free: &self.free,
            tempo: self.transport.tempo,
            rate: self.rate,
            n: 0,
            channel: &self.channels,
            pure: &self.pure,
        };
        let held = self.voices.iter().filter(|v| v.active && v.held).fold(0u16, |m, v| m | 1 << (v.key % 12));
        Glimpse {
            pure: std::array::from_fn(|i| (held >> i & 1 == 1).then_some(self.pure[i])),
            drift: std::array::from_fn(|i| if self.voices[i].active { self.voices[i].wandered() } else { 0.0 }),
            polish: self.polish.taken(),
            tempo: self.transport.tempo,
            voices: self.voices.iter().filter(|v| v.active && !v.is_dying()).count(),
            lfo: if v.active { v.lfo_positions(&sh) } else { [-1.0; LFOS] },
            osc: if v.active { v.osc_positions() } else { [-1.0; OSCS] },
            peak: std::mem::take(&mut self.peak),
            amp: if v.active { v.loudness() } else { 0.0 },
        }
    }

    /// Knob positions after modulation: every target of the program, then
    /// how far each effect target is moved.
    pub fn show_moves(&self, mut param: impl FnMut(usize, f32), mut fx: impl FnMut(usize, f32)) {
        for (k, i) in self.program.targets.iter().enumerate() {
            param(k, spec::specs()[*i].norm(self.global_values[*i]));
        }
        for k in 0..self.program.fx_targets.len() {
            fx(k, self.fx_moves[k]);
        }
    }

    /// The newest note's frequency.
    pub fn pitch_hz(&self) -> f32 {
        let v = &self.voices[self.newest];
        if v.active {
            440.0 * 2f32.powf((v.pitch() - 69.0) / 12.0)
        } else {
            0.0
        }
    }

    /// True while anything can still be heard coming.
    pub fn is_sounding(&self) -> bool {
        self.voices.iter().any(|v| v.active)
    }
}

#[cfg(test)]
mod tests;
