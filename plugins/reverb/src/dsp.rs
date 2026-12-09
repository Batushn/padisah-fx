//! Padisah Reverb's sound: a 16-line feedback delay network.
//!
//! ```text
//! in ─ pre-delay ─┬─ early reflections ───────────────────────────┐
//!                 └─ 4 allpass diffusers ─ 16 modulated delays ─┐  │
//!                        ▲   (each with its own decay filter)   │  │
//!                        └──────── Hadamard mixing ◄────────────┘  │
//!                                   └─ output taps ─ + ◄───────────┘
//!                                        ─ low/high cut ─ width ─ mix
//! ```
//!
//! Each line's loop gain is set from its length so the whole tail decays by
//! 60 dB in the Decay time; a one-pole filter in each loop makes the highs
//! die sooner (Damping). The delays drift slowly and independently
//! (Modulation), which keeps the tail from ringing metallic.

use padisah_fx_dsp::filter::{Svf, SvfMode};
use padisah_fx_dsp::smooth::Smooth;
use padisah_fx_dsp::undenormal;

pub const LINES: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    /// Small and woody, dense early reflections.
    Room,
    /// A concert hall: wide, smooth, with a sense of distance.
    #[default]
    Hall,
    /// A steel plate: instant, dense and bright, no reflections.
    Plate,
    /// Huge and drifting, heavily modulated, for ambient washes.
    Cloud,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Room, Mode::Hall, Mode::Plate, Mode::Cloud];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Room => "Room",
            Mode::Hall => "Hall",
            Mode::Plate => "Plate",
            Mode::Cloud => "Cloud",
        }
    }

    fn shape(self) -> Shape {
        match self {
            Mode::Room => Shape {
                min_ms: 7.0,
                max_ms: 31.0,
                diffusers_ms: [3.1, 4.7, 7.3, 11.1],
                diffusion: 0.62,
                mod_ms: 0.25,
                mod_hz: 0.6,
                early: &[(3.4, 0.62, -0.6), (5.9, 0.55, 0.7), (8.7, 0.48, -0.2), (11.3, 0.44, 0.5), (14.6, 0.4, -0.8), (18.2, 0.33, 0.3), (23.9, 0.27, -0.4), (29.1, 0.22, 0.8)],
            },
            Mode::Hall => Shape {
                min_ms: 28.0,
                max_ms: 97.0,
                diffusers_ms: [4.7, 7.9, 13.3, 21.1],
                diffusion: 0.68,
                mod_ms: 0.45,
                mod_hz: 0.35,
                early: &[(11.0, 0.5, -0.5), (17.3, 0.42, 0.6), (26.9, 0.36, -0.7), (37.4, 0.3, 0.4), (49.6, 0.24, -0.2), (63.1, 0.18, 0.7)],
            },
            Mode::Plate => Shape {
                min_ms: 9.0,
                max_ms: 47.0,
                diffusers_ms: [2.3, 3.7, 6.1, 9.7],
                diffusion: 0.76,
                mod_ms: 0.18,
                mod_hz: 0.9,
                early: &[],
            },
            Mode::Cloud => Shape {
                min_ms: 45.0,
                max_ms: 163.0,
                diffusers_ms: [9.1, 14.3, 23.9, 37.7],
                diffusion: 0.72,
                mod_ms: 1.9,
                mod_hz: 0.13,
                early: &[(31.0, 0.2, -0.8), (67.0, 0.16, 0.8)],
            },
        }
    }
}

/// The colour of an era: the reverb as old hardware would have made it.
/// Older eras run the wet signal at a lower sample rate (with its aliasing
/// grit), with fewer bits, less bandwidth and more chorus-like drift.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Era {
    /// Clean, full bandwidth.
    #[default]
    Now,
    /// Early digital racks: a little soft at the top.
    Nineties,
    /// Bright and grainy: 12 bits at 25 kHz.
    Eighties,
    /// Dark and swimmy: 12 bits at 20 kHz, lots of drift, a little hiss.
    Seventies,
}

impl Era {
    pub const ALL: [Era; 4] = [Era::Now, Era::Nineties, Era::Eighties, Era::Seventies];

    pub fn name(self) -> &'static str {
        match self {
            Era::Now => "Now",
            Era::Nineties => "1990s",
            Era::Eighties => "1980s",
            Era::Seventies => "1970s",
        }
    }

    fn colour(self) -> Colour {
        match self {
            Era::Now => Colour { rate: 0.0, bits: 0.0, band_hz: 0.0, drift: 1.0, damp: 0.0, drive: 0.0, hiss: 0.0 },
            Era::Nineties => Colour { rate: 32_000.0, bits: 16.0, band_hz: 13_000.0, drift: 0.8, damp: 0.05, drive: 0.0, hiss: 0.0 },
            Era::Eighties => Colour { rate: 25_000.0, bits: 12.0, band_hz: 10_000.0, drift: 0.55, damp: -0.12, drive: 0.25, hiss: 0.000_04 },
            Era::Seventies => Colour { rate: 20_000.0, bits: 12.0, band_hz: 7_000.0, drift: 2.2, damp: 0.18, drive: 0.6, hiss: 0.000_12 },
        }
    }
}

