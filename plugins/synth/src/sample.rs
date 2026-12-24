//! Recorded sound: a sample with half-rate copies for high notes, and sets
//! of them spread over the keyboard (SFZ).

use crate::patch::Audio;
use std::sync::Arc;

/// A sample ready to play at any pitch.
pub struct Sample {
    pub name: String,
    pub rate: f32,
    pub looped: Option<(f32, f32)>,
    pub root: Option<f32>,
    /// Each level holds the one before at half the rate: `[left, right]`,
    /// or only `[left]` for mono, with guard points around.
    levels: Vec<Vec<Vec<f32>>>,
    frames: usize,
}

/// Guard points before the first sample.
const PAD: usize = 4;
const LEVELS: usize = 6;

fn padded(x: &[f32]) -> Vec<f32> {
    let mut v = vec![0.0; PAD];
    v.extend(x.iter().map(|x| if x.is_finite() { *x } else { 0.0 }));
    v.extend([0.0; PAD]);
    v
}

/// Every second sample after a short symmetric low-pass.
fn halve(x: &[f32]) -> Vec<f32> {
    // a 15-tap halfband (Kaiser), the zero taps left out
    const H: [f32; 4] = [0.3106, -0.0824, 0.0263, -0.0045];
    let n = x.len();
    let at = |i: isize| if i < 0 || i >= n as isize { 0.0 } else { x[i as usize] };
    (0..n.div_ceil(2))
        .map(|k| {
            let c = 2 * k as isize;
            let mut s = 0.5 * at(c);
            for (j, h) in H.iter().enumerate() {
                let d = 2 * j as isize + 1;
                s += h * (at(c - d) + at(c + d));
            }
            s
        })
        .collect()
}

impl Sample {
    pub fn new(name: impl Into<String>, a: &Audio) -> Self {
        let frames = a.frames();
        let mut plain: Vec<Vec<f32>> = a.channels.iter().take(2).cloned().collect();
        if plain.is_empty() {
            plain.push(Vec::new());
        }
        if plain.len() == 2 && plain[0] == plain[1] {
            plain.pop();
        }
        let mut levels = Vec::with_capacity(LEVELS);
        for l in 0..LEVELS {
            levels.push(plain.iter().map(|c| padded(c)).collect());
            if l + 1 < LEVELS {
                plain = plain.iter().map(|c| halve(c)).collect();
            }
        }
        Self { name: name.into(), rate: a.rate.max(1000.0), looped: a.looped.map(|(s, e)| (s as f32, e as f32)), root: a.root, levels, frames }
    }

    pub fn frames(&self) -> usize {
        self.frames
    }

    pub fn is_stereo(&self) -> bool {
        self.levels[0].len() > 1
    }

    /// The level to read when moving `step` source samples per output one.
    #[inline]
    pub fn level_for(step: f32) -> usize {
        let s = step.abs();
        // up to 1.4x the top octave only folds back above the audible band
        if s < 1.4 {
            0
        } else {
            ((s / 1.4).log2().ceil() as usize).min(LEVELS - 1)
        }
    }

    /// Both channels at `pos` (in source frames).
    #[inline]
    pub fn read(&self, level: usize, pos: f64) -> [f32; 2] {
        let p = pos / (1u32 << level) as f64;
        let i = p.floor();
        let t = (p - i) as f32;
        let i = i as isize + PAD as isize;
        let l = &self.levels[level];
        let len = l[0].len() as isize;
        if i < 1 || i + 2 >= len {
            return [0.0; 2];
        }
        let i = i as usize;
        let one = |c: &[f32]| {
            let d = &c[i - 1..i + 3];
            let (a, b, c, e) = (d[0], d[1], d[2], d[3]);
            let c1 = 0.5 * (c - a);
            let c2 = a - 2.5 * b + 2.0 * c - 0.5 * e;
            let c3 = 0.5 * (e - a) + 1.5 * (b - c);
            ((c3 * t + c2) * t + c1) * t + b
        };
        let a = one(&l[0]);
        [a, if l.len() > 1 { one(&l[1]) } else { a }]
    }

    /// The samples in one cycle of the root note.
    pub fn cycle(&self) -> f32 {
        self.rate / (440.0 * 2f32.powf((self.root.unwrap_or(60.0) - 69.0) / 12.0))
    }

