//! Padisah Delay's sound: a stereo echo with four characters.
//!
//! ```text
//! in ─┬──────────────────────────────────────────────── dry ─┐
//!     └─ + ─ delay line (fractional, wobbling) ─┬─ wet ─ duck ─ mix ─ out
//!        ▲                                      │
//!        └─ saturate ◄─ colour ◄─ low/high cut ◄┘  × feedback
//! ```
//!
//! Every pass through the loop runs the echo through the cut filters, the
//! character's colour and a soft saturator, so repeats get darker, thinner
//! and rounder as they fade, the way tape and bucket-brigade delays do. The
//! saturator also lets Feedback go past 100%: the loop then swells into
//! self-oscillation and settles at a level instead of blowing up.
//!
//! Time changes glide (the pitch bends, like a tape machine changing
//! speed), faster in Clean and slower in Tape and Dub. Wobble drifts the
//! read point: slow wow and fast flutter for tape, a gentle chorus for the
//! others. Hold freezes what is in the line and loops it forever.
//!
//! A Twist changes how the line is read, with two overlapping grains per
//! side (Hann windows, so they sum to one):
//!
//! - **Reverse**: each echo plays the last stretch of time backwards.
//! - **Crystal**: short reversed grains shifted by Pitch; fed back, every
//!   repeat climbs (or falls) again, into glassy cascades.
//! - **Shimmer**: forward grains shifted by Pitch, rising with each repeat.
//! - **Scatter**: grains from random places, now forwards, now backwards.

use padisah_fx_dsp::filter::{Svf, SvfMode};
use padisah_fx_dsp::smooth::{Envelope, Smooth};
use padisah_fx_dsp::{db_to_gain, undenormal};
use std::f32::consts::TAU;

/// The longest base time, ms. Wide stretches the right side by 1.5x.
pub const MAX_MS: f32 = 3_000.0;
const WIDE: f32 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    /// Exact, clean digital echoes.
    Clean,
    /// A tape loop: wow and flutter, a low head bump, highs fading each pass.
    #[default]
    Tape,
    /// A bucket brigade: dark, round and chorusy.
    Analog,
    /// Deep dub: a narrow band, heavy saturation, made for runaway feedback.
    Dub,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Clean, Mode::Tape, Mode::Analog, Mode::Dub];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Clean => "Clean",
            Mode::Tape => "Tape",
            Mode::Analog => "Analog",
            Mode::Dub => "Dub",
        }
    }

    fn character(self) -> Character {
        match self {
            Mode::Clean => Character { glide_ms: 40.0, wow: (0.35, 0.4), flutter: (0.0, 5.0), drift_ms: 0.0, colour: None, bump_db: 0.0, drive: 0.45, grit_drive: 2.5 },
            Mode::Tape => Character { glide_ms: 260.0, wow: (1.4, 0.55), flutter: (0.16, 6.3), drift_ms: 0.7, colour: Some((7_500.0, 0.55)), bump_db: 0.8, drive: 0.9, grit_drive: 4.0 },
            Mode::Analog => Character { glide_ms: 120.0, wow: (0.9, 0.33), flutter: (0.05, 4.8), drift_ms: 0.2, colour: Some((4_200.0, 0.62)), bump_db: 0.0, drive: 0.8, grit_drive: 3.0 },
            Mode::Dub => Character { glide_ms: 320.0, wow: (1.8, 0.28), flutter: (0.12, 4.1), drift_ms: 0.5, colour: Some((2_000.0, 0.7)), bump_db: 0.0, drive: 1.2, grit_drive: 5.0 },
        }
    }
}

struct Character {
    /// How long a time change takes to settle.
    glide_ms: f32,
    /// (depth ms, rate Hz) of the slow sway.
    wow: (f32, f32),
    /// (depth ms, rate Hz) of the fast shake.
    flutter: (f32, f32),
    /// Random wander, ms.
    drift_ms: f32,
    /// An extra lowpass in the loop (Hz, Q).
    colour: Option<(f32, f32)>,
    /// A low shelf in the loop, dB (the tape head bump).
    bump_db: f32,
    /// Saturator drive at Grit 0, and how much Grit adds.
    drive: f32,
    grit_drive: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Routing {
    /// Left echoes left, right echoes right.
    #[default]
    Stereo,
    /// The echoes bounce between the sides.
    PingPong,
    /// The right side repeats at 1.5x the time (straight against dotted).
    Wide,
}

impl Routing {
    pub const ALL: [Routing; 3] = [Routing::Stereo, Routing::PingPong, Routing::Wide];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Twist {
    /// A plain echo.
    #[default]
    Normal,
    Reverse,
    Crystal,
    Shimmer,
    Scatter,
}

impl Twist {
    pub const ALL: [Twist; 5] = [Twist::Normal, Twist::Reverse, Twist::Crystal, Twist::Shimmer, Twist::Scatter];