/// What an era does to the sound (0 means off).
#[derive(Clone, Copy)]
struct Colour {
    /// Sample rate of the wet signal.
    rate: f32,
    bits: f32,
    /// Bandwidth into and out of the tank.
    band_hz: f32,
    /// Modulation multiplier.
    drift: f32,
    /// Added damping.
    damp: f32,
    /// Soft saturation of the tank input.
    drive: f32,
    /// Noise floor of the wet signal.
    hiss: f32,
}

/// Octave-up pitch shifter (two crossfaded sweeping taps), for shimmer.
struct Octave {
    line: Line,
    phase: f32,
    window: f32,
}

impl Octave {
    fn new(rate: f32) -> Self {
        let window = 0.06 * rate;
        Self { line: Line::new(window as usize + 8), phase: 0.0, window }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        self.line.write(x);
        self.phase = (self.phase + 1.0 / self.window) % 1.0;
        let mut y = 0.0;
        for k in [0.0, 0.5] {
            let p = (self.phase + k) % 1.0;
            // the delay shrinks one sample per sample: twice the pitch
            let d = 2.0 + (1.0 - p) * self.window;
            let w = (std::f32::consts::PI * p).sin();
            y += self.line.read(d) * w * w;
        }
        y
    }
}

/// The structure behind a mode.
struct Shape {
    min_ms: f32,
    max_ms: f32,
    diffusers_ms: [f32; 4],
    diffusion: f32,
    mod_ms: f32,
    mod_hz: f32,
    /// (time ms, gain, pan -1..1)
    early: &'static [(f32, f32, f32)],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub mode: Mode,
    /// 0..1, scales the room.
    pub size: f32,
    /// RT60 in seconds.
    pub decay_s: f32,
    pub predelay_ms: f32,
    /// 0..1: how much faster the highs die.
    pub damping: f32,
    /// 0..1
    pub modulation: f32,
    /// 0..1 level of the early reflections.
    pub early: f32,
    pub low_cut_hz: f32,
    pub high_cut_hz: f32,
    /// 0 mono .. 1 normal .. 1.5 extra wide
    pub width: f32,
    /// 0..1 dry/wet
    pub mix: f32,
    /// Hold the tail forever and stop taking input.
    pub freeze: bool,
    /// The colour of old hardware.
    pub era: Era,
    /// 0..1: an octave up fed back into the tail, so it rises and glows.
    pub shimmer: f32,
    /// 0..1: the wet ducks under the dry signal and blooms in the gaps.
    pub ducking: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Hall,
            size: 0.6,
            decay_s: 2.4,
            predelay_ms: 18.0,
            damping: 0.45,
            modulation: 0.5,
            early: 0.5,
            low_cut_hz: 120.0,
            high_cut_hz: 11_000.0,
            width: 1.0,
            mix: 0.3,
            freeze: false,
            era: Era::Now,
            shimmer: 0.0,
            ducking: 0.0,
        }
    }
}

/// A delay line with a fractional, cubic-interpolated read.
#[derive(Clone)]
struct Line {
    buf: Vec<f32>,
    mask: usize,
    pos: usize,
}

impl Line {
    fn new(max: usize) -> Self {
        let n = (max + 4).next_power_of_two();
        Self {
            buf: vec![0.0; n],
            mask: n - 1,
            pos: 0,
        }
    }

    #[inline]
    fn write(&mut self, x: f32) {
        self.buf[self.pos] = x;
        self.pos = (self.pos + 1) & self.mask;
    }

    /// The sample written `d` samples ago (d ≥ 1), Hermite-interpolated.
    #[inline]
    fn read(&self, d: f32) -> f32 {
        let d = d.max(1.0);
        let i = d.floor();
        let f = d - i;
        let i = i as usize;
        let at = |k: usize| self.buf[(self.pos.wrapping_sub(k)) & self.mask];
        let (xm1, x0, x1, x2) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        let c1 = 0.5 * (x1 - xm1);
        let c2 = xm1 - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
        let c3 = 0.5 * (x2 - xm1) + 1.5 * (x0 - x1);
        ((c3 * f + c2) * f + c1) * f + x0
    }

    #[inline]
    fn tap(&self, d: usize) -> f32 {
        self.buf[(self.pos.wrapping_sub(d.max(1))) & self.mask]
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
    }
}

