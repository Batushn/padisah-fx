//! The parameter table. Every number of a patch that can be turned or
//! modulated is one entry of a flat array: the plugin exposes the entries to
//! the host, presets name them by id, and the matrix points at them by index.
//!
//! Modulation happens on the knob, not on the value: an amount of 20% moves
//! any control by a fifth of its travel, whatever its law. [`Spec::norm`]
//! and [`Spec::value`] go between the two.

use crate::names::*;
use std::sync::OnceLock;

/// How a knob position (0..1) becomes a value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Law {
    Lin,
    /// `min + (max - min) * n^p`.
    Pow(f32),
}

/// How a value reads on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Show {
    /// Decimals and a unit.
    Num(u8, &'static str),
    /// 0..1 as percent.
    Percent,
    /// An amplitude of `value^power * scale`, in dB.
    Level(f32, f32),
    /// Seconds.
    Time,
    /// The filter cutoff law, in Hz.
    Cutoff,
    /// Percent of left or right.
    Pan,
    Choice(&'static [&'static str]),
    Toggle,
    ArpRate,
    /// A key, by name; the middle C is C4.
    Key,
}

const KEYS: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

#[derive(Clone, Debug)]
pub struct Spec {
    pub id: String,
    pub name: String,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub law: Law,
    pub show: Show,
    /// Whole numbers only.
    pub step: bool,
}

impl Spec {
    #[inline]
    pub fn norm(&self, v: f32) -> f32 {
        let n = ((v - self.min) / (self.max - self.min)).clamp(0.0, 1.0);
        match self.law {
            Law::Lin => n,
            Law::Pow(p) => n.powf(1.0 / p),
        }
    }

    #[inline]
    pub fn value(&self, n: f32) -> f32 {
        let n = n.clamp(0.0, 1.0);
        let n = match self.law {
            Law::Lin => n,
            Law::Pow(p) => {
                if p == 2.0 {
                    n * n
                } else if p == 4.0 {
                    let q = n * n;
                    q * q
                } else if p == 5.0 {
                    let q = n * n;
                    q * q * n
                } else {
                    n.powf(p)
                }
            }
        };
        let v = self.min + (self.max - self.min) * n;
        if self.step {
            v.round()
        } else {
            v
        }
    }

    pub fn is_choice(&self) -> bool {
        matches!(self.show, Show::Choice(_) | Show::Toggle)
    }

    pub fn format(&self, v: f32) -> String {
        match self.show {
            Show::Num(d, unit) => format!("{v:.0$}{unit}", d as usize),
            Show::Percent => format!("{:.0}%", v * 100.0),
            Show::Level(p, scale) => {
                let a = v.max(0.0).powf(p) * scale;
                if a < 1e-5 {
                    "-inf dB".into()
                } else {
                    format!("{:.1} dB", 20.0 * a.log10())
                }
            }
            Show::Time => {
                if v < 0.01 {
                    format!("{:.1} ms", v * 1000.0)
                } else if v < 1.0 {
                    format!("{:.0} ms", v * 1000.0)
                } else {
                    format!("{v:.2} s")
                }
            }
            Show::Cutoff => {
                let hz = cutoff_hz(v);
                if hz >= 1000.0 {
                    format!("{:.2} kHz", hz / 1000.0)
                } else {
                    format!("{hz:.0} Hz")
                }
            }
            Show::Pan => {
                if v.abs() < 0.5 {
                    "Center".into()
                } else if v < 0.0 {
                    format!("{:.0}% L", -v * 2.0)
                } else {
                    format!("{:.0}% R", v * 2.0)
                }
            }
            Show::Choice(names) => names.get(v.round().max(0.0) as usize).copied().unwrap_or("?").into(),
            Show::Toggle => if v >= 0.5 { "On" } else { "Off" }.into(),
            Show::ArpRate => arp_division(v).1.into(),
            Show::Key => {
                let k = v.round().max(0.0) as i32;
                format!("{}{}", KEYS[k as usize % 12], k / 12 - 1)
            }
        }
    }

    /// Reads what [`Spec::format`] writes (and plain numbers).
    pub fn parse(&self, text: &str) -> Option<f32> {
        let t = text.trim();
        if let Show::Choice(names) = self.show {
            return names.iter().position(|n| n.eq_ignore_ascii_case(t)).map(|i| i as f32);
        }
        if self.show == Show::Toggle {
            return match t.to_ascii_lowercase().as_str() {
                "on" | "1" | "true" => Some(1.0),
                "off" | "0" | "false" => Some(0.0),
                _ => None,
            };
        }
        if self.show == Show::ArpRate {
            return ARP_DIVISIONS.iter().find(|d| d.2 == t).map(|d| d.0);
        }
        if self.show == Show::Key {
            if let Some((name, octave)) = t.find(|c: char| c.is_ascii_digit() || c == '-').map(|i| t.split_at(i)).filter(|(n, _)| !n.is_empty()) {
                let k = KEYS.iter().position(|k| k.eq_ignore_ascii_case(name))?;
                return Some((k as f32 + 12.0 * (octave.parse::<f32>().ok()? + 1.0)).clamp(self.min, self.max));
            }
        }
        if matches!(self.show, Show::Level(..)) && t.starts_with("-inf") {
            return Some(0.0);
        }
        if t.eq_ignore_ascii_case("center") {
            return Some(0.0);
        }
        let end = t.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))).unwrap_or(t.len());
        let x: f32 = t[..end].parse().ok()?;
        let unit = t[end..].trim().to_ascii_lowercase();
        let v = match self.show {
            Show::Percent => x / 100.0,
            Show::Level(p, scale) => (10f32.powf(x / 20.0) / scale).powf(1.0 / p),
            Show::Time => {
                if unit.starts_with('s') {
                    x
                } else {
                    x / 1000.0
                }
            }
            Show::Cutoff => cutoff_knob(if unit.starts_with('k') { x * 1000.0 } else { x }),
            Show::Pan => {
                if unit.ends_with('l') {
                    -x / 2.0
                } else {
                    x / 2.0
                }
            }
            _ => x,
        };
        Some(v.clamp(self.min, self.max))
    }
}