    /// Both channels at `level` or the smallest there is, and which it was.
    pub fn level(&self, level: usize) -> (usize, [&[f32]; 2]) {
        let i = level.min(LEVELS - 1);
        let l = &self.levels[i];
        let plain = |c: &'_ Vec<f32>| PAD..c.len() - PAD;
        let a = &l[0];
        let b = l.get(1).unwrap_or(a);
        (i, [&a[plain(a)], &b[plain(b)]])
    }

    /// The left channel as it came.
    pub fn plain(&self) -> &[f32] {
        &self.levels[0][0][PAD..PAD + self.frames]
    }

    /// Loudness over `points` stretches, for drawing.
    pub fn outline(&self, points: usize) -> Vec<f32> {
        let x = self.plain();
        (0..points)
            .map(|i| {
                let a = i * x.len() / points;
                let b = ((i + 1) * x.len() / points).max(a + 1).min(x.len());
                x.get(a..b).map_or(0.0, |s| s.iter().fold(0.0f32, |m, v| m.max(v.abs())))
            })
            .collect()
    }
}

/// A region of a multisample set.
#[derive(Clone)]
pub struct Region {
    pub sample: Arc<Sample>,
    pub keys: (f32, f32),
    pub velocities: (f32, f32),
    pub root: f32,
    pub tune: f32,
    /// Semitones per key, usually 1.
    pub track: f32,
    pub gain: f32,
    /// -1..1
    pub pan: f32,
    pub looped: Option<(f32, f32)>,
    pub fade: f32,
    pub offset: f32,
    /// 0..1: how much a soft note is softer.
    pub velocity: f32,
    pub env: [f32; 5],
    /// Round robin: which turn of how many.
    pub turn: (u32, u32),
    pub chance: (f32, f32),
}

#[derive(Default, Clone)]
pub struct MultiSet {
    pub name: String,
    pub regions: Vec<Region>,
}

impl MultiSet {
    /// The regions a note plays: at most four.
    pub fn pick(&self, note: f32, velocity: f32, turn: u32, luck: f32, out: &mut [Option<usize>; 4]) {
        *out = [None; 4];
        let v = (velocity * 127.0).round().max(1.0);
        let k = note.round();
        let mut n = 0;
        let fits = |r: &Region| v >= r.velocities.0 && v <= r.velocities.1 && turn % r.turn.1.max(1) == r.turn.0 && luck >= r.chance.0 && luck < r.chance.1;
        for (i, r) in self.regions.iter().enumerate() {
            if k >= r.keys.0 && k <= r.keys.1 && fits(r) && n < 4 {
                out[n] = Some(i);
                n += 1;
            }
        }
        if n == 0 {
            // outside the set: the nearest region stretches
            let far = |r: &Region| if k < r.keys.0 { r.keys.0 - k } else { (k - r.keys.1).max(0.0) };
            out[0] = self.regions.iter().enumerate().filter(|(_, r)| fits(r)).min_by(|a, b| far(a.1).total_cmp(&far(b.1))).map(|(i, _)| i);
        }
    }
}

/// The text of an SFZ file as regions, before any sample is loaded.
pub struct SfzRegion {
    pub sample: String,
    pub region: RegionData,
}

/// A [`Region`] without its audio.
#[derive(Clone, Debug)]
pub struct RegionData {
    pub keys: (f32, f32),
    pub velocities: (f32, f32),
    pub root: Option<f32>,
    pub tune: f32,
    pub track: f32,
    pub gain: f32,
    pub pan: f32,
    /// None: as the file says.
    pub looping: Option<bool>,
    pub loop_points: (Option<f32>, Option<f32>),
    pub fade: f32,
    pub offset: f32,
    pub velocity: f32,
    pub env: [f32; 5],
    pub turn: (u32, u32),
    pub chance: (f32, f32),
}

impl Default for RegionData {
    fn default() -> Self {
        Self {
            keys: (0.0, 127.0),
            velocities: (0.0, 127.0),
            root: None,
            tune: 0.0,
            track: 1.0,
            gain: 1.0,
            pan: 0.0,
            looping: None,
            loop_points: (None, None),
            fade: 0.0,
            offset: 0.0,
            velocity: 1.0,
            env: [0.0, 0.0, 0.0, 1.0, 0.03],
            turn: (0, 1),
            chance: (0.0, 1.1),
        }
    }
}