/// Schroeder allpass.
#[derive(Clone)]
struct Allpass {
    line: Line,
    len: usize,
}

impl Allpass {
    #[inline]
    fn process(&mut self, x: f32, g: f32) -> f32 {
        let d = self.line.tap(self.len);
        let v = x + g * d;
        self.line.write(undenormal(v));
        d - g * v
    }
}

/// In-place fast Walsh–Hadamard transform, scaled to stay energy-preserving.
#[inline]
fn hadamard(x: &mut [f32; LINES]) {
    let mut h = 1;
    while h < LINES {
        let mut i = 0;
        while i < LINES {
            for j in i..i + h {
                let (a, b) = (x[j], x[j + h]);
                x[j] = a + b;
                x[j + h] = a - b;
            }
            i += h * 2;
        }
        h *= 2;
    }
    for v in x.iter_mut() {
        *v *= 0.25; // 1 / sqrt(16)
    }
}

/// Output taps: two rows of a Hadamard matrix, so left and right hear the
/// lines with different signs (and so stay decorrelated).
const TAP_L: [f32; LINES] = [1., 1., 1., 1., 1., 1., 1., 1., -1., -1., -1., -1., -1., -1., -1., -1.];
const TAP_R: [f32; LINES] = [1., -1., 1., -1., -1., 1., -1., 1., 1., -1., 1., -1., -1., 1., -1., 1.];

/// Levels for the UI, gathered since the last [`Reverb::take_meters`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Meters {
    pub input: f32,
    pub wet: f32,
    pub output: f32,
}

pub struct Reverb {
    rate: f32,
    target: Settings,
    mode: Mode,
    lines: Vec<Line>,
    /// Current (smoothed) delay of each line in samples.
    len: [f32; LINES],
    len_target: [f32; LINES],
    gain: [f32; LINES],
    /// One-pole damping per line: coefficient and state.
    damp_a: [f32; LINES],
    damp_s: [f32; LINES],
    state: [f32; LINES],
    lfo: [f32; LINES],
    lfo_inc: [f32; LINES],
    mod_depth: f32,
    diffusers: [[Allpass; 4]; 2],
    diffusion: f32,
    pre: [Line; 2],
    early: Line,
    low: [Svf; 2],
    high: [Svf; 2],
    size: Smooth,
    decay: Smooth,
    predelay: Smooth,
    damping: Smooth,
    modulation: Smooth,
    early_level: Smooth,
    width: Smooth,
    mix: Smooth,
    /// Input gate: fades the input out while frozen.
    feed: Smooth,
    tick: u32,
    meters: Meters,
    // era
    era: Era,
    band_in: [Svf; 2],
    band_out: [[Svf; 2]; 2],
    hold: [f32; 2],
    hold_phase: f32,
    noise: u32,
    // shimmer and ducking
    octave: Octave,
    shim_hp: Svf,
    shim_lp: Svf,
    shim_fb: f32,
    shimmer: Smooth,
    ducking: Smooth,
    duck_env: f32,
    duck_gain: f32,
}

const MAX_LINE_MS: f32 = 163.0 * 1.6 + 10.0;
const MAX_PREDELAY_MS: f32 = 250.0;

impl Reverb {
    pub fn new(rate: f32) -> Self {
        let s = Settings::default();
        let ms = |ms: f32| (ms * 0.001 * rate) as usize;
        let ap = |len_ms: f32| Allpass {
            line: Line::new(ms(40.0 * 1.6)),
            len: ms(len_ms).max(1),
        };
        let mut r = Self {
            rate,
            target: s,
            mode: s.mode,
            lines: (0..LINES).map(|_| Line::new(ms(MAX_LINE_MS))).collect(),
            len: [1.0; LINES],
            len_target: [1.0; LINES],
            gain: [0.0; LINES],
            damp_a: [0.0; LINES],
            damp_s: [0.0; LINES],
            state: [0.0; LINES],
            lfo: std::array::from_fn(|i| i as f32 * 0.618_034 % 1.0),
            lfo_inc: [0.0; LINES],
            mod_depth: 0.0,
            diffusers: std::array::from_fn(|_| std::array::from_fn(|_| ap(5.0))),
            diffusion: 0.6,
            pre: [Line::new(ms(MAX_PREDELAY_MS) + 4), Line::new(ms(MAX_PREDELAY_MS) + 4)],
            early: Line::new(ms(120.0) + ms(MAX_PREDELAY_MS)),
            low: [Svf::default(); 2],
            high: [Svf::default(); 2],
            size: Smooth::new(s.size, 250.0, rate),
            decay: Smooth::new(s.decay_s, 120.0, rate),
            predelay: Smooth::new(s.predelay_ms, 80.0, rate),
            damping: Smooth::new(s.damping, 60.0, rate),
            modulation: Smooth::new(s.modulation, 60.0, rate),
            early_level: Smooth::new(s.early, 30.0, rate),
            width: Smooth::new(s.width, 30.0, rate),
            mix: Smooth::new(s.mix, 20.0, rate),
            feed: Smooth::new(1.0, 15.0, rate),
            tick: 0,
            meters: Meters::default(),
            era: Era::Now,
            band_in: [Svf::default(); 2],
            band_out: [[Svf::default(); 2]; 2],
            hold: [0.0; 2],
            hold_phase: 0.0,
            noise: 0x1234_5678,
            octave: Octave::new(rate),
            shim_hp: Svf::default(),
            shim_lp: Svf::default(),
            shim_fb: 0.0,
            shimmer: Smooth::new(0.0, 40.0, rate),
            ducking: Smooth::new(0.0, 30.0, rate),
            duck_env: 0.0,
            duck_gain: 1.0,
        };
        r.shim_hp.set(SvfMode::Highpass, 300.0, 0.707, 0.0, rate);
        r.shim_lp.set(SvfMode::Lowpass, 6_500.0, 0.707, 0.0, rate);
        r.set_era(Era::Now);
        r.apply_mode(s.mode);
        r.update();
        r.len = r.len_target;
        r
    }

