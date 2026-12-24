//! The arpeggiator: turns held keys into a run of notes.

use crate::names::ArpShape;
use crate::patch::ArpNote;
use crate::spec::a;

const HELD: usize = 32;
const RUN: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ArpEvent {
    On(u8, f32),
    Off(u8),
}

#[derive(Clone, Copy, Default)]
struct Key {
    note: u8,
    velocity: f32,
    down: bool,
}

/// Where the song is, for lining up with its grid.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    pub beat: f64,
    pub playing: bool,
    /// Beats that pass in this tick.
    pub step: f64,
}

pub struct Arp {
    keys: [Key; HELD],
    count: usize,
    /// In beats since the first key.
    beat: f64,
    next: f64,
    step: usize,
    /// Sounding notes and when they end.
    offs: [(u8, f64); HELD],
    sounding: usize,
    run: [u8; RUN],
    len: usize,
    rng: u32,
    drift: usize,
    last: usize,
    running: bool,
    /// Order of a random pass that repeats.
    dirty: bool,
}

impl Default for Arp {
    fn default() -> Self {
        Self {
            keys: [Key::default(); HELD],
            count: 0,
            beat: 0.0,
            next: 0.0,
            step: 0,
            offs: [(0, 0.0); HELD],
            sounding: 0,
            run: [0; RUN],
            len: 0,
            rng: 0x1234_5678,
            drift: 0,
            last: 0,
            running: false,
            dirty: false,
        }
    }
}

impl Arp {
    fn roll(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng as f32 / u32::MAX as f32
    }

    pub fn note_on(&mut self, note: u8, velocity: f32, v: &[f32]) {
        let latch = v[a::LATCH] > 0.5;
        // with latch on, the first key after a pause starts a new chord
        if latch && self.count > 0 && !self.keys[..self.count].iter().any(|k| k.down) {
            self.count = 0;
            self.running = false;
        }
        if let Some(k) = self.keys[..self.count].iter_mut().find(|k| k.note == note) {
            k.down = true;
            k.velocity = velocity;
            return;
        }
        if self.count < HELD {
            self.keys[self.count] = Key { note, velocity, down: true };
            self.count += 1;
            self.dirty = true;
        }
    }

    pub fn note_off(&mut self, note: u8, v: &[f32]) {
        if v[a::LATCH] > 0.5 {
            if let Some(k) = self.keys[..self.count].iter_mut().find(|k| k.note == note) {
                k.down = false;
            }
            return;
        }
        if let Some(i) = self.keys[..self.count].iter().position(|k| k.note == note) {
            self.keys.copy_within(i + 1..self.count, i);
            self.count -= 1;
            self.dirty = true;
        }
    }

    /// Lets go of everything; the caller silences what still sounds.
    pub fn clear(&mut self, out: &mut dyn FnMut(ArpEvent)) {
        for (n, _) in &self.offs[..self.sounding] {
            out(ArpEvent::Off(*n));
        }
        self.sounding = 0;
        self.count = 0;
        self.running = false;
    }

    /// The notes of one pass, in the order they play.
    fn arrange(&mut self, v: &[f32]) {
        let n = self.count;
        let mut base = [0u8; HELD];
        for (b, k) in base.iter_mut().zip(&self.keys[..n]) {
            *b = k.note;
        }
        let shape = ArpShape::at(v[a::SHAPE]);
        if shape != ArpShape::Played {
            base[..n].sort_unstable();
        }
        let mut order = [0usize; HELD * 4];
        let mut m = 0;
        let mut add = |i: usize| {
            if m < order.len() {
                order[m] = i;
                m += 1;
            }
        };
        match shape {
            ArpShape::Down => (0..n).rev().for_each(&mut add),
            ArpShape::UpDown => (0..n).chain((1..n.saturating_sub(1)).rev()).for_each(&mut add),
            ArpShape::DownUp => (0..n).rev().chain(1..n.saturating_sub(1).max(1)).take(if n > 2 { 2 * n - 2 } else { n }).for_each(&mut add),
            ArpShape::UpAndDown => (0..n).chain((0..n).rev()).for_each(&mut add),
            ArpShape::DownAndUp => (0..n).rev().chain(0..n).for_each(&mut add),
            ArpShape::Converge | ArpShape::Diverge | ArpShape::ConvAndDiv => {
                let inward = (0..n).map(|i| if i % 2 == 0 { i / 2 } else { n - 1 - i / 2 });
                match shape {
                    ArpShape::Converge => inward.for_each(&mut add),
                    ArpShape::Diverge => inward.rev().for_each(&mut add),
                    _ => inward.clone().chain(inward.rev().skip(1).take(n.saturating_sub(2))).for_each(&mut add),
                }
            }
            ArpShape::ThumbUp => (1..n.max(2)).for_each(|i| {
                add(0);
                if i < n {
                    add(i);
                }
            }),
            ArpShape::ThumbUD => (1..n.max(2)).chain((2..n.saturating_sub(1).max(2)).rev()).for_each(|i| {
                add(0);
                if i < n {
                    add(i);
                }
            }),
            _ => (0..n).for_each(&mut add),
        }
        let passes = v[a::RANGE].round().max(0.0) as i32 + 1;
        let shift = v[a::SHIFT].round() as i32;
        self.len = 0;
        for p in 0..passes {
            for i in &order[..m] {
                if self.len < RUN {
                    self.run[self.len] = (base[*i] as i32 + shift * p).clamp(0, 127) as u8;
                    self.len += 1;
                }
            }
        }
        if shape == ArpShape::RandOnce {
            for i in (1..self.len).rev() {
                let j = (self.roll() * (i + 1) as f32) as usize % (i + 1);
                self.run.swap(i, j);
            }
        }
    }

