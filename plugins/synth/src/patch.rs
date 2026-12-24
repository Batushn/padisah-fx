//! A patch: everything a preset holds. The numbers live in a flat list
//! (see [`crate::spec`]); this adds what a number can't say: which tables
//! and samples, the drawn LFO shapes, the matrix and the effect racks.

use crate::fx::spec::FxKind;
use crate::spec::{self, LFOS, MACROS, OSCS, SLOTS};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Audio carried inside a patch.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Audio {
    pub rate: f32,
    /// One list per channel (1 or 2).
    pub channels: Vec<Vec<f32>>,
    /// Loop points from the file, in frames.
    pub looped: Option<(usize, usize)>,
    /// The note the file says it plays, if it does.
    pub root: Option<f32>,
}

impl Audio {
    pub fn frames(&self) -> usize {
        self.channels.first().map_or(0, |c| c.len())
    }

    pub fn left(&self) -> &[f32] {
        self.channels.first().map_or(&[], |c| c)
    }

    pub fn right(&self) -> &[f32] {
        self.channels.get(1).map_or(self.left(), |c| c)
    }
}

/// A table or sample a patch plays: by name, and with the audio itself when
/// it has to travel with the patch.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Source {
    /// `own:<name>` for the built-in ones, a path relative to a Serum
    /// presets folder, or an absolute path.
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none", with = "packed")]
    pub audio: Option<Arc<Audio>>,
}

impl Source {
    pub fn named(path: impl Into<String>) -> Self {
        Self { path: path.into(), audio: None }
    }

    /// The last part of the path, without an extension.
    pub fn title(&self) -> String {
        let p = self.path.strip_prefix("own:").unwrap_or(&self.path);
        let p = p.rsplit(['/', '\\']).next().unwrap_or(p);
        p.rsplit_once('.').map_or(p, |(a, b)| if b.len() <= 4 { a } else { p }).to_string()
    }

    pub fn is_empty(&self) -> bool {
        self.path.is_empty() && self.audio.is_none()
    }
}

/// Audio as base64 of 16-bit samples.
mod packed {
    use super::*;
    use serde::{Deserializer, Serializer};

    #[derive(Serialize, Deserialize)]
    struct Raw {
        rate: f32,
        channels: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        looped: Option<(usize, usize)>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        root: Option<f32>,
        peak: f32,
        pcm: String,
    }