    pub fn latency(&self) -> usize {
        0
    }

    pub fn settings(&self) -> &Settings {
        &self.target
    }

    pub fn set(&mut self, s: &Settings) {
        self.target = *s;
        self.size.set(s.size.clamp(0.0, 1.0));
        self.decay.set(s.decay_s.clamp(0.1, 60.0));
        self.predelay.set(s.predelay_ms.clamp(0.0, MAX_PREDELAY_MS));
        self.damping.set(s.damping.clamp(0.0, 1.0));
        self.modulation.set(s.modulation.clamp(0.0, 1.0));
        self.early_level.set(s.early.clamp(0.0, 1.0));
        self.width.set(s.width.clamp(0.0, 1.5));
        self.mix.set(s.mix.clamp(0.0, 1.0));
        self.feed.set(if s.freeze { 0.0 } else { 1.0 });
        let (lo, hi) = (s.low_cut_hz.clamp(10.0, 2_000.0), s.high_cut_hz.clamp(500.0, 22_000.0));
        for f in &mut self.low {
            f.set(SvfMode::Highpass, lo, 0.707, 0.0, self.rate);
        }
        for f in &mut self.high {
            f.set(SvfMode::Lowpass, hi, 0.707, 0.0, self.rate);
        }
        self.shimmer.set(s.shimmer.clamp(0.0, 1.0));
        self.ducking.set(s.ducking.clamp(0.0, 1.0));
        if s.era != self.era {
            self.set_era(s.era);
        }
    }

    fn set_era(&mut self, era: Era) {
        self.era = era;
        let c = era.colour();
        let band = if c.band_hz > 0.0 { c.band_hz.min(self.rate * 0.45) } else { self.rate * 0.45 };
        for f in self.band_in.iter_mut().chain(self.band_out.iter_mut().flatten()) {
            f.set(SvfMode::Lowpass, band, 0.707, 0.0, self.rate);
        }
    }

    pub fn take_meters(&mut self) -> Meters {
        std::mem::take(&mut self.meters)
    }

    pub fn reset(&mut self) {
        for l in &mut self.lines {
            l.clear();
        }
        for side in &mut self.diffusers {
            for a in side {
                a.line.clear();
            }
        }
        for p in &mut self.pre {
            p.clear();
        }
        self.early.clear();
        self.state = [0.0; LINES];
        self.damp_s = [0.0; LINES];
        self.octave.line.clear();
        self.shim_fb = 0.0;
        self.hold = [0.0; 2];
        self.duck_env = 0.0;
        self.duck_gain = 1.0;
        for f in self.band_in.iter_mut().chain(self.band_out.iter_mut().flatten()).chain([&mut self.shim_hp, &mut self.shim_lp]) {
            f.reset();
        }
        for f in self.low.iter_mut().chain(self.high.iter_mut()) {
            f.reset();
        }
        for sm in [&mut self.size, &mut self.decay, &mut self.predelay, &mut self.damping, &mut self.modulation, &mut self.early_level, &mut self.width, &mut self.mix, &mut self.feed, &mut self.shimmer, &mut self.ducking] {
            sm.reset(sm.target());
        }
        if self.target.mode != self.mode {
            self.apply_mode(self.target.mode);
        }
        self.update();
        self.len = self.len_target;
    }