    pub fn name(self) -> &'static str {
        match self {
            Twist::Normal => "Normal",
            Twist::Reverse => "Reverse",
            Twist::Crystal => "Crystal",
            Twist::Shimmer => "Shimmer",
            Twist::Scatter => "Scatter",
        }
    }
}

/// Note values for tempo sync, in quarter notes.
pub const DIVISIONS: [(&str, f32); 13] = [
    ("1/32", 0.125),
    ("1/16T", 1.0 / 6.0),
    ("1/16", 0.25),
    ("1/16.", 0.375),
    ("1/8T", 1.0 / 3.0),
    ("1/8", 0.5),
    ("1/8.", 0.75),
    ("1/4T", 2.0 / 3.0),
    ("1/4", 1.0),
    ("1/4.", 1.5),
    ("1/2", 2.0),
    ("1/2.", 3.0),
    ("1/1", 4.0),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub mode: Mode,
    pub routing: Routing,
    /// The echo time when not synced.
    pub time_ms: f32,
    pub sync: bool,
    /// Index into [`DIVISIONS`].
    pub division: usize,
    /// Host tempo, BPM.
    pub tempo: f32,
    /// 0..1.1; above 1 the loop runs away into the saturator.
    pub feedback: f32,
    /// 0..1 how much the time wanders.
    pub wobble: f32,
    /// 0..1 saturation in the loop.
    pub grit: f32,
    pub low_cut_hz: f32,
    pub high_cut_hz: f32,
    /// 0..1 how far the echoes dip while you play.
    pub ducking: f32,
    pub mix: f32,
    pub output_db: f32,
    /// Loop what is in the line forever.
    pub hold: bool,
    pub twist: Twist,
    /// Semitones for Crystal and Shimmer.
    pub pitch_st: f32,
    /// Grain length for Crystal, Shimmer and Scatter, ms.
    pub splice_ms: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Tape,
            routing: Routing::Stereo,
            time_ms: 375.0,
            sync: true,
            division: 6,
            tempo: 120.0,
            feedback: 0.45,
            wobble: 0.3,
            grit: 0.25,
            low_cut_hz: 80.0,
            high_cut_hz: 9_000.0,
            ducking: 0.0,
            mix: 0.3,
            output_db: 0.0,
            hold: false,
            twist: Twist::Normal,
            pitch_st: 12.0,
            splice_ms: 120.0,
        }
    }
}

impl Settings {
    /// The base echo time, ms (synced or free).
    pub fn base_ms(&self) -> f32 {
        if self.sync {
            let beats = DIVISIONS[self.division.min(DIVISIONS.len() - 1)].1;
            (60_000.0 / self.tempo.clamp(20.0, 999.0) * beats).clamp(1.0, MAX_MS)
        } else {
            self.time_ms.clamp(1.0, MAX_MS)
        }
    }

    /// Left and right echo times, ms.
    pub fn times_ms(&self) -> [f32; 2] {
        let t = self.base_ms();
        match self.routing {
            Routing::Wide => [t, t * WIDE],
            _ => [t, t],
        }
    }
}

/// Peak levels since the last read.
#[derive(Clone, Copy, Debug, Default)]
pub struct Meters {
    pub input: f32,
    pub wet: f32,
    pub output: f32,
}

