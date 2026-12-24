//! Built-in sampled sounds, computed when they are first needed. They stand
//! in for recordings a preset names but this computer doesn't have, and are
//! there to play on their own.

use crate::patch::Audio;
use crate::sample::{MultiSet, RegionData, Sample};
use crate::wave::Wavetable;
use padisah_fx_dsp::filter::{OnePole, Svf, SvfMode};
use std::sync::Arc;

const RATE: f32 = 44100.0;
const TAU: f32 = std::f32::consts::TAU;

/// Repeatable noise.
struct Dice(u32);

impl Dice {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// The sets over the keyboard, by name.
pub const SETS: &[&str] = &["Strings", "Pizzicato", "Piano", "Electric Piano", "Guitar", "Choir", "Brass", "Flute", "Mallets", "Organ"];
/// The noise recordings.
pub const NOISES: &[&str] = &["Air", "Breath", "Hum", "Vinyl", "Rain", "Analog White", "Analog Pink", "Room"];

fn has(path: &str, words: &[&str]) -> bool {
    let p = path.to_lowercase();
    words.iter().any(|w| p.contains(w))
}

/// The set closest to a missing one.
pub fn set_for(path: &str) -> &'static str {
    for (words, name) in [
        (&["pizz", "harp", "pluck", "koto"][..], "Pizzicato"),
        (&["electric piano", "e-piano", "epiano", "rhodes", "wurl", "tine"], "Electric Piano"),
        (&["piano", "keys", "grand", "upright", "clav"], "Piano"),
        (&["string", "violin", "viola", "cello", "ensemble", "orch"], "Strings"),
        (&["guitar", "bass", "banjo", "uke", "sitar"], "Guitar"),
        (&["choir", "vocal", "voice", "vox", "aah", "ooh"], "Choir"),
        (&["brass", "horn", "trumpet", "trombone", "tuba", "sax"], "Brass"),
        (&["flute", "wood", "clarinet", "oboe", "wind", "whistle", "ocarina"], "Flute"),
        (&["bell", "mallet", "marimba", "vibr", "xylo", "glock", "kalimba", "celest", "chime"], "Mallets"),
        (&["organ"], "Organ"),
    ] {
        if has(path, words) {
            return name;
        }
    }
    "Strings"
}

pub fn sample_for(path: &str) -> &'static str {
    match set_for(path) {
        "Strings" if !has(path, &["string", "violin", "cello", "ensemble", "orch"]) => "Choir",
        n => n,
    }
}

pub fn noise_for(path: &str) -> &'static str {
    for (words, name) in [
        (&["hum", "buzz"][..], "Hum"),
        (&["breath"], "Breath"),
        (&["vinyl", "crackle", "dust", "geiger"], "Vinyl"),
        (&["rain", "water", "ocean", "sea"], "Rain"),
        (&["pink"], "Analog Pink"),
        (&["white", "j106", "analog/"], "Analog White"),
        (&["atmos", "room", "amb"], "Room"),
    ] {
        if has(path, words) {
            return name;
        }
    }
    "Air"
}

fn hz(note: f32) -> f32 {
    440.0 * 2f32.powf((note - 69.0) / 12.0)
}

/// Folds the end of a sound over its start so it loops without a seam.
fn seamless(x: &mut Vec<f32>, start: usize, fade: usize) -> (usize, usize) {
    let end = x.len();
    for i in 0..fade {
        let t = i as f32 / fade as f32;
        // equal power: the two sides are unrelated by now
        let (a, b) = ((t * TAU / 4.0).cos(), (t * TAU / 4.0).sin());
        x[end - fade + i] = x[end - fade + i] * a + x[start - fade + i] * b;
    }
    (start, end)
}