/// The lowest cutoff, MIDI note 0.
const CUTOFF_MIN: f32 = 8.1757;
const CUTOFF_MAX: f32 = 22050.0;

/// A stored cutoff (0..1) in Hz: a plain exponential from note 0 to 22 kHz.
#[inline]
pub fn cutoff_hz(n: f32) -> f32 {
    CUTOFF_MIN * (n * (CUTOFF_MAX / CUTOFF_MIN).ln()).exp()
}

/// How much higher a cutoff gets when its knob moves by `n`.
#[inline]
pub fn cutoff_ratio(n: f32) -> f32 {
    (n * (CUTOFF_MAX / CUTOFF_MIN).ln()).exp()
}

/// How far the knob of a filter that tracks the keys goes along: all the way
/// down the filter closes at the note itself.
#[inline]
pub fn follow(note: f32) -> f32 {
    note / (12.0 * (CUTOFF_MAX / CUTOFF_MIN).log2())
}

#[inline]
pub fn cutoff_knob(hz: f32) -> f32 {
    ((hz / CUTOFF_MIN).ln() / (CUTOFF_MAX / CUTOFF_MIN).ln()).clamp(0.0, 1.0)
}

/// Knob centre, length in beats and name of the arpeggiator's divisions.
const ARP_DIVISIONS: &[(f32, f32, &str)] = &[
    (0.0, 4.0, "1 bar"),
    (0.15, 2.0, "1/2"),
    (0.275, 1.0, "1/4"),
    (0.39, 0.5, "1/8"),
    (0.5, 0.25, "1/16"),
    (0.6125, 0.125, "1/32"),
    (0.8, 0.0625, "1/64"),
];

/// The arpeggiator's rate knob: beats per step and the division's name.
pub fn arp_division(knob: f32) -> (f32, &'static str) {
    let i = [0.09, 0.2125, 0.3375, 0.4375, 0.5625, 0.6625].iter().position(|b| knob < *b).unwrap_or(6);
    (ARP_DIVISIONS[i].1, ARP_DIVISIONS[i].2)
}

/// Fields of an oscillator, as offsets from [`osc`].
pub mod o {
    pub const ON: usize = 0;
    pub const KIND: usize = 1;
    pub const LEVEL: usize = 2;
    pub const PAN: usize = 3;
    pub const OCT: usize = 4;
    pub const SEMI: usize = 5;
    pub const FINE: usize = 6;
    pub const COARSE: usize = 7;
    pub const TRACK: usize = 8;
    pub const UNISON: usize = 9;
    pub const DETUNE: usize = 10;
    pub const BLEND: usize = 11;
    pub const WIDTH: usize = 12;
    pub const RANGE: usize = 13;
    pub const MODE: usize = 14;
    pub const STACK: usize = 15;
    pub const POS: usize = 16;
    pub const SMOOTH: usize = 17;
    pub const PHASE: usize = 18;
    pub const RAND: usize = 19;
    pub const WARP1: usize = 20;
    pub const AMT1: usize = 21;
    pub const VAR1: usize = 22;
    pub const WARP2: usize = 23;
    pub const AMT2: usize = 24;
    pub const VAR2: usize = 25;
    pub const SPREAD1: usize = 26;
    pub const SPREAD2: usize = 27;
    pub const SPAN: usize = 28;
    pub const START: usize = 29;
    pub const END: usize = 30;
    pub const REVERSE: usize = 31;
    pub const LOOP: usize = 32;
    pub const LOOP_START: usize = 33;
    pub const LOOP_END: usize = 34;
    pub const LOOP_FADE: usize = 35;
    pub const SCAN: usize = 36;
    pub const SCAN_POS: usize = 37;
    pub const SCAN_KEY: usize = 38;
    pub const DENSITY: usize = 39;
    pub const GRAIN: usize = 40;
    pub const WINDOW: usize = 41;
    pub const WINDOW_AMT: usize = 42;
    pub const WINDOW_SKEW: usize = 43;
    pub const R_OFFSET: usize = 44;
    pub const R_DIR: usize = 45;
    pub const R_PITCH: usize = 46;
    pub const R_LENGTH: usize = 47;
    pub const R_PAN: usize = 48;
    pub const R_GAIN: usize = 49;
    pub const FREQ_LO: usize = 50;
    pub const FREQ_HI: usize = 51;
    pub const SFLT_SHIFT: usize = 52;
    pub const SFLT_MIX: usize = 53;
    pub const UNI_START: usize = 54;
    /// The band's edges: soft ones, and after the warps.
    pub const BAND_SOFT: usize = 55;
    pub const BAND_LATE: usize = 56;
    /// Added to the frequency, the same for every key.
    pub const HZ: usize = 57;
    pub const LEN: usize = 58;
}

