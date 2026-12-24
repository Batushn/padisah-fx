//! Wavetables: frames of one cycle each, kept in a stack of band-limited
//! copies so no note plays harmonics it has no room for.

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// Samples per frame, as Serum uses.
pub const FRAME: usize = 2048;
pub const MAX_FRAMES: usize = 256;
/// Copies with fewer and fewer harmonics, two an octave: 1024, 724, 512
/// down to 1.
pub const LEVELS: usize = 21;
/// The highest harmonic worth playing. Two copies an octave always leave
/// some up to 21 kHz; more would only fold back when something bends them.
pub const TOP_HZ: f32 = 30_000.0;

pub(crate) fn fft(n: usize, inverse: bool) -> Arc<dyn Fft<f32>> {
    type Plans = HashMap<(usize, bool), Arc<dyn Fft<f32>>>;
    static PLANS: OnceLock<Mutex<Plans>> = OnceLock::new();
    let mut plans = PLANS.get_or_init(Default::default).lock().unwrap();
    plans
        .entry((n, inverse))
        .or_insert_with(|| {
            let mut p = FftPlanner::new();
            if inverse {
                p.plan_fft_inverse(n)
            } else {
                p.plan_fft_forward(n)
            }
        })
        .clone()
}

/// Harmonics of a level.
pub const fn harmonics(level: usize) -> usize {
    [FRAME / 2, 724][level % 2] >> (level / 2)
}

/// Points per cycle of a level: enough for the interpolation to be clean,
/// fewer where the harmonics are few.
const fn size(level: usize) -> usize {
    let (n, most) = ((harmonics(level) * 16).next_power_of_two(), 2 * FRAME);
    if n > most {
        most
    } else if n < 64 {
        64
    } else {
        n
    }
}

/// One level: every frame back to back, each with one point before it and
/// two after, so the reader never has to wrap.
struct Level {
    size: usize,
    data: Vec<f32>,
}

pub struct Wavetable {
    pub name: String,
    pub frames: usize,
    levels: Vec<Level>,
}

/// A frame of a level, ready to read.
#[derive(Clone, Copy)]
pub struct Cycle<'a> {
    data: &'a [f32],
    size: f32,
}

impl Cycle<'_> {
    /// The value at `phase` (0..1), 4-point Hermite.
    #[inline(always)]
    pub fn read(&self, phase: f32) -> f32 {
        let x = phase * self.size;
        let i = x as usize;
        let t = x - i as f32;
        // `phase` can round up to 1; the guard points cover that
        let i = i.min(self.data.len() - 4);
        let d = &self.data[i..i + 4];
        let (a, b, c, e) = (d[0], d[1], d[2], d[3]);
        let c1 = 0.5 * (c - a);
        let c2 = a - 2.5 * b + 2.0 * c - 0.5 * e;
        let c3 = 0.5 * (e - a) + 1.5 * (b - c);
        ((c3 * t + c2) * t + c1) * t + b
    }
}

impl Wavetable {
    /// From frames of [`FRAME`] samples.
    pub fn new(name: impl Into<String>, samples: &[f32]) -> Self {
        let frames = (samples.len() / FRAME).clamp(1, MAX_FRAMES);
        let forward = fft(FRAME, false);
        let mut spectra = Vec::with_capacity(frames);
        for f in 0..frames {
            let mut buf: Vec<Complex32> = (0..FRAME).map(|i| Complex32::new(samples.get(f * FRAME + i).copied().filter(|x| x.is_finite()).unwrap_or(0.0), 0.0)).collect();
            forward.process(&mut buf);
            buf.truncate(FRAME / 2);
            // a constant offset would thump with every note
            buf[0] = Complex32::default();
            buf.iter_mut().for_each(|c| *c /= FRAME as f32 / 2.0);
            spectra.push(buf);
        }
        Self::from_spectra(name, &spectra)
    }