/// A soft saturator: linear for small signals, rounding off towards ±1.
#[inline]
fn soft(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

/// 4-point Hermite interpolation between `x0` and `x1`.
#[inline]
fn hermite(xm1: f32, x0: f32, x1: f32, x2: f32, t: f32) -> f32 {
    let c1 = 0.5 * (x1 - xm1);
    let c2 = xm1 - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
    let c3 = 0.5 * (x2 - xm1) + 1.5 * (x0 - x1);
    ((c3 * t + c2) * t + c1) * t + x0
}

/// Read the line `delay` samples back from `pos` (4-point Hermite).
#[inline]
fn read_line(line: &[f32], pos: usize, delay: f32) -> f32 {
    let n = line.len();
    let d = delay.clamp(2.0, (n - 4) as f32);
    let rp = pos as f32 + n as f32 - d;
    let i = rp.floor();
    let t = rp - i;
    let i = i as usize;
    let at = |k: usize| line[(i + k + n - 1) % n];
    hermite(at(0), at(1), at(2), at(3), t)
}

/// One grain: where it starts reading and how fast it moves.
#[derive(Clone, Copy, Debug)]
struct Grain {
    /// 0..1 through the grain.
    phase: f32,
    /// Length, samples.
    len: f32,
    /// Delay at the start, samples.
    d0: f32,
    /// Read speed: 1 forwards, -1 backwards, 2 an octave up.
    speed: f32,
}

/// Two overlapping grains reading one side of the line.
#[derive(Clone, Copy, Debug)]
struct Grains {
    g: [Grain; 2],
}

impl Grains {
    fn new() -> Self {
        let g = Grain { phase: 0.0, len: 4800.0, d0: 2400.0, speed: 1.0 };
        Self { g: [g, Grain { phase: 0.5, ..g }] }
    }

    /// Start grain `k` for echo time `t` (samples).
    #[allow(clippy::too_many_arguments)]
    fn start(&mut self, k: usize, twist: Twist, t: f32, ratio: f32, splice: f32, rate: f32, rnd: [f32; 2]) {
        let (len, speed, centre) = match twist {
            Twist::Normal => (splice, 1.0, t),
            // a reverse echo is as long as the time (up to 2 s)
            Twist::Reverse => (t.clamp(0.02 * rate, 2.0 * rate), -1.0, t),
            Twist::Crystal => (splice, -ratio, t),
            Twist::Shimmer => (splice, ratio, t),
            Twist::Scatter => {
                let speed = if rnd[0] < 0.45 { 1.0 } else if rnd[0] < 0.9 { -1.0 } else { ratio };
                (splice, speed, t * (0.4 + rnd[1] * 1.2))
            }
        };
        // centred on the echo time; never ahead of the write head
        let mut d0 = centre - (1.0 - speed) * len * 0.5;
        let lowest = d0.min(d0 + (1.0 - speed) * len);
        if lowest < 2.0 {
            d0 += 2.0 - lowest;
        }
        let g = &mut self.g[k];
        g.len = len.max(16.0);
        g.d0 = d0;
        g.speed = speed;
    }

    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn next(&mut self, line: &[f32], pos: usize, twist: Twist, t: f32, ratio: f32, splice: f32, rate: f32, rng: &mut u32) -> f32 {
        let mut out = 0.0;
        for k in 0..2 {
            if self.g[k].phase >= 1.0 {
                self.g[k].phase -= 1.0;
                let rnd = [noise01(rng), noise01(rng)];
                self.start(k, twist, t, ratio, splice, rate, rnd);
            }
            let g = self.g[k];
            let e = g.phase * g.len;
            let d = g.d0 + (1.0 - g.speed) * e;
            let w = (std::f32::consts::PI * g.phase).sin();
            out += w * w * read_line(line, pos, d);
            self.g[k].phase += 1.0 / g.len;
        }
        out
    }
}

#[inline]
fn noise01(rng: &mut u32) -> f32 {
    *rng ^= *rng << 13;
    *rng ^= *rng >> 17;
    *rng ^= *rng << 5;
    *rng as f32 / u32::MAX as f32
}

/// The filters one pass through the loop goes through, per side.
#[derive(Clone, Copy)]
struct Loop {
    low: Svf,
    high: Svf,
    colour: Svf,
    bump: Svf,
    has_colour: bool,
    has_bump: bool,
}

impl Loop {
    fn new() -> Self {
        Self {
            low: Svf::default(),
            high: Svf::default(),
            colour: Svf::default(),
            bump: Svf::default(),
            has_colour: false,
            has_bump: false,
        }
    }

    fn set(&mut self, s: &Settings, rate: f32) {
        let c = s.mode.character();
        let nyq = rate * 0.45;
        self.low.set(SvfMode::Highpass, s.low_cut_hz.clamp(10.0, nyq), 0.6, 0.0, rate);
        self.high.set(SvfMode::Lowpass, s.high_cut_hz.clamp(200.0, nyq), 0.6, 0.0, rate);
        self.has_colour = c.colour.is_some();
        if let Some((hz, q)) = c.colour {
            self.colour.set(SvfMode::Lowpass, hz.min(nyq), q, 0.0, rate);
        }
        self.has_bump = c.bump_db != 0.0;
        self.bump.set(SvfMode::LowShelf, 110.0, 0.7, c.bump_db, rate);
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let mut y = self.high.process(self.low.process(x));
        if self.has_colour {
            y = self.colour.process(y);
        }
        if self.has_bump {
            y = self.bump.process(y);
        }
        y
    }

    fn reset(&mut self) {
        self.low.reset();
        self.high.reset();
        self.colour.reset();
        self.bump.reset();
    }
}

pub struct Delay {
    rate: f32,
    s: Settings,
    line: [Vec<f32>; 2],
    pos: usize,
    /// Echo time per side, samples, gliding.
    time: [Smooth; 2],
    loops: [Loop; 2],
    feedback: Smooth,
    wet_gain: Smooth,
    dry_gain: Smooth,
    out_gain: Smooth,
    hold: Smooth,
    drive: f32,
    wow: f32,
    flutter: f32,
    /// Random wander per side: noise state and its smoothed value.
    rng: u32,
    drift: [f32; 2],
    duck_env: Envelope,
    duck: Smooth,
    meters: Meters,
    grains: [Grains; 2],
    /// 0 plain reading .. 1 grains, so switching never clicks.
    twisted: Smooth,
    /// The twist the grains play (kept while fading back to Normal).
    grain_twist: Twist,
    ratio: f32,
}

impl Delay {
    pub fn new(rate: f32) -> Self {
        let rate = rate.max(8_000.0);
        // room for the longest time plus a reverse grain or a pitched one
        let cap = ((MAX_MS * WIDE + 2_100.0) * 0.001 * rate) as usize + 8;
        let s = Settings::default();
        let mut d = Self {
            rate,
            s,
            line: [vec![0.0; cap], vec![0.0; cap]],
            pos: 0,
            time: [Smooth::new(0.0, 100.0, rate); 2],
            loops: [Loop::new(); 2],
            feedback: Smooth::new(0.0, 30.0, rate),
            wet_gain: Smooth::new(0.0, 20.0, rate),
            dry_gain: Smooth::new(1.0, 20.0, rate),
            out_gain: Smooth::new(1.0, 20.0, rate),
            hold: Smooth::new(0.0, 25.0, rate),
            drive: 1.0,
            wow: 0.0,
            flutter: 0.0,
            rng: 0x2545_f491,
            drift: [0.0; 2],
            duck_env: Envelope::new(4.0, 220.0, rate),
            duck: Smooth::new(1.0, 30.0, rate),
            meters: Meters::default(),
            grains: [Grains::new(); 2],
            twisted: Smooth::new(0.0, 25.0, rate),
            grain_twist: Twist::Normal,
            ratio: 2.0,
        };
        d.set(&s);
        d.reset();
        d
    }

    pub fn settings(&self) -> &Settings {
        &self.s
    }

    pub fn set(&mut self, s: &Settings) {
        let mode_changed = s.mode != self.s.mode;
        let filters_changed = mode_changed || s.low_cut_hz != self.s.low_cut_hz || s.high_cut_hz != self.s.high_cut_hz;
        self.s = *s;
        let c = s.mode.character();
        let times = s.times_ms();
        for (sm, ms) in self.time.iter_mut().zip(times) {
            sm.set_time(c.glide_ms, self.rate);
            sm.set(ms * 0.001 * self.rate);
        }
        if filters_changed {
            for l in &mut self.loops {
                l.set(s, self.rate);
            }
        }
        self.feedback.set(s.feedback.clamp(0.0, 1.1));
        let mix = s.mix.clamp(0.0, 1.0);
        self.wet_gain.set((mix * 2.0).min(1.0));
        self.dry_gain.set(((1.0 - mix) * 2.0).min(1.0));
        self.out_gain.set(db_to_gain(s.output_db));
        self.hold.set(if s.hold { 1.0 } else { 0.0 });
        self.drive = c.drive + c.grit_drive * s.grit.clamp(0.0, 1.0);
        self.twisted.set(if s.twist == Twist::Normal { 0.0 } else { 1.0 });
        if s.twist != Twist::Normal {
            self.grain_twist = s.twist;
        }
        self.ratio = 2f32.powf(s.pitch_st.clamp(-24.0, 24.0) / 12.0);
    }

    pub fn reset(&mut self) {
        for l in &mut self.line {
            l.fill(0.0);
        }
        let times = self.s.times_ms();
        for (sm, ms) in self.time.iter_mut().zip(times) {
            sm.reset(ms * 0.001 * self.rate);
        }
        for l in &mut self.loops {
            l.reset();
        }
        self.feedback.reset(self.feedback.target());
        self.wet_gain.reset(self.wet_gain.target());
        self.dry_gain.reset(self.dry_gain.target());
        self.out_gain.reset(self.out_gain.target());
        self.hold.reset(self.hold.target());
        self.duck_env.reset();
        self.duck.reset(1.0);
        self.drift = [0.0; 2];
        // start the grains from the current settings, half a grain apart
        let splice = self.s.splice_ms.clamp(10.0, 1000.0) * 0.001 * self.rate;
        for (side, ms) in times.iter().enumerate() {
            let t = ms * 0.001 * self.rate;
            let mut g = Grains::new();
            for k in 0..2 {
                g.start(k, self.grain_twist, t, self.ratio, splice, self.rate, [0.5, 0.5]);
                g.g[k].phase = k as f32 * 0.5;
            }
            self.grains[side] = g;
        }
        self.twisted.reset(self.twisted.target());
    }

    pub fn take_meters(&mut self) -> Meters {
        std::mem::take(&mut self.meters)
    }

    #[inline]
    fn noise(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        let c = self.s.mode.character();
        let wobble = self.s.wobble.clamp(0.0, 1.0);
        let ms = 0.001 * self.rate;

        // modulation: slow wow, fast flutter, a random wander; the right
        // side a quarter turn behind for width
        self.wow = (self.wow + c.wow.1 / self.rate) % 1.0;
        self.flutter = (self.flutter + c.flutter.1 / self.rate) % 1.0;
        let k = 1.0 - (-TAU * 0.8 / self.rate).exp();
        for side in 0..2 {
            let n = self.noise();
            self.drift[side] += (n - self.drift[side]) * k;
        }
        let swing = |phase: f32, side: usize| ((phase + side as f32 * 0.25) * TAU).sin();
        let fb = self.feedback.next();
        let hold = self.hold.next();
        let fb = fb + (1.0 - fb) * hold;
        let feed_in = 1.0 - hold;
        let twisted = self.twisted.next();
        let splice = self.s.splice_ms.clamp(10.0, 1000.0) * ms;

        let mut taps = [0.0; 2];
        for (side, tap) in taps.iter_mut().enumerate() {
            let m = wobble * (c.wow.0 * swing(self.wow, side) + c.flutter.0 * swing(self.flutter, side) + c.drift_ms * self.drift[side] * 6.0);
            let t = self.time[side].next() + m * ms;
            let plain = if twisted < 1.0 { read_line(&self.line[side], self.pos, t) } else { 0.0 };
            let grains = if twisted > 0.0 {
                self.grains[side].next(&self.line[side], self.pos, self.grain_twist, t, self.ratio, splice, self.rate, &mut self.rng)
            } else {
                0.0
            };
            let raw = plain + (grains - plain) * twisted;
            // one pass of colour; Hold keeps the loop as it is
            let coloured = self.loops[side].process(raw);
            let y = coloured + (raw - coloured) * hold;
            // the saturator, normalised so it is unity for small signals;
            // a held loop stays clean so it never fades
            let sat = soft(y * self.drive) / self.drive;
            *tap = sat + (y - sat) * hold;
        }

        let n = self.line[0].len();
        let (w0, w1) = match self.s.routing {
            Routing::PingPong => ((x[0] + x[1]) * 0.5 * feed_in + taps[1] * fb, taps[0] * fb),
            _ => (x[0] * feed_in + taps[0] * fb, x[1] * feed_in + taps[1] * fb),
        };
        self.line[0][self.pos] = undenormal(w0);
        self.line[1][self.pos] = undenormal(w1);
        self.pos = (self.pos + 1) % n;

        // ducking: the echoes dip under what you play
        let level = self.duck_env.next(x[0].abs().max(x[1].abs()));
        self.duck.set(1.0 - self.s.ducking.clamp(0.0, 1.0) * (level * 4.0).min(1.0));
        let duck = self.duck.next();

        let wet = self.wet_gain.next() * duck;
        let dry = self.dry_gain.next();
        let g = self.out_gain.next();
        let y = [(x[0] * dry + taps[0] * wet) * g, (x[1] * dry + taps[1] * wet) * g];

        let m = &mut self.meters;
        m.input = m.input.max(x[0].abs().max(x[1].abs()));
        m.wet = m.wet.max(taps[0].abs().max(taps[1].abs()));
        m.output = m.output.max(y[0].abs().max(y[1].abs()));
        y
    }
}

/// How much one pass through the loop keeps at 1 kHz (filters only), for
/// drawing the echoes.
pub fn pass_gain(s: &Settings, rate: f32) -> f32 {
    let mut l = Loop::new();
    l.set(s, rate);
    let hz = 1_000.0;
    let n = (rate * 0.04) as usize;
    let mut peak: f32 = 0.0;
    for i in 0..n {
        let y = l.process((TAU * hz * i as f32 / rate).sin());
        if i > n * 3 / 4 {
            peak = peak.max(y.abs());
        }
    }
    peak
}

/// One echo as heard: when (s), how loud (linear) and on which side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Echo {
    pub at: f32,
    pub level: f32,
    /// 0 left, 1 right, 2 both.
    pub side: u8,
}