    pub fn serialize<S: Serializer>(a: &Option<Arc<Audio>>, s: S) -> Result<S::Ok, S::Error> {
        let raw = a.as_ref().map(|a| {
            let peak = a.channels.iter().flatten().fold(1e-9f32, |m, x| m.max(x.abs()));
            let mut bytes = Vec::with_capacity(a.frames() * a.channels.len() * 2);
            for i in 0..a.frames() {
                for c in &a.channels {
                    let v = (c.get(i).copied().unwrap_or(0.0) / peak * 32767.0).round() as i16;
                    bytes.extend(v.to_le_bytes());
                }
            }
            Raw { rate: a.rate, channels: a.channels.len(), looped: a.looped, root: a.root, peak, pcm: base64(&bytes) }
        });
        raw.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Arc<Audio>>, D::Error> {
        let raw = Option::<Raw>::deserialize(d)?;
        Ok(raw.map(|r| {
            let n = r.channels.clamp(1, 2);
            let bytes = unbase64(&r.pcm);
            let mut channels = vec![Vec::with_capacity(bytes.len() / 2 / n); n];
            for (i, b) in bytes.chunks_exact(2).enumerate() {
                channels[i % n].push(i16::from_le_bytes([b[0], b[1]]) as f32 / 32767.0 * r.peak);
            }
            let len = channels.iter().map(|c| c.len()).min().unwrap_or(0);
            channels.iter_mut().for_each(|c| c.truncate(len));
            Arc::new(Audio { rate: r.rate.clamp(1000.0, 768000.0), channels, looped: r.looped, root: r.root })
        }))
    }

    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    fn base64(b: &[u8]) -> String {
        let mut out = String::with_capacity(b.len() * 4 / 3 + 4);
        for c in b.chunks(3) {
            let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            for k in 0..4 {
                if k <= c.len() {
                    out.push(ALPHABET[(v >> (18 - 6 * k)) as usize & 63] as char);
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    fn unbase64(s: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(s.len() * 3 / 4);
        let (mut acc, mut bits) = (0u32, 0);
        for c in s.bytes() {
            let v = match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => continue,
            };
            acc = acc << 6 | v as u32;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((acc >> bits) as u8);
            }
        }
        out
    }
}

/// A drawn curve over 0..1: points with a bend towards the next one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Curve {
    pub points: Vec<Point>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
    /// How the line to the next point bends: 0 is straight, positive rushes
    /// at first, negative at the end.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bend: f32,
}

fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

/// Progress along a bent segment. `bend` is -0.5..0.5 of a curve knob.
#[inline]
pub fn bent(x: f32, bend: f32) -> f32 {
    let k = -17.5 * bend;
    if k.abs() < 0.01 {
        x
    } else {
        ((k * x).exp() - 1.0) / (k.exp() - 1.0)
    }
}

impl Curve {
    pub fn new(points: &[(f32, f32)]) -> Self {
        Self { points: points.iter().map(|(x, y)| Point { x: *x, y: *y, bend: 0.0 }).collect() }
    }

    /// 0 to 1, straight.
    pub fn line() -> Self {
        Self::new(&[(0.0, 0.0), (1.0, 1.0)])
    }

    pub fn is_line(&self) -> bool {
        *self == Self::line()
    }

    pub fn triangle() -> Self {
        Self::new(&[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)])
    }

    pub fn at(&self, x: f32) -> f32 {
        let p = &self.points;
        if p.is_empty() {
            return 0.0;
        }
        if x <= p[0].x {
            return p[0].y;
        }
        for w in p.windows(2) {
            if x < w[1].x {
                let t = (x - w[0].x) / (w[1].x - w[0].x).max(1e-6);
                return w[0].y + (w[1].y - w[0].y) * bent(t, w[0].bend);
            }
        }
        p[p.len() - 1].y
    }

    /// Sampled into a lookup of `n + 1` values. Steps stay steps: a value
    /// is taken from the side the reader comes from.
    pub fn table(&self, n: usize) -> Vec<f32> {
        (0..=n).map(|i| self.at(i as f32 / n as f32)).collect()
    }
}

/// Ready-made LFO shapes.
pub fn shapes() -> Vec<(&'static str, Curve)> {
    let steps = |n: usize, f: &dyn Fn(usize) -> f32| {
        let mut p = Vec::new();
        for i in 0..n {
            let y = f(i);
            p.push((i as f32 / n as f32, y));
            p.push(((i + 1) as f32 / n as f32, y));
        }
        Curve::new(&p)
    };
    let curved = |list: &[(f32, f32, f32)]| Curve { points: list.iter().map(|(x, y, bend)| Point { x: *x, y: *y, bend: *bend }).collect() };
    vec![
        ("Triangle", Curve::triangle()),
        ("Sine", {
            // a quarter at a time, eased
            let n = 16;
            Curve::new(&(0..=n).map(|i| (i as f32 / n as f32, 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos())).collect::<Vec<_>>())
        }),
        ("Saw up", Curve::line()),
        ("Saw down", Curve::new(&[(0.0, 1.0), (1.0, 0.0)])),
        ("Square", Curve::new(&[(0.0, 1.0), (0.5, 1.0), (0.5, 0.0), (1.0, 0.0)])),
        ("Pluck", curved(&[(0.0, 1.0, 0.28), (1.0, 0.0, 0.0)])),
        ("Swell", curved(&[(0.0, 0.0, -0.28), (1.0, 1.0, 0.0)])),
        ("Sidechain", curved(&[(0.0, 0.0, 0.05), (0.12, 0.05, 0.12), (0.8, 1.0, 0.0), (1.0, 1.0, 0.0)])),
        ("Gate", Curve::new(&[(0.0, 1.0), (0.25, 1.0), (0.25, 0.0), (0.5, 0.0), (0.5, 1.0), (0.625, 1.0), (0.625, 0.0), (0.75, 0.0), (0.75, 1.0), (0.875, 1.0), (0.875, 0.0), (1.0, 0.0)])),
        ("Stairs", steps(8, &|i| i as f32 / 7.0)),
        ("Steps", steps(8, &|i| [0.9, 0.3, 0.65, 0.1, 1.0, 0.45, 0.75, 0.2][i])),
        ("Wobble", curved(&[(0.0, 0.0, 0.1), (0.17, 1.0, -0.1), (0.34, 0.0, 0.1), (0.5, 1.0, -0.1), (0.75, 0.0, 0.1), (1.0, 1.0, 0.0)])),
        ("Talk", curved(&[(0.0, 0.1, 0.2), (0.15, 0.85, 0.05), (0.4, 0.35, -0.1), (0.62, 1.0, 0.1), (1.0, 0.1, 0.0)])),
    ]
}

impl Default for Curve {
    fn default() -> Self {
        Self::line()
    }
}

/// An LFO's drawn shape, and the path for the X/Y type.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LfoShape {
    pub curve: Curve,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<[f32; 2]>,
}

impl Default for LfoShape {
    fn default() -> Self {
        Self { curve: Curve::triangle(), path: Vec::new() }
    }
}

/// What moves something: Serum's own numbering, so presets map one to one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Src(pub u8);

impl Src {
    /// Noise, oscillators, sub and filters: signals too fast for a value a
    /// tick.
    pub fn is_sound(self) -> bool {
        matches!(self.0, 20 | 49..=54)
    }

    pub const NONE: Src = Src(0);
    pub const WHEEL: Src = Src(1);
    pub const VELOCITY: Src = Src(16);
    pub const NOTE: Src = Src(17);
    pub const AFTERTOUCH: Src = Src(18);
    pub const POLY_AT: Src = Src(19);
    pub const NOISE: Src = Src(20);
    pub const RAND1: Src = Src(21);
    pub const RAND2: Src = Src(22);
    pub const ALT1: Src = Src(23);
    pub const ALT2: Src = Src(24);
    pub const BEND: Src = Src(33);
    pub const EXPR_X: Src = Src(34);
    pub const EXPR_Y: Src = Src(35);
    pub const EXPR_Z: Src = Src(36);
    pub const RELEASE_VEL: Src = Src(37);
    pub const FIXED: Src = Src(38);
    pub const OSC_A: Src = Src(49);
    pub const SUB: Src = Src(52);
    pub const FILTER1: Src = Src(53);
    pub const VOICES: Src = Src(55);
    pub const VOICE_MOD1: Src = Src(56);
    pub const VOICE_INDEX: Src = Src(58);
    pub const RANDOM_STEP: Src = Src(59);
    pub const COUNT: usize = 60;