    /// From the complex amplitudes of harmonics 0.. of each frame.
    pub fn from_spectra(name: impl Into<String>, spectra: &[Vec<Complex32>]) -> Self {
        let frames = spectra.len().clamp(1, MAX_FRAMES);
        let levels = (0..LEVELS)
            .map(|l| {
                let (n, h) = (size(l), harmonics(l));
                let inverse = fft(n, true);
                let mut data = Vec::with_capacity(frames * (n + 3));
                let mut buf = vec![Complex32::default(); n];
                for s in &spectra[..frames.min(spectra.len())] {
                    buf.fill(Complex32::default());
                    for k in 1..(h + 1).min(s.len()).min(n / 2).min(FRAME / 2) {
                        buf[k] = s[k] * 0.5;
                        buf[n - k] = s[k].conj() * 0.5;
                    }
                    inverse.process(&mut buf);
                    data.push(buf[n - 1].re);
                    data.extend(buf.iter().map(|c| c.re));
                    data.push(buf[0].re);
                    data.push(buf[1].re);
                }
                Level { size: n, data }
            })
            .collect();
        Self { name: name.into(), frames, levels }
    }

    #[inline]
    pub fn cycle(&self, level: usize, frame: usize) -> Cycle<'_> {
        let l = &self.levels[level.min(LEVELS - 1)];
        let w = l.size + 3;
        let f = frame.min(self.frames - 1);
        Cycle { data: &l.data[f * w..(f + 1) * w], size: l.size as f32 }
    }

    /// The level whose top harmonic at `step` cycles per sample stays under
    /// `top` of the sample rate.
    #[inline]
    pub fn level_for(step: f32, top: f32) -> usize {
        let room = top / step.abs().max(1e-9);
        if room >= harmonics(0) as f32 {
            return 0;
        }
        // the last levels are rounded down, which only helps
        ((harmonics(0) as f32 / room).log2() * 2.0).ceil().min((LEVELS - 1) as f32) as usize
    }

    /// The two levels to read between for a wave `pace` times too fast for
    /// its first harmonic, and how much of the second. Both stay under the
    /// limit `pace` was measured against.
    #[inline]
    pub fn between_levels(pace: f32) -> (usize, f32) {
        use std::f32::consts::SQRT_2;
        let bits = (pace.max(1e-9) * harmonics(0) as f32).to_bits();
        // the bits after the exponent run from 1 to 2 over an octave
        let m = f32::from_bits((bits & 0x7f_ffff) | 0x3f80_0000);
        let l = ((bits >> 23) as i32 - 127) * 2 + 1;
        let (l, t) = if m < SQRT_2 { (l, (m - 1.0) / (SQRT_2 - 1.0)) } else { (l + 1, (m - SQRT_2) / (2.0 - SQRT_2)) };
        if l < 0 {
            (0, 0.0)
        } else if l as usize >= LEVELS - 1 {
            (LEVELS - 2, 1.0)
        } else {
            (l as usize, t)
        }
    }

    /// A frame as points for drawing.
    pub fn outline(&self, frame: usize, points: usize) -> Vec<f32> {
        let c = self.cycle(4, frame);
        (0..points).map(|i| c.read(i as f32 / points as f32)).collect()
    }
}

// ----------------------------------------------------------------- recipes

/// A frame as harmonic amplitudes (sine phase), written by a recipe.
struct Spec(Vec<Complex32>);

impl Spec {
    fn new() -> Self {
        Spec(vec![Complex32::default(); FRAME / 2])
    }

    /// Adds `amp * sin(2 pi k x + phase)`.
    fn add(&mut self, k: usize, amp: f32, phase: f32) {
        if k > 0 && k < FRAME / 2 {
            // sin(t + p) = Re(-i e^{ip} e^{it})
            self.0[k] += Complex32::from_polar(amp, phase - std::f32::consts::FRAC_PI_2);
        }
    }

    fn sines(f: impl Fn(usize) -> f32) -> Self {
        let mut s = Self::new();
        for k in 1..FRAME / 2 {
            let a = f(k);
            if a != 0.0 {
                s.add(k, a, 0.0);
            }
        }
        s
    }