    fn apply_mode(&mut self, mode: Mode) {
        self.mode = mode;
        let sh = mode.shape();
        for side in 0..2 {
            for (k, a) in self.diffusers[side].iter_mut().enumerate() {
                // the right side's diffusers are a little longer
                let ms = sh.diffusers_ms[k] * if side == 1 { 1.09 } else { 1.0 };
                a.len = ((ms * 0.001 * self.rate) as usize).clamp(1, a.line.mask - 2);
            }
        }
        self.diffusion = sh.diffusion;
    }

    /// Recompute lengths, gains and filters from the smoothed settings.
    fn update(&mut self) {
        let sh = self.mode.shape();
        let size = self.size.value();
        let scale = 0.55 + size * 1.05;
        // the interpolated, drifting reads soak up a little energy every
        // pass (about 6% of the decay time); aim long by that much
        let rt = if self.target.freeze { 1e9 } else { self.decay.value() * 1.065 };
        let colour = self.era.colour();
        let damping = if self.target.freeze { 0.0 } else { (self.damping.value() + colour.damp).clamp(0.0, 1.0) };
        for i in 0..LINES {
            // lengths spread geometrically between the mode's bounds, nudged
            // off any common pattern
            let u = i as f32 / (LINES - 1) as f32;
            let ms = sh.min_ms * (sh.max_ms / sh.min_ms).powf(u) * (1.0 + 0.031 * ((i * 7 % 5) as f32 - 2.0));
            let samples = (ms * scale * 0.001 * self.rate).max(8.0);
            self.len_target[i] = samples;
            // the loop is the line plus the read offset (see `process`)
            let loop_len = samples + 2.0;
            let g = 10f32.powf(-3.0 * loop_len / (rt * self.rate));
            // highs decay faster: the loop's gain at Nyquist
            let hf_rt = rt * (1.0 - 0.88 * damping);
            let g_hf = 10f32.powf(-3.0 * loop_len / (hf_rt.max(0.05) * self.rate));
            let ratio = (g_hf / g).clamp(0.0, 1.0);
            self.gain[i] = g;
            self.damp_a[i] = (1.0 - ratio) / (1.0 + ratio);
            self.lfo_inc[i] = sh.mod_hz * (0.71 + 0.58 * ((i * 5 % 16) as f32 / 15.0)) / self.rate;
        }
        self.mod_depth = sh.mod_ms * 0.001 * self.rate * self.modulation.value() * 2.0 * colour.drift;
    }

    #[inline]
    #[allow(clippy::needless_range_loop)]
    pub fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        if self.target.mode != self.mode {
            self.apply_mode(self.target.mode);
        }
        // smoothed settings, coefficients every 32 samples
        self.size.next();
        self.decay.next();
        self.damping.next();
        self.modulation.next();
        let predelay = self.predelay.next();
        let early_level = self.early_level.next();
        let width = self.width.next();
        let mix = self.mix.next();
        let feed = self.feed.next();
        let shimmer = self.shimmer.next();
        let ducking = self.ducking.next();
        let colour = self.era.colour();
        if self.tick == 0 {
            self.update();
        }
        self.tick = (self.tick + 1) % 32;

        // pre-delay
        let pd = (predelay * 0.001 * self.rate).max(1.0);
        let mut v = [0.0f32; 2];
        for c in 0..2 {
            self.pre[c].write(x[c] * feed);
            v[c] = self.pre[c].read(pd);
        }
        // early reflections from the pre-delayed mono signal
        self.early.write(0.5 * (v[0] + v[1]));
        let mut er = [0.0f32; 2];
        let sh = self.mode.shape();
        let erscale = 0.6 + self.size.value() * 0.8;
        for &(ms, g, pan) in sh.early {
            let s = self.early.tap((ms * erscale * 0.001 * self.rate) as usize) * g;
            er[0] += s * (1.0 - pan).min(1.0);
            er[1] += s * (1.0 + pan).min(1.0);
        }

        // shimmer: last sample's octave-up tail goes back in
        if shimmer > 0.0 {
            let s = self.shim_fb * shimmer * 0.62 * feed.max(0.0);
            v[0] += s;
            v[1] += s;
        }
        // an era narrows the band into the tank and drives it a little
        if colour.band_hz > 0.0 {
            for c in 0..2 {
                v[c] = self.band_in[c].process(v[c]);
                if colour.drive > 0.0 {
                    let k = 1.0 + colour.drive * 2.0;
                    v[c] = (v[c] * k).tanh() / k;
                }
            }
        }

        // diffusion
        let g = self.diffusion;
        for c in 0..2 {
            for a in self.diffusers[c].iter_mut() {
                v[c] = a.process(v[c], g);
            }
        }