/// `60`, `c4` or `F#3` (c4 = 60).
fn key(v: &str) -> Option<f32> {
    if let Ok(n) = v.parse::<f32>() {
        return Some(n);
    }
    let b = v.as_bytes();
    let step = match b.first()?.to_ascii_lowercase() {
        b'c' => 0,
        b'd' => 2,
        b'e' => 4,
        b'f' => 5,
        b'g' => 7,
        b'a' => 9,
        b'b' => 11,
        _ => return None,
    };
    let (bend, rest) = match b.get(1)? {
        b'#' => (1, &v[2..]),
        b'b' => (-1, &v[2..]),
        _ => (0, &v[1..]),
    };
    let octave: i32 = rest.parse().ok()?;
    Some(((octave + 1) * 12 + step + bend) as f32)
}

/// `opcode=value` pairs of a line; values may hold spaces.
fn opcodes(line: &str) -> Vec<(&str, &str)> {
    let mut starts = Vec::new();
    for (i, _) in line.match_indices('=') {
        let from = line[..i].rfind(char::is_whitespace).map_or(0, |p| p + 1);
        if from < i && line[from..i].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            starts.push((from, i));
        }
    }
    (0..starts.len())
        .map(|k| {
            let (from, eq) = starts[k];
            let end = starts.get(k + 1).map_or(line.len(), |n| n.0);
            (&line[from..eq], line[eq + 1..end].trim())
        })
        .collect()
}

pub fn parse_sfz(text: &str) -> Vec<SfzRegion> {
    #[derive(Clone, Default)]
    struct Level {
        data: RegionData,
        sample: String,
    }
    // global, master, group, region: each starts as a copy of its parent
    let mut stack: [Level; 4] = Default::default();
    let mut at = 0;
    let mut folder = String::new();
    let mut control = false;
    let mut out = Vec::new();
    let flush = |at: usize, l: &Level, out: &mut Vec<SfzRegion>| {
        if at == 3 && !l.sample.is_empty() && out.len() < 4096 {
            out.push(SfzRegion { sample: l.sample.clone(), region: l.data.clone() });
        }
    };
    for line in text.lines() {
        let line = line.split("//").next().filter(|_| line.trim_start().starts_with("//")).unwrap_or(line);
        let mut rest = line;
        loop {
            // headers and opcodes can share a line
            let (body, header, tail) = match rest.find('<').and_then(|a| rest[a..].find('>').map(|b| (a, a + b))) {
                Some((a, b)) => (&rest[..a], Some(&rest[a + 1..b]), &rest[b + 1..]),
                None => (rest, None, ""),
            };
            for (k, v) in opcodes(body) {
                if control {
                    if k == "default_path" {
                        folder = v.to_string();
                    }
                    continue;
                }
                let l = &mut stack[at];
                let d = &mut l.data;
                let num = v.parse::<f32>().ok().filter(|x| x.is_finite());
                match (k, num) {
                    ("sample", _) => l.sample = format!("{folder}{v}").replace('\\', "/"),
                    ("loop_mode" | "loopmode", _) => d.looping = Some(v != "no_loop" && v != "one_shot"),
                    ("lokey", _) => d.keys.0 = key(v).unwrap_or(0.0),
                    ("hikey", _) => d.keys.1 = key(v).unwrap_or(127.0),
                    ("pitch_keycenter", _) => d.root = key(v).or(d.root),
                    ("key", _) => {
                        if let Some(k) = key(v) {
                            d.keys = (k, k);
                            d.root = Some(k);
                        }
                    }
                    ("lovel", Some(x)) => d.velocities.0 = x,
                    ("hivel", Some(x)) => d.velocities.1 = x,
                    ("tune" | "pitch", Some(x)) => d.tune = x / 100.0,
                    ("transpose", Some(x)) => d.tune += x,
                    ("pitch_keytrack", Some(x)) => d.track = x / 100.0,
                    ("volume", Some(x)) => d.gain = 10f32.powf(x.clamp(-120.0, 24.0) / 20.0),
                    ("pan", Some(x)) => d.pan = (x / 100.0).clamp(-1.0, 1.0),
                    ("loop_start" | "loopstart", Some(x)) => d.loop_points.0 = Some(x),
                    ("loop_end" | "loopend", Some(x)) => d.loop_points.1 = Some(x),
                    ("loop_crossfade", Some(x)) => d.fade = x.max(0.0),
                    ("offset", Some(x)) => d.offset = x.max(0.0),
                    ("amp_veltrack", Some(x)) => d.velocity = (x / 100.0).clamp(-1.0, 1.0),
                    ("ampeg_attack", Some(x)) => d.env[0] = x.max(0.0),
                    ("ampeg_hold", Some(x)) => d.env[1] = x.max(0.0),
                    ("ampeg_decay", Some(x)) => d.env[2] = x.max(0.0),
                    ("ampeg_sustain", Some(x)) => d.env[3] = (x / 100.0).clamp(0.0, 1.0),
                    ("ampeg_release", Some(x)) => d.env[4] = x.max(0.0),
                    ("seq_length", Some(x)) => d.turn.1 = x.max(1.0) as u32,
                    ("seq_position", Some(x)) => d.turn.0 = (x.max(1.0) as u32) - 1,
                    ("lorand", Some(x)) => d.chance.0 = x,
                    ("hirand", Some(x)) => d.chance.1 = if x >= 1.0 { 1.1 } else { x },
                    _ => {}
                }
            }
            let Some(h) = header else { break };
            flush(at, &stack[at], &mut out);
            control = h == "control";
            at = match h {
                "global" => 0,
                "master" => 1,
                "group" => 2,
                "region" => 3,
                _ => at,
            };
            if at == 0 && !control {
                stack[0] = Level::default();
            } else if at > 0 && !control {
                stack[at] = stack[at - 1].clone();
            }
            // what comes after a group belongs to it, not to an old one
            for i in at + 1..4 {
                stack[i] = stack[at].clone();
            }
            rest = tail;
        }
    }
    flush(at, &stack[at], &mut out);
    out
}