/// Noise oscillator.
pub mod n {
    pub const ON: usize = 0;
    pub const LEVEL: usize = 1;
    pub const PAN: usize = 2;
    pub const KIND: usize = 3;
    pub const COLOR: usize = 4;
    pub const FINE: usize = 5;
    pub const START: usize = 6;
    pub const RAND: usize = 7;
    pub const ONE_SHOT: usize = 8;
    pub const TRACK: usize = 9;
    pub const LEN: usize = 10;
}

/// Sub oscillator.
pub mod s {
    pub const ON: usize = 0;
    pub const LEVEL: usize = 1;
    pub const PAN: usize = 2;
    pub const SHAPE: usize = 3;
    pub const OCT: usize = 4;
    pub const COARSE: usize = 5;
    pub const TRACK: usize = 6;
    pub const LEN: usize = 7;
}

/// Voice filters.
pub mod f {
    pub const ON: usize = 0;
    pub const KIND: usize = 1;
    pub const CUTOFF: usize = 2;
    pub const RESO: usize = 3;
    pub const DRIVE: usize = 4;
    pub const VAR: usize = 5;
    pub const MIX: usize = 6;
    pub const LEVEL: usize = 7;
    pub const PAN: usize = 8;
    pub const TRACK: usize = 9;
    pub const LEN: usize = 10;
}

/// Envelopes.
pub mod e {
    pub const ATTACK: usize = 0;
    pub const HOLD: usize = 1;
    pub const DECAY: usize = 2;
    pub const SUSTAIN: usize = 3;
    pub const RELEASE: usize = 4;
    pub const CURVE_A: usize = 5;
    pub const CURVE_D: usize = 6;
    pub const CURVE_R: usize = 7;
    pub const LEN: usize = 8;
}

/// LFOs.
pub mod l {
    pub const KIND: usize = 0;
    pub const MODE: usize = 1;
    pub const SYNC: usize = 2;
    pub const RATE: usize = 3;
    pub const DOTTED: usize = 4;
    pub const TRIPLET: usize = 5;
    pub const X10: usize = 6;
    pub const PHASE: usize = 7;
    pub const DELAY: usize = 8;
    pub const RISE: usize = 9;
    pub const SMOOTH: usize = 10;
    pub const MONO: usize = 11;
    pub const LEN: usize = 12;
}

/// Routing of a source: the three oscillators, noise, sub, the two filters.
pub mod r {
    pub const TO: usize = 0;
    pub const BALANCE: usize = 1;
    pub const BUS1: usize = 2;
    pub const BUS2: usize = 3;
    /// Whether envelope 1 shapes what goes out here. A sampled instrument
    /// that comes with an envelope of its own can do without.
    pub const ENV: usize = 4;
    pub const LEN: usize = 5;
}

/// Everything global.
pub mod g {
    pub const VOLUME: usize = 0;
    pub const AMP: usize = 1;
    pub const TRANSPOSE: usize = 2;
    pub const TUNING: usize = 3;
    pub const POLY: usize = 4;
    pub const MONO: usize = 5;
    pub const LEGATO: usize = 6;
    pub const GLIDE: usize = 7;
    pub const GLIDE_CURVE: usize = 8;
    pub const GLIDE_ALWAYS: usize = 9;
    pub const GLIDE_SCALED: usize = 10;
    pub const BEND_UP: usize = 11;
    pub const BEND_DOWN: usize = 12;
    pub const DIRECT: usize = 13;
    pub const BUS1: usize = 14;
    pub const BUS2: usize = 15;
    pub const BUS1_TO: usize = 16;
    pub const BUS2_TO: usize = 17;
    pub const ENV_TIME: usize = 18;
    pub const LFO_TIME: usize = 19;
    pub const R_PAN: usize = 20;
    pub const R_DETUNE: usize = 21;
    pub const R_ENV: usize = 22;
    pub const R_CUTOFF: usize = 23;
    pub const SWING: usize = 24;
    pub const ONE_PER_NOTE: usize = 25;
    pub const LEN: usize = 26;
}

/// Arpeggiator.
pub mod a {
    pub const ON: usize = 0;
    pub const SHAPE: usize = 1;
    pub const RATE: usize = 2;
    pub const DOTTED: usize = 3;
    pub const TRIPLET: usize = 4;
    pub const GATE: usize = 5;
    pub const RANGE: usize = 6;
    pub const SHIFT: usize = 7;
    pub const OFFSET: usize = 8;
    pub const REPEATS: usize = 9;
    pub const CHANCE: usize = 10;
    pub const RETRIG: usize = 11;
    pub const LATCH: usize = 12;
    pub const VELO: usize = 13;
    pub const VELO_TO: usize = 14;
    /// The keys it takes; the others play as they are.
    pub const KEY_LO: usize = 15;
    pub const KEY_HI: usize = 16;
    pub const LEN: usize = 17;
}

