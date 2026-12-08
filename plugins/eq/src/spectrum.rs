//! The analyser behind the curve: the audio thread drops the output into
//! a ring of atomics ([`Tap`]), the editor reads the latest stretch, runs
//! an FFT and smooths it into a line ([`Analyser`]). Nothing locks; a
//! torn read only ever blurs one frame.

use nih_plug::prelude::AtomicF32;
use std::sync::atomic::{AtomicUsize, Ordering};

/// FFT length (about 12 Hz a bin at 48 kHz).
pub const SIZE: usize = 4096;
const MASK: usize = SIZE - 1;
/// Points across the screen, log spaced from `LO` to `HI` Hz.
pub const POINTS: usize = 180;
pub const LO: f32 = 20.0;
pub const HI: f32 = 20000.0;

pub struct Tap {
    buf: Box<[AtomicF32]>,
    pos: AtomicUsize,
    pub rate: AtomicF32,
}

impl Default for Tap {
    fn default() -> Self {
        Self {
            buf: (0..SIZE).map(|_| AtomicF32::new(0.0)).collect(),
            pos: AtomicUsize::new(0),
            rate: AtomicF32::new(48_000.0),
        }
    }
}

impl Tap {
    /// Write a block of mono samples, starting where the last one ended.
    pub fn write(&self, samples: impl Iterator<Item = f32>) {
        let mut p = self.pos.load(Ordering::Relaxed);
        for x in samples {
            self.buf[p & MASK].store(x, Ordering::Relaxed);
            p = p.wrapping_add(1);
        }
        self.pos.store(p, Ordering::Release);
    }

    fn read(&self, out: &mut [f32; SIZE]) {
        let end = self.pos.load(Ordering::Acquire);
        for (i, o) in out.iter_mut().enumerate() {
            *o = self.buf[end.wrapping_add(i) & MASK].load(Ordering::Relaxed);
        }
    }
}

/// Frequency of screen point `i`.
pub fn point_hz(i: usize) -> f32 {
    LO * (HI / LO).powf(i as f32 / (POINTS - 1) as f32)
}

pub struct Analyser {
    window: Vec<f32>,
    re: Box<[f32; SIZE]>,
    im: Box<[f32; SIZE]>,
    /// Smoothed level per screen point, dB (tilted +4.5 dB/oct about 1 kHz
    /// so a mix reads flat-ish, the way engineers expect).
    pub db: [f32; POINTS],
    last: usize,
}

impl Default for Analyser {
    fn default() -> Self {
        Self {
            window: (0..SIZE).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / SIZE as f32).cos()).collect(),
            re: Box::new([0.0; SIZE]),
            im: Box::new([0.0; SIZE]),
            db: [-120.0; POINTS],
            last: usize::MAX,
        }
    }
}

/// In-place iterative radix-2 FFT.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let a = -std::f32::consts::TAU / len as f32;
        let (wr, wi) = (a.cos(), a.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (i, j) = (start + k, start + k + len / 2);
                let tr = re[j] * cr - im[j] * ci;
                let ti = re[j] * ci + im[j] * cr;
                re[j] = re[i] - tr;
                im[j] = im[i] - ti;
                re[i] += tr;
                im[i] += ti;
                (cr, ci) = (cr * wr - ci * wi, cr * wi + ci * wr);
            }
        }
        len <<= 1;
    }
}

impl Analyser {
    pub fn update(&mut self, tap: &Tap, dt: f32) {
        let pos = tap.pos.load(Ordering::Relaxed);
        let fresh = pos != self.last;
        self.last = pos;
        if !fresh {
            // nothing playing: let it sink
            for d in &mut self.db {
                *d -= 40.0 * dt;
            }
            return;
        }
        tap.read(&mut self.re);
        for (x, w) in self.re.iter_mut().zip(&self.window) {
            *x *= w;
        }
        self.im.fill(0.0);
        fft(&mut self.re[..], &mut self.im[..]);
        let rate = tap.rate.load(Ordering::Relaxed).max(8_000.0);
        let bin_hz = rate / SIZE as f32;
        // a full-scale sine reads 0 dB (Hann: |X| = A·N/4)
        let norm = 4.0 / SIZE as f32;
        let power = |k: usize| {
            let k = k.clamp(1, SIZE / 2 - 1);
            (self.re[k] * self.re[k] + self.im[k] * self.im[k]).sqrt() * norm
        };
        let half_step = (HI / LO).powf(0.5 / (POINTS - 1) as f32);
        for i in 0..POINTS {
            let hz = point_hz(i);
            let (a, b) = (hz / half_step / bin_hz, hz * half_step / bin_hz);
            let level = if b - a < 1.0 {
                // between bins: interpolate
                let x = hz / bin_hz;
                let k = x.floor() as usize;
                let f = x - k as f32;
                power(k) * (1.0 - f) + power(k + 1) * f
            } else {
                (a.ceil() as usize..=b.floor() as usize).map(power).fold(0.0, f32::max)
            };
            let db = 20.0 * level.max(1e-7).log10() + 4.5 * (hz / 1000.0).log2();
            let d = &mut self.db[i];
            // quick up, slow down
            *d = if db > *d { *d + (db - *d) * (1.0 - (-dt / 0.03).exp()) } else { (*d - 30.0 * dt).max(db) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sine_lands_on_its_point_at_its_level() {
        let tap = Tap::default();
        let hz = 1000.0;
        tap.write((0..SIZE).map(|i| (std::f32::consts::TAU * hz * i as f32 / 48_000.0).sin() * 0.5));
        let mut a = Analyser::default();
        for _ in 0..200 {
            tap.write(std::iter::empty());
            a.last = usize::MAX;
            a.update(&tap, 0.016);
        }
        let (i, peak) = a.db.iter().enumerate().fold((0, f32::MIN), |m, (i, d)| if *d > m.1 { (i, *d) } else { m });
        assert!((point_hz(i) / hz).log2().abs() < 0.05, "peak at {} Hz", point_hz(i));
        assert!((peak + 6.0).abs() < 1.0, "level {peak}");
    }
}
