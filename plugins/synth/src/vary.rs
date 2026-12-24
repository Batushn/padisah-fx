//! New sounds out of the one that is there, for the corners of the morph
//! pad. Each corner leans its own way (brighter, softer, moving, rougher),
//! the dice do the rest. What makes a sound playable stays as it is: its
//! pitch, its routing, what the keys do, and how loud it is, which is
//! checked by playing it.

use crate::engine::{Synth, Transport};
use crate::fx::spec::{FxKind, LEVEL, MIX};
use crate::names::{FilterKind, LfoKind, OscKind, Warp};
use crate::patch::{Corner, Patch, Src};
use crate::program::Program;
use crate::spec::{self, e, env, f, filter, g, l, lfo, n, o, osc, s, AMOUNT, ENVS, FILTERS, LFOS, NOISE, OSCS, SUB};

/// Which way each corner leans, in the order of [`Patch::corners`].
pub const LEANS: [&str; 4] = ["Brighter", "Softer", "Moving", "Rougher"];
pub const PARTS: [&str; 6] = ["Oscillators", "Filters", "Envelopes", "LFOs", "Matrix", "Effects"];

#[derive(Clone, Copy, Debug)]
pub struct Dice {
    pub seed: u32,
    /// 0..1, how far from home.
    pub far: f32,
    /// By [`PARTS`]: what may change.
    pub parts: [bool; 6],
}

struct Rng(u32);

impl Rng {
    /// 0..1
    fn one(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32
    }
    /// -1..1
    fn both(&mut self) -> f32 {
        self.one() * 2.0 - 1.0
    }
    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[(self.one() * of.len() as f32) as usize % of.len()]
    }
}

/// The sound of a corner, as loud as the patch itself. `None` if the dice
/// only found silence.
pub fn corner(p: &Patch, which: usize, dice: &Dice) -> Option<Corner> {
    let home = loudness(p);
    for turn in 0..4u32 {
        let mut rng = Rng((dice.seed ^ (which as u32 + 1).wrapping_mul(0x9e37_79b9) ^ turn.wrapping_mul(0x85eb_ca6b)) | 1);
        for _ in 0..4 {
            rng.one();
        }
        let mut q = roll(p, which, dice, &mut rng);
        let here = loudness(&q);
        if here.0 < home.0 - 26.0 && here.0 < -40.0 || !here.0.is_finite() {
            continue;
        }
        // as loud as home, and no closer to the top than that
        let gain = 10f32.powf((home.0 - here.0).clamp(-24.0, 6.0) / 20.0).min(home.1.max(0.7) * 1.2 / here.1.max(1e-4));
        let amp = q.values[g::AMP] * gain;
        q.put(g::AMP, amp);
        return Some(Corner::off(p, &q, LEANS[which]));
    }
    None
}

