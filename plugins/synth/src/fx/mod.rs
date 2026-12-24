//! The effect racks: units that process short blocks at the host's rate,
//! and the runner that chains them, splitters included.

pub mod convolve;
pub mod dynamics;
pub mod line;
pub mod motion;
pub mod padisah;
pub mod space;
pub mod spec;
pub mod time;
pub mod tone;

use crate::engine::TICK;
use crate::patch::Module;
use crate::program::{ModuleRun, Program};
use padisah_fx_dsp::filter::{Svf, SvfMode};
use spec::FxKind;
use std::hash::{Hash, Hasher};

/// What a unit gets besides sound.
#[derive(Clone, Copy)]
pub struct FxTick<'a> {
    /// Its controls, by [`FxKind::params`].
    pub v: &'a [f32],
    pub tempo: f32,
    /// The last note played.
    pub note: f32,
    /// A phrase began in this tick.
    pub retrig: bool,
}

/// A running effect. It returns its wet signal; the rack mixes.
pub trait Unit: Send {
    /// At most [`TICK`] samples.
    fn process(&mut self, t: &FxTick, l: &mut [f32], r: &mut [f32]);
    /// Holds the dry signal back by the unit's own latency.
    fn align(&mut self, _l: &mut [f32], _r: &mut [f32]) {}
    fn reset(&mut self);
}

/// Marks everything a unit bakes in when it is made.
pub fn stamp(m: &Module) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    m.kind.id().hash(&mut h);
    match m.kind {
        FxKind::Distortion => {
            for c in &m.shapers {
                for p in &c.points {
                    [p.x, p.y, p.bend].map(|v| v.to_bits()).hash(&mut h);
                }
            }
        }
        FxKind::Convolve => {
            m.impulse.path.hash(&mut h);
            m.impulse.audio.as_ref().map(|a| std::sync::Arc::as_ptr(a) as usize).hash(&mut h);
            for v in &m.values[2..] {
                v.to_bits().hash(&mut h);
            }
        }
        _ => {}
    }
    h.finish()
}

/// Makes the unit of a module.
pub fn unit(m: &Module, rate: f32) -> Box<dyn Unit> {
    match m.kind {
        FxKind::Distortion => Box::new(tone::Distortion::new(rate, &m.shapers)),
        FxKind::Flanger => Box::new(motion::Flanger::new(rate)),
        FxKind::Phaser => Box::new(motion::Phaser::new(rate)),
        FxKind::Chorus => Box::new(motion::Chorus::new(rate)),
        FxKind::Delay => Box::new(time::Echo::new(rate)),
        FxKind::Compressor => Box::new(dynamics::Comp::new(rate)),
        FxKind::Reverb => Box::new(space::Room::new(rate)),
        FxKind::Eq => Box::new(tone::Eq::new(rate)),
        FxKind::Filter => Box::new(tone::FilterUnit::new(rate)),
        FxKind::Hyper => Box::new(motion::Hyper::new(rate)),
        FxKind::Bode => Box::new(time::Bode::new(rate)),
        FxKind::Convolve => Box::new(convolve::Convolver::new(rate, m)),
        FxKind::Utility => Box::new(tone::Utility::new(rate)),
        FxKind::SplitLH | FxKind::SplitLMH | FxKind::SplitMS => Box::new(Nothing),
        _ => padisah::unit(m.kind, rate),
    }
}

/// Crossovers of a splitter. The runner asks it for bands.
struct Splitter {
    rate: f32,
    /// Two crossovers, each low and high, each two in a row, per channel.
    f: [[[Svf; 2]; 2]; 4],
    /// Turns the low band's phase as the upper crossover turns the others.
    turn: [[Svf; 2]; 2],
}

impl Splitter {
    fn new(rate: f32) -> Self {
        Self { rate, f: Default::default(), turn: Default::default() }
    }