/// The echoes a single hit makes, loudest first, until they fall below
/// -60 dB or `max` of them (saturation ignored).
pub fn echoes(s: &Settings, max: usize) -> Vec<Echo> {
    let g = pass_gain(s, 48_000.0);
    let fb = if s.hold { 1.0 } else { s.feedback.clamp(0.0, 1.1) };
    let loss = if s.hold { 1.0 } else { g * fb };
    let [tl, tr] = s.times_ms().map(|t| t * 0.001);
    let mut out = Vec::new();
    let mut level = if s.hold { 1.0 } else { g };
    for n in 1..=max {
        if level < 0.001 {
            break;
        }
        let shown = level.min(1.0);
        match s.routing {
            Routing::Stereo => out.push(Echo { at: tl * n as f32, level: shown, side: 2 }),
            Routing::PingPong => out.push(Echo { at: tl * n as f32, level: shown, side: if n % 2 == 1 { 0 } else { 1 } }),
            Routing::Wide => {
                out.push(Echo { at: tl * n as f32, level: shown, side: 0 });
                out.push(Echo { at: tr * n as f32, level: shown, side: 1 });
            }
        }
        level *= loss;
    }
    out
}

/// Padisah FX's host-neutral interface (for Padisah's mixer).
pub mod effect {
    use super::{Delay, Mode, Routing, Settings, Twist, DIVISIONS};
    use padisah_fx_dsp::effect::{Effect, EffectInfo, ParamInfo, ParamKind};

