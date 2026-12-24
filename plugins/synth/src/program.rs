//! A patch made ready to play: everything the audio thread needs that takes
//! work or memory to prepare. Built away from it and swapped in whole.

use crate::engine::lfo::LfoTable;
use crate::engine::osc::{sub_table, OscSource};
use crate::engine::spectral::Spectral;
use crate::engine::POOL;
use crate::fx::{spec::FxKind, Glue, Unit};
use crate::library;
use crate::names::OscKind;
use crate::patch::{ArpNote, Dest, Patch, Src};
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
    /// What voices with spectral oscillators borrow.
    pub spectral: Vec<Box<Spectral>>,
    /// Files that weren't found and what plays instead.
    pub missing: Vec<String>,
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
        let used = |i: usize| p.values[spec::osc(i, spec::o::ON)] > 0.5 || i == 0;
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
                    let stage = if (spec::MACRO..spec::MACRO + spec::MACROS).contains(&i) {
                        0
                    } else if i >= spec::AMOUNT {
                        1
                    } else {
                        2
                    };
                    (Target::Param(k), stage)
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
                    ModuleRun { uid: m.uid, kind: m.kind, on: m.on, branches: m.branches, unit: crate::fx::unit(m, rate), stamp: crate::fx::stamp(m), glue: Glue::new(m.kind, rate), knobs }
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
