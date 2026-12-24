//! LFOs: drawn shapes, paths, chaos and random steps.

use crate::names::{LfoKind, LfoMode};
use crate::patch::LfoShape;

/// Points in a drawn shape's lookup.
const SIZE: usize = 1024;

/// A shape ready to read.
pub struct LfoTable {
    curve: Vec<f32>,
    path: Vec<[f32; 2]>,
}

impl LfoTable {
    pub fn new(s: &LfoShape) -> Self {
        Self { curve: s.curve.table(SIZE), path: s.path.clone() }
    }

    fn at(&self, phase: f32) -> f32 {
        let p = phase.clamp(0.0, 1.0) * SIZE as f32;
        let i = (p as usize).min(SIZE - 1);
        let (a, b) = (self.curve[i], self.curve[i + 1]);
        // a drawn step stays a step
        if (a - b).abs() > 0.25 {
            a
        } else {
            a + (b - a) * (p - i as f32)
        }
    }

    pub fn on_path(&self, phase: f32) -> [f32; 2] {
        let n = self.path.len();
        if n < 2 {
            // without a path: a circle
            let (s, c) = (phase * std::f32::consts::TAU).sin_cos();
            return [0.5 + 0.5 * s, 0.5 + 0.5 * c];
        }
        let p = phase.clamp(0.0, 1.0) * (n - 1) as f32;
        let i = (p as usize).min(n - 2);
        let t = p - i as f32;
        let (a, b) = (self.path[i], self.path[i + 1]);
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    }
}

#[derive(Clone, Copy, Debug)]
pub struct LfoSet {
    pub kind: LfoKind,
    pub mode: LfoMode,
    /// Cycles per second.
    pub hz: f32,
    /// 0..1
    pub phase: f32,
    /// Seconds.
    pub delay: f32,
    pub rise: f32,
    /// 0..1
    pub smooth: f32,
    /// Where the song puts the phase of a free LFO, if it is playing.
    pub song: Option<f32>,
}

#[derive(Clone, Copy, Debug)]
pub struct Lfo {
    phase: f32,
    age: f32,
    done: bool,
    /// Chaos: a point drifting around its attractor.
    p: [f32; 3],
    /// Random steps: the last two.
    steps: [f32; 2],
    smooth: [f32; 2],
    fresh: bool,
    pub value: f32,
    pub y: f32,
}

impl Default for Lfo {
    fn default() -> Self {
        Self { phase: 0.0, age: 0.0, done: false, p: [1.0, 1.0, 20.0], steps: [0.5; 2], smooth: [0.0; 2], fresh: true, value: 0.0, y: 0.0 }
    }
}

impl Lfo {
    pub fn trigger(&mut self, s: &LfoSet, seed: f32) {
        self.age = 0.0;
        self.done = false;
        self.fresh = true;
        if s.mode != LfoMode::Free {
            self.phase = 0.0;
        }
        self.p = [1.0 + 6.0 * seed, 1.0 + 4.0 * seed, 20.0];
        self.steps = [seed, (seed * 7.31).fract()];
    }

    /// The position in the cycle, for drawing.
    pub fn position(&self, s: &LfoSet) -> f32 {
        if s.mode == LfoMode::Envelope {
            (self.phase + s.phase).min(1.0)
        } else {
            (self.phase + s.phase).fract()
        }
    }