        // the network
        let mut out = [0.0f32; LINES];
        for i in 0..LINES {
            self.len[i] += (self.len_target[i] - self.len[i]) * 0.0004;
            self.lfo[i] = (self.lfo[i] + self.lfo_inc[i]) % 1.0;
            let wobble = (self.lfo[i] * std::f32::consts::TAU).sin() * self.mod_depth;
            let y = self.lines[i].read(self.len[i] + wobble + 2.0);
            // decay and damping
            let a = self.damp_a[i];
            self.damp_s[i] = undenormal((1.0 - a) * y * self.gain[i] + a * self.damp_s[i]);
            out[i] = self.damp_s[i];
        }
        let mut fb = out;
        hadamard(&mut fb);
        for i in 0..LINES {
            let inject = v[i & 1] * if (i >> 1) & 1 == 0 { 1.0 } else { -1.0 } * 0.5;
            self.lines[i].write(undenormal(fb[i] + inject));
        }

        let (mut wl, mut wr) = (0.0f32, 0.0f32);
        for i in 0..LINES {
            wl += out[i] * TAP_L[i];
            wr += out[i] * TAP_R[i];
        }
        let norm = 0.25;
        if shimmer > 0.0 {
            let up = self.octave.process(0.5 * (wl + wr) * norm);
            self.shim_fb = undenormal(self.shim_lp.process(self.shim_hp.process(up)).tanh());
        }
        let mut w = [wl * norm + er[0] * early_level, wr * norm + er[1] * early_level];
        // an era's converters: a lower sample rate (held, with its images
        // half filtered away), fewer bits and a little hiss
        if colour.rate > 0.0 && colour.rate < self.rate {
            self.hold_phase += colour.rate / self.rate;
            if self.hold_phase >= 1.0 {
                self.hold_phase -= 1.0;
                let q = 2f32.powf(colour.bits - 1.0);
                for c in 0..2 {
                    self.noise = self.noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let n = ((self.noise >> 9) as f32 / 8_388_608.0 - 1.0) * colour.hiss;
                    let x = self.band_out[0][c].process(w[c]) + n;
                    self.hold[c] = (x * q).round() / q;
                }
            }
            for c in 0..2 {
                w[c] = self.band_out[1][c].process(self.hold[c]);
            }
        }
        // ducking: the wet steps aside while the dry plays
        let level = x[0].abs().max(x[1].abs());
        let (att, rel) = (1.0 - (-1.0 / (0.004 * self.rate)).exp(), 1.0 - (-1.0 / (0.22 * self.rate)).exp());
        self.duck_env += (level - self.duck_env) * if level > self.duck_env { att } else { rel };
        let duck = 1.0 / (1.0 + ducking * 10.0 * self.duck_env);
        self.duck_gain += (duck - self.duck_gain) * att;
        for v in &mut w {
            *v *= self.duck_gain;
        }
        for c in 0..2 {
            w[c] = self.high[c].process(self.low[c].process(w[c]));
        }
        // width (mid/side)
        let mid = 0.5 * (w[0] + w[1]);
        let side = 0.5 * (w[0] - w[1]) * width;
        let w = [mid + side, mid - side];

        // dry stays at full level up to 50% mix, the wet comes up to full by
        // 50%: the balance of a send, in one knob
        let dry = (2.0 * (1.0 - mix)).min(1.0);
        let out_l = x[0] * dry + w[0] * (2.0 * mix).min(1.0);
        let out_r = x[1] * dry + w[1] * (2.0 * mix).min(1.0);
        self.meters.input = self.meters.input.max(x[0].abs().max(x[1].abs()));
        self.meters.wet = self.meters.wet.max(w[0].abs().max(w[1].abs()));
        self.meters.output = self.meters.output.max(out_l.abs().max(out_r.abs()));
        [out_l, out_r]
    }
}

/// The early reflection taps of a mode, (time ms, gain, pan), for the UI.
/// Times grow with Size as in the sound.
pub fn early_taps(mode: Mode, size: f32) -> Vec<(f32, f32)> {
    let scale = 0.6 + size * 0.8;
    mode.shape().early.iter().map(|&(ms, g, _)| (ms * scale, g)).collect()
}

/// The ideal decay envelope for the UI: level in dB at time `t` seconds
/// after a hit (pre-delay, a short swell, then a straight dB slope).
pub fn envelope_db(s: &Settings, t: f32) -> f32 {
    let pd = s.predelay_ms * 0.001;
    if t < pd {
        return -90.0;
    }
    let t = t - pd;
    // a soft swell as the diffusion builds up
    let swell = 1.0 - (-t / 0.012).exp();
    -60.0 * t / s.decay_s.max(0.1) + 20.0 * swell.max(1e-4).log10()
}

/// The reverb as a host-neutral [`padisah_fx_dsp::effect::Effect`].
pub mod effect {
    use super::{Era, Mode, Reverb, Settings};
    use padisah_fx_dsp::effect::{Effect, EffectInfo, ParamInfo, ParamKind};