/// A note of `seconds`, both channels, played by `voices` detuned readers
/// of a wavetable frame with slow drift and vibrato.
fn ensemble(table: &Wavetable, note: f32, voices: usize, spread: f32, vibrato: f32, seconds: f32, seed: u32) -> [Vec<f32>; 2] {
    let n = (seconds * RATE) as usize;
    let mut out = [vec![0.0; n], vec![0.0; n]];
    let mut dice = Dice(seed | 1);
    let frames = table.frames as f32;
    for v in 0..voices {
        let detune = if voices > 1 { (v as f32 / (voices - 1) as f32 * 2.0 - 1.0) * spread + dice.next() * spread * 0.3 } else { 0.0 };
        let base = hz(note + detune / 100.0) / RATE;
        let (rate, at) = (4.6 + dice.next() * 0.7, dice.next() * 3.0);
        let mut phase = dice.next() * 0.5 + 0.5;
        let pan = if voices > 1 { v as f32 / (voices - 1) as f32 } else { 0.5 };
        let (gl, gr) = ((pan * TAU / 4.0).cos(), (pan * TAU / 4.0).sin());
        let level = Wavetable::level_for(base, 0.45);
        let start = (v * 97) % 400;
        let mut drift = 0.0f32;
        let mut aim = 0.0f32;
        for i in start..n {
            if i % 2048 == 0 {
                aim = dice.next();
            }
            drift += (aim - drift) * 0.0002;
            let t = i as f32 / RATE;
            let sway = (vibrato * (TAU * rate * t + at).sin() * (t * 2.0).min(1.0) + drift * 5.0) / 1200.0;
            phase += base * (1.0 + sway * std::f32::consts::LN_2);
            phase -= phase.floor();
            let f = ((drift * 0.5 + 0.5) * (frames - 1.0)) as usize;
            let s = table.cycle(level, f).read(phase);
            out[0][i] += s * gl;
            out[1][i] += s * gr;
        }
    }
    let g = 0.5 / (voices as f32).sqrt();
    out.iter_mut().flatten().for_each(|x| *x *= g);
    out
}

/// Runs a chain of resonances and shelves over a channel.
fn body(x: &mut [f32], bands: &[(SvfMode, f32, f32, f32)]) {
    for (mode, f, q, db) in bands {
        let mut s = Svf::new(*mode, *f, *q, *db, RATE);
        x.iter_mut().for_each(|v| *v = s.process(*v));
    }
}

fn swell(x: &mut [f32], attack: f32) {
    let n = (attack * RATE) as usize;
    for (i, v) in x.iter_mut().take(n).enumerate() {
        let t = i as f32 / n as f32;
        *v *= t * t * (3.0 - 2.0 * t);
    }
}

/// Decaying partials: `(ratio, level, seconds to fall 60 dB)`.
fn struck(note: f32, partials: &[(f32, f32, f32)], seconds: f32, seed: u32) -> Vec<f32> {
    let n = (seconds * RATE) as usize;
    let mut out = vec![0.0; n];
    let mut dice = Dice(seed | 1);
    for (ratio, level, t60) in partials {
        let f = hz(note) * ratio;
        if f > RATE * 0.45 {
            continue;
        }
        // a spinning and shrinking pair is a decaying sine
        let r = (-6.9 / (t60 * RATE)).exp();
        let (s, c) = (TAU * f / RATE).sin_cos();
        let p = dice.next() * 0.6;
        let (mut x, mut y) = (p.cos() * level, p.sin() * level);
        for v in out.iter_mut() {
            *v += y;
            (x, y) = ((x * c - y * s) * r, (x * s + y * c) * r);
        }
    }
    out
}