/// What the synth does beyond the usual: where the morph pad stands, chords
/// tuned pure, voices that drift, and a last polish on the output.
pub mod x {
    pub const MORPH_X: usize = 0;
    pub const MORPH_Y: usize = 1;
    pub const PURE: usize = 2;
    pub const ALIVE: usize = 3;
    pub const POLISH: usize = 4;
    /// Moves every pitch, smoothly; what the matrix bends the synth with.
    pub const PITCH: usize = 5;
    pub const LEN: usize = 6;
}

/// Which keys and velocities the oscillators, the noise and the sub answer.
pub mod z {
    pub const KEY_LO: usize = 0;
    pub const KEY_HI: usize = 1;
    pub const VEL_LO: usize = 2;
    pub const VEL_HI: usize = 3;
    pub const LEN: usize = 4;
}

pub const OSCS: usize = 3;
pub const FILTERS: usize = 2;
pub const ENVS: usize = 4;
pub const LFOS: usize = 10;
pub const MACROS: usize = 8;
pub const SOURCES: usize = 7;
pub const ZONES: usize = 5;
pub const SLOTS: usize = 64;

pub const GLOBAL: usize = 0;
pub const OSC: usize = GLOBAL + g::LEN;
pub const NOISE: usize = OSC + OSCS * o::LEN;
pub const SUB: usize = NOISE + n::LEN;
pub const FILTER: usize = SUB + s::LEN;
pub const ENV: usize = FILTER + FILTERS * f::LEN;
pub const LFO: usize = ENV + ENVS * e::LEN;
pub const MACRO: usize = LFO + LFOS * l::LEN;
pub const ROUTE: usize = MACRO + MACROS;
pub const ARP: usize = ROUTE + SOURCES * r::LEN;
pub const EXTRA: usize = ARP + a::LEN;
pub const ZONE: usize = EXTRA + x::LEN;
/// The matrix amounts, so one modulation can scale another.
pub const AMOUNT: usize = ZONE + ZONES * z::LEN;
pub const COUNT: usize = AMOUNT + SLOTS;

pub const fn osc(i: usize, field: usize) -> usize {
    OSC + i * o::LEN + field
}
pub const fn filter(i: usize, field: usize) -> usize {
    FILTER + i * f::LEN + field
}
pub const fn env(i: usize, field: usize) -> usize {
    ENV + i * e::LEN + field
}
pub const fn lfo(i: usize, field: usize) -> usize {
    LFO + i * l::LEN + field
}
pub const fn route(i: usize, field: usize) -> usize {
    ROUTE + i * r::LEN + field
}
pub const fn zone(i: usize, field: usize) -> usize {
    ZONE + i * z::LEN + field
}

/// Whether the corners of the morph pad hold this parameter. What decides
/// how the keys are played, what has to be loaded and the macros stay put.
pub fn morphs(i: usize) -> bool {
    if i < OSC {
        return matches!(i, g::AMP | g::GLIDE | g::GLIDE_CURVE | g::DIRECT | g::BUS1 | g::BUS2 | g::ENV_TIME | g::LFO_TIME | g::R_PAN..=g::R_CUTOFF);
    }
    if i < NOISE {
        return (i - OSC) % o::LEN != o::KIND;
    }
    !(MACRO..MACRO + MACROS).contains(&i) && !(ARP..AMOUNT).contains(&i)
}

/// Everything that can be switched off as a whole: its switch, the knob
/// that says how loud it is, and all its parameters.
pub fn blocks() -> [(usize, usize, std::ops::Range<usize>); 7] {
    let a = |i: usize| (osc(i, o::ON), osc(i, o::LEVEL), osc(i, 0)..osc(i + 1, 0));
    let c = |i: usize| (filter(i, f::ON), filter(i, f::MIX), filter(i, 0)..filter(i + 1, 0));
    [a(0), a(1), a(2), (NOISE + n::ON, NOISE + n::LEVEL, NOISE..SUB), (SUB + s::ON, SUB + s::LEVEL, SUB..FILTER), c(0), c(1)]
}

/// The kinds of warp, whose first is none at all, and their amounts.
pub fn warps() -> [(usize, usize); 6] {
    let w = |i: usize, k: usize| (osc(i, [o::WARP1, o::WARP2][k]), osc(i, [o::AMT1, o::AMT2][k]));
    [w(0, 0), w(0, 1), w(1, 0), w(1, 1), w(2, 0), w(2, 1)]
}

/// An envelope time knob reaches 32 s on a fifth-power law.
const LONG: Law = Law::Pow(5.0);

struct Build {
    list: Vec<Spec>,
    id: String,
    name: String,
}

impl Build {
    #[allow(clippy::too_many_arguments)]
    fn add(&mut self, id: &str, name: &str, min: f32, max: f32, default: f32, law: Law, show: Show) {
        let sep = if self.name.is_empty() { "" } else { " " };
        let step = matches!(show, Show::Choice(_) | Show::Toggle | Show::Key);
        self.list.push(Spec {
            id: format!("{}{id}", self.id),
            name: format!("{}{sep}{name}", self.name),
            min,
            max,
            default,
            law,
            show,
            step,
        });
    }

