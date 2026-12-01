//! Linear-phase oversampling, 1x to 8x.
//!
//! A cascade of 2x halfband FIR stages. Halfband filters have every other
//! tap zero and a centre tap of exactly 1/2, so each stage costs one short
//! dot product per input sample. The first stage (next to the host rate) is
//! long and steep, keeping the passband flat to ~20 kHz with ~90 dB of
//! alias rejection; the inner stages only need to protect the audio band
//! and are short.
//!
//! The whole chain is linear-phase with a whole-sample latency at the host
//! rate (see [`Oversampler::latency`]), so a dry signal delayed by that much
//! lines up exactly with the processed one.

use crate::delay::Delay;

/// Tap counts of the stages, outermost first. Each is `4k + 3`.
const STAGE_TAPS: [usize; 3] = [95, 31, 19];
const KAISER_BETA: f64 = 9.0;
pub const MAX_FACTOR: usize = 8;

fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let q = x * x / 4.0;
    for k in 1..64 {
        term *= q / (k * k) as f64;
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

/// The nonzero taps `h[2j]` of a Kaiser-windowed halfband lowpass of `n`
/// taps (`n = 4k + 3`; the centre tap, 1/2, is not included).
fn halfband(n: usize, beta: f64) -> Vec<f32> {
    assert!(n % 4 == 3, "halfband length must be 4k + 3");
    let c = (n - 1) / 2;
    let mut h: Vec<f64> = (0..n)
        .step_by(2)
        .map(|i| {
            let m = i as f64 - c as f64;
            let sinc = (std::f64::consts::PI * m / 2.0).sin() / (std::f64::consts::PI * m);
            let r = 2.0 * i as f64 / (n - 1) as f64 - 1.0;
            sinc * bessel_i0(beta * (1.0 - r * r).max(0.0).sqrt()) / bessel_i0(beta)
        })
        .collect();
    // the side taps must sum to 1/2 for unity gain at DC
    let sum: f64 = h.iter().sum();
    for t in &mut h {
        *t *= 0.5 / sum;
    }
    h.into_iter().map(|t| t as f32).collect()
}

#[inline]
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut acc = [0.0f32; 4];
    let (ca, ra) = a.split_at(a.len() - a.len() % 4);
    let (cb, rb) = b.split_at(ca.len());
    for (x, y) in ca.as_chunks::<4>().0.iter().zip(cb.as_chunks::<4>().0) {
        for i in 0..4 {
            acc[i] += x[i] * y[i];
        }
    }
    let mut s = acc[0] + acc[1] + acc[2] + acc[3];
    for (x, y) in ra.iter().zip(rb) {
        s += x * y;
    }
    s
}

/// Newest-first history of the last `n` values, readable as one slice.
#[derive(Clone, Debug)]
struct History {
    buf: Vec<f32>,
    pos: usize,
    n: usize,
}

impl History {
    fn new(n: usize) -> Self {
        Self {
            buf: vec![0.0; 2 * n],
            pos: 0,
            n,
        }
    }

    #[inline]
    fn push(&mut self, x: f32) {
        self.pos = if self.pos == 0 { self.n - 1 } else { self.pos - 1 };
        self.buf[self.pos] = x;
        self.buf[self.pos + self.n] = x;
    }

    /// `[x[n], x[n-1], ...]`
    #[inline]
    fn slice(&self) -> &[f32] {
        &self.buf[self.pos..self.pos + self.n]
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
    }
}

/// One 2x stage of one channel.
#[derive(Clone, Debug)]
struct Stage {
    taps: Vec<f32>,
    /// `(n - 3) / 4`: the pure-delay branch reads `k` samples back.
    k: usize,
    up: History,
    down_even: History,
    down_odd: History,
}

impl Stage {
    fn new(n: usize) -> Self {
        let taps = halfband(n, KAISER_BETA);
        let b = taps.len();
        Self {
            taps,
            k: (n - 3) / 4,
            up: History::new(b),
            down_even: History::new(b),
            down_odd: History::new(b),
        }
    }

    /// Latency of this stage (up and down) in samples of its lower rate.
    fn latency(&self) -> usize {
        2 * self.k + 1
    }

    #[inline]
    fn up(&mut self, x: f32) -> [f32; 2] {
        self.up.push(x);
        let h = self.up.slice();
        [2.0 * dot(&self.taps, h), h[self.k]]
    }

    #[inline]
    fn down(&mut self, even: f32, odd: f32) -> f32 {
        self.down_even.push(even);
        self.down_odd.push(odd);
        dot(&self.taps, self.down_even.slice()) + 0.5 * self.down_odd.slice()[self.k + 1]
    }

    fn reset(&mut self) {
        self.up.reset();
        self.down_even.reset();
        self.down_odd.reset();
    }
}

/// Oversampler for one channel.
#[derive(Clone, Debug)]
pub struct Oversampler {
    stages: Vec<Stage>,
    factor: usize,
    /// Extra delay at the high rate that rounds the latency to whole
    /// samples at the host rate.
    pad: Delay,
    latency: usize,
}

impl Default for Oversampler {
    fn default() -> Self {
        Self::new(1)
    }
}

impl Oversampler {
    /// `factor` is 1, 2, 4 or 8.
    pub fn new(factor: usize) -> Self {
        let mut o = Self {
            stages: STAGE_TAPS.iter().map(|&n| Stage::new(n)).collect(),
            factor: 1,
            pad: Delay::new(MAX_FACTOR),
            latency: 0,
        };
        o.set_factor(factor);
        o
    }

