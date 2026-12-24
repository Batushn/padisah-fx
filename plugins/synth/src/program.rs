//! A patch made ready to play: everything the audio thread needs that takes
//! work or memory to prepare. Built away from it and swapped in whole.

use crate::engine::lfo::LfoTable;
use crate::engine::osc::{sub_table, OscSource};
use crate::engine::spectral::Spectral;
use crate::engine::POOL;
use crate::fx::{spec::FxKind, Glue, Unit};
use crate::library;
use crate::names::OscKind;
use crate::patch::{morph_weights, ArpNote, Dest, Module, Patch, Src};
use crate::sample::Sample;
use crate::spec::{self, OSCS};
use crate::wave::Wavetable;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

/// Where a modulation lands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// An index into [`Program::targets`].
    Param(usize),
    /// An index into [`Program::fx_targets`].
    Fx(usize),
}

/// One active line of the matrix.
pub struct Route {
    pub fast: Option<Fast>,
    /// Its number, for the amount parameter.
    pub slot: usize,
    pub src: Src,
    pub aux: Src,
    pub aux_inverted: bool,
    pub bipolar: bool,
    pub curve: f32,
    pub aux_curve: f32,
    /// 257 points, or empty.
    pub shape: Vec<f32>,
    pub aux_shape: Vec<f32>,
    /// Seconds.
    pub rise: f32,
    pub fall: f32,
    pub to: Target,
    /// Lines that move macros and amounts come before those that read them.
    pub stage: u8,
}

pub struct FxTarget {
    pub rack: usize,
    pub module: usize,
    pub param: usize,
}

/// An effect of a rack with its running state.
pub struct ModuleRun {
    pub uid: u32,
    pub kind: FxKind,
    pub on: bool,
    pub branches: [u8; 3],
    /// The knobs, shared with the editor, which turns them without a new
    /// program.
    pub knobs: Arc<Knobs>,
    pub unit: Box<dyn Unit>,
    pub glue: Glue,
    /// Marks what the unit was prepared with (curves, an impulse).
    pub stamp: u64,
    pub corners: FxCorners,
}

/// The sounds in the corners of the morph pad, as knob positions.
pub struct Morph {
    there: [bool; 4],
    /// The parameters they hold, and whether one can't be halfway.
    list: Vec<(usize, bool)>,
    /// Not a number where a corner goes with the knob.
    at: [Vec<f32>; 4],
    /// The switch and the level of each block, as places in `list`, and
    /// where its parameters are there.
    blocks: Vec<(usize, usize, std::ops::Range<usize>)>,
    warps: Vec<(usize, usize)>,
}

impl Morph {
    pub fn new(p: &Patch) -> Option<Self> {
        if p.corners.iter().all(|c| c.is_none()) {
            return None;
        }
        let specs = spec::specs();
        let list: Vec<(usize, bool)> = (0..spec::COUNT).filter(|i| spec::morphs(*i)).map(|i| (i, specs[i].is_choice())).collect();
        let place = |i: usize| list.iter().position(|l| l.0 == i).unwrap();
        Some(Self {
            there: std::array::from_fn(|c| p.corners[c].is_some()),
            at: std::array::from_fn(|c| p.corners[c].as_ref().map_or(Vec::new(), |c| list.iter().map(|(i, _)| c.values[*i].map_or(f32::NAN, |v| specs[*i].norm(v))).collect())),
blocks: spec::blocks().into_iter().map(|(a, b, r)| (place(a), place(b), place(r.start)..place(r.end - 1) + 1)).collect(),
            warps: spec::warps().iter().map(|(a, b)| (place(*a), place(*b))).collect(),
            list,
        })
    }

    pub fn weights(&self, x: f32, y: f32) -> [f32; 5] {
        morph_weights(x, y, self.there)
    }

    /// Whether some corner has parameter `i` switched on.
    pub fn any_on(&self, i: usize) -> bool {
        let Some(k) = self.list.iter().position(|l| l.0 == i) else { return false };
        self.at.iter().any(|a| a.get(k).is_some_and(|v| *v > 0.5))
    }

