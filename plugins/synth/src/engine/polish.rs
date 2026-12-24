//! The last thing the sound goes through: lows in the middle, bands that
//! stick out held back, and a ceiling nothing gets over.

use padisah_fx_dsp::filter::{Svf, SvfMode};

/// Below this the sides fade away.
const LOWS: f32 = 130.0;
/// Where sounds get sharp, and how much of the whole such a band may be.
const SHARP: [f32; 2] = [3200.0, 6800.0];
const SHARE: f32 = 0.12;
const MOST_DB: f32 = 5.0;
/// -1 dB.
const CEILING: f32 = 0.891;

pub struct Polish {
    rate: f32,
    side: Svf,
    bell: [[Svf; 2]; 2],
    /// Energy of the bands and of everything.
    band: [f32; 2],
    all: f32,
    /// What the bands are turned down by.
    cut: [f32; 2],
    hold: f32,
    amount: f32,
}

impl Polish {
    pub fn new(rate: f32) -> Self {
        let mut p = Self { rate, side: Svf::default(), bell: Default::default(), band: [0.0; 2], all: 0.0, cut: [0.0; 2], hold: 1.0, amount: 0.0 };
        p.side.set(SvfMode::Highpass, LOWS, std::f32::consts::FRAC_1_SQRT_2, 0.0, rate);
        for (b, hz) in p.bell.iter_mut().zip(SHARP) {
            b.iter_mut().for_each(|f| f.set(SvfMode::Bandpass, hz.min(rate * 0.45), 1.0, 0.0, rate));
        }
        p
    }

    pub fn reset(&mut self) {
        self.side.reset();
        self.bell.iter_mut().flatten().for_each(|f| f.reset());
        (self.band, self.all, self.cut, self.hold) = ([0.0; 2], 0.0, [0.0; 2], 1.0);
    }

    /// Decibels the two bands and the ceiling take away now.
    pub fn taken(&self) -> [f32; 3] {
        let db = |g: f32| -20.0 * g.max(1e-3).log10();
        if self.amount == 0.0 {
            return [0.0; 3];
        }
        [db(1.0 - self.cut[0]), db(1.0 - self.cut[1]), db(self.hold)]
    }

    /// Before the volume.
    pub fn shape(&mut self, amount: f32, l: &mut [f32], r: &mut [f32]) {
        let was = std::mem::replace(&mut self.amount, amount);
        if amount == 0.0 && was == 0.0 {
            return;
        }
        if was == 0.0 {
            self.reset();
        }
        let n = l.len() as f32;
        let k = |ms: f32| 1.0 - (-1000.0 / (ms * self.rate)).exp();
        let (up, down, slow) = (k(8.0), k(90.0), k(25.0));
        for (i, (l, r)) in l.iter_mut().zip(r.iter_mut()).enumerate() {
            let a = was + (amount - was) * (i + 1) as f32 / n;
            let (m, s) = (0.5 * (*l + *r), 0.5 * (*l - *r));
            let s = s + (self.side.process(s) - s) * a;
            let (mut x, mut y) = (m + s, m - s);
            let e = x * x + y * y;
            self.all += (e - self.all) * if e > self.all { up } else { down };
            let (x0, y0) = (x, y);
            for k in 0..2 {
                let (bx, by) = (self.bell[k][0].process(x0), self.bell[k][1].process(y0));
                let e = bx * bx + by * by;
                self.band[k] += (e - self.band[k]) * if e > self.band[k] { up } else { down };
                // over its share it is brought half the way back
                let over = self.band[k] / (self.all * SHARE + 1e-9);
                let want = if over > 1.0 { 1.0 - over.powf(-0.25).max(10f32.powf(-MOST_DB / 20.0)) } else { 0.0 };
                self.cut[k] += (want * a - self.cut[k]) * slow;
                x -= bx * self.cut[k];
                y -= by * self.cut[k];
            }
            (*l, *r) = (x, y);
        }
    }

    /// After the volume.
    pub fn ceiling(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.amount == 0.0 {
            return;
        }
        // the first bit of the knob brings it down to where it stays
        let top = CEILING * 10f32.powf((1.0 - self.amount * 5.0).max(0.0) * 0.9);
        let back = 1.0 - (-1.0 / (0.12 * self.rate)).exp();
        for (l, r) in l.iter_mut().zip(r.iter_mut()) {
            let peak = l.abs().max(r.abs());
            self.hold += (1.0 - self.hold) * back;
            if peak * self.hold > top {
                self.hold = top / peak;
            }
            *l *= self.hold;
            *r *= self.hold;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(p: &mut Polish, amount: f32, f: impl Fn(f32) -> (f32, f32)) -> (Vec<f32>, Vec<f32>) {
        let (mut a, mut b): (Vec<f32>, Vec<f32>) = (0..48000).map(|i| f(i as f32 / 48000.0)).unzip();
        for (l, r) in a.chunks_mut(16).zip(b.chunks_mut(16)) {
            p.shape(amount, l, r);
            p.ceiling(l, r);
        }
        (a[24000..].to_vec(), b[24000..].to_vec())
    }
    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn it_does_what_it_says_and_nothing_when_off() {
        let tone = |hz: f32| move |t: f32| (std::f32::consts::TAU * hz * t).sin();
        // off is off
        let (a, _) = run(&mut Polish::new(48000.0), 0.0, |t| (3.0 * tone(3200.0)(t), 0.0));
        assert_eq!(a[7], 3.0 * tone(3200.0)(24007.0 / 48000.0));
        // low sides go to the middle, high ones stay
        let side = |hz: f32| {
            let (a, b) = run(&mut Polish::new(48000.0), 1.0, |t| (0.2 * tone(hz)(t), -0.2 * tone(hz)(t)));
            rms(&a.iter().zip(&b).map(|(a, b)| a - b).collect::<Vec<_>>())
        };
        assert!(side(40.0) < 0.12 * side(1000.0), "{} {}", side(40.0), side(1000.0));
        // a sharp tone over a low one comes down a little, a small one doesn't
        let sharp = |g: f32| {
            let (a, _) = run(&mut Polish::new(48000.0), 1.0, |t| {
                let x = 0.2 * tone(200.0)(t) + g * tone(3200.0)(t);
                (x, x)
            });
            let (s, c) = a.iter().enumerate().fold((0.0, 0.0), |m, (i, x)| {
                let p = std::f32::consts::TAU * 3200.0 * i as f32 / 48000.0;
                (m.0 + x * p.sin(), m.1 + x * p.cos())
            });
            20.0 * (2.0 * (s * s + c * c).sqrt() / a.len() as f32 / g).log10()
        };
        assert!((-5.5..-2.0).contains(&sharp(0.3)), "{}", sharp(0.3));
        assert!(sharp(0.02) > -0.2, "{}", sharp(0.02));
        // nothing over the ceiling
        let (a, _) = run(&mut Polish::new(48000.0), 0.5, |t| (4.0 * tone(110.0)(t), 0.0));
        assert!(a.iter().all(|x| x.abs() <= 0.8911));
    }
}