fn roll(p: &Patch, which: usize, dice: &Dice, rng: &mut Rng) -> Patch {
    let mut q = p.clone();
    q.corners = Default::default();
    let [bright, soft, moving, rough] = std::array::from_fn(|i| (i == which) as u8 as f32);
    let far = dice.far.clamp(0.0, 1.0);
    let specs = spec::specs();
    // moves a knob by up to `wide` of its travel, leaning by `lean` (-1..1)
    let nudge = |q: &mut Patch, rng: &mut Rng, i: usize, wide: f32, lean: f32| {
        // not everything at once, or all corners end up the same mush
        if lean == 0.0 && rng.one() > 0.35 + 0.4 * far {
            return;
        }
        let s = &specs[i];
        let n = s.norm(q.values[i]) + far * wide * (0.75 * lean + 0.55 * rng.both());
        q.put(i, s.value(n.clamp(0.0, 1.0)));
    };

    if dice.parts[0] {
        for i in (0..OSCS).filter(|i| p.values[osc(*i, o::ON)] > 0.5) {
            let kind = OscKind::at(p.values[osc(i, o::KIND)]);
            if kind == OscKind::Wavetable {
                nudge(&mut q, rng, osc(i, o::POS), 0.5, 0.4 * (bright + rough) - 0.4 * soft);
            }
            for (w, a) in [(o::WARP1, o::AMT1), (o::WARP2, o::AMT2)] {
                if q.values[osc(i, w)] > 0.0 {
                    nudge(&mut q, rng, osc(i, a), 0.45, 0.7 * rough + 0.3 * bright - 0.6 * soft);
                } else if kind == OscKind::Wavetable && w == o::WARP1 && rng.one() < far * (0.35 + 0.55 * (rough + bright)) {
                    let one = if rough > 0.0 { rng.pick(&[Warp::Tube, Warp::SinFold, Warp::LinFold, Warp::Diode1, Warp::Sync, Warp::TapeSat]) } else { rng.pick(&[Warp::Sync, Warp::BendPos, Warp::BendNeg, Warp::Pwm, Warp::AsymPos, Warp::AsymNeg, Warp::SelfPd]) };
                    q.values[osc(i, w)] = one.index() as f32;
                    q.put(osc(i, a), far * (0.15 + 0.4 * rng.one()));
                }
            }
            if q.values[osc(i, o::UNISON)] > 1.5 {
                nudge(&mut q, rng, osc(i, o::DETUNE), 0.25, 0.3 * (rough + moving));
                nudge(&mut q, rng, osc(i, o::BLEND), 0.3, 0.0);
            }
            nudge(&mut q, rng, osc(i, o::WIDTH), 0.2, 0.3 * moving);
            nudge(&mut q, rng, osc(i, o::LEVEL), 0.25, 0.0);
            if kind == OscKind::Granular {
                nudge(&mut q, rng, osc(i, o::DENSITY), 0.25, 0.4 * moving);
                nudge(&mut q, rng, osc(i, o::GRAIN), 0.2, 0.0);
            }
        }
        if p.values[NOISE + n::ON] > 0.5 {
            nudge(&mut q, rng, NOISE + n::LEVEL, 0.25, 0.4 * rough - 0.5 * soft);
            nudge(&mut q, rng, NOISE + n::COLOR, 0.35, 0.4 * bright - 0.4 * soft);
        }
        if p.values[SUB + s::ON] > 0.5 {
            nudge(&mut q, rng, SUB + s::LEVEL, 0.2, 0.4 * soft);
        }
    }

    if dice.parts[1] {
        for i in (0..FILTERS).filter(|i| p.values[filter(*i, f::ON)] > 0.5) {
            // turned around for one that cuts the lows
            let kind = FilterKind::at(p.values[filter(i, f::KIND)]);
            let low = if (FilterKind::H6..=FilterKind::H24).contains(&kind) { -1.0 } else { 1.0 };
            nudge(&mut q, rng, filter(i, f::CUTOFF), 0.25, low * (0.9 * bright - 0.9 * soft + 0.3 * rough));
            nudge(&mut q, rng, filter(i, f::RESO), 0.3, 0.3 * (moving + bright) - 0.3 * soft);
            nudge(&mut q, rng, filter(i, f::DRIVE), 0.45, 0.8 * rough - 0.4 * soft);
            nudge(&mut q, rng, filter(i, f::VAR), 0.3, 0.0);
        }
    }

    if dice.parts[2] {
        for i in 0..ENVS {
            if i > 0 && !uses(p, Src::env(i)) {
                continue;
            }
            // the long end of these knobs is very long
            nudge(&mut q, rng, env(i, e::ATTACK), 0.12, 0.9 * soft - 0.5 * (rough + bright));
            nudge(&mut q, rng, env(i, e::DECAY), 0.12, 0.0);
            nudge(&mut q, rng, env(i, e::RELEASE), 0.12, 0.6 * soft);
            if q.values[env(i, e::SUSTAIN)] > 0.0 {
                nudge(&mut q, rng, env(i, e::SUSTAIN), 0.3, 0.0);
            }
            nudge(&mut q, rng, env(i, e::CURVE_D), 0.2, 0.0);
        }
    }

    if dice.parts[3] {
        for i in (0..LFOS).filter(|i| uses(p, Src::lfo(*i)) || uses(p, Src(40 + *i as u8)) && *i < 9) {
            nudge(&mut q, rng, lfo(i, l::RATE), 0.16, 0.8 * moving - 0.5 * soft);
            nudge(&mut q, rng, lfo(i, l::PHASE), 0.5, 0.0);
            if LfoKind::at(p.values[lfo(i, l::KIND)]) != LfoKind::Path {
                nudge(&mut q, rng, lfo(i, l::SMOOTH), 0.3, 0.4 * soft);
            }
        }
    }

    if dice.parts[4] {
        for (i, line) in p.slots.iter().enumerate().filter(|(_, s)| s.used()) {
            // what shapes the pitch stays in tune
            let pitch = matches!(line.dest, crate::patch::Dest::Param(k) if k < g::POLY || (0..OSCS).any(|c| (osc(c, o::OCT)..=osc(c, o::COARSE)).contains(&k)));
            if pitch {
                continue;
            }
            let much = 1.0 + far * (0.6 * rng.both() + 0.8 * moving - 0.3 * soft);
            let flip = if rng.one() < 0.2 * far * moving { -1.0 } else { 1.0 };
            q.put(AMOUNT + i, p.values[AMOUNT + i] * much * flip);
        }
    }

    if dice.parts[5] {
        for m in q.racks.iter_mut().flatten().filter(|m| m.on && m.kind.branches() == 0 && !matches!(m.kind, FxKind::Utility | FxKind::Eq | FxKind::PadisahLimiter | FxKind::PadisahEq)) {
            let space = matches!(m.kind, FxKind::Reverb | FxKind::PadisahReverb | FxKind::Delay | FxKind::PadisahDelay | FxKind::Chorus | FxKind::Phaser | FxKind::Flanger | FxKind::Hyper | FxKind::Convolve);
            let dirt = matches!(m.kind, FxKind::Distortion | FxKind::PadisahSaturator);
            for (k, q) in m.kind.params().iter().enumerate() {
                let id = q.spec.id.trim_start_matches("p_");
                // nothing that only changes how loud it is, or needs to be exact
                if q.spec.is_choice() || k == LEVEL || ["output", "makeup", "ceiling", "gain", "thresh", "threshold", "ratio", "level", "freeze", "hold", "left", "right", "off_l", "off_r", "time", "pitch", "shift", "xfreq"].contains(&id) {
                    continue;
                }
                let lean = match (k == MIX || id == "mix" || id == "drive", space, dirt) {
                    (true, true, _) => 0.7 * moving + 0.5 * soft - 0.4 * rough,
                    (true, _, true) => 0.9 * rough - 0.7 * soft,
                    _ => 0.0,
                };
                // an effect that is there stays there
                let least = if k == MIX { q.spec.norm(m.values[k]).min(0.08) } else { 0.0 };
                if lean == 0.0 && rng.one() > 0.3 + 0.3 * far {
                    continue;
                }
                let n = q.spec.norm(m.values[k]) + far * 0.3 * (0.75 * lean + 0.5 * rng.both());
                m.values[k] = q.spec.value(n.clamp(least, 1.0));
            }
        }
    }
    q
}