    fn lin(&mut self, id: &str, name: &str, min: f32, max: f32, default: f32, show: Show) {
        self.add(id, name, min, max, default, Law::Lin, show);
    }

    fn whole(&mut self, id: &str, name: &str, min: f32, max: f32, default: f32, unit: &'static str) {
        self.lin(id, name, min, max, default, Show::Num(0, unit));
        self.list.last_mut().unwrap().step = true;
    }

    fn pick(&mut self, id: &str, name: &str, names: &'static [&'static str], default: usize) {
        self.lin(id, name, 0.0, (names.len() - 1) as f32, default as f32, Show::Choice(names));
    }

    fn switch(&mut self, id: &str, name: &str, default: bool) {
        self.lin(id, name, 0.0, 1.0, default as u8 as f32, Show::Toggle);
    }

    fn group(&mut self, id: impl Into<String>, name: impl Into<String>) {
        self.id = id.into();
        self.name = name.into();
    }

    fn here(&self, at: usize) {
        assert_eq!(self.list.len(), at, "the parameter table is out of step at {}", self.id);
    }
}

fn build() -> Vec<Spec> {
    let mut b = Build { list: Vec::with_capacity(COUNT), id: String::new(), name: String::new() };
    let pct = Show::Num(0, "%");

    b.group("", "");
    b.lin("volume", "Volume", 0.0, 1.0, 0.5, Show::Level(1.5, 1.0));
    b.lin("amp", "Voice amp", 0.0, 2.0, 1.0, Show::Percent);
    b.whole("transpose", "Transpose", -48.0, 48.0, 0.0, " st");
    b.lin("tuning", "Tuning", 400.0, 480.0, 440.0, Show::Num(1, " Hz"));
    b.whole("poly", "Voices", 1.0, 32.0, 8.0, "");
    b.switch("mono", "Mono", false);
    b.switch("legato", "Legato", false);
    b.add("glide", "Glide", 0.0, 10.0, 0.0, LONG, Show::Time);
    b.lin("glide_curve", "Glide curve", -100.0, 100.0, 0.0, Show::Num(0, ""));
    b.switch("glide_always", "Glide always", false);
    b.switch("glide_scaled", "Glide scaled", false);
    b.whole("bend_up", "Bend up", 0.0, 48.0, 2.0, " st");
    b.whole("bend_down", "Bend down", 0.0, 48.0, 2.0, " st");
    b.add("direct", "Direct volume", 0.0, 4.0, 1.0, Law::Pow(2.0), Show::Level(1.0, 1.0));
    b.add("bus1", "Bus 1 volume", 0.0, 4.0, 1.0, Law::Pow(2.0), Show::Level(1.0, 1.0));
    b.add("bus2", "Bus 2 volume", 0.0, 4.0, 1.0, Law::Pow(2.0), Show::Level(1.0, 1.0));
    b.pick("bus1_to", "Bus 1 to", &["Main", "Direct", "Bus 2"], 0);
    b.pick("bus2_to", "Bus 2 to", &["Main", "Direct"], 0);
    b.lin("env_time", "Envelope times", 0.0, 400.0, 100.0, pct);
    b.lin("lfo_time", "LFO rates", 0.0, 400.0, 100.0, pct);
    b.lin("rand_pan", "Random pan", 0.0, 100.0, 0.0, pct);
    b.lin("rand_detune", "Random detune", 0.0, 100.0, 0.0, pct);
    b.lin("rand_env", "Random env times", 0.0, 100.0, 0.0, pct);
    b.lin("rand_cutoff", "Random cutoff", 0.0, 100.0, 0.0, pct);
    b.lin("swing", "Swing", 0.0, 100.0, 50.0, pct);
    b.switch("one_per_note", "One voice per note", false);

    for (i, tag) in ["a", "b", "c"].iter().enumerate() {
        b.group(format!("{tag}_"), tag.to_uppercase());
        b.here(osc(i, 0));
        b.switch("on", "On", i == 0);
        b.pick("kind", "Type", OscKind::NAMES, 0);
        b.lin("level", "Level", 0.0, 1.0, 0.75, Show::Level(2.0, 1.0));
        b.lin("pan", "Pan", -50.0, 50.0, 0.0, Show::Pan);
        b.whole("oct", "Octave", -4.0, 4.0, 0.0, "");
        b.whole("semi", "Semitones", -12.0, 12.0, 0.0, " st");
        b.lin("fine", "Fine", -100.0, 100.0, 0.0, Show::Num(1, " ct"));
        b.lin("coarse", "Coarse pitch", -64.0, 64.0, 0.0, Show::Num(2, " st"));
        b.switch("track", "Key tracking", true);
        b.whole("unison", "Unison", 1.0, 16.0, 1.0, "");
        b.add("detune", "Detune", 0.0, 1.0, 0.25, Law::Pow(2.0), Show::Num(2, ""));
        b.lin("blend", "Blend", 0.0, 100.0, 75.0, pct);
        b.lin("width", "Width", -100.0, 100.0, 100.0, pct);
        b.lin("range", "Detune range", 0.0, 48.0, 2.0, Show::Num(1, " st"));
        b.pick("mode", "Detune mode", UniMode::NAMES, 0);
        b.pick("stack", "Stack", UniStack::NAMES, 0);
        b.lin("pos", "Position", 0.0, 256.0, 0.0, Show::Num(1, ""));
        b.switch("smooth", "Smooth frames", false);
        b.lin("phase", "Phase", 0.0, 360.0, 180.0, Show::Num(0, "°"));
        b.lin("rand", "Random phase", 0.0, 100.0, 100.0, pct);
        b.pick("warp1", "Warp 1", Warp::NAMES, 0);
        b.lin("amt1", "Warp 1 amount", 0.0, 1.0, 0.0, Show::Percent);
        b.lin("var1", "Warp 1 variation", 0.0, 1.0, 0.0, Show::Percent);
        b.pick("warp2", "Warp 2", Warp::NAMES, 0);
        b.lin("amt2", "Warp 2 amount", 0.0, 1.0, 0.0, Show::Percent);
        b.lin("var2", "Warp 2 variation", 0.0, 1.0, 0.0, Show::Percent);
        b.lin("spread1", "Unison warp 1", -100.0, 100.0, 0.0, pct);
        b.lin("spread2", "Unison warp 2", -100.0, 100.0, 0.0, pct);
        b.lin("span", "Unison position", -100.0, 100.0, 0.0, pct);
        b.lin("start", "Start", 0.0, 100.0, 0.0, Show::Num(1, "%"));
        b.lin("end", "End", 0.0, 100.0, 100.0, Show::Num(1, "%"));
        b.switch("reverse", "Reverse", false);
        b.pick("loop", "Loop", LoopMode::NAMES, 0);
        b.lin("loop_start", "Loop start", 0.0, 100.0, 0.0, Show::Num(1, "%"));
        b.lin("loop_end", "Loop end", 0.0, 100.0, 100.0, Show::Num(1, "%"));
        b.lin("loop_fade", "Loop crossfade", 0.0, 100.0, 0.0, pct);
        b.lin("scan", "Scan rate", -200.0, 200.0, 100.0, pct);
        b.lin("scan_pos", "Scan position", 0.0, 100.0, 0.0, Show::Num(1, "%"));
        b.switch("scan_key", "Scan key tracking", false);
        b.add("density", "Density", 0.0, 1000.0, 20.0, Law::Pow(4.0), Show::Num(1, " Hz"));
        b.add("grain", "Grain length", 0.0, 10.0, 0.124, Law::Pow(4.0), Show::Time);
        b.pick("window", "Grain window", GrainWindow::NAMES, 0);
        b.lin("window_amt", "Window shape", 0.0, 100.0, 50.0, pct);
        b.lin("window_skew", "Window skew", -100.0, 100.0, 0.0, pct);
        b.lin("r_offset", "Random offset", 0.0, 100.0, 0.0, pct);
        b.lin("r_dir", "Random direction", 0.0, 100.0, 0.0, pct);
        b.lin("r_pitch", "Random pitch", 0.0, 12.0, 0.0, Show::Num(1, " st"));
        b.lin("r_length", "Random length", 0.0, 100.0, 0.0, pct);
        b.lin("r_pan", "Random pan", 0.0, 100.0, 0.0, pct);
        b.lin("r_gain", "Random gain", 0.0, 100.0, 0.0, pct);
        b.lin("freq_lo", "Low cut", 0.0, 1.0, 0.0, Show::Cutoff);
        b.lin("freq_hi", "High cut", 0.0, 1.0, 1.0, Show::Cutoff);
        b.lin("sflt_shift", "Spectral filter shift", -100.0, 100.0, 0.0, pct);
        b.lin("sflt_mix", "Spectral filter mix", 0.0, 100.0, 100.0, pct);
        b.lin("uni_start", "Unison random start", 0.0, 100.0, 0.0, pct);
        b.switch("band_soft", "Soft cuts", false);
        b.switch("band_late", "Cuts after warps", false);
        b.lin("hz", "Shift", -1000.0, 1000.0, 0.0, Show::Num(1, " Hz"));
    }

    b.group("noise_", "Noise");
    b.here(NOISE);
    b.switch("on", "On", false);
    b.lin("level", "Level", 0.0, 1.0, 0.25, Show::Level(2.0, 1.0));
    b.lin("pan", "Pan", -50.0, 50.0, 0.0, Show::Pan);
    b.pick("kind", "Type", NoiseKind::NAMES, 0);
    b.lin("color", "Color", 0.0, 1.0, 0.5, Show::Percent);
    b.lin("fine", "Fine", -100.0, 100.0, 0.0, Show::Num(1, " ct"));
    b.lin("start", "Start", 0.0, 100.0, 0.0, pct);
    b.lin("rand", "Random start", 0.0, 100.0, 100.0, pct);
    b.switch("oneshot", "One shot", false);
    b.switch("track", "Key tracking", false);

    b.group("sub_", "Sub");
    b.here(SUB);
    b.switch("on", "On", false);
    b.lin("level", "Level", 0.0, 1.0, 0.75, Show::Level(2.0, 1.0));
    b.lin("pan", "Pan", -50.0, 50.0, 0.0, Show::Pan);
    b.pick("shape", "Shape", SubShape::NAMES, 0);
    b.whole("oct", "Octave", -4.0, 4.0, 0.0, "");
    b.lin("coarse", "Coarse pitch", -64.0, 64.0, 0.0, Show::Num(2, " st"));
    b.switch("track", "Key tracking", true);

    for i in 0..FILTERS {
        b.group(format!("f{}_", i + 1), format!("Filter {}", i + 1));
        b.here(filter(i, 0));
        b.switch("on", "On", false);
        b.pick("kind", "Type", FilterKind::NAMES, FilterKind::MgL12.index());
        b.lin("cutoff", "Cutoff", 0.0, 1.0, 0.5, Show::Cutoff);
        b.lin("reso", "Resonance", 0.0, 100.0, 10.0, pct);
        b.lin("drive", "Drive", 0.0, 100.0, 0.0, pct);
        b.lin("var", "Variation", 0.0, 100.0, 0.0, pct);
        b.lin("mix", "Mix", 0.0, 100.0, 100.0, pct);
        b.lin("level", "Level", 0.0, 1.0, 0.5, Show::Level(2.0, 4.0));
        b.lin("pan", "Cutoff spread", 0.0, 100.0, 50.0, pct);
        b.switch("track", "Key tracking", false);
    }

    for i in 0..ENVS {
        b.group(format!("env{}_", i + 1), format!("Env {}", i + 1));
        b.here(env(i, 0));
        b.add("attack", "Attack", 0.0, 32.0, 0.0005, LONG, Show::Time);
        b.add("hold", "Hold", 0.0, 32.0, 0.0, LONG, Show::Time);
        b.add("decay", "Decay", 0.0, 32.0, 1.0, LONG, Show::Time);
        b.lin("sustain", "Sustain", 0.0, 1.0, 1.0, Show::Level(2.0, 1.0));
        b.add("release", "Release", 0.0, 32.0, 0.015, LONG, Show::Time);
        b.lin("curve_a", "Attack curve", 0.0, 100.0, 50.0, Show::Num(0, ""));
        b.lin("curve_d", "Decay curve", 0.0, 100.0, 66.6, Show::Num(0, ""));
        b.lin("curve_r", "Release curve", 0.0, 100.0, 66.6, Show::Num(0, ""));
    }

    for i in 0..LFOS {
        b.group(format!("lfo{}_", i + 1), format!("LFO {}", i + 1));
        b.here(lfo(i, 0));
        b.pick("kind", "Type", LfoKind::NAMES, 0);
        b.pick("mode", "Mode", LfoMode::NAMES, LfoMode::Retrig.index());
        b.switch("sync", "Tempo sync", true);
        b.add("rate", "Rate", 0.0, 100.0, 6.25, Law::Pow(4.0), Show::Num(2, " Hz"));
        b.switch("dotted", "Dotted", false);
        b.switch("triplet", "Triplet", false);
        b.switch("x10", "10x", false);
        b.lin("phase", "Phase", 0.0, 360.0, 0.0, Show::Num(0, "°"));
        b.add("delay", "Delay", 0.0, 32.0, 0.0, LONG, Show::Time);
        b.add("rise", "Rise", 0.0, 32.0, 0.0, LONG, Show::Time);
        b.lin("smooth", "Smooth", 0.0, 100.0, 0.0, pct);
        b.switch("mono", "Mono", false);
    }

    b.group("", "");
    b.here(MACRO);
    for i in 0..MACROS {
        b.lin(&format!("macro{}", i + 1), &format!("Macro {}", i + 1), 0.0, 100.0, 0.0, pct);
    }

    for (i, (id, name)) in [("a", "A"), ("b", "B"), ("c", "C"), ("noise", "Noise"), ("sub", "Sub"), ("f1", "Filter 1"), ("f2", "Filter 2")].iter().enumerate() {
        b.group(format!("{id}_"), *name);
        b.here(route(i, 0));
        b.pick("to", "Output", RouteTo::NAMES, if i == 0 { 0 } else { 1 });
        b.lin("balance", "Filter balance", 0.0, 100.0, 0.0, pct);
        b.lin("send1", "Bus 1 send", 0.0, 100.0, 0.0, pct);
        b.lin("send2", "Bus 2 send", 0.0, 100.0, 0.0, pct);
        b.switch("via_env", "Through Env 1", true);
    }

    b.group("arp_", "Arp");
    b.here(ARP);
    b.switch("on", "On", false);
    b.pick("shape", "Shape", ArpShape::NAMES, ArpShape::Up.index());
    b.lin("rate", "Rate", 0.0, 1.0, 0.5, Show::ArpRate);
    b.switch("dotted", "Dotted", false);
    b.switch("triplet", "Triplet", false);
    b.lin("gate", "Gate", 0.0, 200.0, 75.0, pct);
    b.whole("range", "Range", 0.0, 8.0, 0.0, "");
    b.whole("shift", "Shift", -24.0, 24.0, 12.0, " st");
    b.whole("offset", "Offset", -16.0, 16.0, 0.0, "");
    b.whole("repeats", "Repeats", 0.0, 8.0, 0.0, "");
    b.lin("chance", "Chance", 0.0, 100.0, 100.0, pct);
    b.switch("retrig", "Retrigger", true);
    b.switch("latch", "Latch", false);
    b.lin("velo", "Velocity decay", 0.0, 100.0, 0.0, pct);
    b.lin("velo_to", "Velocity target", 0.0, 127.0, 0.0, Show::Num(0, ""));
    b.add("key_lo", "Lowest key", 0.0, 127.0, 0.0, Law::Lin, Show::Key);
    b.add("key_hi", "Highest key", 0.0, 127.0, 127.0, Law::Lin, Show::Key);

    b.group("", "");
    b.here(EXTRA);
    b.lin("morph_x", "Morph left to right", 0.0, 100.0, 50.0, pct);
    b.lin("morph_y", "Morph bottom to top", 0.0, 100.0, 50.0, pct);
    b.lin("pure", "Pure chords", 0.0, 100.0, 0.0, pct);
    b.lin("alive", "Alive", 0.0, 100.0, 0.0, pct);
    b.lin("polish", "Polish", 0.0, 100.0, 0.0, pct);
    b.lin("pitch", "Pitch", -64.0, 64.0, 0.0, Show::Num(2, " st"));

    for (i, (id, name)) in [("a", "A"), ("b", "B"), ("c", "C"), ("noise", "Noise"), ("sub", "Sub")].iter().enumerate() {
        b.group(format!("{id}_"), *name);
        b.here(zone(i, 0));
        b.add("key_lo", "Lowest key", 0.0, 127.0, 0.0, Law::Lin, Show::Key);
        b.add("key_hi", "Highest key", 0.0, 127.0, 127.0, Law::Lin, Show::Key);
        b.whole("vel_lo", "Softest", 0.0, 127.0, 0.0, "");
        b.whole("vel_hi", "Hardest", 0.0, 127.0, 127.0, "");
    }
    b.group("", "");

    b.here(AMOUNT);
    for i in 0..SLOTS {
        b.lin(&format!("mod{}", i + 1), &format!("Mod {} amount", i + 1), -100.0, 100.0, 0.0, pct);
    }
    b.here(COUNT);
    b.list
}