    /// Change the factor. Clears the filter state.
    pub fn set_factor(&mut self, factor: usize) {
        let factor = factor.clamp(1, MAX_FACTOR).next_power_of_two();
        self.factor = factor;
        let count = factor.trailing_zeros() as usize;
        // latency in samples of the highest rate
        let hi: usize = self.stages[..count]
            .iter()
            .enumerate()
            .map(|(i, s)| s.latency() * (factor >> i))
            .sum();
        let pad = (factor - hi % factor) % factor;
        self.pad.set_len(pad);
        self.latency = (hi + pad) / factor;
        self.reset();
    }

    pub fn factor(&self) -> usize {
        self.factor
    }

    /// Round-trip latency (`up` then `down`) in host-rate samples.
    pub fn latency(&self) -> usize {
        self.latency
    }

    fn count(&self) -> usize {
        self.factor.trailing_zeros() as usize
    }

    /// Upsample one host-rate sample into `out[..factor]`.
    #[inline]
    pub fn up(&mut self, x: f32, out: &mut [f32; MAX_FACTOR]) {
        out[0] = x;
        let mut n = 1;
        for s in 0..self.count() {
            let src = *out;
            for i in 0..n {
                let [a, b] = self.stages[s].up(src[i]);
                out[2 * i] = a;
                out[2 * i + 1] = b;
            }
            n *= 2;
        }
        if !self.pad.is_empty() {
            for v in out.iter_mut().take(n) {
                *v = self.pad.process(*v);
            }
        }
    }

    /// Downsample `buf[..factor]` (high rate) to one host-rate sample.
    #[inline]
    pub fn down(&mut self, buf: &mut [f32; MAX_FACTOR]) -> f32 {
        let mut n = self.factor;
        for s in (0..self.count()).rev() {
            for i in 0..n / 2 {
                buf[i] = self.stages[s].down(buf[2 * i], buf[2 * i + 1]);
            }
            n /= 2;
        }
        buf[0]
    }

    pub fn reset(&mut self) {
        for s in &mut self.stages {
            s.reset();
        }
        self.pad.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(o: &mut Oversampler, x: f32) -> f32 {
        let mut b = [0.0; MAX_FACTOR];
        o.up(x, &mut b);
        o.down(&mut b)
    }

    #[test]
    fn impulse_is_symmetric_at_the_reported_latency() {
        for f in [1, 2, 4, 8] {
            let mut o = Oversampler::new(f);
            let lat = o.latency();
            let ir: Vec<f32> = (0..lat * 2 + 64)
                .map(|i| roundtrip(&mut o, if i == 0 { 1.0 } else { 0.0 }))
                .collect();
            let peak = ir
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                .unwrap()
                .0;
            assert_eq!(peak, lat, "factor {f}");
            for i in 1..lat {
                assert!((ir[lat - i] - ir[lat + i]).abs() < 1e-4, "factor {f} tap {i}");
            }
            let dc: f32 = ir.iter().sum();
            assert!((dc - 1.0).abs() < 1e-3, "factor {f}: dc {dc}");
        }
    }

    fn level(f: usize, hz: f32, rate: f32) -> f32 {
        let mut o = Oversampler::new(f);
        let n = rate as usize / 2;
        let mut peak = 0.0f32;
        for i in 0..n {
            let x = (std::f32::consts::TAU * hz * i as f32 / rate).sin();
            let y = roundtrip(&mut o, x);
            if i > n / 2 {
                peak = peak.max(y.abs());
            }
        }
        peak
    }

    #[test]
    fn passband_is_flat() {
        let rate = 48_000.0;
        for f in [2, 4, 8] {
            for hz in [50.0, 1000.0, 10_000.0, 18_000.0, 20_000.0] {
                let db = crate::gain_to_db(level(f, hz, rate));
                assert!(db.abs() < 0.1, "factor {f} at {hz} Hz: {db} dB");
            }
        }
    }

    /// A tone in the upper octaves stays clean when a nonlinearity runs at
    /// the high rate: everything it would fold back is filtered out.
    #[test]
    fn rejects_images() {
        let rate = 48_000.0;
        let mut o = Oversampler::new(2);
        let hz = 15_000.0;
        let mut b = [0.0; MAX_FACTOR];
        // the image of 15 kHz at 2x lands at 33 kHz; measure what is left of
        // it by looking at the high-rate signal's energy above 24 kHz
        let n = 8192;
        let mut hi = Vec::with_capacity(n * 2);
        for i in 0..n {
            o.up((std::f32::consts::TAU * hz * i as f32 / rate).sin(), &mut b);
            hi.extend_from_slice(&b[..2]);
        }
        let hi = &hi[2000..];
        // correlate against the image frequency
        let img = rate - hz;
        let (mut c, mut s) = (0.0f64, 0.0f64);
        for (i, v) in hi.iter().enumerate() {
            let p = std::f64::consts::TAU * img as f64 * i as f64 / (2.0 * rate) as f64;
            c += *v as f64 * p.cos();
            s += *v as f64 * p.sin();
        }
        let amp = 2.0 * (c * c + s * s).sqrt() / hi.len() as f64;
        assert!(amp < 10f64.powf(-80.0 / 20.0), "image at {} dB", 20.0 * amp.log10());
    }
}