/// A plucked string: a delay that loses its highs.
fn plucked(note: f32, bright: f32, t60: f32, seconds: f32, seed: u32) -> Vec<f32> {
    let n = (seconds * RATE) as usize;
    let period = RATE / hz(note);
    let smooth = 0.5 - 0.42 * bright;
    // the loop is the line, the smoothing's own delay and an all-pass that
    // makes up the rest
    let len = ((period - smooth - 0.2).floor() as usize).max(4);
    let rest = period - smooth - len as f32;
    let mut dice = Dice(seed | 1);
    let mut line: Vec<f32> = (0..len + 2).map(|_| dice.next()).collect();
    let mut lp = OnePole::new(600.0 + bright * 9000.0, RATE);
    line.iter_mut().for_each(|v| *v = lp.lowpass(*v));
    // plucked near the bridge
    let at = (len as f32 * 0.13) as usize;
    let src = line.clone();
    for i in 0..line.len() {
        line[i] = src[i] - 0.8 * src[(i + line.len() - at) % line.len()];
    }
    let loss = 10f32.powf(-3.0 * period / RATE / t60);
    let (mut last, mut ap_x, mut ap_y) = (0.0, 0.0, 0.0);
    let k = (1.0 - rest) / (1.0 + rest);
    let mut p = 0;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let x = line[p % len];
        let low = x * (1.0 - smooth) + last * smooth;
        last = x;
        let y = k * low + ap_x - k * ap_y;
        ap_x = low;
        ap_y = y;
        line[p % len] = y * loss;
        p += 1;
        out.push(x);
    }
    out
}

fn normalize(x: &mut [&mut Vec<f32>], peak: f32) {
    let p = x.iter().flat_map(|c| c.iter()).fold(1e-6f32, |m, v| m.max(v.abs()));
    x.iter_mut().for_each(|c| c.iter_mut().for_each(|v| *v *= peak / p));
}

struct Take {
    channels: Vec<Vec<f32>>,
    looped: Option<(usize, usize)>,
}

impl Take {
    fn mono(x: Vec<f32>) -> Self {
        Self { channels: vec![x], looped: None }
    }

    /// Loops the last part of a steady sound.
    fn sustained(mut c: [Vec<f32>; 2], attack: f32) -> Self {
        let mut at = (0, 0);
        for x in c.iter_mut() {
            let n = x.len();
            at = seamless(x, n / 3, n / 4);
            swell(x, attack);
        }
        let [mut l, mut r] = c;
        normalize(&mut [&mut l, &mut r], 0.6);
        Self { channels: vec![l, r], looped: Some(at) }
    }

    fn faded(mut x: Vec<f32>, peak: f32) -> Self {
        let n = x.len();
        let f = 2000.min(n);
        for i in 0..f {
            x[n - 1 - i] *= i as f32 / f as f32;
        }
        normalize(&mut [&mut x], peak);
        Self::mono(x)
    }
}