    const MODES: &[&str] = &["Clean", "Tape", "Analog", "Dub"];
    const ROUTINGS: &[&str] = &["Stereo", "Ping-pong", "Wide"];
    const TWISTS: &[&str] = &["Normal", "Reverse", "Crystal", "Shimmer", "Scatter"];
    const NOTES: &[&str] = &["1/32", "1/16T", "1/16", "1/16.", "1/8T", "1/8", "1/8.", "1/4T", "1/4", "1/4.", "1/2", "1/2.", "1/1"];

    pub static INFO: EffectInfo = EffectInfo {
        id: "delay",
        name: "Delay",
        kind: "delay",
        accent: [96, 214, 166],
        params: &[
            ParamInfo::new("mode", "Mode", 0.0, 3.0, 1.0, ParamKind::Choice(MODES)),
            ParamInfo::new("routing", "Stereo", 0.0, 2.0, 0.0, ParamKind::Choice(ROUTINGS)),
            ParamInfo::new("time", "Time", 1.0, 2000.0, 375.0, ParamKind::Linear(" ms")).main(),
            ParamInfo::new("sync", "Sync", 0.0, 1.0, 0.0, ParamKind::Toggle),
            ParamInfo::new("division", "Note", 0.0, 12.0, 6.0, ParamKind::Choice(NOTES)),
            ParamInfo::new("feedback", "Feedback", 0.0, 1.1, 0.45, ParamKind::Percent),
            ParamInfo::new("wobble", "Wobble", 0.0, 1.0, 0.3, ParamKind::Percent),
            ParamInfo::new("grit", "Grit", 0.0, 1.0, 0.25, ParamKind::Percent),
            ParamInfo::new("lowcut", "Low cut", 20.0, 2000.0, 80.0, ParamKind::Linear(" Hz")),
            ParamInfo::new("highcut", "High cut", 1000.0, 20000.0, 9000.0, ParamKind::Linear(" Hz")),
            ParamInfo::new("ducking", "Ducking", 0.0, 1.0, 0.0, ParamKind::Percent),
            ParamInfo::new("mix", "Mix", 0.0, 1.0, 0.3, ParamKind::Percent),
            ParamInfo::new("hold", "Hold", 0.0, 1.0, 0.0, ParamKind::Toggle),
            ParamInfo::new("twist", "Twist", 0.0, 4.0, 0.0, ParamKind::Choice(TWISTS)),
            ParamInfo::new("pitch", "Pitch", -12.0, 12.0, 12.0, ParamKind::Linear(" st")).bipolar(),
            ParamInfo::new("splice", "Splice", 20.0, 500.0, 120.0, ParamKind::Linear(" ms")),
        ],
        presets: crate::presets::PRESETS,
    };