    pub fn advance(&mut self, dt: f32, s: &LfoSet, table: &LfoTable, dice: &mut impl FnMut() -> f32) {
        let first = self.fresh;
        self.fresh = false;
        let run = if first { 0.0 } else { dt };
        self.age += run;
        // the delay holds the shape at its start
        let wait = self.age < s.delay;
        if !wait && !self.done {
            self.phase += run * s.hz;
        }
        if let (LfoMode::Free, Some(p)) = (s.mode, s.song) {
            self.phase = p;
        }
        if self.phase >= 1.0 {
            if s.mode == LfoMode::Envelope {
                self.phase = 1.0;
                self.done = true;
            } else {
                self.phase -= self.phase.floor();
                self.steps = [self.steps[1], dice()];
            }
        }
        let at = self.position(s);
        let (x, y) = match s.kind {
            LfoKind::Normal => {
                let v = table.at(at);
                (v, v)
            }
            LfoKind::Path => {
                let v = table.on_path(at);
                (v[0], v[1])
            }
            LfoKind::RandomSh => (self.steps[1], self.steps[0]),
            LfoKind::Lorenz | LfoKind::Rossler => {
                let lorenz = s.kind == LfoKind::Lorenz;
                // one "cycle" is roughly one turn of the attractor
                let mut left = (run * s.hz * if lorenz { 0.75 } else { 6.0 }).min(2.0);
                while left > 0.0 {
                    let h = left.min(0.01);
                    left -= h;
                    let [x, y, z] = self.p;
                    let d = if lorenz { [10.0 * (y - x), x * (28.0 - z) - y, x * y - 8.0 / 3.0 * z] } else { [-y - z, x + 0.2 * y, 0.2 + z * (x - 5.7)] };
                    for (p, d) in self.p.iter_mut().zip(d) {
                        *p = (*p + d * h).clamp(-60.0, 60.0);
                    }
                }
                let k = if lorenz { [40.0, 54.0] } else { [22.0, 22.0] };
                ((0.5 + self.p[0] / k[0]).clamp(0.0, 1.0), (0.5 + self.p[1] / k[1]).clamp(0.0, 1.0))
            }
        };
        // random steps slide into each other by the smooth knob
        let lag = if s.smooth > 0.0 { (-dt / (0.001 + 0.5 * s.smooth * s.smooth)).exp() } else { 0.0 };
        if first {
            self.smooth = [x, y];
        }
        self.smooth[0] = x + (self.smooth[0] - x) * lag;
        self.smooth[1] = y + (self.smooth[1] - y) * lag;
        let rise = if s.rise > 0.0 { ((self.age - s.delay) / s.rise).clamp(0.0, 1.0) } else { 1.0 };
        self.value = self.smooth[0] * rise;
        self.y = self.smooth[1] * rise;
    }
}

/// Beats of one cycle at a synced rate knob (0..1).
pub fn synced_beats(knob: f32) -> f32 {
    let k = (knob * 14.0).round().clamp(0.0, 14.0);
    2f32.powf(7.0 - k)
}

/// The name of that division.
pub fn synced_name(knob: f32) -> &'static str {
    ["32 bar", "16 bar", "8 bar", "4 bar", "2 bar", "1 bar", "1/2", "1/4", "1/8", "1/16", "1/32", "1/64", "1/128", "1/256", "1/512"][(knob * 14.0).round().clamp(0.0, 14.0) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::Curve;

    fn set(kind: LfoKind, mode: LfoMode) -> LfoSet {
        LfoSet { kind, mode, hz: 2.0, phase: 0.0, delay: 0.0, rise: 0.0, smooth: 0.0, song: None }
    }

    #[test]
    fn shapes_repeat_or_stop() {
        let t = LfoTable::new(&LfoShape { curve: Curve::line(), path: vec![] });
        let mut dice = || 0.5;
        for (mode, want) in [(LfoMode::Retrig, 0.4), (LfoMode::Envelope, 1.0)] {
            let s = set(LfoKind::Normal, mode);
            let mut l = Lfo::default();
            l.trigger(&s, 0.3);
            l.advance(0.001, &s, &t, &mut dice);
            assert_eq!(l.value, 0.0, "the first value is the start of the shape");
            for _ in 0..700 {
                l.advance(0.001, &s, &t, &mut dice);
            }
            assert!((l.value - want).abs() < 0.01, "{mode:?}: {}", l.value);
        }
        assert_eq!(synced_beats(0.5), 1.0);
        assert_eq!(synced_name(0.5), "1/4");
    }

    #[test]
    fn chaos_moves_and_stays_in_range() {
        let t = LfoTable::new(&LfoShape::default());
        for kind in [LfoKind::Lorenz, LfoKind::Rossler, LfoKind::Path, LfoKind::RandomSh] {
            let s = set(kind, LfoMode::Retrig);
            let mut l = Lfo::default();
            l.trigger(&s, 0.7);
            let mut n = 0u32;
            let mut dice = || {
                n += 1;
                (n as f32 * 0.37).fract()
            };
            let (mut lo, mut hi) = (1.0f32, 0.0f32);
            for _ in 0..30000 {
                l.advance(0.0005, &s, &t, &mut dice);
                assert!((0.0..=1.0).contains(&l.value));
                (lo, hi) = (lo.min(l.value), hi.max(l.value));
            }
            assert!(hi - lo > 0.4, "{kind:?} {lo}..{hi}");
        }
    }
}