    fn tune(&mut self, v: &[f32]) {
        let q = std::f32::consts::FRAC_1_SQRT_2;
        for (k, hz) in [v[spec::split::FREQ], v[if v.len() > spec::split::FREQ2 { spec::split::FREQ2 } else { spec::split::FREQ }]].into_iter().enumerate() {
            for (m, mode) in [SvfMode::Lowpass, SvfMode::Highpass].into_iter().enumerate() {
                for s in self.f[2 * k + m].iter_mut().flatten() {
                    s.set(mode, hz.clamp(20.0, 20000.0), q, 0.0, self.rate);
                }
            }
            if k == 1 {
                for c in 0..2 {
                    self.turn[c][0].set(SvfMode::Lowpass, hz.clamp(20.0, 20000.0), q, 0.0, self.rate);
                    self.turn[c][1].set(SvfMode::Highpass, hz.clamp(20.0, 20000.0), q, 0.0, self.rate);
                }
            }
        }
    }

    fn band(&mut self, k: usize, c: usize, x: f32) -> f32 {
        let [a, b] = &mut self.f[k][c];
        b.process(a.process(x))
    }
}

/// Bands of a splitter for one tick: `[branch][channel][sample]`.
type Bands = [[[f32; TICK]; 2]; 3];

/// Stands in the unit list for a splitter, whose bands the runner asks for.
struct Nothing;

impl Unit for Nothing {
    fn process(&mut self, _: &FxTick, _: &mut [f32], _: &mut [f32]) {}
    fn reset(&mut self) {}
}

impl Splitter {
    fn split(&mut self, kind: FxKind, v: &[f32], l: &[f32], r: &[f32], out: &mut Bands) {
        let n = l.len();
        match kind {
            FxKind::SplitMS => {
                for i in 0..n {
                    let (m, s) = (0.5 * (l[i] + r[i]), 0.5 * (l[i] - r[i]));
                    out[0][0][i] = m;
                    out[0][1][i] = m;
                    out[1][0][i] = s;
                    out[1][1][i] = -s;
                }
            }
            _ => {
                self.tune(v);
                for (c, x) in [l, r].into_iter().enumerate() {
                    for i in 0..n {
                        let low = self.band(0, c, x[i]);
                        let high = self.band(1, c, x[i]);
                        if kind == FxKind::SplitLH {
                            out[0][c][i] = low;
                            out[1][c][i] = high;
                        } else {
                            // low + high of a Butterworth pair in a row is an all-pass
                            let t = {
                                let a = self.turn[c][0].process(low);
                                let b = self.turn[c][1].process(low);
                                a + b
                            };
                            out[0][c][i] = t;
                            out[1][c][i] = self.band(2, c, high);
                            out[2][c][i] = self.band(3, c, high);
                        }
                    }
                }
            }
        }
    }
}

/// The wet and dry gains of a mix knob (0..1).
#[inline]
pub fn mix_gains(w: f32) -> (f32, f32) {
    let w = w.clamp(0.0, 1.0);
    let s = (w * std::f32::consts::FRAC_PI_2).sin();
    (s * s, 1.0 - w * w)
}

/// Per-module state the runner keeps: glided controls, gains, splitters.
pub struct Glue {
    now: Vec<f32>,
    /// Where the controls were a tick ago, and a set on the way.
    was: Vec<f32>,
    way: Vec<f32>,
    moves: bool,
    fresh: bool,
    wet: f32,
    dry: f32,
    level: f32,
    split: Option<Splitter>,
}

impl Glue {
    pub fn new(kind: FxKind, rate: f32) -> Self {
        Self { now: vec![0.0; kind.params().len()], was: vec![0.0; kind.params().len()], way: vec![0.0; kind.params().len()], moves: false, fresh: true, wet: 1.0, dry: 0.0, level: 1.0, split: (kind.branches() > 0).then(|| Splitter::new(rate)) }
    }
}

/// Runs a rack over one tick, with the morph pad at `place` (see
/// [`crate::patch::morph_weights`]).
pub fn run_rack(p: &mut Program, rack: usize, t: &FxTick, place: &[f32; 5], moves: &[f32], scratch: &mut [f32], l: &mut [f32], r: &mut [f32]) {
    let targets = &p.fx_targets;
    let list = &mut p.racks[rack];
    // the controls of every module first: knobs plus modulation, glided
    for (i, m) in list.iter_mut().enumerate() {
        let params = m.kind.params();
        for (j, q) in params.iter().enumerate() {
            let v = m.knobs.get(j).clamp(q.spec.min, q.spec.max);
            scratch[j] = crate::program::fx_blend(&m.corners, place, j, &q.spec, v);
        }
        for (k, x) in targets.iter().enumerate().filter(|(_, x)| x.rack == rack && x.module == i) {
            let s = &params[x.param].spec;
            scratch[x.param] = s.value(s.norm(scratch[x.param]) + moves[k]);
        }
        let g = &mut m.glue;
        g.was.copy_from_slice(&g.now);
        g.moves = false;
        for (j, (((now, was), x), q)) in g.now.iter_mut().zip(&mut g.was).zip(scratch.iter()).zip(params).enumerate() {
            if g.fresh || q.spec.step {
                *now = *x;
                *was = *x;
            } else if *now != *x {
                let far = *x - *now;
                // close enough is there
                *now = if far.abs() < (q.spec.max - q.spec.min) * 1e-6 { *x } else { *now + far * 0.12 };
                g.moves |= j != spec::MIX && j != spec::LEVEL;
            }
        }
    }
    run_list(list, t, l, r);
}