    pub struct DelayEffect {
        dsp: Delay,
        settings: Settings,
        bypass: bool,
    }

    impl DelayEffect {
        pub fn new(rate: f32) -> Self {
            let mut e = Self { dsp: Delay::new(rate), settings: Settings::default(), bypass: false };
            for (i, p) in INFO.params.iter().enumerate() {
                e.write(i, p.default);
            }
            e.apply();
            e.dsp.reset();
            e
        }

        fn write(&mut self, index: usize, v: f32) {
            let s = &mut self.settings;
            match INFO.params.get(index).map(|p| p.id) {
                Some("mode") => s.mode = Mode::ALL[(v.round() as usize).min(3)],
                Some("routing") => s.routing = Routing::ALL[(v.round() as usize).min(2)],
                Some("time") => s.time_ms = v,
                Some("sync") => s.sync = v >= 0.5,
                Some("division") => s.division = (v.round() as usize).min(DIVISIONS.len() - 1),
                Some("feedback") => s.feedback = v,
                Some("wobble") => s.wobble = v,
                Some("grit") => s.grit = v,
                Some("lowcut") => s.low_cut_hz = v,
                Some("highcut") => s.high_cut_hz = v,
                Some("ducking") => s.ducking = v,
                Some("mix") => s.mix = v,
                Some("hold") => s.hold = v >= 0.5,
                Some("twist") => s.twist = Twist::ALL[(v.round() as usize).min(4)],
                Some("pitch") => s.pitch_st = v,
                Some("splice") => s.splice_ms = v,
                _ => {}
            }
        }