    pub const fn env(i: usize) -> Src {
        Src(2 + i as u8)
    }
    pub const fn lfo(i: usize) -> Src {
        Src(6 + i as u8)
    }
    /// The height of an LFO that follows a path.
    pub const fn lfo_y(i: usize) -> Src {
        Src(39 + i as u8)
    }
    /// The source `n` places after this one.
    pub const fn next(self, n: usize) -> Src {
        Src(self.0 + n as u8)
    }
    pub const fn makro(i: usize) -> Src {
        Src(25 + i as u8)
    }

    pub fn name(self) -> String {
        match self.0 {
            0 => "None".into(),
            1 => "Mod wheel".into(),
            i @ 2..=5 => format!("Env {}", i - 1),
            i @ 6..=15 => format!("LFO {}", i - 5),
            16 => "Velocity".into(),
            17 => "Note".into(),
            18 => "Aftertouch".into(),
            19 => "Poly aftertouch".into(),
            20 => "Noise osc".into(),
            21 => "Random 1".into(),
            22 => "Random 2".into(),
            23 => "Alternate 1".into(),
            24 => "Alternate 2".into(),
            i @ 25..=32 => format!("Macro {}", i - 24),
            33 => "Pitch bend".into(),
            34 => "MPE X".into(),
            35 => "MPE Y".into(),
            36 => "MPE Z".into(),
            37 => "Release velocity".into(),
            38 => "Fixed".into(),
            i @ 39..=48 => format!("LFO {} Y", i - 38),
            49 => "Osc A".into(),
            50 => "Osc B".into(),
            51 => "Osc C".into(),
            52 => "Sub".into(),
            53 => "Filter 1".into(),
            54 => "Filter 2".into(),
            55 => "Active voices".into(),
            56 => "Voice mod 1".into(),
            57 => "Voice mod 2".into(),
            58 => "Voice index".into(),
            59 => "Random step".into(),
            i => format!("Source {i}"),
        }
    }

    /// The ones a menu offers, in a sensible order.
    pub fn menu() -> Vec<Src> {
        let mut v = vec![Src::NONE];
        v.extend((0..4).map(Src::env));
        v.extend((0..10).map(Src::lfo));
        v.extend((0..8).map(Src::makro));
        v.extend([1, 33, 16, 17, 18, 19, 21, 22, 23, 24, 34, 35, 36, 37, 38, 20, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 39].map(Src));
        v
    }
}

/// What a matrix slot moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dest {
    None,
    /// An entry of the parameter table.
    Param(usize),
    /// A control of the rack effect with this number.
    Fx { uid: u32, param: usize },
}

/// One line of the matrix. Its amount is a parameter (`mod1`..`mod64`).
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub src: Src,
    pub aux: Src,
    pub aux_inverted: bool,
    pub dest: Dest,
    pub bipolar: bool,
    pub off: bool,
    /// Bends of the source and of the second source, -1..1.
    pub curve: f32,
    pub aux_curve: f32,
    /// A drawn response instead of a bend.
    pub shape: Option<Curve>,
    pub aux_shape: Option<Curve>,
    /// 0..1.
    pub rise: f32,
    pub fall: f32,
}

impl Default for Slot {
    fn default() -> Self {
        Self {
            src: Src::NONE,
            aux: Src::NONE,
            aux_inverted: false,
            dest: Dest::None,
            bipolar: false,
            off: false,
            curve: 0.0,
            aux_curve: 0.0,
            shape: None,
            aux_shape: None,
            rise: 0.0,
            fall: 0.0,
        }
    }
}

impl Slot {
    pub fn used(&self) -> bool {
        self.src != Src::NONE && self.dest != Dest::None
    }
}

/// An effect in a rack.
#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    /// Stays with the effect when it moves, so the matrix keeps its aim.
    pub uid: u32,
    pub kind: FxKind,
    pub on: bool,
    /// By [`FxKind::params`].
    pub values: Vec<f32>,
    /// Convolve's impulse.
    pub impulse: Source,
    /// X-shaper's two curves.
    pub shapers: [Curve; 2],
    /// How many of the following effects sit in each branch of a splitter.
    pub branches: [u8; 3],
}

impl Module {
    pub fn new(kind: FxKind, uid: u32) -> Self {
        Self { uid, kind, on: true, values: kind.defaults(), impulse: Source::default(), shapers: Default::default(), branches: [0; 3] }
    }
}

/// A sound in a corner of the morph pad. A control it has no value for goes
/// with the knob, whatever happens to that later.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Corner {
    pub name: String,
    /// It keeps every control, not only those that were different.
    pub whole: bool,
    /// By [`spec::specs`]; only those that [`spec::morphs`] names.
    pub values: Vec<Option<f32>>,
    /// By the number of the effect.
    pub fx: Vec<(u32, Vec<Option<f32>>)>,
}

impl Corner {
    /// A patch as it is, for good.
    pub fn of(p: &Patch, name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            whole: true,
            values: p.values.iter().enumerate().map(|(i, v)| spec::morphs(i).then_some(*v)).collect(),
            fx: p.racks.iter().flatten().map(|m| (m.uid, m.values.iter().map(|v| Some(*v)).collect())).collect(),
        }
    }
    /// Only what `p` has otherwise than `home`.
    pub fn off(home: &Patch, p: &Patch, name: impl Into<String>) -> Self {
        let mut c = Self::of(p, name);
        c.whole = false;
        c.values.iter_mut().zip(&home.values).for_each(|(v, h)| *v = v.filter(|v| v != h));
        for (uid, v) in &mut c.fx {
            if let Some(m) = home.module(*uid) {
                v.iter_mut().zip(&m.values).for_each(|(v, h)| *v = v.filter(|v| v != h));
            }
        }
        c
    }
    pub fn module(&self, uid: u32) -> Option<&Vec<Option<f32>>> {
        self.fx.iter().find(|m| m.0 == uid).map(|m| &m.1)
    }
}