    fn mix(&self, o: &Spec, t: f32) -> Spec {
        Spec(self.0.iter().zip(&o.0).map(|(a, b)| a * (1.0 - t) + b * t).collect())
    }

    fn shape(mut self, f: impl Fn(usize) -> f32) -> Spec {
        for (k, c) in self.0.iter_mut().enumerate() {
            *c *= f(k);
        }
        self
    }

    fn wave(&self) -> Vec<f32> {
        let mut b = vec![Complex32::default(); FRAME];
        for k in 1..FRAME / 2 {
            b[k] = self.0[k] * 0.5;
            b[FRAME - k] = self.0[k].conj() * 0.5;
        }
        fft(FRAME, true).process(&mut b);
        b.iter().map(|c| c.re).collect()
    }

    fn of(wave: &[f32]) -> Spec {
        let mut b: Vec<Complex32> = wave.iter().map(|x| Complex32::new(*x, 0.0)).collect();
        fft(FRAME, false).process(&mut b);
        b.truncate(FRAME / 2);
        b[0] = Complex32::default();
        b.iter_mut().for_each(|c| *c /= FRAME as f32 / 2.0);
        Spec(b)
    }

    /// Draws the frame sample by sample.
    fn drawn(f: impl Fn(f32) -> f32) -> Spec {
        Self::of(&(0..FRAME).map(|i| f(i as f32 / FRAME as f32)).collect::<Vec<_>>())
    }

    /// Turns the harmonics so that they don't all peak at the same moment.
    /// The same spectrum fills the cycle instead of making one spike in it,
    /// and is 4 to 7 dB louder for the same peak, behind a filter too. Every
    /// frame is turned alike, so the ones between two frames stay whole.
    fn spread(mut self) -> Spec {
        for (k, c) in self.0.iter_mut().enumerate() {
            *c *= Complex32::from_polar(1.0, (1.4 * (k * k) as f64 % std::f64::consts::TAU) as f32);
        }
        self
    }

    /// Peak to `level`.
    fn peak(self, level: f32) -> Spec {
        let p = self.wave().iter().fold(1e-9f32, |m, x| m.max(x.abs()));
        self.shape(|_| level / p)
    }
}

const PI: f32 = std::f32::consts::PI;
const TAU: f32 = std::f32::consts::TAU;

/// The shapes everything starts from, at a peak of about 1. The saw falls
/// like Serum's own (it starts at the top).
fn saw() -> Spec {
    Spec::sines(|k| 2.0 / PI / k as f32).shape(|k| gibbs(k))
}
fn sine() -> Spec {
    Spec::sines(|k| (k == 1) as u8 as f32)
}
fn triangle() -> Spec {
    Spec::sines(|k| if k % 2 == 1 { 8.0 / (PI * PI) / (k * k) as f32 * if k % 4 == 1 { 1.0 } else { -1.0 } } else { 0.0 })
}
fn square() -> Spec {
    Spec::sines(|k| if k % 2 == 1 { 4.0 / PI / k as f32 } else { 0.0 }).shape(|k| gibbs(k))
}
fn pulse(width: f32) -> Spec {
    let mut s = Spec::new();
    for k in 1..FRAME / 2 {
        // a saw minus the same saw later
        let a = 2.0 / PI / k as f32 * gibbs(k);
        s.add(k, a, 0.0);
        s.add(k, -a, -TAU * k as f32 * width);
    }
    s
}

/// A gentle roll-off at the very top keeps the corners from ringing.
fn gibbs(k: usize) -> f32 {
    let x = k as f32 / (FRAME / 2) as f32;
    if x < 0.5 {
        1.0
    } else {
        0.5 + 0.5 * (PI * (x - 0.5) * 2.0).cos()
    }
}

/// Repeatable "random" numbers, 0..1.
fn hash(a: u32, b: u32) -> f32 {
    let mut x = a.wrapping_mul(0x9e37_79b9) ^ b.wrapping_mul(0x85eb_ca6b);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2c1b_3c6d);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297a_2d39);
    x ^= x >> 15;
    x as f32 / u32::MAX as f32
}