        fn apply(&mut self) {
            let mut s = self.settings;
            if self.bypass {
                // the echoes already in the line keep ringing out, nothing
                // new goes in
                s.mix = 0.0;
            }
            self.dsp.set(&s);
        }
    }

    impl Effect for DelayEffect {
        fn info(&self) -> &'static EffectInfo {
            &INFO
        }

        fn set_param(&mut self, index: usize, value: f32) {
            if let Some(p) = INFO.params.get(index) {
                self.write(index, p.clamp(value));
                self.apply();
            }
        }

        fn set_bypass(&mut self, bypass: bool) {
            self.bypass = bypass;
            self.apply();
        }

        fn set_tempo(&mut self, bpm: f32) {
            if (bpm - self.settings.tempo).abs() > 1e-3 {
                self.settings.tempo = bpm;
                self.apply();
            }
        }

        #[inline]
        fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
            self.dsp.process(x)
        }

        fn latency(&self) -> usize {
            0
        }

        fn reset(&mut self) {
            self.dsp.reset();
        }

        fn activity(&mut self) -> f32 {
            self.dsp.take_meters().wet.min(1.0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    fn clean(s: Settings) -> Settings {
        Settings { wobble: 0.0, grit: 0.0, mode: Mode::Clean, low_cut_hz: 10.0, high_cut_hz: 20_000.0, mix: 1.0, ..s }
    }

    /// Run an impulse and return the output.
    fn run(s: &Settings, secs: f32) -> Vec<[f32; 2]> {
        let mut d = Delay::new(RATE);
        d.set(s);
        d.reset();
        (0..(secs * RATE) as usize)
            .map(|i| d.process(if i == 0 { [1.0, 1.0] } else { [0.0, 0.0] }))
            .collect()
    }

    fn peak_near(y: &[[f32; 2]], side: usize, at_s: f32) -> (usize, f32) {
        let c = (at_s * RATE) as usize;
        (c - 200..c + 200).map(|i| (i, y[i][side].abs())).fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a })
    }

    #[test]
    fn echoes_land_on_time() {
        let s = clean(Settings { sync: false, time_ms: 250.0, feedback: 0.5, ..Settings::default() });
        let y = run(&s, 1.0);
        for n in 1..=3 {
            let (i, p) = peak_near(&y, 0, 0.25 * n as f32);
            assert!((i as i64 - (12_000 * n) as i64).abs() <= 1, "echo {n} at {i}");
            assert!(p > 0.05, "echo {n} too quiet: {p}");
        }
        // at 100% mix the dry is gone
        assert!(y[0][0].abs() < 1e-3);
    }

    #[test]
    fn sync_follows_the_tempo() {
        let s = Settings { sync: true, division: 6, tempo: 120.0, ..Settings::default() };
        assert!((s.base_ms() - 375.0).abs() < 1e-3);
        let s = Settings { tempo: 90.0, division: 8, ..s };
        assert!((s.base_ms() - 666.667).abs() < 0.01);
    }

    #[test]
    fn ping_pong_alternates() {
        let s = clean(Settings { sync: false, time_ms: 100.0, feedback: 0.8, routing: Routing::PingPong, ..Settings::default() });
        let y = run(&s, 0.5);
        let (_, l1) = peak_near(&y, 0, 0.1);
        let (_, r1) = peak_near(&y, 1, 0.1);
        let (_, l2) = peak_near(&y, 0, 0.2);
        let (_, r2) = peak_near(&y, 1, 0.2);
        assert!(l1 > 0.3 && r1 < 1e-3, "first echo left: {l1} {r1}");
        assert!(r2 > 0.2 && l2 < 1e-3, "second echo right: {l2} {r2}");
    }

    #[test]
    fn wide_puts_the_right_side_later() {
        let s = clean(Settings { sync: false, time_ms: 200.0, feedback: 0.0, routing: Routing::Wide, ..Settings::default() });
        let y = run(&s, 0.5);
        let (i, _) = peak_near(&y, 1, 0.3);
        assert!((i as i64 - 14_400).abs() <= 1, "right echo at {i}");
    }

    #[test]
    fn runaway_feedback_stays_bounded_in_every_mode() {
        for mode in Mode::ALL {
            for routing in Routing::ALL {
                let s = Settings { mode, routing, sync: false, time_ms: 40.0, feedback: 1.1, grit: 1.0, wobble: 1.0, ..Settings::default() };
                let mut d = Delay::new(RATE);
                d.set(&s);
                let mut worst: f32 = 0.0;
                for i in 0..(RATE * 6.0) as usize {
                    let x = if i < 4800 { ((i as f32) * 0.05).sin() } else { 0.0 };
                    let y = d.process([x, x]);
                    assert!(y[0].is_finite() && y[1].is_finite());
                    worst = worst.max(y[0].abs()).max(y[1].abs());
                }
                assert!(worst < 4.0, "{mode:?} {routing:?} reached {worst}");
            }
        }
    }

    #[test]
    fn hold_keeps_the_loop_going() {
        let s = Settings { sync: false, time_ms: 100.0, feedback: 0.3, mix: 1.0, ..Settings::default() };
        let mut d = Delay::new(RATE);
        d.set(&s);
        for i in 0..4800 {
            let x = ((i as f32) * 0.03).sin() * 0.5;
            d.process([x, x]);
        }
        d.set(&Settings { hold: true, ..s });
        let mut late: f32 = 0.0;
        for i in 0..(RATE * 4.0) as usize {
            // anything played now is kept out of the loop
            let y = d.process([0.3, 0.3]);
            if i > (RATE * 3.0) as usize {
                late = late.max(y[0].abs());
            }
        }
        assert!(late > 0.1, "the held loop faded to {late}");
    }

    /// Rising zero crossings per second over `y[from..]`, left side.
    fn pitch_of(y: &[[f32; 2]], from: usize) -> f32 {
        let seg = &y[from..];
        let n = seg.windows(2).filter(|w| w[0][0] <= 0.0 && w[1][0] > 0.0).count();
        n as f32 / (seg.len() as f32 / RATE)
    }

    #[test]
    fn crystal_and_shimmer_shift_the_pitch() {
        for twist in [Twist::Crystal, Twist::Shimmer] {
            let s = clean(Settings { sync: false, time_ms: 200.0, feedback: 0.0, twist, pitch_st: 12.0, ..Settings::default() });
            let mut d = Delay::new(RATE);
            d.set(&s);
            d.reset();
            let y: Vec<[f32; 2]> = (0..(RATE * 2.0) as usize).map(|i| {
                let x = (i as f32 / RATE * TAU * 300.0).sin() * 0.3;
                d.process([x, x])
            }).collect();
            let f = pitch_of(&y, (RATE * 0.8) as usize);
            assert!((f - 600.0).abs() < 40.0, "{twist:?}: {f} Hz");
        }
    }

    #[test]
    fn reverse_plays_backwards() {
        // 200 Hz then 800 Hz comes back as 800 Hz then 200 Hz
        let s = clean(Settings { sync: false, time_ms: 300.0, feedback: 0.0, twist: Twist::Reverse, ..Settings::default() });
        let mut d = Delay::new(RATE);
        d.set(&s);
        d.reset();
        let half = (RATE * 0.15) as usize;
        let y: Vec<[f32; 2]> = (0..(RATE * 0.7) as usize)
            .map(|i| {
                let hz = if i < half { 200.0 } else { 800.0 };
                let x = if i < 2 * half { (i as f32 / RATE * TAU * hz).sin() * 0.5 } else { 0.0 };
                d.process([x, x])
            })
            .collect();
        let at = |a: f32, b: f32| pitch_of(&y[..(b * RATE) as usize], (a * RATE) as usize);
        let (first, second) = (at(0.32, 0.43), at(0.47, 0.58));
        assert!((first - 800.0).abs() < 60.0 && (second - 200.0).abs() < 30.0, "{first} Hz then {second} Hz");
    }

    #[test]
    fn every_twist_stays_bounded() {
        for twist in Twist::ALL {
            for mode in Mode::ALL {
                let s = Settings { twist, mode, sync: false, time_ms: 90.0, feedback: 1.1, grit: 1.0, wobble: 1.0, pitch_st: 12.0, splice_ms: 40.0, ..Settings::default() };
                let mut d = Delay::new(RATE);
                d.set(&s);
                let mut worst: f32 = 0.0;
                for i in 0..(RATE * 4.0) as usize {
                    let x = if i < 4800 { ((i as f32) * 0.05).sin() } else { 0.0 };
                    let y = d.process([x, x]);
                    assert!(y[0].is_finite() && y[1].is_finite());
                    worst = worst.max(y[0].abs()).max(y[1].abs());
                }
                assert!(worst < 4.0, "{twist:?} {mode:?} reached {worst}");
            }
        }
    }

    #[test]
    fn the_echo_list_fades_and_respects_hold() {
        let s = Settings { feedback: 0.5, ..Settings::default() };
        let e = echoes(&s, 32);
        assert!(e.len() > 3 && e.windows(2).all(|w| w[1].level <= w[0].level));
        let h = echoes(&Settings { hold: true, ..s }, 8);
        assert_eq!(h.len(), 8);
        assert!(h.iter().all(|e| (e.level - 1.0).abs() < 1e-6));
    }
}