    const MODES: &[&str] = &["Room", "Hall", "Plate", "Cloud"];
    const ERAS: &[&str] = &["Now", "1990s", "1980s", "1970s"];

    pub static INFO: EffectInfo = EffectInfo {
        id: "reverb",
        name: "Reverb",
        kind: "reverb",
        accent: [120, 180, 245],
        params: &[
            ParamInfo::new("mode", "Mode", 0.0, 3.0, 1.0, ParamKind::Choice(MODES)),
            ParamInfo::new("decay", "Decay", 0.2, 20.0, 2.4, ParamKind::Linear(" s")).main(),
            ParamInfo::new("size", "Size", 0.0, 1.0, 0.6, ParamKind::Percent),
            ParamInfo::new("predelay", "Pre-delay", 0.0, 250.0, 18.0, ParamKind::Linear(" ms")),
            ParamInfo::new("damping", "Damping", 0.0, 1.0, 0.45, ParamKind::Percent),
            ParamInfo::new("mod", "Modulation", 0.0, 1.0, 0.5, ParamKind::Percent),
            ParamInfo::new("early", "Early", 0.0, 1.0, 0.5, ParamKind::Percent),
            ParamInfo::new("lowcut", "Low cut", 20.0, 1000.0, 120.0, ParamKind::Linear(" Hz")),
            ParamInfo::new("highcut", "High cut", 1000.0, 20000.0, 11000.0, ParamKind::Linear(" Hz")),
            ParamInfo::new("width", "Width", 0.0, 1.5, 1.0, ParamKind::Percent),
            ParamInfo::new("mix", "Mix", 0.0, 1.0, 0.3, ParamKind::Percent),
            ParamInfo::new("freeze", "Freeze", 0.0, 1.0, 0.0, ParamKind::Toggle),
            ParamInfo::new("era", "Era", 0.0, 3.0, 0.0, ParamKind::Choice(ERAS)),
            ParamInfo::new("shimmer", "Shimmer", 0.0, 1.0, 0.0, ParamKind::Percent),
            ParamInfo::new("ducking", "Ducking", 0.0, 1.0, 0.0, ParamKind::Percent),
        ],
        presets: crate::presets::PRESETS,
    };

    pub struct ReverbEffect {
        dsp: Reverb,
        settings: Settings,
        bypass: bool,
    }

    impl ReverbEffect {
        pub fn new(rate: f32) -> Self {
            let mut e = Self { dsp: Reverb::new(rate), settings: Settings::default(), bypass: false };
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
                Some("decay") => s.decay_s = v,
                Some("size") => s.size = v,
                Some("predelay") => s.predelay_ms = v,
                Some("damping") => s.damping = v,
                Some("mod") => s.modulation = v,
                Some("early") => s.early = v,
                Some("lowcut") => s.low_cut_hz = v,
                Some("highcut") => s.high_cut_hz = v,
                Some("width") => s.width = v,
                Some("mix") => s.mix = v,
                Some("freeze") => s.freeze = v >= 0.5,
                Some("era") => s.era = Era::ALL[(v.round() as usize).min(3)],
                Some("shimmer") => s.shimmer = v,
                Some("ducking") => s.ducking = v,
                _ => {}
            }
        }