/// Vowels: three formant frequencies and levels.
const VOWELS: [[(f32, f32); 3]; 6] = [
    [(730.0, 1.0), (1090.0, 0.5), (2440.0, 0.25)],
    [(530.0, 1.0), (1840.0, 0.4), (2480.0, 0.3)],
    [(270.0, 1.0), (2290.0, 0.35), (3010.0, 0.3)],
    [(570.0, 1.0), (840.0, 0.6), (2410.0, 0.12)],
    [(300.0, 1.0), (870.0, 0.35), (2240.0, 0.08)],
    [(490.0, 1.0), (1350.0, 0.4), (1690.0, 0.3)],
];

/// A voice at 110 Hz singing between the vowels in `order`.
fn vowels(t: f32, order: &[usize], width: f32) -> Spec {
    let p = t * (order.len() - 1) as f32;
    let i = (p as usize).min(order.len().saturating_sub(2));
    let f = p - i as f32;
    let (a, b) = (VOWELS[order[i]], VOWELS[order[(i + 1).min(order.len() - 1)]]);
    Spec::sines(|k| {
        let hz = k as f32 * 110.0;
        let mut g = 0.02;
        for j in 0..3 {
            let c = a[j].0 * (b[j].0 / a[j].0).powf(f);
            let l = a[j].1 + (b[j].1 - a[j].1) * f;
            let w = width * (80.0 + c * 0.08);
            g += l / (1.0 + ((hz - c) / w).powi(2));
        }
        // the throat behind the mouth keeps the low end full
        g / (k as f32).powf(0.45) + 0.75 / (k as f32).powf(1.1) / (1.0 + (k as f32 / 14.0).powi(2))
    })
}

/// The same mouth without the chest behind it: a weak fundamental and wide
/// formants.
fn mouth(t: f32, order: &[usize]) -> Spec {
    let p = t * (order.len() - 1) as f32;
    let i = (p as usize).min(order.len().saturating_sub(2));
    let f = p - i as f32;
    let (a, b) = (VOWELS[order[i]], VOWELS[order[i + 1]]);
    let mut s = Spec::new();
    for k in 1..FRAME / 2 {
        let x = k as f32;
        let mut g = 0.12;
        for j in 0..3 {
            let c = a[j].0 * (b[j].0 / a[j].0).powf(f);
            let l = a[j].1 + (b[j].1 - a[j].1) * f;
            g += l / (1.0 + ((x * 110.0 - c) / (1.8 * (80.0 + c * 0.08))).powi(2));
        }
        let low = [0.45, 0.8].get(k - 1).copied().unwrap_or(1.0);
        s.add(k, g * low / x.powf(0.45) / (1.0 + (x / 260.0).powi(2)), 0.0);
    }
    s.spread()
}

fn fm(ratio: f32, index: f32) -> Spec {
    Spec::drawn(|x| (TAU * x + index * (TAU * ratio * x).sin()).sin())
}

/// Two saws drifting apart: the phase of a detuned pair, frame by frame.
fn reese(t: f32, voices: usize) -> Spec {
    let mut s = Spec::new();
    for v in 0..voices {
        let at = if v == 0 { 0.0 } else { t * v as f32 + hash(v as u32, 7) };
        for k in 1..FRAME / 2 {
            s.add(k, 1.2 / PI / k as f32 * gibbs(k), TAU * at * k as f32);
        }
    }
    s
}

/// A resonant low-pass over a spectrum, its corner at harmonic `c`.
fn resonant(s: Spec, c: f32, q: f32) -> Spec {
    s.shape(|k| {
        let r = k as f32 / c;
        1.0 / ((1.0 - r * r).powi(2) + (r / q).powi(2)).sqrt()
    })
}

type Recipe = fn(f32) -> Spec;

/// Between a list of shapes.
fn morph(t: f32, list: &[fn() -> Spec]) -> Spec {
    let p = t * (list.len() - 1) as f32;
    let i = (p as usize).min(list.len() - 2);
    list[i]().mix(&list[i + 1](), p - i as f32)
}