impl RegionData {
    /// With its audio.
    pub fn with(&self, sample: Arc<Sample>) -> Region {
        let end = sample.frames() as f32;
        let looped = if self.looping == Some(false) {
            None
        } else {
            let from_file = sample.looped;
            let points = match self.loop_points {
                (None, None) => from_file.or((self.looping == Some(true)).then_some((0.0, end))),
                (a, b) => Some((a.or(from_file.map(|l| l.0)).unwrap_or(0.0), b.or(from_file.map(|l| l.1)).unwrap_or(end))),
            };
            points.map(|(a, b)| (a.clamp(0.0, end), b.clamp(0.0, end))).filter(|(a, b)| b - a > 8.0)
        };
        Region {
            keys: self.keys,
            velocities: self.velocities,
            root: self.root.or(sample.root).unwrap_or(60.0),
            tune: self.tune,
            track: self.track,
            gain: self.gain,
            pan: self.pan,
            looped,
            fade: self.fade,
            offset: self.offset,
            velocity: self.velocity,
            env: self.env,
            turn: self.turn,
            chance: self.chance,
            sample,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sfz_inherits_and_keeps_spaces() {
        let r = parse_sfz(
            "// a comment\n<group> loop_mode=loop_continuous amp_veltrack=25 ampeg_release=0.9\n<region> hikey=25 pitch_keycenter=24 lovel=1 hivel=44 loop_start=10 loop_end=90 sample=Full Strings/XF long-01 C0.flac\n<region> lokey=c4 key=f#3 sample=b.wav tune=-14\n<group> seq_length=2\n<region> sample=c.wav seq_position=2",
        );
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].sample, "Full Strings/XF long-01 C0.flac");
        assert_eq!(r[0].region.keys, (0.0, 25.0));
        assert_eq!(r[0].region.env[4], 0.9);
        assert_eq!(r[1].region.root, Some(54.0));
        assert!((r[1].region.tune + 0.14).abs() < 1e-6);
        assert_eq!(r[1].region.velocity, 0.25);
        assert_eq!((r[2].region.turn, r[2].region.velocity), ((1, 2), 1.0));
    }

    #[test]
    fn halving_keeps_lows_and_drops_highs() {
        let tone = |f: f32| (0..4000).map(|i| (std::f32::consts::TAU * f * i as f32).sin()).collect::<Vec<_>>();
        let rms = |x: &[f32]| (x[100..x.len() - 100].iter().map(|v| v * v).sum::<f32>() / (x.len() - 200) as f32).sqrt();
        assert!((rms(&halve(&tone(0.05))) - 0.707).abs() < 0.01);
        assert!(rms(&halve(&tone(0.4))) < 0.02);
    }

    #[test]
    fn reading_is_exact_on_the_samples() {
        let s = Sample::new("x", &Audio { rate: 44100.0, channels: vec![vec![0.1, 0.5, -0.3, 0.8, 0.0, 0.2]], looped: None, root: None });
        assert!((s.read(0, 3.0)[0] - 0.8).abs() < 1e-6);
        assert_eq!(s.read(0, 900.0), [0.0; 2]);
        assert_eq!(s.read(0, -50.0), [0.0; 2]);
    }
}