/// The table.
pub fn specs() -> &'static [Spec] {
    static TABLE: OnceLock<Vec<Spec>> = OnceLock::new();
    TABLE.get_or_init(build)
}

/// The index of an id.
pub fn find(id: &str) -> Option<usize> {
    use std::collections::HashMap;
    static INDEX: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    INDEX.get_or_init(|| specs().iter().enumerate().map(|(i, s)| (s.id.as_str(), i)).collect()).get(id).copied()
}

/// All defaults, in order.
pub fn defaults() -> Vec<f32> {
    specs().iter().map(|s| s.default).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_defaults_fit() {
        assert_eq!(specs().len(), COUNT);
        let mut seen = std::collections::HashSet::new();
        for s in specs() {
            assert!(seen.insert(&s.id), "{} twice", s.id);
            assert!(s.default >= s.min && s.default <= s.max, "{}", s.id);
            let back = s.value(s.norm(s.default));
            assert!((back - s.default).abs() < 1e-3 * (s.max - s.min).min(1.0), "{}: {} -> {back}", s.id, s.default);
        }
    }

    #[test]
    fn fields_are_where_they_say() {
        for (i, id) in [
            (g::ONE_PER_NOTE, "one_per_note"),
            (osc(1, o::RANGE), "b_range"),
            (osc(2, o::UNI_START), "c_uni_start"),
            (osc(1, o::HZ), "b_hz"),
            (osc(0, o::VAR2), "a_var2"),
            (osc(0, o::DENSITY), "a_density"),
            (NOISE + n::TRACK, "noise_track"),
            (SUB + s::TRACK, "sub_track"),
            (filter(1, f::TRACK), "f2_track"),
            (env(3, e::CURVE_R), "env4_curve_r"),
            (lfo(9, l::MONO), "lfo10_mono"),
            (route(5, r::BUS2), "f1_send2"),
            (ARP + a::VELO_TO, "arp_velo_to"),
            (EXTRA + x::PITCH, "pitch"),
            (zone(4, z::VEL_HI), "sub_vel_hi"),
            (AMOUNT + 63, "mod64"),
        ] {
            assert_eq!(specs()[i].id, id);
            assert_eq!(find(id), Some(i));
        }
    }

    #[test]
    fn text_round_trips() {
        for s in specs() {
            for k in [0.13, 0.5, 0.81] {
                let v = s.value(k);
                let t = s.format(v);
                let back = s.parse(&t).unwrap_or_else(|| panic!("{}: {t}", s.id));
                assert_eq!(s.format(back), t, "{}", s.id);
            }
        }
    }

    #[test]
    fn known_readouts() {
        assert_eq!(specs()[g::VOLUME].format(0.5), "-9.0 dB");
        assert_eq!(specs()[osc(0, o::LEVEL)].format(0.75), "-5.0 dB");
        assert_eq!(specs()[filter(0, f::CUTOFF)].format(0.5), "425 Hz");
        assert_eq!(specs()[filter(0, f::LEVEL)].format(0.5), "0.0 dB");
    }
}