/// How much of each corner (top left, top right, bottom left, bottom right)
/// and of the knobs themselves a place on the pad is made of. The knobs sit
/// in the middle; a corner without a sound is the knobs as well.
pub fn morph_weights(x: f32, y: f32, there: [bool; 4]) -> [f32; 5] {
    let (u, v) = (2.0 * x.clamp(0.0, 1.0) - 1.0, 2.0 * y.clamp(0.0, 1.0) - 1.0);
    let (a, b) = (u.abs(), v.abs());
    let mut w = [0.0; 5];
    w[4] = (1.0 - a) * (1.0 - b);
    let (right, down) = ((u > 0.0) as usize, (v < 0.0) as usize);
    w[right + 2 * down] += a * b;
    for k in 0..2 {
        // the middle of an edge is half of both its corners
        w[right + 2 * k] += 0.5 * a * (1.0 - b);
        w[k + 2 * down] += 0.5 * b * (1.0 - a);
    }
    for c in 0..4 {
        if !there[c] {
            w[4] += std::mem::take(&mut w[c]);
        }
    }
    w
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArpNote {
    /// In beats.
    pub start: f32,
    pub length: f32,
    /// Relative to the held notes (a step of the chord, plus octaves).
    pub note: i32,
    pub velocity: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, from = "File", into = "File")]
pub struct Patch {
    pub name: String,
    pub author: String,
    pub about: String,
    pub tags: Vec<String>,
    /// By [`spec::specs`].
    pub values: Vec<f32>,
    pub waves: [Source; OSCS],
    pub samples: [Source; OSCS],
    /// SFZ text of the multisample oscillators, with the path of the set.
    pub multis: [Multi; OSCS],
    pub noise: Source,
    pub lfos: Vec<LfoShape>,
    /// Drawn remap curves of the two warps of each oscillator.
    pub remaps: [[Curve; 2]; OSCS],
    /// Drawn filters of the spectral oscillators, 20 Hz to 20 kHz.
    pub masks: [Curve; OSCS],
    pub slots: Vec<Slot>,
    /// Main, bus 1, bus 2.
    pub racks: [Vec<Module>; 3],
    pub macros: [String; MACROS],
    pub velocity: Curve,
    pub keys: Curve,
    pub arp_notes: Vec<ArpNote>,
    pub arp_beats: f32,
    /// The morph pad: top left, top right, bottom left, bottom right.
    pub corners: [Option<Corner>; 4],
    /// Where the mod wheel stands when the sound is loaded, 0..1.
    pub wheel: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Multi {
    pub path: String,
    pub sfz: String,
    /// Attack, hold, decay, sustain, release over the set's own envelope.
    #[serde(skip_serializing_if = "no_env")]
    pub env: [Option<f32>; 5],
    /// The envelope above replaces the regions' own one.
    #[serde(skip_serializing_if = "is_false")]
    pub env_wins: bool,
    /// Velocity tracking in percent, instead of the set's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub velocity: Option<f32>,
    /// Plays the samples of keys this many semitones away.
    #[serde(skip_serializing_if = "is_zero")]
    pub timbre: f32,
}

fn no_env(e: &[Option<f32>; 5]) -> bool {
    e.iter().all(|v| v.is_none())
}

impl Multi {
    pub fn is_empty(&self) -> bool {
        self.path.is_empty() && self.sfz.is_empty()
    }
}

/// What new oscillators play.
pub const INIT_TABLE: &str = "own:Default Shapes";

impl Default for Patch {
    fn default() -> Self {
        Self {
            name: "Init".into(),
            author: String::new(),
            about: String::new(),
            tags: Vec::new(),
            values: spec::defaults(),
            waves: std::array::from_fn(|_| Source::named(INIT_TABLE)),
            samples: Default::default(),
            multis: Default::default(),
            noise: Source::default(),
            lfos: vec![LfoShape::default(); LFOS],
            remaps: Default::default(),
            masks: std::array::from_fn(|_| Self::open()),
            slots: vec![Slot::default(); SLOTS],
            racks: Default::default(),
            macros: Default::default(),
            velocity: Curve::line(),
            keys: Curve::line(),
            arp_notes: Vec::new(),
            arp_beats: 4.0,
            corners: Default::default(),
            wheel: 0.0,
        }
    }
}

impl Patch {
    /// A drawn filter that lets everything through.
    pub fn open() -> Curve {
        Curve::new(&[(0.0, 1.0), (1.0, 1.0)])
    }

    pub fn get(&self, id: &str) -> f32 {
        self.values[spec::find(id).unwrap_or_else(|| panic!("no parameter {id}"))]
    }

    /// Sets a parameter by id, clamped into its range.
    pub fn set(&mut self, id: &str, v: f32) -> &mut Self {
        let i = spec::find(id).unwrap_or_else(|| panic!("no parameter {id}"));
        self.put(i, v);
        self
    }

