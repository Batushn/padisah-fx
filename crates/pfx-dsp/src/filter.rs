//! Filters. All are topology-preserving (trapezoidal) designs: they stay
//! stable and click-free while their settings are modulated.

use std::f32::consts::PI;

/// Prewarped integrator gain of a cutoff, kept safely below Nyquist.
#[inline]
fn warp(hz: f32, rate: f32) -> f32 {
    (PI * hz.clamp(1.0, rate * 0.49) / rate).tan()
}

/// First-order low/high-pass.
#[derive(Clone, Copy, Debug, Default)]
pub struct OnePole {
    g: f32,
    s: f32,
}

impl OnePole {
    pub fn new(hz: f32, rate: f32) -> Self {
        let mut f = Self::default();
        f.set(hz, rate);
        f
    }

    pub fn set(&mut self, hz: f32, rate: f32) {
        let g = warp(hz, rate);
        self.g = g / (1.0 + g);
    }

    /// Returns `(low, high)`.
    #[inline]
    pub fn process(&mut self, x: f32) -> (f32, f32) {
        let v = (x - self.s) * self.g;
        let lp = v + self.s;
        self.s = crate::undenormal(lp + v);
        (lp, x - lp)
    }

    #[inline]
    pub fn lowpass(&mut self, x: f32) -> f32 {
        self.process(x).0
    }

    #[inline]
    pub fn highpass(&mut self, x: f32) -> f32 {
        self.process(x).1
    }

    pub fn reset(&mut self) {
        self.s = 0.0;
    }
}

/// First-order spectral tilt around a pivot frequency: half of `db` up at
/// the top, half down at the bottom, so the pivot keeps its level.
/// `Tilt::new(.., db)` followed by `Tilt::new(.., -db)` is an exact
/// identity, which lets a processor emphasise part of the spectrum before a
/// nonlinearity and undo it after.
#[derive(Clone, Copy, Debug)]
pub struct Tilt {
    b0: f32,
    b1: f32,
    a1: f32,
    x1: f32,
    y1: f32,
}

impl Tilt {
    pub fn new(pivot: f32, db: f32, rate: f32) -> Self {
        let mut t = Self {
            b0: 1.0,
            b1: 0.0,
            a1: 0.0,
            x1: 0.0,
            y1: 0.0,
        };
        t.set(pivot, db, rate);
        t
    }

    /// `db` is the total difference between the top and the bottom.
    pub fn set(&mut self, pivot: f32, db: f32, rate: f32) {
        let r = 10f32.powf(db / 40.0);
        let t = warp(pivot, rate);
        let n = 1.0 / (1.0 + r * t);
        self.b0 = (r + t) * n;
        self.b1 = (t - r) * n;
        self.a1 = (r * t - 1.0) * n;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 - self.a1 * self.y1;
        self.x1 = x;
        self.y1 = crate::undenormal(y);
        y
    }

    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.y1 = 0.0;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SvfMode {
    Lowpass,
    Highpass,
    Bandpass,
    /// Band-pass with unity gain at the centre.
    BandpassNorm,
    Bell,
    LowShelf,
    HighShelf,
    Notch,
}

/// Linear trapezoidal state-variable filter (A. Simper, Cytomic), the
/// workhorse for EQ bands.
#[derive(Clone, Copy, Debug)]
pub struct Svf {
    g: f32,
    k: f32,
    a1: f32,
    a2: f32,
    a3: f32,
    m0: f32,
    m1: f32,
    m2: f32,
    ic1: f32,
    ic2: f32,
}

impl Default for Svf {
    fn default() -> Self {
        Self {
            g: 0.0,
            k: 1.0,
            a1: 0.0,
            a2: 0.0,
            a3: 0.0,
            m0: 1.0,
            m1: 0.0,
            m2: 0.0,
            ic1: 0.0,
            ic2: 0.0,
        }
    }
}

impl Svf {
    pub fn new(mode: SvfMode, hz: f32, q: f32, db: f32, rate: f32) -> Self {
        let mut f = Self::default();
        f.set(mode, hz, q, db, rate);
        f
    }

    pub fn set(&mut self, mode: SvfMode, hz: f32, q: f32, db: f32, rate: f32) {
        let q = q.max(0.025);
        let a = 10f32.powf(db / 40.0);
        let mut g = warp(hz, rate);
        let mut k = 1.0 / q;
        let (m0, m1, m2);
        match mode {
            SvfMode::Lowpass => (m0, m1, m2) = (0.0, 0.0, 1.0),
            SvfMode::Highpass => (m0, m1, m2) = (1.0, -k, -1.0),
            SvfMode::Bandpass => (m0, m1, m2) = (0.0, 1.0, 0.0),
            SvfMode::BandpassNorm => (m0, m1, m2) = (0.0, k, 0.0),
            SvfMode::Notch => (m0, m1, m2) = (1.0, -k, 0.0),
            SvfMode::Bell => {
                k = 1.0 / (q * a);
                (m0, m1, m2) = (1.0, k * (a * a - 1.0), 0.0);
            }
            SvfMode::LowShelf => {
                g /= a.sqrt();
                (m0, m1, m2) = (1.0, k * (a - 1.0), a * a - 1.0);
            }
            SvfMode::HighShelf => {
                g *= a.sqrt();
                (m0, m1, m2) = (a * a, k * (1.0 - a) * a, 1.0 - a * a);
            }
        }
        (self.g, self.k) = (g, k);
        self.a1 = 1.0 / (1.0 + g * (g + k));
        self.a2 = g * self.a1;
        self.a3 = g * self.a2;
        (self.m0, self.m1, self.m2) = (m0, m1, m2);
    }

