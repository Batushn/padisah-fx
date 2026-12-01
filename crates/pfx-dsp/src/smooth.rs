//! Parameter smoothing.

/// One-pole smoother: moves towards its target with a time constant, so
/// parameter changes never click.
#[derive(Clone, Copy, Debug)]
pub struct Smooth {
    value: f32,
    target: f32,
    coef: f32,
}

impl Smooth {
    /// `ms` is the time to cover about 63% of a jump.
    pub fn new(value: f32, ms: f32, rate: f32) -> Self {
        Self {
            value,
            target: value,
            coef: Self::coef(ms, rate),
        }
    }

    fn coef(ms: f32, rate: f32) -> f32 {
        if ms <= 0.0 {
            1.0
        } else {
            1.0 - (-1.0 / (ms * 0.001 * rate)).exp()
        }
    }

    pub fn set_time(&mut self, ms: f32, rate: f32) {
        self.coef = Self::coef(ms, rate);
    }

    pub fn set(&mut self, target: f32) {
        self.target = target;
    }

    /// Jump straight to `value`.
    pub fn reset(&mut self, value: f32) {
        self.value = value;
        self.target = value;
    }

    #[inline]
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> f32 {
        let d = self.target - self.value;
        if d.abs() < 1e-7 {
            self.value = self.target;
        } else {
            self.value += d * self.coef;
        }
        self.value
    }

    #[inline]
    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn settled(&self) -> bool {
        self.value == self.target
    }
}

/// Peak follower with separate attack and release, for meters and
/// program-dependent behaviour.
#[derive(Clone, Copy, Debug)]
pub struct Envelope {
    value: f32,
    attack: f32,
    release: f32,
}

impl Envelope {
    pub fn new(attack_ms: f32, release_ms: f32, rate: f32) -> Self {
        let c = |ms: f32| 1.0 - (-1.0 / (ms.max(0.01) * 0.001 * rate)).exp();
        Self {
            value: 0.0,
            attack: c(attack_ms),
            release: c(release_ms),
        }
    }

    #[inline]
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self, x: f32) -> f32 {
        let x = x.abs();
        let c = if x > self.value {
            self.attack
        } else {
            self.release
        };
        self.value += (x - self.value) * c;
        self.value = crate::undenormal(self.value);
        self.value
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn reset(&mut self) {
        self.value = 0.0;
    }
}