fn uses(p: &Patch, src: Src) -> bool {
    p.slots.iter().any(|s| s.used() && !s.off && (s.src == src || s.aux == src))
}

/// Loudness in dB, lows counting less as they do for ears, and the peak.
fn loudness(p: &Patch) -> (f32, f32) {
    const RATE: f32 = 44100.0;
    let mut s = Synth::new(RATE, Box::new(Program::new(p, RATE)));
    p.values.iter().enumerate().for_each(|(i, v)| s.jump(i, *v));
    s.set_transport(Transport { tempo: 120.0, beat: Some(0.0), playing: true });
    let keys: &[u8] = if p.get("mono") > 0.5 { &[41] } else { &[48, 55, 64] };
    keys.iter().for_each(|k| s.note_on(*k, 0, -1, 0.8));
    let (mut l, mut r) = ([0.0f32; 441], [0.0f32; 441]);
    let (mut sum, mut peak, mut low, mut all) = (0.0f32, 0.0f32, [0.0f32; 2], 0);
    for i in 0..90 {
        if i == 65 {
            keys.iter().for_each(|k| s.note_off(*k, 0, -1, 0.0));
        }
        s.process(&mut l, &mut r);
        for (a, b) in l.iter().zip(&r) {
            for (x, low) in [a, b].into_iter().zip(&mut low) {
                *low += (x - *low) * 0.02;
                sum += (x - *low) * (x - *low);
                peak = peak.max(x.abs());
            }
            all += 2;
        }
    }
    (10.0 * (sum / all as f32).max(1e-12).log10(), peak)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_differ_and_stay_playable() {
        let names = ["Festival Stack", "Frozen Choir", "House Organ", "Trance Gate"];
        std::thread::scope(|t| {
            for name in names {
                t.spawn(move || {
                    let p = crate::presets::list().iter().find(|f| f.name == name).unwrap().patch();
                    let home = loudness(&p);
                    let dice = Dice { seed: 7, far: 0.7, parts: [true; 6] };
                    for i in 0..4 {
                        let c = corner(&p, i, &dice).unwrap_or_else(|| panic!("{name}: {} is silent", LEANS[i]));
                        let changed = (0..spec::COUNT).filter(|k| c.values[*k].is_some()).count();
                        assert!(changed > 5, "{name}: only {changed} knobs");
                        for k in [osc(0, o::OCT), osc(0, o::SEMI), osc(0, o::FINE), g::VOLUME, g::POLY, spec::route(0, 0)] {
                            assert_eq!(c.values[k], None, "{name}: {}", spec::specs()[k].id);
                        }
                        let mut q = p.clone();
                        q.corners = Default::default();
                        q.corners[1] = Some(c);
                        let there = loudness(&q.morphed(1.0, 1.0));
                        assert!((there.0 - home.0).abs() < 7.0 && there.1 < 1.3, "{name}, {}: {there:?} against {home:?}", LEANS[i]);
                    }
                    // nothing it wasn't allowed to touch
                    let c = corner(&p, 0, &Dice { parts: [false, true, false, false, false, false], ..dice }).unwrap();
                    assert!((0..spec::COUNT).all(|k| c.values[k].is_none() || k == g::AMP || (spec::FILTER..spec::ENV).contains(&k)));
                });
            }
        });
    }
}