    #[inline]
    pub fn process(&mut self, v0: f32) -> f32 {
        let v3 = v0 - self.ic2;
        let v1 = self.a1 * self.ic1 + self.a2 * v3;
        let v2 = self.ic2 + self.a2 * self.ic1 + self.a3 * v3;
        self.ic1 = crate::undenormal(2.0 * v1 - self.ic1);
        self.ic2 = crate::undenormal(2.0 * v2 - self.ic2);
        self.m0 * v0 + self.m1 * v1 + self.m2 * v2
    }

    pub fn reset(&mut self) {
        self.ic1 = 0.0;
        self.ic2 = 0.0;
    }

    /// Carry on from another filter's state (new coefficients, no click).
    pub fn take_state(&mut self, from: &Svf) {
        self.ic1 = from.ic1;
        self.ic2 = from.ic2;
    }

    /// The exact gain (linear) at `hz`. The trapezoidal SVF is the
    /// prewarped bilinear transform of its analog prototype, so this is
    /// that prototype at the warped frequency: no sampling, for drawing
    /// curves.
    pub fn magnitude(&self, hz: f32, rate: f32) -> f32 {
        if self.g <= 0.0 {
            return self.m0.abs();
        }
        let w = (PI * (hz / rate).min(0.4999)).tan() / self.g;
        // H(jw) = m0 + (m1 jw + m2) / (1 - w² + j k w)
        let (dr, di) = (1.0 - w * w, self.k * w);
        let (nr, ni) = (self.m2, self.m1 * w);
        let d2 = dr * dr + di * di;
        let re = self.m0 + (nr * dr + ni * di) / d2;
        let im = (ni * dr - nr * di) / d2;
        (re * re + im * im).sqrt()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gain_at(mut f: impl FnMut(f32) -> f32, hz: f32, rate: f32) -> f32 {
        let n = (rate * 0.5) as usize;
        let mut peak = 0.0f32;
        for i in 0..n {
            let y = f((2.0 * PI * hz * i as f32 / rate).sin());
            if i > n / 2 {
                peak = peak.max(y.abs());
            }
        }
        peak
    }

    #[test]
    fn svf_magnitude_matches_the_filter() {
        let rate = 48_000.0;
        let cases = [
            (SvfMode::Bell, 1000.0, 1.4, 9.0),
            (SvfMode::Bell, 300.0, 0.5, -12.0),
            (SvfMode::LowShelf, 120.0, 0.707, 8.0),
            (SvfMode::HighShelf, 6000.0, 0.707, -6.0),
            (SvfMode::Highpass, 80.0, 0.707, 0.0),
            (SvfMode::Lowpass, 9000.0, 1.3, 0.0),
        ];
        for (mode, fc, q, db) in cases {
            let f = Svf::new(mode, fc, q, db, rate);
            for hz in [40.0, 200.0, 1000.0, 5000.0, 15000.0] {
                let mut g = f;
                let measured = gain_at(|x| g.process(x), hz, rate);
                let maths = f.magnitude(hz, rate);
                let err = 20.0 * (measured / maths).log10();
                // peak picking misses a little at 15 kHz (3 samples a cycle)
                assert!(err.abs() < 0.1, "{mode:?} {fc} at {hz}: {measured} vs {maths}");
            }
        }
    }

    #[test]
    fn tilt_then_inverse_is_identity() {
        let rate = 48_000.0;
        let mut a = Tilt::new(800.0, 9.0, rate);
        let mut b = Tilt::new(800.0, -9.0, rate);
        for i in 0..4000 {
            let x = ((i * 7919) % 1000) as f32 / 500.0 - 1.0;
            let y = b.process(a.process(x));
            assert!((y - x).abs() < 1e-4, "{i}: {x} -> {y}");
        }
    }

    #[test]
    fn tilt_levels() {
        let rate = 48_000.0;
        let mut t = Tilt::new(800.0, 12.0, rate);
        let lo = crate::gain_to_db(gain_at(|x| t.process(x), 20.0, rate));
        let mut t = Tilt::new(800.0, 12.0, rate);
        let hi = crate::gain_to_db(gain_at(|x| t.process(x), 18_000.0, rate));
        assert!((lo + 6.0).abs() < 0.5, "low {lo}");
        assert!((hi - 6.0).abs() < 0.5, "high {hi}");
    }

    #[test]
    fn bell_hits_its_gain() {
        let rate = 48_000.0;
        let mut f = Svf::new(SvfMode::Bell, 1000.0, 1.0, 6.0, rate);
        let g = crate::gain_to_db(gain_at(|x| f.process(x), 1000.0, rate));
        assert!((g - 6.0).abs() < 0.1, "{g}");
    }
}