    /// Moves knob positions from `norm` to a mixture with the corners, and
    /// the values of those that end up elsewhere.
    pub fn blend(&self, w: &[f32; 5], norm: &[f32], to: &mut [f32], values: &mut [f32]) {
        if w[4] >= 1.0 {
            return;
        }
        let specs = spec::specs();
        let part = |c: usize, k: usize| {
            let v = if c < 4 { self.at[c][k] } else { f32::NAN };
            if v.is_nan() { norm[self.list[k].0] } else { v }
        };
        let mut put = |i: usize, n: f32| {
            to[i] = n;
            if (n - norm[i]).abs() > 1e-6 {
                values[i] = specs[i].value(n);
            }
        };
        let mixture = |w: &[f32; 5], k: usize| {
            let (i, whole) = self.list[k];
            (i, if whole { part(heaviest(w), k) } else { (0..5).filter(|c| w[*c] > 0.0).map(|c| w[c] * part(c, k)).sum() })
        };
        // a block sounds as it does where it is on, and only gets quieter
        // on the way to where it is off
        let only = |w: &[f32; 5], switch: usize| {
            let mut w = std::array::from_fn(|c| if w[c] > 0.0 && part(c, switch) > 0.0 { w[c] } else { 0.0 });
            let all: f32 = w.iter().sum();
            w.iter_mut().for_each(|x| *x /= all.max(1e-9));
            (w, all)
        };
        let mut from = 0;
        for (on, much, all) in &self.blocks {
            for k in from..all.start {
                let (i, n) = mixture(w, k);
                put(i, n);
            }
            from = all.end;
            let (there, share) = only(w, *on);
            let there = if share > 0.0 { there } else { *w };
            for k in all.clone() {
                let (i, n) = mixture(&there, k);
                put(i, if k == *much && share > 0.0 { n * share } else { n });
            }
            for (kind, much) in self.warps.iter().filter(|w| all.contains(&w.0)) {
                let (there, share) = only(&there, *kind);
                if share > 0.0 {
                    put(self.list[*kind].0, mixture(&there, *kind).1);
                    put(self.list[*much].0, mixture(&there, *much).1 * share);
                }
            }
        }
        for k in from..self.list.len() {
            let (i, n) = mixture(w, k);
            put(i, n);
        }
    }
}

fn heaviest(w: &[f32; 5]) -> usize {
    (0..5).max_by(|a, b| w[*a].total_cmp(&w[*b])).unwrap_or(4)
}

/// The knob positions of one effect in the corners, not a number where one
/// goes with the knob.
pub type FxCorners = [Vec<f32>; 4];

pub fn fx_corners(p: &Patch, m: &Module) -> FxCorners {
    std::array::from_fn(|c| {
        let v = p.corners[c].as_ref().and_then(|c| c.module(m.uid)).filter(|v| v.len() == m.values.len());
        v.map_or(Vec::new(), |v| m.kind.params().iter().zip(v).map(|(q, v)| v.map_or(f32::NAN, |v| q.spec.norm(v))).collect())
    })
}

/// A control of an effect at a place on the pad; `v` is where its knob is.
pub fn fx_blend(corners: &FxCorners, w: &[f32; 5], j: usize, s: &spec::Spec, v: f32) -> f32 {
    if w[4] >= 1.0 || corners.iter().all(|c| c.is_empty()) {
        return v;
    }
    let home = s.norm(v);
    let part = |c: usize| if c < 4 { corners[c].get(j).copied().filter(|v| !v.is_nan()).unwrap_or(home) } else { home };
    let n = if s.is_choice() { part(heaviest(w)) } else { (0..5).map(|c| w[c] * part(c)).sum() };
    if (n - home).abs() > 1e-6 {
        s.value(n)
    } else {
        v
    }
}

/// Knob values both threads can touch.
pub struct Knobs(Vec<AtomicU32>);