    pub fn put(&mut self, i: usize, v: f32) {
        let s = &spec::specs()[i];
        let v = if v.is_finite() { v.clamp(s.min, s.max) } else { s.default };
        self.values[i] = if s.step { v.round() } else { v };
    }

    pub fn module(&self, uid: u32) -> Option<&Module> {
        self.racks.iter().flatten().find(|m| m.uid == uid)
    }

    pub fn module_mut(&mut self, uid: u32) -> Option<&mut Module> {
        self.racks.iter_mut().flatten().find(|m| m.uid == uid)
    }

    /// A number no effect of this patch has.
    pub fn new_uid(&self) -> u32 {
        self.racks.iter().flatten().map(|m| m.uid).max().unwrap_or(0) + 1
    }

    /// Adds an effect at the end of a rack.
    pub fn add_fx(&mut self, rack: usize, kind: FxKind) -> u32 {
        let uid = self.new_uid();
        self.racks[rack].push(Module::new(kind, uid));
        uid
    }

    /// Takes an effect out, and the matrix lines aimed at it.
    pub fn remove_fx(&mut self, uid: u32) {
        for rack in &mut self.racks {
            if let Some(i) = rack.iter().position(|m| m.uid == uid) {
                resize_branch(rack, i, -1);
                rack.remove(i);
            }
        }
        for s in &mut self.slots {
            if matches!(s.dest, Dest::Fx { uid: u, .. } if u == uid) {
                *s = Slot::default();
            }
        }
    }

    /// Moves an effect to a place in its own rack, counted without it. Put
    /// between two effects of a splitter's branch it joins them.
    pub fn move_fx(&mut self, uid: u32, to: usize) {
        for rack in &mut self.racks {
            if let Some(i) = rack.iter().position(|m| m.uid == uid) {
                resize_branch(rack, i, -1);
                let m = rack.remove(i);
                let to = to.min(rack.len());
                resize_branch(rack, to, 1);
                rack.insert(to, m);
            }
        }
    }

    /// Puts a modulation into the first free slot.
    pub fn modulate(&mut self, src: Src, dest: Dest, amount: f32) -> Option<usize> {
        let i = self.slots.iter().position(|s| !s.used())?;
        self.slots[i] = Slot { src, dest, ..Slot::default() };
        self.put(spec::AMOUNT + i, amount);
        self.corners_put(spec::AMOUNT + i, amount);
        Some(i)
    }

    /// Has a control be the same everywhere on the morph pad, as for a line
    /// of the matrix that is new or gone.
    pub fn corners_put(&mut self, i: usize, v: f32) {
        for c in self.corners.iter_mut().flatten() {
            c.values[i] = c.whole.then_some(v);
        }
    }

    /// The knobs as they sound with the pad at a place, back in its middle.
    pub fn morphed(&self, x: f32, y: f32) -> Patch {
        let mut p = self.clone();
        if let Some(m) = crate::program::Morph::new(self) {
            let w = m.weights(x, y);
            let norm: Vec<f32> = spec::specs().iter().zip(&self.values).map(|(s, v)| s.norm(*v)).collect();
            let mut at = norm.clone();
            m.blend(&w, &norm, &mut at, &mut p.values);
            for m in p.racks.iter_mut().flatten() {
                let c = crate::program::fx_corners(self, m);
                for (j, q) in m.kind.params().iter().enumerate() {
                    m.values[j] = crate::program::fx_blend(&c, &w, j, &q.spec, m.values[j]);
                }
            }
        }
        p.values[spec::EXTRA + spec::x::MORPH_X] = 50.0;
        p.values[spec::EXTRA + spec::x::MORPH_Y] = 50.0;
        p
    }

    pub fn dest_name(&self, d: Dest) -> String {
        match d {
            Dest::None => "None".into(),
            Dest::Param(i) => spec::specs()[i].name.clone(),
            Dest::Fx { uid, param } => match self.module(uid) {
                Some(m) => format!("{} {}", m.kind.name(), m.kind.params().get(param).map_or("?", |p| &p.spec.name).to_lowercase()),
                None => "None".into(),
            },
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|e| e.to_string())
    }
}

/// Every splitter whose branch reaches over place `i` counts one more or
/// one less.
fn resize_branch(rack: &mut [Module], i: usize, by: i8) {
    for (k, m) in rack.iter_mut().enumerate().take(i) {
        let mut at = k + 1;
        for b in &mut m.branches[..m.kind.branches()] {
            let end = at + *b as usize;
            if (at..end).contains(&i) {
                *b = b.saturating_add_signed(by);
                break;
            }
            at = end;
        }
    }
}

// ---------------------------------------------------------------- the file

/// The file form of a patch: names instead of indexes, defaults left out.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct File {
    format: String,
    name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    author: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    about: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tags: Vec<String>,
    values: BTreeMap<String, f32>,
    waves: Vec<Source>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    samples: Vec<Source>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    multis: Vec<Multi>,
    #[serde(skip_serializing_if = "Source::is_empty")]
    noise: Source,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    lfos: BTreeMap<usize, LfoShape>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    remaps: Vec<[Curve; 2]>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    masks: Vec<Curve>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    matrix: BTreeMap<usize, SlotFile>,
    racks: Vec<Vec<ModuleFile>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    macros: Vec<String>,
    #[serde(skip_serializing_if = "Curve::is_line")]
    velocity: Curve,
    #[serde(skip_serializing_if = "Curve::is_line")]
    keys: Curve,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    arp_notes: Vec<ArpNote>,
    #[serde(skip_serializing_if = "Option::is_none")]
    arp_beats: Option<f32>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    corners: BTreeMap<usize, CornerFile>,
    #[serde(skip_serializing_if = "is_zero")]
    wheel: f32,
}