fn fold(x: f32) -> f32 {
    (x * PI * 0.5).sin()
}

/// The built-in tables: name, frames, and how frame `t` (0..1) sounds.
const OWN: &[(&str, usize, Recipe)] = &[
    ("Default Shapes", 9, |t| match (t * 8.0).round() as usize {
        0 => saw(),
        1 => sine(),
        2 => triangle(),
        3 => triangle().mix(&square(), 0.5),
        4 => square(),
        n => pulse([0.4, 0.3, 0.2, 0.1][n - 5]),
    }),
    ("Basic Shapes", 64, |t| morph(t, &[sine, triangle, saw, square])),
    ("Pulse Width", 64, |t| pulse(0.5 - 0.47 * t)),
    ("Saw to Square", 64, |t| saw().mix(&square(), t)),
    ("Soft Saw", 32, |t| saw().shape(|k| (-(k as f32) * 0.02 * (1.0 - t)).exp())),
    ("Fading Saw", 128, |t| saw().shape(|k| 1.0 / (1.0 + (k as f32 / (512.0 * (1.0 - t).powi(3) + 1.0)).powi(4)))),
    ("Fading Square", 128, |t| square().shape(|k| 1.0 / (1.0 + (k as f32 / (512.0 * (1.0 - t).powi(3) + 1.0)).powi(4)))),
    ("Drive Sine", 64, |t| Spec::drawn(|x| ((TAU * x).sin() * (1.0 + 14.0 * t * t)).tanh())),
    ("Sub 808", 16, |t| {
        Spec::drawn(|x| {
            let s = (TAU * x).sin();
            (s * (1.0 + 2.2 * t) + 0.12 * t * (2.0 * TAU * x).sin()).tanh() / (1.0 + 2.2 * t).tanh()
        })
    }),
    ("Reese", 64, |t| reese(t, 2)),
    ("Wide Reese", 128, |t| reese(t, 4).shape(|_| 0.7)),
    ("Strings", 64, |t| reese(t * 0.7, 6).shape(|k| 0.5 / (1.0 + k as f32 / 40.0))),
    ("Acid", 64, |t| resonant(saw(), 2.0 + 60.0 * t * t, 4.0).peak(1.0)),
    ("Acid Square", 64, |t| resonant(square(), 2.0 + 60.0 * t * t, 4.0).peak(1.0)),
    ("Hollow", 32, |t| Spec::sines(|k| if k % 2 == 1 { 1.0 / (k as f32).powf(0.9 + 1.2 * (1.0 - t)) } else { 0.12 * t / k as f32 })),
    ("Organ", 16, |t| {
        let bars = [1.0, 0.9, 0.7, 0.8, 0.35, 0.45, 0.25, 0.5];
        let mut s = Spec::new();
        for (i, k) in [1usize, 2, 3, 4, 5, 6, 8, 16].iter().enumerate() {
            let on = ((t * 8.0 + 1.0) - i as f32).clamp(0.0, 1.0);
            s.add(*k, bars[i] * on, 0.0);
        }
        s.peak(1.0)
    }),
    ("Harmonics", 64, |t| {
        let p = 1.0 + t * 31.0;
        Spec::sines(|k| (1.0 - (k as f32 - p).abs()).max(0.0))
    }),
    ("Octaves", 16, |t| {
        let mut s = Spec::new();
        for i in 0..9 {
            let x = (i as f32 + t) / 9.0;
            s.add(1 << i, 0.5 * (PI * x).sin().powi(2), 0.0);
        }
        s
    }),
    ("Vowels", 128, |t| vowels(t, &[0, 1, 2, 3, 4], 1.0).peak(1.0)),
    ("Talk", 256, |t| vowels(t, &[4, 0, 2, 3, 1, 5, 0, 4, 2], 0.8).peak(1.0)),
    ("Mouth", 256, |t| mouth(t, &[4, 0, 2, 3, 1, 5, 0, 4, 2]).peak(1.0)),
    ("Hum", 128, |t| vowels(t, &[4, 3, 5, 4], 1.4).shape(|k| 1.0 / (1.0 + k as f32 / 12.0)).peak(1.0)),
    ("FM Two", 64, |t| fm(2.0, 7.0 * t)),
    ("FM Three", 64, |t| fm(3.0, 6.0 * t)),
    ("FM Seven", 64, |t| fm(7.0, 3.5 * t)),
    ("FM Growl", 128, |t| Spec::drawn(|x| (TAU * x + (1.0 + 5.0 * t) * (TAU * x + 3.0 * t * (3.0 * TAU * x).sin()).sin()).sin())),
    ("Tines", 32, |t| {
        let mut s = fm(1.0, 0.4 + 1.2 * t);
        s.add(14, 0.18 * t, 0.0);
        s.add(15, 0.1 * t, 0.0);
        s.peak(1.0)
    }),
    ("Bells", 64, |t| {
        let mut s = Spec::new();
        for (k, a) in [(1, 1.0), (3, 0.7), (4, 0.4), (7, 0.55), (11, 0.4), (16, 0.3), (23, 0.22), (31, 0.15)] {
            s.add(k, a * (-(k as f32) * 0.16 * (1.0 - t)).exp(), 0.0);
        }
        s.peak(1.0)
    }),
    ("Pluck", 128, |t| saw().shape(|k| (-(k as f32) * 0.35 * t * t).exp() * (1.0 - 0.6 * (PI * k as f32 * 0.21).cos().powi(8))).peak(1.0)),
    ("Growl", 128, |t| {
        let w = vowels(t, &[3, 0, 5, 1, 2], 0.7).peak(1.0).wave();
        Spec::of(&w.iter().map(|x| (x * 3.5).tanh()).collect::<Vec<_>>())
    }),
    ("Grit", 64, |t| Spec::drawn(|x| fold((TAU * x).sin() * (1.0 + 7.0 * t) + 0.35 * (3.0 * TAU * x).sin()))),
    ("Fold", 64, |t| Spec::drawn(|x| fold((TAU * x).sin() * (1.0 + 9.0 * t)))),
    ("Scream", 64, |t| {
        let c = 6.0 + 50.0 * t;
        let w = resonant(saw(), c, 9.0).peak(1.0).wave();
        Spec::of(&w.iter().map(|x| (x * 4.0).tanh()).collect::<Vec<_>>())
    }),
    ("Sync Sweep", 64, |t| {
        Spec::drawn(|x| {
            let p = (x * (1.0 + 7.0 * t)).fract();
            (1.0 - 2.0 * p) * (1.0 - x.powi(12))
        })
    }),
    ("Chip", 16, |t| {
        let w = 0.5 - 0.375 * t;
        Spec::drawn(|x| {
            let s = ((x * 32.0).floor() + 0.5) / 32.0;
            if s < w {
                1.0
            } else {
                -1.0
            }
        })
        .mix(&Spec::drawn(|x| ((1.0 - 4.0 * ((x + 0.25).fract() - 0.5).abs()) * 7.5).round() / 7.5), 0.35 * t)
    }),
    ("Crushed", 64, |t| {
        let steps = 64.0 * (1.0 - t).powi(2) + 3.0;
        Spec::drawn(|x| (TAU * (x * steps).floor() / steps).sin() * 0.8 + 0.2 * (1.0 - 2.0 * (x * 3.0).fract()))
    }),
    ("Buzz", 64, |t| Spec::sines(|k| if (k as f32) < 4.0 + 60.0 * t { 1.0 / (k as f32).powf(0.4) } else { 0.0 }).spread().peak(1.0)),
    ("Random Partials", 64, |t| {
        let f = t * 15.0;
        let i = f as u32;
        Spec::sines(|k| {
            let a = hash(k as u32, i).powi(4);
            let b = hash(k as u32, i + 1).powi(4);
            if k < 90 {
                (a + (b - a) * f.fract()) / (k as f32).powf(0.5)
            } else {
                0.0
            }
        })
        .spread()
        .peak(1.0)
    }),
    ("Static", 64, |t| {
        let mut s = Spec::new();
        for k in 1..700 {
            s.add(k, hash(k as u32, (t * 63.0) as u32) * 0.06, TAU * hash(k as u32, 900 + (t * 63.0) as u32));
        }
        s.peak(1.0)
    }),
    ("Chord", 4, |t| {
        let sets: [&[usize]; 4] = [&[4, 5, 6], &[10, 12, 15], &[8, 10, 12, 15], &[6, 8, 9]];
        let mut s = Spec::new();
        for r in sets[(t * 3.0).round() as usize] {
            for k in 1..24 {
                s.add(r * k, 0.4 / k as f32, 0.0);
            }
        }
        s.peak(1.0)
    }),
];