fn play(name: &str, note: f32) -> Take {
    let table = |n: &str| crate::wave::own(n).unwrap();
    let seed = note as u32 * 7919 + name.len() as u32;
    match name {
        "Pizzicato" => {
            let mut x = plucked(note, 0.55, 0.9 - note * 0.004, 1.6, seed);
            body(&mut x, &[(SvfMode::Bell, 290.0, 1.4, 5.0), (SvfMode::Bell, 1100.0, 1.0, 3.0), (SvfMode::HighShelf, 4500.0, 0.7, -9.0)]);
            Take::faded(x, 0.8)
        }
        "Guitar" => {
            let mut x = plucked(note, 0.8, 5.0 - note * 0.03, 4.0, seed);
            body(&mut x, &[(SvfMode::Bell, 110.0, 1.2, 4.0), (SvfMode::Bell, 220.0, 1.6, 3.0), (SvfMode::HighShelf, 6000.0, 0.7, -4.0)]);
            Take::faded(x, 0.8)
        }
        "Piano" => {
            let b = 0.00018 * 2f32.powf((note - 48.0) / 14.0);
            let t = 14.0 * 2f32.powf(-(note - 40.0) / 16.0);
            let hit = 0.5 - (note - 60.0) * 0.004;
            let p: Vec<_> = (1..40)
                .flat_map(|k| {
                    let k = k as f32;
                    let r = k * (1.0 + b * k * k).sqrt();
                    let a = (-(k - 1.0) * hit * 0.42).exp() * (1.0 - 0.85 * (TAU * k / 16.0).cos().max(0.0).powi(6)) / k.powf(0.3);
                    // three strings a touch apart: a quick start, a long tail
                    [(r, a, t / (1.0 + 0.32 * k) * 0.35), (r * 1.0005, a * 0.45, t / (1.0 + 0.2 * k)), (r * 0.9996, a * 0.3, t / (1.0 + 0.2 * k))]
                })
                .collect();
            let secs = (t * 0.9).clamp(1.5, 7.0);
            let mut x = struck(note, &p, secs, seed);
            let mut dice = Dice(seed | 1);
            let mut knock = OnePole::new(900.0, RATE);
            for (i, v) in x.iter_mut().take(2500).enumerate() {
                *v += knock.lowpass(dice.next()) * (-(i as f32) / 350.0).exp() * 0.5;
            }
            swell(&mut x, 0.0015);
            Take::faded(x, 0.85)
        }
        "Electric Piano" => {
            let t = 7.0 * 2f32.powf(-(note - 48.0) / 20.0);
            let mut x = struck(note, &[(1.0, 1.0, t), (2.0, 0.22, t * 0.5), (3.0, 0.08, t * 0.35), (7.04, 0.1, 0.35), (14.1, 0.05, 0.16)], t.clamp(1.5, 6.0), seed);
            x.iter_mut().for_each(|v| *v = (*v * 1.4 + 0.18).tanh() - 0.178);
            swell(&mut x, 0.002);
            Take::faded(x, 0.8)
        }
        "Mallets" => {
            let t = 2.6 * 2f32.powf(-(note - 60.0) / 18.0);
            let x = struck(note, &[(1.0, 1.0, t), (3.93, 0.35, t * 0.35), (9.2, 0.16, t * 0.12), (16.0, 0.05, t * 0.06)], t.clamp(0.8, 4.0), seed);
            Take::faded(x, 0.8)
        }
        "Organ" => {
            let t = table("Organ");
            Take::sustained(ensemble(&t, note, 2, 1.5, 0.0, 2.0, seed), 0.004)
        }
        "Choir" => {
            let t = table("Vowels");
            // the vowel table is drawn for a low voice: read it where the
            // formants land right for this note
            let mut x = ensemble(&t, note, 7, 16.0, 22.0, 3.2, seed);
            for c in &mut x {
                body(c, &[(SvfMode::Bell, 650.0, 1.1, 7.0), (SvfMode::Bell, 1080.0, 1.6, 6.0), (SvfMode::HighShelf, 2600.0, 0.7, -14.0)]);
            }
            Take::sustained(x, 0.14)
        }
        "Brass" => {
            let t = table("Soft Saw");
            let mut x = ensemble(&t, note, 4, 6.0, 7.0, 2.6, seed);
            for c in &mut x {
                body(c, &[(SvfMode::Bell, 600.0, 0.9, 5.0), (SvfMode::Lowpass, 3200.0, 0.8, 0.0)]);
            }
            Take::sustained(x, 0.06)
        }
        "Flute" => {
            let t = table("Hollow");
            let mut x = ensemble(&t, note, 1, 0.0, 14.0, 2.6, seed);
            let mut dice = Dice(seed | 1);
            let mut air = Svf::new(SvfMode::BandpassNorm, (hz(note) * 2.0).min(9000.0), 1.0, 0.0, RATE);
            for i in 0..x[0].len() {
                let a = air.process(dice.next()) * 0.09;
                x[0][i] = x[0][i] * 0.6 + a;
                x[1][i] = x[0][i];
            }
            for c in &mut x {
                body(c, &[(SvfMode::Lowpass, (hz(note) * 4.0).clamp(1500.0, 12000.0), 0.7, 0.0)]);
            }
            Take::sustained(x, 0.05)
        }
        _ => {
            let t = table("Soft Saw");
            let mut x = ensemble(&t, note, 9, 13.0, 9.0, 4.0, seed);
            for c in &mut x {
                body(c, &[(SvfMode::Highpass, 60.0, 0.7, 0.0), (SvfMode::Bell, 290.0, 1.2, 3.0), (SvfMode::Bell, 2300.0, 0.9, 2.5), (SvfMode::HighShelf, 5200.0, 0.6, -8.0)]);
            }
            Take::sustained(x, 0.12)
        }
    }
}