    /// Plays one tick. `v` is the arpeggiator's part of the parameters.
    pub fn tick(&mut self, v: &[f32], swing: f32, pattern: &[ArpNote], beats: f32, clock: &Clock, out: &mut dyn FnMut(ArpEvent)) {
        let end = self.beat + clock.step;
        // ends first, so a repeated note starts anew
        let mut i = 0;
        while i < self.sounding {
            if self.offs[i].1 < end {
                out(ArpEvent::Off(self.offs[i].0));
                self.sounding -= 1;
                self.offs[i] = self.offs[self.sounding];
            } else {
                i += 1;
            }
        }
        if self.count == 0 {
            self.running = false;
            self.beat = end;
            return;
        }
        let (mut len, _) = crate::spec::arp_division(v[a::RATE]);
        if v[a::DOTTED] > 0.5 {
            len *= 1.5;
        }
        if v[a::TRIPLET] > 0.5 {
            len *= 2.0 / 3.0;
        }
        let len = len as f64;
        let shape = ArpShape::at(v[a::SHAPE]);
        if !self.running {
            self.running = true;
            self.step = 0;
            self.beat = 0.0;
            self.next = 0.0;
            self.dirty = true;
            if clock.playing && v[a::RETRIG] < 0.5 {
                // wait for the song's grid
                let into = (clock.beat / len).fract() * len;
                self.next = if into < clock.step { 0.0 } else { len - into };
            }
            if shape == ArpShape::Pattern {
                self.next = 0.0;
            }
        }
        if self.dirty {
            self.dirty = false;
            self.arrange(v);
        }
        let end = self.beat + clock.step;
        let gate = (v[a::GATE] / 100.0).max(0.02) as f64;
        if shape == ArpShape::Pattern && !pattern.is_empty() {
            let total = (beats as f64).max(0.25);
            let from = self.beat.rem_euclid(total);
            for p in pattern {
                let mut at = p.start as f64 - from;
                if at < 0.0 {
                    at += total;
                }
                if at < clock.step && self.roll() * 100.0 < v[a::CHANCE] {
                    // steps count through the chord and wrap into octaves
                    let n = self.count as i32;
                    let (k, oct) = (p.note.rem_euclid(n), p.note.div_euclid(n));
                    let mut notes: [u8; HELD] = std::array::from_fn(|i| self.keys[i].note);
                    notes[..self.count].sort_unstable();
                    let note = (notes[k as usize] as i32 + 12 * oct).clamp(0, 127) as u8;
                    self.play(note, p.velocity, end + p.length as f64 * gate / 0.75, out);
                }
            }
            self.beat = end;
            return;
        }
        while self.next < end && self.len > 0 {
            let repeats = v[a::REPEATS].round().max(0.0) as usize + 1;
            let k = self.step / repeats + v[a::OFFSET].round().rem_euclid(self.len as f32) as usize;
            let long = self.next + len * gate;
            // the velocity walks towards its target, note by note
            let first = self.keys[0].velocity;
            let fade = (1.0 - (-(self.step as f32) * v[a::VELO] / 100.0 * 0.5).exp()).clamp(0.0, 1.0);
            let velocity = first + (v[a::VELO_TO] / 127.0 - first) * fade;
            if self.roll() * 100.0 < v[a::CHANCE] {
                match shape {
                    ArpShape::Chord => {
                        let up = v[a::SHIFT].round() as i32 * (k as i32 % (v[a::RANGE].round() as i32 + 1));
                        for i in 0..self.count {
                            let n = (self.keys[i].note as i32 + up).clamp(0, 127) as u8;
                            self.play(n, velocity, long, out);
                        }
                    }
                    _ => {
                        let i = match shape {
                            ArpShape::Rand => (self.roll() * self.len as f32) as usize % self.len,
                            ArpShape::RandNoDup => {
                                let mut i = (self.roll() * self.len as f32) as usize % self.len;
                                if i == self.last && self.len > 1 {
                                    i = (i + 1) % self.len;
                                }
                                i
                            }
                            ArpShape::RandDrift => {
                                let d = if self.roll() < 0.5 { self.len - 1 } else { 1 };
                                self.drift = (self.drift + d) % self.len;
                                self.drift
                            }
                            _ => k % self.len,
                        };
                        self.last = i;
                        let n = self.run[i];
                        self.play(n, velocity, long, out);
                    }
                }
            }
            self.step += 1;
            // swing: every second step comes late (50 is straight)
            let late = (swing as f64 / 100.0 - 0.5) * 2.0 * len * 0.66;
            self.next += if self.step % 2 == 1 { len + late } else { len - late };
        }
        self.beat = end;
    }