/// Only what differs from the knobs of the patch.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct CornerFile {
    name: String,
    #[serde(skip_serializing_if = "is_false")]
    whole: bool,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    values: BTreeMap<String, f32>,
    /// By `<effect>:<control>`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    fx: BTreeMap<String, f32>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct SlotFile {
    src: Src,
    #[serde(skip_serializing_if = "is_none")]
    aux: Src,
    #[serde(skip_serializing_if = "is_false")]
    aux_inverted: bool,
    dest: String,
    #[serde(skip_serializing_if = "is_false")]
    bipolar: bool,
    #[serde(skip_serializing_if = "is_false")]
    off: bool,
    #[serde(skip_serializing_if = "is_zero")]
    curve: f32,
    #[serde(skip_serializing_if = "is_zero")]
    aux_curve: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    shape: Option<Curve>,
    #[serde(skip_serializing_if = "Option::is_none")]
    aux_shape: Option<Curve>,
    #[serde(skip_serializing_if = "is_zero")]
    rise: f32,
    #[serde(skip_serializing_if = "is_zero")]
    fall: f32,
}

fn is_none(s: &Src) -> bool {
    *s == Src::NONE
}
fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct ModuleFile {
    uid: u32,
    kind: String,
    #[serde(skip_serializing_if = "is_false")]
    off: bool,
    values: BTreeMap<String, f32>,
    #[serde(skip_serializing_if = "Source::is_empty")]
    impulse: Source,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    shapers: Vec<Curve>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    branches: Vec<u8>,
}

impl From<Patch> for File {
    fn from(p: Patch) -> Self {
        let dest = |d: Dest| match d {
            Dest::None => String::new(),
            Dest::Param(i) => spec::specs()[i].id.clone(),
            Dest::Fx { uid, param } => match p.module(uid).and_then(|m| m.kind.params().get(param)) {
                Some(x) => format!("fx:{uid}:{}", x.spec.id),
                None => String::new(),
            },
        };
        let matrix = p
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| **s != Slot::default())
            .map(|(i, s)| {
                (
                    i + 1,
                    SlotFile {
                        src: s.src,
                        aux: s.aux,
                        aux_inverted: s.aux_inverted,
                        dest: dest(s.dest),
                        bipolar: s.bipolar,
                        off: s.off,
                        curve: s.curve,
                        aux_curve: s.aux_curve,
                        shape: s.shape.clone(),
                        aux_shape: s.aux_shape.clone(),
                        rise: s.rise,
                        fall: s.fall,
                    },
                )
            })
            .collect();
        let racks = p
            .racks
            .iter()
            .map(|r| {
                r.iter()
                    .map(|m| ModuleFile {
                        uid: m.uid,
                        kind: m.kind.id().into(),
                        off: !m.on,
                        values: m.kind.params().iter().zip(&m.values).filter(|(q, v)| **v != q.spec.default).map(|(q, v)| (q.spec.id.clone(), *v)).collect(),
                        impulse: m.impulse.clone(),
                        shapers: if m.shapers.iter().all(|c| c.is_line()) { Vec::new() } else { m.shapers.to_vec() },
                        branches: if m.kind.branches() > 0 { m.branches[..m.kind.branches()].to_vec() } else { Vec::new() },
                    })
                    .collect()
            })
            .collect();
        let corners = p
            .corners
            .iter()
            .enumerate()
            .filter_map(|(i, c)| {
                let c = c.as_ref()?;
                let values = spec::specs().iter().enumerate().filter_map(|(i, s)| Some((s.id.clone(), c.values[i].filter(|v| *v != p.values[i])?))).collect();
                let fx = p
                    .racks
                    .iter()
                    .flatten()
                    .filter_map(|m| Some((m, c.module(m.uid)?)))
                    .flat_map(|(m, v)| m.kind.params().iter().zip(v).zip(&m.values).filter_map(move |((q, a), b)| Some((format!("{}:{}", m.uid, q.spec.id), a.filter(|a| a != b)?))))
                    .collect();
                Some((i + 1, CornerFile { name: c.name.clone(), whole: c.whole, values, fx }))
            })
            .collect();
        let used = |l: &[Source]| if l.iter().all(|s| s.is_empty()) { Vec::new() } else { l.to_vec() };
        File {
            format: "padisah-synth 1".into(),
            values: spec::specs().iter().zip(&p.values).filter(|(s, v)| **v != s.default).map(|(s, v)| (s.id.clone(), *v)).collect(),
            waves: p.waves.to_vec(),
            samples: used(&p.samples),
            multis: if p.multis.iter().all(|m| m.is_empty()) { Vec::new() } else { p.multis.to_vec() },
            lfos: p.lfos.iter().enumerate().filter(|(_, l)| **l != LfoShape::default()).map(|(i, l)| (i + 1, l.clone())).collect(),
            remaps: if p.remaps.iter().flatten().all(|c| c.is_line()) { Vec::new() } else { p.remaps.to_vec() },
            masks: if p.masks.iter().all(|c| *c == Patch::open()) { Vec::new() } else { p.masks.to_vec() },
            macros: if p.macros.iter().all(|m| m.is_empty()) { Vec::new() } else { p.macros.to_vec() },
            arp_beats: (!p.arp_notes.is_empty()).then_some(p.arp_beats),
            matrix,
            racks,
            corners,
            name: p.name,
            author: p.author,
            about: p.about,
            tags: p.tags,
            noise: p.noise,
            velocity: p.velocity,
            keys: p.keys,
            arp_notes: p.arp_notes,
            wheel: p.wheel,
        }
    }
}