        fn apply(&mut self) {
            let mut s = self.settings;
            if self.bypass {
                s.mix = 0.0;
            }
            self.dsp.set(&s);
        }
    }

    impl Effect for ReverbEffect {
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

    fn impulse_response(s: &Settings, secs: f32) -> Vec<[f32; 2]> {
        let mut r = Reverb::new(RATE);
        r.set(&Settings { mix: 1.0, ..*s });
        r.reset();
        (0..(RATE * secs) as usize)
            .map(|i| r.process(if i == 0 { [1.0, 1.0] } else { [0.0, 0.0] }))
            .collect()
    }

    /// T30 from the Schroeder backward-integrated energy curve.
    fn rt60(ir: &[[f32; 2]]) -> f32 {
        let e: Vec<f64> = ir.iter().map(|f| (f[0] as f64).powi(2) + (f[1] as f64).powi(2)).collect();
        let mut acc = 0.0;
        let mut curve = vec![0.0; e.len()];
        for i in (0..e.len()).rev() {
            acc += e[i];
            curve[i] = acc;
        }
        let total = curve[0];
        let db = |i: usize| 10.0 * (curve[i] / total).log10();
        let t5 = (0..e.len()).find(|&i| db(i) < -5.0).unwrap();
        let t35 = (0..e.len()).find(|&i| db(i) < -35.0).unwrap_or(e.len() - 1);
        (t35 - t5) as f32 / RATE * 2.0
    }

    #[test]
    fn decay_time_is_what_you_set() {
        for mode in Mode::ALL {
            for decay in [1.0, 3.0] {
                let s = Settings { mode, decay_s: decay, damping: 0.0, low_cut_hz: 10.0, high_cut_hz: 22_000.0, early: 0.0, predelay_ms: 0.0, ..Settings::default() };
                let ir = impulse_response(&s, decay * 1.6 + 0.5);
                let t = rt60(&ir);
                assert!((t / decay - 1.0).abs() < 0.2, "{mode:?} {decay} s: measured {t:.2} s");
            }
        }
    }

    #[test]
    fn stays_stable_at_the_extremes() {
        let mut r = Reverb::new(44_100.0);
        r.set(&Settings { mode: Mode::Cloud, size: 1.0, decay_s: 60.0, modulation: 1.0, damping: 0.0, mix: 1.0, width: 1.5, ..Settings::default() });
        r.reset();
        let mut peak = 0.0f32;
        let mut seed = 1u32;
        for i in 0..44_100 * 12 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let n = if i < 44_100 { (seed >> 9) as f32 / 8_388_608.0 - 1.0 } else { 0.0 };
            let y = r.process([n * 0.5, n * 0.5]);
            assert!(y[0].is_finite() && y[1].is_finite());
            peak = peak.max(y[0].abs());
        }
        assert!(peak < 8.0, "peak {peak}");
    }

    #[test]
    fn every_era_and_full_shimmer_stay_stable() {
        for era in Era::ALL {
            let mut r = Reverb::new(44_100.0);
            r.set(&Settings { era, shimmer: 1.0, decay_s: 30.0, damping: 0.0, mix: 1.0, ..Settings::default() });
            r.reset();
            let mut peak = 0.0f32;
            let mut seed = 7u32;
            for i in 0..44_100 * 10 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let n = if i < 22_050 { (seed >> 9) as f32 / 8_388_608.0 - 1.0 } else { 0.0 };
                let y = r.process([n * 0.5, n * 0.5]);
                assert!(y[0].is_finite());
                peak = peak.max(y[0].abs());
            }
            assert!(peak < 8.0, "{era:?}: peak {peak}");
        }
    }

    #[test]
    fn ducking_pulls_the_wet_down_under_the_dry() {
        let run = |ducking: f32| {
            let mut r = Reverb::new(RATE);
            r.set(&Settings { ducking, mix: 0.5, ..Settings::default() });
            r.reset();
            let mut e = 0.0f64;
            for i in 0..48_000 {
                let x = if i % 4800 < 2400 { ((i as f32) * 0.05).sin() * 0.5 } else { 0.0 };
                let y = r.process([x, x]);
                if i > 24_000 && i % 4800 < 2400 {
                    e += ((y[0] - x) as f64).powi(2);
                }
            }
            e
        };
        assert!(run(1.0) < run(0.0) * 0.3);
    }

    #[test]
    fn dry_at_zero_mix() {
        let mut r = Reverb::new(RATE);
        r.set(&Settings { mix: 0.0, ..Settings::default() });
        r.reset();
        for i in 0..4000 {
            let x = ((i * 7919) % 1000) as f32 / 500.0 - 1.0;
            let y = r.process([x, -x]);
            assert_eq!(y, [x, -x]);
        }
    }

    #[test]
    fn freeze_holds_the_tail() {
        let mut r = Reverb::new(RATE);
        let s = Settings { decay_s: 1.0, mix: 1.0, low_cut_hz: 10.0, ..Settings::default() };
        r.set(&s);
        r.reset();
        let energy = |r: &mut Reverb, n: usize, x: f32| -> f64 {
            (0..n).map(|_| { let y = r.process([x, x]); (y[0] as f64).powi(2) }).sum::<f64>()
        };
        energy(&mut r, 4800, 0.3);
        r.set(&Settings { freeze: true, ..s });
        energy(&mut r, 4800, 0.0);
        let a = energy(&mut r, 24_000, 0.0);
        let b = energy(&mut r, 24_000, 0.3); // input is ignored while frozen
        let c = energy(&mut r, 24_000, 0.0);
        assert!(c > a * 0.5, "tail faded while frozen: {a} -> {c}");
        assert!(b < a * 2.0, "frozen reverb took input");
    }

    #[test]
    fn left_and_right_are_decorrelated() {
        let ir = impulse_response(&Settings { early: 0.0, ..Settings::default() }, 1.5);
        let tail = &ir[4800..];
        let (mut lr, mut ll, mut rr) = (0.0f64, 0.0f64, 0.0f64);
        for f in tail {
            lr += f[0] as f64 * f[1] as f64;
            ll += (f[0] as f64).powi(2);
            rr += (f[1] as f64).powi(2);
        }
        let corr = lr / (ll * rr).sqrt();
        assert!(corr.abs() < 0.3, "correlation {corr}");
    }
}