    fn play(&mut self, note: u8, velocity: f32, until: f64, out: &mut dyn FnMut(ArpEvent)) {
        if let Some(i) = self.offs[..self.sounding].iter().position(|o| o.0 == note) {
            out(ArpEvent::Off(note));
            self.offs[i].1 = until;
        } else if self.sounding < HELD {
            self.offs[self.sounding] = (note, until);
            self.sounding += 1;
        } else {
            return;
        }
        out(ArpEvent::On(note, velocity));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec;

    fn played(shape: ArpShape, set: &[(usize, f32)], notes: &[u8], count: usize) -> Vec<u8> {
        let mut v = spec::defaults()[spec::ARP..spec::ARP + a::LEN].to_vec();
        v[a::SHAPE] = shape.index() as f32;
        for (i, x) in set {
            v[*i] = *x;
        }
        let mut arp = Arp::default();
        for n in notes {
            arp.note_on(*n, 0.8, &v);
        }
        let mut out = Vec::new();
        for _ in 0..40000 {
            arp.tick(&v, 50.0, &[], 4.0, &Clock { beat: 0.0, playing: false, step: 0.0007 }, &mut |e| {
                if let ArpEvent::On(n, _) = e {
                    out.push(n);
                }
            });
            if out.len() >= count {
                break;
            }
        }
        out.truncate(count);
        out
    }

    #[test]
    fn shapes_run_as_described() {
        let c = [64, 60, 67];
        assert_eq!(played(ArpShape::Up, &[], &c, 4), [60, 64, 67, 60]);
        assert_eq!(played(ArpShape::Down, &[], &c, 4), [67, 64, 60, 67]);
        assert_eq!(played(ArpShape::UpDown, &[], &c, 5), [60, 64, 67, 64, 60]);
        assert_eq!(played(ArpShape::UpAndDown, &[], &c, 7), [60, 64, 67, 67, 64, 60, 60]);
        assert_eq!(played(ArpShape::Played, &[], &c, 3), [64, 60, 67]);
        assert_eq!(played(ArpShape::Up, &[(a::RANGE, 1.0)], &c, 7), [60, 64, 67, 72, 76, 79, 60]);
        assert_eq!(played(ArpShape::Up, &[(a::REPEATS, 1.0)], &c, 4), [60, 60, 64, 64]);
        assert_eq!(played(ArpShape::Chord, &[], &c, 6).len(), 6);
        assert_eq!(played(ArpShape::ThumbUp, &[], &c, 4), [60, 64, 60, 67]);
        for s in ArpShape::ALL {
            for n in 1..5 {
                let _ = played(*s, &[(a::RANGE, 2.0)], &[50, 53, 57, 60][..n], 20);
            }
        }
    }

    #[test]
    fn every_note_ends() {
        let v = spec::defaults()[spec::ARP..spec::ARP + a::LEN].to_vec();
        let mut arp = Arp::default();
        arp.note_on(60, 1.0, &v);
        let mut open = 0i32;
        let clock = Clock { beat: 0.0, playing: false, step: 0.001 };
        for i in 0..5000 {
            if i == 2500 {
                arp.note_off(60, &v);
            }
            arp.tick(&v, 60.0, &[], 4.0, &clock, &mut |e| open += if matches!(e, ArpEvent::On(..)) { 1 } else { -1 });
            assert!((0..=1).contains(&open));
        }
        assert_eq!(open, 0);
    }
}