/// A built-in set over the whole keyboard.
pub fn set(name: &str) -> Option<MultiSet> {
    let name = *SETS.iter().find(|n| n.eq_ignore_ascii_case(name))?;
    let roots: Vec<f32> = (0..11).map(|i| 24.0 + 8.0 * i as f32).collect();
    let mut regions = Vec::new();
    std::thread::scope(|s| {
        let jobs: Vec<_> = roots.chunks(3).map(|c| s.spawn(move || c.iter().map(|r| (*r, play(name, *r))).collect::<Vec<_>>())).collect();
        for j in jobs {
            for (root, take) in j.join().unwrap() {
                let a = Audio { rate: RATE, channels: take.channels, looped: take.looped, root: Some(root) };
                let keys = (if root <= 24.0 { 0.0 } else { root - 4.0 }, if root >= 104.0 { 127.0 } else { root + 3.0 });
                let release = if take.looped.is_some() { 0.25 } else { 0.12 };
                let d = RegionData { keys, velocity: 0.6, env: [0.0, 0.0, 0.0, 1.0, release], ..RegionData::default() };
                regions.push(d.with(Arc::new(Sample::new(name, &a))));
            }
        }
    });
    Some(MultiSet { name: name.into(), regions })
}

/// One note of a set, for the sample and granular oscillators.
pub fn sample(name: &str) -> Option<Sample> {
    if NOISES.iter().any(|n| n.eq_ignore_ascii_case(name)) {
        return noise(name);
    }
    let name = *SETS.iter().find(|n| n.eq_ignore_ascii_case(name))?;
    let t = play(name, 60.0);
    Some(Sample::new(name, &Audio { rate: RATE, channels: t.channels, looped: t.looped, root: Some(60.0) }))
}

