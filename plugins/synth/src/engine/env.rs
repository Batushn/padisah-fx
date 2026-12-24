//! The envelopes: attack, hold, decay, sustain, release with bent slopes.

use crate::patch::bent;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    Idle,
    Attack,
    Hold,
    Decay,
    Sustain,
    Release,
}

/// Times in seconds, sustain 0..1, bends -0.5..0.5.
#[derive(Clone, Copy, Debug)]
pub struct EnvSet {
    pub attack: f32,
    pub hold: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
    pub bend: [f32; 3],
}

#[derive(Clone, Copy, Debug)]
pub struct Env {
    stage: Stage,
    /// Progress through the stage, 0..1.
    t: f32,
    from: f32,
    pub value: f32,
}

impl Default for Env {
    fn default() -> Self {
        Self { stage: Stage::Idle, t: 0.0, from: 0.0, value: 0.0 }
    }
}

impl Env {
    /// Starts over, rising from wherever it is.
    pub fn trigger(&mut self) {
        self.stage = Stage::Attack;
        self.from = self.value;
        self.t = 0.0;
    }

    pub fn release(&mut self) {
        if self.stage != Stage::Idle && self.stage != Stage::Release {
            self.stage = Stage::Release;
            self.from = self.value;
            self.t = 0.0;
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn is_idle(&self) -> bool {
        self.stage == Stage::Idle
    }

    /// How much of the release is left, whatever the level it began at.
    pub fn hold(&self) -> f32 {
        match self.stage {
            Stage::Idle => 0.0,
            Stage::Release => (self.value / self.from.max(1e-6)).clamp(0.0, 1.0),
            _ => 1.0,
        }
    }

    pub fn is_releasing(&self) -> bool {
        self.stage == Stage::Release
    }

    /// Moves on by `dt` seconds.
    pub fn advance(&mut self, mut dt: f32, s: &EnvSet) -> f32 {
        // a tick can span several short stages
        for _ in 0..6 {
            let len = match self.stage {
                Stage::Idle => {
                    self.value = 0.0;
                    return 0.0;
                }
                Stage::Sustain => {
                    // follows the knob without a step
                    self.value += (s.sustain - self.value) * (dt * 200.0).min(1.0);
                    return self.value;
                }
                Stage::Attack => s.attack,
                Stage::Hold => s.hold,
                Stage::Decay => s.decay,
                Stage::Release => s.release,
            };
            let left = (1.0 - self.t) * len;
            if dt < left {
                self.t += dt / len;
                break;
            }
            dt -= left.max(0.0);
            self.t = 0.0;
            (self.stage, self.value) = match self.stage {
                Stage::Attack => (Stage::Hold, 1.0),
                Stage::Hold => (Stage::Decay, 1.0),
                Stage::Decay => (Stage::Sustain, s.sustain),
                _ => (Stage::Idle, 0.0),
            };
        }
        self.value = match self.stage {
            Stage::Attack => self.from + (1.0 - self.from) * bent(self.t, s.bend[0]),
            Stage::Hold => 1.0,
            Stage::Decay => 1.0 + (s.sustain - 1.0) * bent(self.t, s.bend[1]),
            Stage::Release => self.from * (1.0 - bent(self.t, s.bend[2])),
            _ => self.value,
        };
        self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: EnvSet = EnvSet { attack: 0.1, hold: 0.05, decay: 0.2, sustain: 0.4, release: 0.1, bend: [0.0, 0.166, 0.166] };

    #[test]
    fn walks_through_its_stages() {
        let mut e = Env::default();
        assert!(e.is_idle());
        e.trigger();
        let run = |e: &mut Env, secs: f32| {
            for _ in 0..(secs * 3000.0).round() as usize {
                e.advance(1.0 / 3000.0, &S);
            }
            e.value
        };
        assert!((run(&mut e, 0.05) - 0.5).abs() < 0.01);
        assert!((run(&mut e, 0.07) - 1.0).abs() < 0.01);
        let mid = run(&mut e, 0.08);
        assert!(mid > 0.4 && mid < 0.7);
        assert!((run(&mut e, 0.3) - 0.4).abs() < 0.01);
        e.release();
        assert!(run(&mut e, 0.05) < 0.2);
        run(&mut e, 0.06);
        assert!(e.is_idle());
    }

    #[test]
    fn a_long_tick_covers_short_stages() {
        let mut e = Env::default();
        e.trigger();
        let z = EnvSet { attack: 0.0, hold: 0.0, decay: 0.0, ..S };
        assert!((e.advance(0.001, &z) - 0.4).abs() < 1e-6);
        // starting over rises from the current level
        e.trigger();
        assert!(e.advance(0.001, &S) >= 0.4);
    }
}