/// Names of the built-in tables.
pub fn own_names() -> impl Iterator<Item = &'static str> {
    OWN.iter().map(|o| o.0)
}

/// A built-in table.
pub fn own(name: &str) -> Option<Wavetable> {
    let (n, frames, f) = OWN.iter().find(|o| o.0.eq_ignore_ascii_case(name))?;
    let spectra: Vec<_> = (0..*frames).map(|i| f(i as f32 / (*frames - 1).max(1) as f32).0).collect();
    Some(Wavetable::from_spectra(*n, &spectra))
}

/// The built-in table closest to a table this computer doesn't have, going
/// by its name. The second value is false for the one table whose shapes
/// are simply known.
pub fn stand_in(path: &str) -> (&'static str, bool) {
    let p = path.to_ascii_lowercase();
    let file = p.rsplit('/').next().unwrap_or(&p);
    let table: &[(&[&str], &str)] = &[
        (&["default shapes"], "Default Shapes"),
        (&["basic shapes", "basic mini", "basic mg", "basic shape"], "Basic Shapes"),
        // starts as something close to a sine
        (&["analog four"], "Basic Shapes"),
        (&["saw to square", "sawroundedtosquare"], "Saw to Square"),
        (&["pwm", "pulse", "matrixy"], "Pulse Width"),
        (&["dying saw", "sawrounded", "warm saw", "saw drift", "oscar"], "Fading Saw"),
        (&["dying sq", "bsod_square", "square drift"], "Fading Square"),
        (&["dying sine", "triangle sub", "warm sub", "subbass", "subby"], "Sub 808"),
        (&["808", "sub"], "Sub 808"),
        (&["longreece", "reese", "reece"], "Wide Reese"),
        (&["polysaw", "phasey", "sawphase", "supersaw", "hoover"], "Reese"),
        (&["string", "solina", "ensemble"], "Strings"),
        (&["hum", "choir", "aah", "ooh"], "Hum"),
        (&["talking", "talk", "speak", "speek", "vowel", "voice", "vocal", "vox"], "Mouth"),
        (&["growl", "yoi", "yah", "wub", "fwap"], "Growl"),
        (&["scream", "squeal", "squeak", "razor", "wraith"], "Scream"),
        (&["acid", "303", "filthy"], "Acid"),
        (&["organ", "drawbar"], "Organ"),
        (&["shep", "octave"], "Octaves"),
        (&["harmonic series", "harmonic"], "Harmonics"),
        (&["piano", "tine", "rhodes", "wurl", "ep "], "Tines"),
        (&["bell", "xylo", "mallet", "glass", "chime"], "Bells"),
        (&["pluck", "guitar", "harp", "koto"], "Pluck"),
        (&["flute", "mello", "solo", "breath"], "Hollow"),
        (&["fm", "dx", "opl"], "FM Growl"),
        (&["mario", "chip", "8bit", "c64", "nes", "toy", "game"], "Chip"),
        (&["bit", "crush", "redux", "digi"], "Crushed"),
        (&["dist", "grit", "dirty", "harsh", "sludge", "splat", "kream"], "Grit"),
        (&["fold", "warp"], "Fold"),
        (&["sync"], "Sync Sweep"),
        (&["chord"], "Chord"),
        (&["noise", "static"], "Static"),
        (&["generative", "random"], "Random Partials"),
        (&["saw", "jno", "juno", "mini", "jupiter", "analog/", "bs2", "4088"], "Fading Saw"),
        (&["sq"], "Fading Square"),
        (&["sine"], "Drive Sine"),
    ];
    for (keys, name) in table {
        if keys.iter().any(|k| file.contains(k)) {
            return (name, *name != "Default Shapes");
        }
    }
    (if p.contains("analog") { "Fading Saw" } else { "FM Growl" }, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_are_what_they_are_called() {
        let t = own("Default Shapes").unwrap();
        assert_eq!(t.frames, 9);
        let at = |f: usize, p: f32| t.cycle(0, f).read(p);
        assert!(at(0, 0.05) > 0.8 && at(0, 0.95) < -0.8, "a falling saw");
        assert!((at(1, 0.25) - 1.0).abs() < 1e-3, "a sine");
        assert!((at(2, 0.25) - 1.0).abs() < 0.02 && at(2, 0.0).abs() < 0.01, "a triangle");
        assert!((at(4, 0.25) - 1.0).abs() < 0.05 && (at(4, 0.75) + 1.0).abs() < 0.05, "a square");
    }

    #[test]
    fn levels_drop_harmonics_and_nothing_else() {
        let t = own("Default Shapes").unwrap();
        for l in 0..LEVELS - 1 {
            // the fundamental of every level of the saw is the same
            let c = t.cycle(l, 0);
            let n = 4096;
            let a: f32 = (0..n).map(|i| c.read(i as f32 / n as f32) * (TAU * i as f32 / n as f32).sin()).sum::<f32>() * 2.0 / n as f32;
            assert!((a - 2.0 / PI).abs() < 2e-3, "level {l}: {a}");
        }
        assert_eq!(Wavetable::level_for(1.0 / 2048.0, 0.75), 0);
        for hz in [30.0f32, 110.0, 440.0, 3000.0, 12000.0] {
            let step = hz / 96000.0;
            let l = Wavetable::level_for(step, 0.75);
            assert!(harmonics(l) as f32 * step <= 0.75 + 1e-6);
            assert!(l == 0 || harmonics(l - 1) as f32 * 1.01 * step > 0.75, "{hz} Hz keeps what fits");
        }
    }

    #[test]
    fn every_table_is_sane() {
        let names: Vec<_> = own_names().collect();
        std::thread::scope(|s| {
            for chunk in names.chunks(names.len().div_ceil(6)) {
                s.spawn(move || {
                    for n in chunk {
                        let t = own(n).unwrap();
                        for f in 0..t.frames {
                            let w = t.outline(f, 512);
                            let peak = w.iter().fold(0f32, |m, x| m.max(x.abs()));
                            assert!(peak > 0.1 && peak < 2.6, "{n} frame {f}: peak {peak}");
                        }
                    }
                });
            }
        });
    }

    #[test]
    fn dense_tables_fill_their_cycle() {
        for (name, least) in [("Mouth", 0.38), ("Buzz", 0.35), ("Random Partials", 0.25)] {
            let t = own(name).unwrap();
            for f in 0..t.frames {
                let w = t.outline(f, FRAME);
                let rms = (w.iter().map(|x| x * x).sum::<f32>() / w.len() as f32).sqrt();
                assert!(rms > least, "{name} {f}: {rms}");
            }
        }
    }

    #[test]
    fn stand_ins_exist() {
        for p in ["S2 Tables/Digital/Talking Vox.wav", "Analog/PWM Juno.wav", "S2 Tables/Analog/AT Analog Four.wav", "Digital/Reese.wav", "zzz"] {
            let (n, _) = stand_in(p);
            assert!(own(n).is_some(), "{n}");
        }
        assert_eq!(stand_in("S2 Tables/Default Shapes.wav"), ("Default Shapes", false));
    }
}