fn run_list(list: &mut [ModuleRun], t: &FxTick, l: &mut [f32], r: &mut [f32]) {
    let n = l.len();
    let mut i = 0;
    while i < list.len() {
        let (m, rest) = list[i..].split_first_mut().unwrap();
        i += 1;
        let g = &mut m.glue;
        let v = &g.now;
        let (mut wet, mut dry) = mix_gains(v[spec::MIX] / 100.0);
        let level = v[spec::LEVEL] * v[spec::LEVEL] * 4.0;
        let branches = m.kind.branches();
        if branches > 0 {
            let total: usize = m.branches[..branches].iter().map(|b| *b as usize).sum::<usize>().min(rest.len());
            i += total;
            let (inside, _) = rest.split_at_mut(total);
            if !m.on {
                // off with everything in it
                continue;
            }
            let mut bands: Bands = [[[0.0; TICK]; 2]; 3];
            if let Some(s) = &mut g.split {
                s.split(m.kind, &g.now, l, r, &mut bands);
            }
            let gl = if g.fresh { level } else { g.level };
            g.level = level;
            g.fresh = false;
            l.fill(0.0);
            r.fill(0.0);
            let mut at = 0;
            for (b, band) in bands.iter_mut().enumerate().take(branches) {
                let count = (m.branches[b] as usize).min(inside.len() - at);
                let [x, y] = band;
                run_list(&mut inside[at..at + count], t, &mut x[..n], &mut y[..n]);
                at += count;
                for k in 0..n {
                    l[k] += x[k];
                    r[k] += y[k];
                }
            }
            for k in 0..n {
                let e = gl + (level - gl) * (k + 1) as f32 / n as f32;
                l[k] *= e;
                r[k] *= e;
            }
            continue;
        }
        if !m.on {
            (wet, dry) = (0.0, 1.0);
        }
        let level = if m.on { level } else { 1.0 };
        if g.fresh {
            (g.wet, g.dry, g.level) = (wet, dry, level);
            g.fresh = false;
        }
        let mut dl = [0.0f32; TICK];
        let mut dr = [0.0f32; TICK];
        dl[..n].copy_from_slice(l);
        dr[..n].copy_from_slice(r);
        m.unit.align(&mut dl[..n], &mut dr[..n]);
        // a sleeping effect costs nothing once it has faded
        if wet > 0.0 || g.wet > 0.0 {
            if g.moves {
                // new settings so often that nobody hears the steps
                let mut at = 0;
                while at < n {
                    let end = (at + 2).min(n);
                    let e = end as f32 / n as f32;
                    for ((w, a), b) in g.way.iter_mut().zip(&g.was).zip(&g.now) {
                        *w = a + (b - a) * e;
                    }
                    m.unit.process(&FxTick { v: &g.way, retrig: t.retrig && at == 0, ..*t }, &mut l[at..end], &mut r[at..end]);
                    at = end;
                }
            } else {
                m.unit.process(&FxTick { v: &g.now, ..*t }, l, r);
            }
        }
        for k in 0..n {
            let e = (k + 1) as f32 / n as f32;
            let (w, d, o) = (g.wet + (wet - g.wet) * e, g.dry + (dry - g.dry) * e, g.level + (level - g.level) * e);
            let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
            l[k] = (dl[k] * d + clean(l[k]) * w) * o;
            r[k] = (dr[k] * d + clean(r[k]) * w) * o;
        }
        (g.wet, g.dry, g.level) = (wet, dry, level);
    }
}

#[cfg(test)]
mod tests;