impl From<File> for Patch {
    fn from(f: File) -> Self {
        let mut p = Patch { name: f.name, author: f.author, about: f.about, tags: f.tags, noise: f.noise, velocity: f.velocity, keys: f.keys, arp_notes: f.arp_notes, ..Patch::default() };
        p.wheel = if f.wheel.is_finite() { f.wheel.clamp(0.0, 1.0) } else { 0.0 };
        p.arp_beats = f.arp_beats.unwrap_or(4.0).clamp(0.25, 64.0);
        for (id, v) in f.values {
            if let Some(i) = spec::find(&id) {
                p.put(i, v);
            }
        }
        for (to, from) in p.waves.iter_mut().zip(f.waves) {
            *to = from;
        }
        for (to, from) in p.samples.iter_mut().zip(f.samples) {
            *to = from;
        }
        for (to, from) in p.multis.iter_mut().zip(f.multis) {
            *to = from;
        }
        for (i, l) in f.lfos {
            if (1..=LFOS).contains(&i) {
                p.lfos[i - 1] = l;
            }
        }
        for (to, from) in p.remaps.iter_mut().zip(f.remaps) {
            *to = from;
        }
        for (to, from) in p.masks.iter_mut().zip(f.masks) {
            *to = from;
        }
        for (to, from) in p.macros.iter_mut().zip(f.macros) {
            *to = from;
        }
        for (to, from) in p.racks.iter_mut().zip(f.racks) {
            for m in from {
                let Some(kind) = FxKind::from_id(&m.kind) else { continue };
                let mut x = Module::new(kind, m.uid);
                x.on = !m.off;
                x.impulse = m.impulse;
                for (i, v) in m.values {
                    if let Some(i) = kind.param(&i) {
                        let s = &kind.params()[i].spec;
                        x.values[i] = if v.is_finite() { v.clamp(s.min, s.max) } else { s.default };
                    }
                }
                for (to, from) in x.shapers.iter_mut().zip(m.shapers) {
                    *to = from;
                }
                for (to, from) in x.branches.iter_mut().zip(m.branches) {
                    *to = from;
                }
                to.push(x);
            }
        }
        for (i, s) in f.matrix {
            if !(1..=SLOTS).contains(&i) {
                continue;
            }
            let dest = match s.dest.strip_prefix("fx:").and_then(|r| r.split_once(':')) {
                Some((uid, id)) => uid.parse().ok().and_then(|uid| Some(Dest::Fx { uid, param: p.module(uid)?.kind.param(id)? })).unwrap_or(Dest::None),
                None => spec::find(&s.dest).map_or(Dest::None, Dest::Param),
            };
            p.slots[i - 1] = Slot {
                src: Src(s.src.0.min(Src::COUNT as u8 - 1)),
                aux: Src(s.aux.0.min(Src::COUNT as u8 - 1)),
                aux_inverted: s.aux_inverted,
                dest,
                bipolar: s.bipolar,
                off: s.off,
                curve: s.curve,
                aux_curve: s.aux_curve,
                shape: s.shape,
                aux_shape: s.aux_shape,
                rise: s.rise,
                fall: s.fall,
            };
        }
        for (i, c) in f.corners {
            if !(1..=4).contains(&i) {
                continue;
            }
            let mut q = Patch { values: p.values.clone(), racks: p.racks.clone(), ..Patch::default() };
            for (id, v) in c.values {
                if let Some(i) = spec::find(&id).filter(|i| spec::morphs(*i)) {
                    q.put(i, v);
                }
            }
            for (id, v) in c.fx {
                let Some((uid, id)) = id.split_once(':') else { continue };
                let Some(m) = uid.parse().ok().and_then(|u| q.module_mut(u)) else { continue };
                if let Some(k) = m.kind.param(id) {
                    let s = &m.kind.params()[k].spec;
                    m.values[k] = if v.is_finite() { v.clamp(s.min, s.max) } else { s.default };
                }
            }
            p.corners[i - 1] = Some(if c.whole { Corner::of(&q, c.name) } else { Corner::off(&p, &q, c.name) });
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patches_survive_the_file() {
        let mut p = Patch::default();
        p.name = "Test".into();
        p.set("a_pos", 77.0).set("f1_on", 1.0).set("b_unison", 7.0);
        p.lfos[2].curve = Curve::new(&[(0.0, 1.0), (1.0, 0.0)]);
        p.racks[0].clear();
        let uid = p.add_fx(0, FxKind::Reverb);
        p.module_mut(uid).unwrap().values[0] = 12.0;
        p.modulate(Src::lfo(0), Dest::Param(spec::find("f1_cutoff").unwrap()), 40.0);
        p.modulate(Src::makro(1), Dest::Fx { uid, param: 0 }, -25.0);
        p.samples[1] = Source { path: "x.wav".into(), audio: Some(Arc::new(Audio { rate: 48000.0, channels: vec![vec![0.0, 0.5, -1.0], vec![0.25, 0.0, 1.0]], looped: Some((0, 2)), root: Some(60.0) })) };
        let q = Patch::from_json(&p.to_json()).unwrap();
        assert_eq!(q.values, p.values);
        assert_eq!(q.slots, p.slots);
        assert_eq!(q.racks, p.racks);
        assert_eq!(q.lfos, p.lfos);
        let (a, b) = (q.samples[1].audio.as_ref().unwrap(), p.samples[1].audio.as_ref().unwrap());
        assert_eq!(a.looped, b.looped);
        for (x, y) in a.channels.iter().flatten().zip(b.channels.iter().flatten()) {
            assert!((x - y).abs() < 1e-4);
        }
    }

    #[test]
    fn the_pad_is_made_of_its_corners() {
        let all = [true; 4];
        for (x, y, want) in [(0.5, 0.5, [0.0, 0.0, 0.0, 0.0, 1.0]), (0.0, 1.0, [1.0, 0.0, 0.0, 0.0, 0.0]), (1.0, 1.0, [0.0, 1.0, 0.0, 0.0, 0.0]), (0.0, 0.0, [0.0, 0.0, 1.0, 0.0, 0.0]), (1.0, 0.5, [0.0, 0.5, 0.0, 0.5, 0.0])] {
            assert_eq!(morph_weights(x, y, all), want, "{x} {y}");
        }
        for i in 0..100 {
            let (x, y) = ((i as f32 * 0.37).fract(), (i as f32 * 0.61).fract());
            assert!((morph_weights(x, y, [true, false, true, false]).iter().sum::<f32>() - 1.0).abs() < 1e-5);
        }

        let mut p = Patch::default();
        let uid = p.add_fx(0, FxKind::Reverb);
        let mut q = p.clone();
        q.set("a_pos", 128.0).set("a_level", 0.25).set("b_on", 1.0).set("b_level", 0.8).set("macro1", 90.0).set("a_warp1", 3.0).set("a_amt1", 0.6);
        q.module_mut(uid).unwrap().values[crate::fx::spec::MIX] = 100.0;
        p.module_mut(uid).unwrap().values[crate::fx::spec::MIX] = 0.0;
        p.corners[1] = Some(Corner::of(&q, "Loud"));
        let back = Patch::from_json(&p.to_json()).unwrap();
        assert_eq!(back.corners[1].as_ref().unwrap().fx, p.corners[1].as_ref().unwrap().fx);
        assert_eq!(back.to_json(), p.to_json());

        // all the way there it is that sound, except for the macros
        let there = p.morphed(1.0, 1.0);
        for id in ["a_pos", "a_level", "b_on", "b_level", "a_warp1", "a_amt1"] {
            assert!((there.get(id) - q.get(id)).abs() < 1e-4, "{id}");
        }
        assert_eq!(there.get("macro1"), 0.0);
        assert!((there.racks[0][0].values[crate::fx::spec::MIX] - 100.0).abs() < 1e-3);
        // and what one end doesn't have fades in instead of popping up
        let near = p.morphed(0.6, 0.6);
        assert_eq!((near.get("b_on"), near.get("a_warp1")), (1.0, 3.0));
        assert!(near.get("b_level") < 0.2 && near.get("a_amt1") < 0.15);
        // the middle is the knobs
        assert_eq!(p.morphed(0.5, 0.5).values, p.values);

        // a corner that only knows what is different follows the rest
        p.corners[1] = Some(Corner::off(&p, &q, "Off"));
        let back = Patch::from_json(&p.to_json()).unwrap();
        assert_eq!(back.corners, p.corners);
        p.set("f1_reso", 80.0);
        let there = p.morphed(1.0, 1.0);
        assert!((there.get("f1_reso") - 80.0).abs() < 1e-3 && (there.get("a_pos") - 128.0).abs() < 1e-3);
    }

    #[test]
    fn splitters_keep_count() {
        let mut p = Patch::default();
        let split = p.add_fx(0, FxKind::SplitLH);
        let ids: Vec<u32> = [FxKind::Eq, FxKind::Reverb, FxKind::Delay, FxKind::Chorus].into_iter().map(|k| p.add_fx(0, k)).collect();
        p.module_mut(split).unwrap().branches = [2, 1, 0];
        p.modulate(Src::lfo(0), Dest::Fx { uid: ids[1], param: 0 }, 10.0);
        // the last one joins the low branch, between the first two
        p.move_fx(ids[3], 2);
        assert_eq!(p.module(split).unwrap().branches, [3, 1, 0]);
        assert_eq!(p.racks[0].iter().map(|m| m.uid).collect::<Vec<_>>(), [split, ids[0], ids[3], ids[1], ids[2]]);
        p.remove_fx(ids[1]);
        assert_eq!(p.module(split).unwrap().branches, [2, 1, 0]);
        assert!(!p.slots[0].used(), "nothing aims at an effect that is gone");
        p.remove_fx(ids[2]);
        assert_eq!(p.module(split).unwrap().branches, [2, 0, 0]);
    }

    #[test]
    fn curves_bend_the_way_an_envelope_does() {
        assert!((bent(0.5, 0.0) - 0.5).abs() < 1e-6);
        assert!(bent(0.3, 0.166) > 0.5, "a decay curve of 66 rushes at first");
        assert!(bent(0.3, -0.1) < 0.3);
        assert!((bent(1.0, 0.3) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn junk_files_do_not_panic() {
        for t in ["", "{}", "{\"values\":{\"nope\":1,\"a_pos\":1e30}}", "{\"matrix\":{\"99\":{\"dest\":\"x\"},\"0\":{}}}", "[1]"] {
            let _ = Patch::from_json(t);
        }
    }
}