impl Knobs {
    pub fn new(v: &[f32]) -> Self {
        Self(v.iter().map(|x| AtomicU32::new(x.to_bits())).collect())
    }
    pub fn get(&self, i: usize) -> f32 {
        self.0.get(i).map_or(0.0, |x| f32::from_bits(x.load(Ordering::Relaxed)))
    }
    pub fn set(&self, i: usize, v: f32) {
        if let Some(x) = self.0.get(i) {
            x.store(v.to_bits(), Ordering::Relaxed);
        }
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// What a sound in the matrix moves at every sample instead of once a tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fast {
    Cutoff(usize),
    Level(usize),
    /// An oscillator, and the semitones of the whole knob.
    Pitch(usize, f32),
}

impl Fast {
    fn of(i: usize, wavetable: impl Fn(usize) -> bool) -> Option<Self> {
        for k in 0..spec::FILTERS {
            if i == spec::filter(k, spec::f::CUTOFF) {
                return Some(Self::Cutoff(k));
            }
        }
        for k in 0..OSCS {
            let at = |f: usize| i == spec::osc(k, f);
            let range = || spec::specs()[i].max - spec::specs()[i].min;
            if at(spec::o::LEVEL) {
                return Some(Self::Level(k));
            } else if at(spec::o::COARSE) && wavetable(k) {
                return Some(Self::Pitch(k, range()));
            } else if at(spec::o::FINE) && wavetable(k) {
                return Some(Self::Pitch(k, range() / 100.0));
            }
        }
        None
    }
}

pub struct Program {
    pub oscs: [OscSource; OSCS],
    pub noise: Option<Arc<Sample>>,
    pub sub: Arc<Wavetable>,
    pub lfos: Vec<LfoTable>,
    pub routes: Vec<Route>,
    /// The parameters some route moves.
    pub targets: Vec<usize>,
    pub fx_targets: Vec<FxTarget>,
    pub racks: [Vec<ModuleRun>; 3],
    /// 257 points each.
    pub velocity: Vec<f32>,
    pub keys: Vec<f32>,
    pub arp_notes: Vec<ArpNote>,
    pub arp_beats: f32,
    pub morph: Option<Morph>,
    /// What voices with spectral oscillators borrow.
    pub spectral: Vec<Box<Spectral>>,
    /// Files that weren't found and what plays instead.
    pub missing: Vec<String>,
}

/// The macros and the morph pad move first, then the amounts, then the rest.
pub fn stage(i: usize) -> u8 {
    if (spec::MACRO..spec::MACRO + spec::MACROS).contains(&i) || (spec::EXTRA..spec::EXTRA + 2).contains(&i) {
        0
    } else if i >= spec::AMOUNT {
        1
    } else {
        2
    }
}

/// Reads a 257-point lookup at 0..1.
#[inline]
pub fn look(t: &[f32], x: f32) -> f32 {
    let p = x.clamp(0.0, 1.0) * 256.0;
    let i = (p as usize).min(255);
    t[i] + (t[i + 1] - t[i]) * (p - i as f32)
}

fn shared_sub() -> Arc<Wavetable> {
    static T: std::sync::OnceLock<Arc<Wavetable>> = std::sync::OnceLock::new();
    T.get_or_init(|| Arc::new(sub_table())).clone()
}

/// A slow-moving knob (0..1) as seconds.
fn slew(v: f32) -> f32 {
    2.0 * v * v
}

impl Program {
    /// Prepares a patch for an engine whose effects run at `rate`.
    pub fn new(p: &Patch, rate: f32) -> Self {
        let mut missing: Vec<String> = Vec::new();
        let mut miss = |m: Option<String>| {
            if let Some(m) = m {
                if !missing.contains(&m) {
                    missing.push(m);
                }
            }
        };
        let morph = Morph::new(p);
        let used = |i: usize| i == 0 || p.values[spec::osc(i, spec::o::ON)] > 0.5 || morph.as_ref().is_some_and(|m| m.any_on(spec::osc(i, spec::o::ON)));
        let oscs = std::array::from_fn(|i| {
            let kind = OscKind::at(p.values[spec::osc(i, spec::o::KIND)]);
            let table = library::table(&p.waves[i]);
            if used(i) && kind == OscKind::Wavetable {
                miss(table.missing);
            }
            let sample = library::sample(&p.samples[i]).map(|f| {
                if used(i) && !matches!(kind, OscKind::Wavetable | OscKind::Multisample) {
                    miss(f.missing);
                }
                f.item
            });
            let set = (kind == OscKind::Multisample).then(|| library::multi(&p.multis[i])).flatten().map(|f| {
                if used(i) {
                    miss(f.missing);
                }
                f.item
            });
            OscSource { table: table.item, sample, set, multi: p.multis[i].clone(), remap: std::array::from_fn(|k| p.remaps[i][k].table(256)), mask: if p.masks[i] == Patch::open() { Vec::new() } else { p.masks[i].table(256) } }
        });
        let noise = library::noise(&p.noise).map(|f| {
            if p.get("noise_on") > 0.5 && p.get("noise_kind") >= 3.5 && p.get("noise_level") > 0.0 {
                miss(f.missing);
            }
            f.item
        });
        // room for those the voices give back too
        let mut spectral = Vec::with_capacity(POOL * OSCS);
        for i in 0..OSCS {
            if used(i) && OscKind::at(p.values[spec::osc(i, spec::o::KIND)]) == OscKind::Spectral {
                spectral.extend((0..POOL).map(|_| Box::new(Spectral::new())));
            }
        }
        let mut targets = Vec::new();
        let mut fx_targets: Vec<FxTarget> = Vec::new();
        let mut routes: Vec<Route> = Vec::new();
        for (slot, s) in p.slots.iter().enumerate() {
            if !s.used() || s.off {
                continue;
            }
            let (to, stage) = match s.dest {
                Dest::None => continue,
                Dest::Param(i) => {
                    let k = targets.iter().position(|t| *t == i).unwrap_or_else(|| {
                        targets.push(i);
                        targets.len() - 1
                    });
                    (Target::Param(k), stage(i))
                }
                Dest::Fx { uid, param } => {
                    let Some((rack, module)) = p.racks.iter().enumerate().find_map(|(r, l)| l.iter().position(|m| m.uid == uid).map(|m| (r, m))) else { continue };
                    let k = fx_targets.iter().position(|t| (t.rack, t.module, t.param) == (rack, module, param)).unwrap_or_else(|| {
                        fx_targets.push(FxTarget { rack, module, param });
                        fx_targets.len() - 1
                    });
                    (Target::Fx(k), 2)
                }
            };
            let fast = match s.dest {
                Dest::Param(i) if s.src.is_sound() && s.rise <= 0.0 && s.fall <= 0.0 => Fast::of(i, |k| OscKind::at(p.values[spec::osc(k, spec::o::KIND)]) == OscKind::Wavetable),
                _ => None,
            };
            routes.push(Route {
                fast,
                slot,
                src: s.src,
                aux: s.aux,
                aux_inverted: s.aux_inverted,
                bipolar: s.bipolar,
                curve: s.curve.clamp(-1.0, 1.0) * 0.5,
                aux_curve: s.aux_curve.clamp(-1.0, 1.0) * 0.5,
                shape: s.shape.as_ref().map_or(Vec::new(), |c| c.table(256)),
                aux_shape: s.aux_shape.as_ref().map_or(Vec::new(), |c| c.table(256)),
                rise: slew(s.rise),
                fall: slew(s.fall),
                to,
                stage,
            });
        }
        routes.sort_by_key(|r| r.stage);
        let racks = std::array::from_fn(|r| {
            p.racks[r]
                .iter()
                .map(|m| {
                    let knobs = Arc::new(Knobs::new(&m.values));
                    ModuleRun { uid: m.uid, kind: m.kind, on: m.on, branches: m.branches, unit: crate::fx::unit(m, rate), stamp: crate::fx::stamp(m), glue: Glue::new(m.kind, rate), knobs, corners: if m.kind == FxKind::Convolve { Default::default() } else { fx_corners(p, m) } }
                })
                .collect()
        });
        Self {
            oscs,
            noise,
            sub: shared_sub(),
            lfos: p.lfos.iter().map(LfoTable::new).collect(),
            routes,
            targets,
            fx_targets,
            racks,
            velocity: p.velocity.table(256),
            keys: p.keys.table(256),
            arp_notes: p.arp_notes.clone(),
            arp_beats: p.arp_beats,
            morph,
            spectral,
            missing,
        }
    }

    /// Takes over the running effects of the program before it, so tails
    /// carry on through an edit elsewhere.
    pub fn adopt(&mut self, old: &mut Program) {
        for m in self.racks.iter_mut().flatten() {
            for o in old.racks.iter_mut().flatten() {
                if o.uid == m.uid && o.kind == m.kind && o.stamp == m.stamp {
                    std::mem::swap(&mut m.unit, &mut o.unit);
                    std::mem::swap(&mut m.glue, &mut o.glue);
                    break;
                }
            }
        }
    }
}