/// A looping stereo noise.
pub fn noise(name: &str) -> Option<Sample> {
    let name = *NOISES.iter().find(|n| n.eq_ignore_ascii_case(name))?;
    let n = (RATE * 3.0) as usize;
    let mut out = Vec::new();
    for c in 0..2u32 {
        let mut dice = Dice(977 + c * 31 + name.len() as u32 * 7);
        let mut x: Vec<f32> = (0..n).map(|_| dice.next()).collect();
        match name {
            "Analog White" => body(&mut x, &[(SvfMode::HighShelf, 9000.0, 0.7, -3.0)]),
            "Analog Pink" => {
                let mut p = [0.0f32; 3];
                for v in x.iter_mut() {
                    p[0] = 0.99765 * p[0] + *v * 0.0990460;
                    p[1] = 0.96300 * p[1] + *v * 0.2965164;
                    p[2] = 0.57000 * p[2] + *v * 1.0526913;
                    *v = p[0] + p[1] + p[2] + *v * 0.1848;
                }
            }
            "Hum" => {
                let mut buzz = vec![0.0f32; n];
                for k in 1..40 {
                    // harmonics of the mains, loops cleanly over 3 s
                    let a = 1.0 / (k as f32).powf(0.9) * if k % 2 == 0 { 1.0 } else { 0.6 };
                    let p = dice.next() * 3.0;
                    for (i, b) in buzz.iter_mut().enumerate() {
                        *b += a * (TAU * 60.0 * k as f32 * i as f32 / RATE + p).sin();
                    }
                }
                body(&mut x, &[(SvfMode::Lowpass, 3000.0, 0.6, 0.0)]);
                x.iter_mut().zip(&buzz).for_each(|(a, b)| *a = *a * 0.5 + b * 0.35);
            }
            "Vinyl" => {
                body(&mut x, &[(SvfMode::Lowpass, 400.0, 0.7, 0.0)]);
                let mut at = 0.0;
                while (at as usize) < n - 60 {
                    let i = at as usize;
                    let a = dice.next().powi(3) * 1.5;
                    for k in 0..40 {
                        x[i + k] += a * (-(k as f32) / 6.0).exp() * dice.next();
                    }
                    at += 200.0 + (dice.next() + 1.0) * 2400.0;
                }
            }
            "Rain" => body(&mut x, &[(SvfMode::Highpass, 900.0, 0.7, 0.0), (SvfMode::Bell, 5200.0, 0.8, 5.0), (SvfMode::HighShelf, 10000.0, 0.7, -6.0)]),
            "Breath" => {
                body(&mut x, &[(SvfMode::Highpass, 300.0, 0.7, 0.0), (SvfMode::Bell, 1500.0, 1.2, 9.0), (SvfMode::Bell, 3600.0, 1.5, 6.0), (SvfMode::HighShelf, 7000.0, 0.7, -8.0)]);
                for (i, v) in x.iter_mut().enumerate() {
                    *v *= 0.6 + 0.4 * (TAU * i as f32 / n as f32).sin();
                }
            }
            "Room" => body(&mut x, &[(SvfMode::Lowpass, 700.0, 0.6, 0.0), (SvfMode::LowShelf, 140.0, 0.7, 8.0)]),
            _ => body(&mut x, &[(SvfMode::Highpass, 1200.0, 0.6, 0.0), (SvfMode::Bell, 7000.0, 0.7, 4.0)]),
        }
        out.push(x);
    }
    let mut at = (0, n);
    if name != "Hum" {
        for x in out.iter_mut() {
            at = seamless(x, 12000, 8000);
        }
    }
    let (a, b) = out.split_at_mut(1);
    normalize(&mut [&mut a[0], &mut b[0]], 0.9);
    Some(Sample::new(name, &Audio { rate: RATE, channels: out, looped: Some(at), root: Some(60.0) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_sounds() {
        for s in SETS {
            let set = set(s).unwrap();
            assert_eq!(set.regions.len(), 11);
            for r in &set.regions {
                let x = r.sample.plain();
                let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
                assert!(peak > 0.3 && peak < 1.0, "{s} {}: {peak}", r.root);
            }
            assert!(sample(s).is_some());
        }
        for n in NOISES {
            assert!(noise(n).unwrap().frames() > 1000);
        }
        for w in ["Factory/Strings/Violins Pizz LE.sfz", "x/Dreamy Piano.sfz", "?"] {
            assert!(SETS.contains(&set_for(w)));
        }
    }

    /// The pitch of the plucked and struck sounds, by autocorrelation.
    #[test]
    fn notes_are_in_tune() {
        for s in ["Pizzicato", "Guitar", "Piano", "Electric Piano", "Strings"] {
            for note in [40.0f32, 64.0, 80.0] {
                let t = play(s, note);
                let x = &t.channels[0][8000..8000 + 16384.min(t.channels[0].len() - 8000)];
                let want = RATE / hz(note);
                let score = |lag: f32| {
                    let (i, f) = (lag as usize, lag.fract());
                    (0..x.len() - i - 2).map(|k| x[k] * (x[k + i] * (1.0 - f) + x[k + i + 1] * f)).sum::<f32>()
                };
                let best = (-40..=40).map(|c| c as f32 * 2.0).max_by(|a, b| score(want * 2f32.powf(*a / 1200.0)).total_cmp(&score(want * 2f32.powf(*b / 1200.0)))).unwrap();
                assert!(best.abs() <= 22.0, "{s} {note}: {best} cents off");
            }
        }
    }
}
