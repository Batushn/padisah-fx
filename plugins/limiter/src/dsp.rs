//! Padisah Limiter's sound: a look-ahead brickwall limiter, and a loudness
//! meter (ITU-R BS.1770 / EBU R128).
//!
//! ```text
//! in ─ gain ─ (clipper, Loud) ─┬──────────── delay ─────────── × ─ ceiling ─ out
//!                              └ peak / true peak ─ min hold ─ average ─ release ┘
//! ```
//!
//! The gain path holds the smallest gain needed over the look-ahead
//! window, averages it over (part of) that window and lets it recover with
//! the release. Held over the whole window and averaged inside it, the
//! gain has fully arrived by the time the peak comes out of the delay, so
//! no sample passes the ceiling (a last safety clip guards it anyway). The
//! delay is fixed, whatever the look-ahead, so the latency never changes.
//!
//! - **Clean**: the full window to fade in, a release that lengthens while
//!   the limiter keeps working (no pumping on dense material).
//! - **Punch**: a quarter of the window to fade in, so transients start
//!   before the gain dips; a little edgier, a lot punchier.
//! - **Loud**: a soft clipper shaves the peaks into the ceiling first and
//!   the release is quicker: the loudest, at some cost in grit.
//!
//! **True peak** looks between the samples too (8x interpolation), so the
//! peaks a DAC or a lossy encoder would make stay under the ceiling.

use padisah_fx_dsp::{db_to_gain, gain_to_db, undenormal};

/// The longest look-ahead, ms (the latency follows it).
pub const MAX_LOOKAHEAD_MS: f32 = 5.0;
/// The true-peak interpolator's taps and its delay.
const TAPS: usize = 32;
const TP_DELAY: usize = TAPS / 2;
/// How far under the ceiling true peak aims (-0.2 dB).
const TP_MARGIN: f32 = 0.977_237;
/// Points looked at between two samples (8x oversampling).
const PHASES: usize = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Clean,
    Punch,
    Loud,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Clean, Mode::Punch, Mode::Loud];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Clean => "Clean",
            Mode::Punch => "Punch",
            Mode::Loud => "Loud",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub mode: Mode,
    /// Drive into the limiter, dB.
    pub gain_db: f32,
    /// The highest the output goes, dBFS (dBTP with true peak).
    pub ceiling_db: f32,
    pub release_ms: f32,
    pub lookahead_ms: f32,
    pub true_peak: bool,
    /// 0 each side on its own .. 1 both sides together.
    pub link: f32,
    /// Listen at the level that went in (take the gain back off), to hear
    /// what the limiting does rather than how much louder it is.
    pub unity: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { mode: Mode::Clean, gain_db: 0.0, ceiling_db: -0.3, release_ms: 80.0, lookahead_ms: 2.0, true_peak: true, link: 1.0, unity: false }
    }
}

/// Peak levels since the last read.
#[derive(Clone, Copy, Debug, Default)]
pub struct Meters {
    pub input: f32,
    pub output: f32,
    /// The most gain reduction, dB.
    pub reduction: f32,
}

fn coef(ms: f32, rate: f32) -> f32 {
    (-1.0 / (ms.max(0.01) * 0.001 * rate)).exp()
}

/// Windowed-sinc taps for the points an eighth, a quarter, .. seven
/// eighths of the way between the middle two samples.
fn interpolator() -> [[f32; TAPS]; PHASES] {
    std::array::from_fn(|p| {
        let frac = (p + 1) as f32 / (PHASES + 1) as f32;
        let mut t: [f32; TAPS] = std::array::from_fn(|j| {
            let x = j as f32 - (TP_DELAY as f32 - 1.0) - frac;
            let sinc = if x.abs() < 1e-6 { 1.0 } else { (std::f32::consts::PI * x).sin() / (std::f32::consts::PI * x) };
            // Hann over the span
            let w = 0.5 + 0.5 * (std::f32::consts::PI * x / (TAPS as f32 * 0.5 + 0.5)).cos();
            sinc * w
        });
        let sum: f32 = t.iter().sum();
        for v in &mut t {
            *v /= sum;
        }
        t
    })
}

/// The last `TAPS` samples, and the peak between the middle two.
#[derive(Clone, Copy)]
struct PeakFinder {
    h: [f32; TAPS],
}

impl PeakFinder {
    #[inline]
    fn push(&mut self, x: f32) {
        self.h.copy_within(1.., 0);
        self.h[TAPS - 1] = x;
    }

    /// |sample| at the delay point, and with `taps` the peak between it and
    /// the next.
    #[inline]
    fn peak(&self, taps: Option<&[[f32; TAPS]; PHASES]>) -> f32 {
        let mut p = self.h[TAPS - 1 - TP_DELAY].abs();
        if let Some(taps) = taps {
            for t in taps {
                let v: f32 = self.h.iter().zip(t).map(|(a, b)| a * b).sum();
                p = p.max(v.abs());
            }
        }
        p
    }
}

/// The smallest value over a sliding window (a monotonic queue in fixed
/// storage, no allocation while running).
struct MinHold {
    val: Vec<f32>,
    at: Vec<u64>,
    head: usize,
    len: usize,
    n: u64,
}

impl MinHold {
    fn new(cap: usize) -> Self {
        Self { val: vec![1.0; cap + 1], at: vec![0; cap + 1], head: 0, len: 0, n: 0 }
    }

    #[inline]
    fn push(&mut self, v: f32, window: usize) -> f32 {
        let cap = self.val.len();
        // drop larger values from the back: they can never be the minimum
        while self.len > 0 {
            let back = (self.head + self.len - 1) % cap;
            if self.val[back] >= v {
                self.len -= 1;
            } else {
                break;
            }
        }
        let slot = (self.head + self.len) % cap;
        self.val[slot] = v;
        self.at[slot] = self.n;
        self.len += 1;
        // and old ones from the front
        while self.n - self.at[self.head] >= window as u64 {
            self.head = (self.head + 1) % cap;
            self.len -= 1;
        }
        self.n += 1;
        self.val[self.head]
    }

    fn reset(&mut self) {
        self.head = 0;
        self.len = 0;
        self.n = 0;
    }
}

/// A sliding average whose length can change.
struct Average {
    ring: Vec<f32>,
    pos: usize,
    len: usize,
    sum: f64,
}

impl Average {
    fn new(cap: usize) -> Self {
        Self { ring: vec![1.0; cap], pos: 0, len: 1, sum: 1.0 }
    }

    fn set_len(&mut self, len: usize) {
        let len = len.clamp(1, self.ring.len());
        if len != self.len {
            self.len = len;
            let cap = self.ring.len();
            self.sum = (0..len).map(|k| self.ring[(self.pos + cap - 1 - k) % cap] as f64).sum();
        }
    }

    #[inline]
    fn push(&mut self, v: f32) -> f32 {
        let cap = self.ring.len();
        let old = self.ring[(self.pos + cap - self.len) % cap];
        self.ring[self.pos] = v;
        self.pos = (self.pos + 1) % cap;
        self.sum += v as f64 - old as f64;
        // keep rounding from creeping up: never above the newest minimum's
        // own window can hold
        (self.sum / self.len as f64) as f32
    }

    fn reset(&mut self) {
        self.ring.fill(1.0);
        self.sum = self.len as f64;
    }
}

/// One side's gain path.
struct GainPath {
    hold: MinHold,
    avg: Average,
    /// Delays the gain so a short look-ahead still lines up with the fixed
    /// signal delay.
    late: Vec<f32>,
    late_pos: usize,
    env: f32,
}

impl GainPath {
    fn new(max: usize) -> Self {
        Self { hold: MinHold::new(max), avg: Average::new(max), late: vec![1.0; max + 1], late_pos: 0, env: 1.0 }
    }

    fn reset(&mut self) {
        self.hold.reset();
        self.avg.reset();
        self.late.fill(1.0);
        self.env = 1.0;
    }
}

pub struct Limiter {
    rate: f32,
    s: Settings,
    /// Look-ahead window, attack length and extra gain delay, samples.
    window: usize,
    attack: usize,
    late: usize,
    max: usize,
    taps: [[f32; TAPS]; PHASES],
    finder: [PeakFinder; 2],
    path: [GainPath; 2],
    delay: [Vec<f32>; 2],
    dpos: usize,
    drive: f32,
    ceiling: f32,
    rel: f32,
    memory: f32,
    mem_up: f32,
    mem_down: f32,
    meters: Meters,
    /// Samples the last clip had to catch (the gain path missed), for tests.
    pub(crate) caught: u64,
}

impl Limiter {
    pub fn new(rate: f32) -> Self {
        let rate = rate.max(8_000.0);
        let max = (MAX_LOOKAHEAD_MS * 0.001 * rate).ceil() as usize;
        let d = max - 1 + TP_DELAY;
        let mut l = Self {
            rate,
            s: Settings::default(),
            window: 1,
            attack: 1,
            late: 0,
            max,
            taps: interpolator(),
            finder: [PeakFinder { h: [0.0; TAPS] }; 2],
            path: [GainPath::new(max), GainPath::new(max)],
            delay: [vec![0.0; d + 1], vec![0.0; d + 1]],
            dpos: 0,
            drive: 1.0,
            ceiling: 1.0,
            rel: 0.0,
            memory: 0.0,
            mem_up: 1.0 - coef(400.0, rate),
            mem_down: 1.0 - coef(2500.0, rate),
            meters: Meters::default(),
            caught: 0,
        };
        l.set(&Settings::default());
        l
    }

    /// The fixed delay through the limiter, samples.
    pub fn latency(&self) -> usize {
        self.delay[0].len() - 1
    }

    pub fn set(&mut self, s: &Settings) {
        self.s = *s;
        let window = ((s.lookahead_ms.clamp(0.1, MAX_LOOKAHEAD_MS) * 0.001 * self.rate).round() as usize).clamp(1, self.max);
        self.window = window;
        self.attack = match s.mode {
            Mode::Punch => (window / 4).max(1),
            _ => window,
        };
        self.late = self.max - window;
        for p in &mut self.path {
            p.avg.set_len(self.attack);
        }
        self.drive = db_to_gain(s.gain_db.clamp(-24.0, 36.0));
        self.ceiling = db_to_gain(s.ceiling_db.clamp(-30.0, 0.0));
        let release = match s.mode {
            Mode::Loud => s.release_ms * 0.4,
            _ => s.release_ms,
        };
        self.rel = coef(release.clamp(1.0, 3000.0), self.rate);
    }

    pub fn reset(&mut self) {
        for f in &mut self.finder {
            f.h = [0.0; TAPS];
        }
        for p in &mut self.path {
            p.reset();
        }
        for d in &mut self.delay {
            d.fill(0.0);
        }
        self.memory = 0.0;
    }

    pub fn take_meters(&mut self) -> Meters {
        std::mem::take(&mut self.meters)
    }

    /// The gain reduction right now, dB.
    pub fn reduction(&self) -> f32 {
        -gain_to_db(self.path[0].env.min(self.path[1].env))
    }

    /// Loud's clipper: shaves what goes over -3 dB under the ceiling
    /// smoothly into the ceiling.
    #[inline]
    fn clip(&self, x: f32) -> f32 {
        let c = self.ceiling;
        let knee = c * 0.7;
        let a = x.abs();
        if a <= knee {
            x
        } else {
            let room = c - knee;
            (knee + room * ((a - knee) / room).tanh()).copysign(x)
        }
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        let s = self.s;
        let mut v = [x[0] * self.drive, x[1] * self.drive];
        // what the clipper shaves counts as reduction too
        let mut shaved = 0.0f32;
        if s.mode == Mode::Loud {
            let c = [self.clip(v[0]), self.clip(v[1])];
            for k in 0..2 {
                if v[k].abs() > 1e-6 {
                    shaved = shaved.max(-gain_to_db(c[k].abs() / v[k].abs()));
                }
            }
            v = c;
        }

        // detect
        let taps = if s.true_peak { Some(&self.taps) } else { None };
        let mut peak = [0.0f32; 2];
        for c in 0..2 {
            self.finder[c].push(v[c]);
            peak[c] = self.finder[c].peak(taps);
        }
        let both = peak[0].max(peak[1]);
        let link = s.link.clamp(0.0, 1.0);
        let ceiling = self.ceiling;
        // the interpolator reads a hair low on bright material: aim 0.2 dB
        // under so the real waveform stays under the ceiling
        let aim = if s.true_peak { ceiling * TP_MARGIN } else { ceiling };

        // program-dependent release for Clean
        let rel = if s.mode == Mode::Clean {
            let work = (self.reduction() / 6.0).min(1.0);
            let k = if work > self.memory { self.mem_up } else { self.mem_down };
            self.memory += (work - self.memory) * k;
            self.rel.powf(1.0 / (1.0 + 2.0 * self.memory))
        } else {
            self.rel
        };

        let (window, late) = (self.window, self.late);
        let n = self.delay[0].len();
        let mut y = [0.0f32; 2];
        for c in 0..2 {
            let p = peak[c].max(both * link);
            let need = if p > aim { aim / p } else { 1.0 };
            let path = &mut self.path[c];
            let held = path.hold.push(need, window);
            let smooth = path.avg.push(held);
            // line the gain up with the fixed signal delay
            let lp = path.late.len();
            path.late[path.late_pos] = smooth;
            let g = path.late[(path.late_pos + lp - late) % lp];
            path.late_pos = (path.late_pos + 1) % lp;
            // down at once (already smoothed), up with the release
            path.env = if g < path.env { g } else { undenormal(g + (path.env - g) * rel) };

            let d = &mut self.delay[c];
            let out = d[(self.dpos + 1) % n];
            d[self.dpos] = v[c];
            // the gain path rounds a hair; the clip only ever catches that
            let o = out * path.env;
            if o.abs() > ceiling * 1.0001 {
                self.caught += 1;
            }
            y[c] = o.clamp(-ceiling, ceiling);
        }
        self.dpos = (self.dpos + 1) % n;

        let gr = self.reduction() + shaved;
        let m = &mut self.meters;
        m.input = m.input.max(x[0].abs().max(x[1].abs()));
        m.reduction = m.reduction.max(gr);
        if s.unity {
            let back = 1.0 / self.drive;
            y = [y[0] * back, y[1] * back];
        }
        m.output = m.output.max(y[0].abs().max(y[1].abs()));
        y
    }
}

/// A BS.1770 biquad, in f64.
#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// The K-weighting filter of BS.1770 at any rate (a high shelf for the
/// head, a high-pass for the low end).
fn k_weighting(rate: f32) -> [Biquad; 2] {
    let fs = rate as f64;
    let (f0, g, q) = (1_681.974_450_955_533, 3.999_843_853_973_347, 0.707_175_236_955_419_6);
    let k = (std::f64::consts::PI * f0 / fs).tan();
    let vh = 10f64.powf(g / 20.0);
    let vb = vh.powf(0.499_666_774_154_541_6);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Biquad { b: [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0], a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0], z: [0.0; 2] };
    let (f0, q) = (38.135_470_876_024_44, 0.500_327_037_323_877_3);
    let k = (std::f64::consts::PI * f0 / fs).tan();
    let a0 = 1.0 + k / q + k * k;
    let hp = Biquad { b: [1.0, -2.0, 1.0], a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0], z: [0.0; 2] };
    [shelf, hp]
}

/// Loudness bins for the integrated reading: 0.1 LU from -70 to +10 LUFS.
const BINS: usize = 800;

/// Loudness and true peak, by BS.1770-4 / EBU R128: momentary (400 ms),
/// short-term (3 s), integrated (gated, since the last reset) and the
/// highest true peak.
pub struct Loudness {
    k: [[Biquad; 2]; 2],
    block: usize,
    count: usize,
    acc: f64,
    /// Mean squares of the last 30 blocks of 100 ms.
    blocks: [f64; 30],
    filled: usize,
    pos: usize,
    hist_n: Box<[u32; BINS]>,
    hist_e: Box<[f64; BINS]>,
    finder: [PeakFinder; 2],
    taps: [[f32; TAPS]; PHASES],
    pub true_peak: f32,
}

/// Mean square to LUFS.
fn lufs(ms: f64) -> f32 {
    if ms <= 0.0 {
        -144.0
    } else {
        (-0.691 + 10.0 * ms.log10()) as f32
    }
}

impl Loudness {
    pub fn new(rate: f32) -> Self {
        let k = k_weighting(rate.max(8_000.0));
        Self {
            k: [k, k],
            block: ((rate.max(8_000.0) * 0.1).round() as usize).max(1),
            count: 0,
            acc: 0.0,
            blocks: [0.0; 30],
            filled: 0,
            pos: 0,
            hist_n: Box::new([0; BINS]),
            hist_e: Box::new([0.0; BINS]),
            finder: [PeakFinder { h: [0.0; TAPS] }; 2],
            taps: interpolator(),
            true_peak: 0.0,
        }
    }

    pub fn reset(&mut self) {
        for side in &mut self.k {
            for f in side {
                f.z = [0.0; 2];
            }
        }
        self.count = 0;
        self.acc = 0.0;
        self.blocks = [0.0; 30];
        self.filled = 0;
        self.hist_n.fill(0);
        self.hist_e.fill(0.0);
        self.true_peak = 0.0;
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2]) {
        for (c, v) in x.iter().enumerate() {
            let [a, b] = &mut self.k[c];
            let w = b.process(a.process(*v as f64));
            self.acc += w * w;
            self.finder[c].push(*v);
            self.true_peak = self.true_peak.max(self.finder[c].peak(Some(&self.taps)));
        }
        self.count += 1;
        if self.count == self.block {
            self.blocks[self.pos] = self.acc / self.block as f64;
            self.pos = (self.pos + 1) % 30;
            self.filled = (self.filled + 1).min(30);
            self.acc = 0.0;
            self.count = 0;
            // every 100 ms a new 400 ms gating block (75% overlap)
            if self.filled >= 4 {
                let ms = self.mean(4);
                let l = lufs(ms);
                if l > -70.0 {
                    let bin = (((l + 70.0) * 10.0) as usize).min(BINS - 1);
                    self.hist_n[bin] += 1;
                    self.hist_e[bin] += ms;
                }
            }
        }
    }

    fn mean(&self, n: usize) -> f64 {
        let n = n.min(self.filled).max(1);
        (0..n).map(|k| self.blocks[(self.pos + 30 - 1 - k) % 30]).sum::<f64>() / n as f64
    }

    pub fn momentary(&self) -> f32 {
        if self.filled < 4 {
            return -144.0;
        }
        lufs(self.mean(4))
    }

    pub fn short_term(&self) -> f32 {
        if self.filled < 30 {
            return -144.0;
        }
        lufs(self.mean(30))
    }

    /// Gated: blocks over -70 LUFS, then those within 10 LU of their mean.
    pub fn integrated(&self) -> f32 {
        let (n, e) = (0..BINS).fold((0u64, 0.0f64), |(n, e), i| (n + self.hist_n[i] as u64, e + self.hist_e[i]));
        if n == 0 {
            return -144.0;
        }
        let gate = lufs(e / n as f64) - 10.0;
        let from = (((gate + 70.0) * 10.0).max(0.0) as usize).min(BINS);
        let (n, e) = (from..BINS).fold((0u64, 0.0f64), |(n, e), i| (n + self.hist_n[i] as u64, e + self.hist_e[i]));
        if n == 0 {
            return -144.0;
        }
        lufs(e / n as f64)
    }
}

/// Padisah FX's host-neutral interface (for Padisah's mixer).
pub mod effect {
    use super::{Limiter, Mode, Settings};
    use padisah_fx_dsp::effect::{Effect, EffectInfo, ParamInfo, ParamKind};

    const MODES: &[&str] = &["Clean", "Punch", "Loud"];

    pub static INFO: EffectInfo = EffectInfo {
        id: "limiter",
        name: "Limiter",
        kind: "limiter",
        accent: [110, 140, 230],
        params: &[
            ParamInfo::new("mode", "Mode", 0.0, 2.0, 0.0, ParamKind::Choice(MODES)),
            ParamInfo::new("gain", "Gain", 0.0, 24.0, 0.0, ParamKind::Db).main(),
            ParamInfo::new("ceiling", "Ceiling", -12.0, 0.0, -0.3, ParamKind::Db),
            ParamInfo::new("release", "Release", 1.0, 1000.0, 80.0, ParamKind::Linear(" ms")),
            ParamInfo::new("lookahead", "Look-ahead", 0.1, 5.0, 2.0, ParamKind::Linear(" ms")),
            ParamInfo::new("truepeak", "True peak", 0.0, 1.0, 1.0, ParamKind::Toggle),
            ParamInfo::new("link", "Link", 0.0, 1.0, 1.0, ParamKind::Percent),
        ],
        presets: crate::presets::PRESETS,
    };

    pub struct LimiterEffect {
        dsp: Limiter,
        settings: Settings,
        bypass: bool,
    }

    impl LimiterEffect {
        pub fn new(rate: f32) -> Self {
            let mut e = Self { dsp: Limiter::new(rate), settings: Settings::default(), bypass: false };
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
                Some("mode") => s.mode = Mode::ALL[(v.round() as usize).min(2)],
                Some("gain") => s.gain_db = v,
                Some("ceiling") => s.ceiling_db = v,
                Some("release") => s.release_ms = v,
                Some("lookahead") => s.lookahead_ms = v,
                Some("truepeak") => s.true_peak = v >= 0.5,
                Some("link") => s.link = v,
                _ => {}
            }
        }

        fn apply(&mut self) {
            let s = if self.bypass {
                // no gain, nothing limited, the same delay
                Settings { gain_db: 0.0, ceiling_db: 0.0, mode: Mode::Clean, ..self.settings }
            } else {
                self.settings
            };
            self.dsp.set(&s);
        }
    }

    impl Effect for LimiterEffect {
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
            self.dsp.latency()
        }

        fn reset(&mut self) {
            self.dsp.reset();
        }

        /// How hard the wall is pushed: 9 dB of reduction is all the way.
        fn activity(&mut self) -> f32 {
            (self.dsp.take_meters().reduction / 9.0).min(1.0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    const RATE: f32 = 48_000.0;

    /// Noisy drums: decaying bursts with sharp starts, very hot.
    fn drums(i: usize) -> f32 {
        let t = i % 9600;
        let env = (-(t as f32) / 1800.0).exp();
        let n = (((i as u64).wrapping_mul(2654435761) >> 7) % 2000) as f32 / 1000.0 - 1.0;
        let tone = (i as f32 / RATE * TAU * 60.0).sin();
        (0.6 * n + 0.8 * tone) * env * 1.6
    }

    /// The true peak of a signal, by 8x band-limited interpolation.
    fn true_peak(y: &[f32]) -> f32 {
        let taps = 64;
        let mut peak = y.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        for i in taps..y.len().saturating_sub(taps) {
            for p in 1..8 {
                let f = p as f32 / 8.0;
                let mut v = 0.0;
                for j in -(taps as i32)..(taps as i32) {
                    let x = j as f32 - f;
                    let w = 0.5 + 0.5 * (std::f32::consts::PI * x / (taps as f32 + 1.0)).cos();
                    v += y[(i as i32 + j) as usize] * (std::f32::consts::PI * x).sin() / (std::f32::consts::PI * x) * w;
                }
                peak = peak.max(v.abs());
            }
        }
        peak
    }

    fn run(s: &Settings, n: usize, f: impl Fn(usize) -> [f32; 2]) -> Vec<[f32; 2]> {
        let mut l = Limiter::new(RATE);
        l.set(s);
        l.reset();
        (0..n).map(|i| l.process(f(i))).collect()
    }

    #[test]
    fn no_sample_passes_the_ceiling() {
        for mode in Mode::ALL {
            for la in [0.2f32, 1.0, 5.0] {
                for release in [1.0f32, 80.0, 900.0] {
                    let s = Settings { mode, gain_db: 18.0, ceiling_db: -1.0, lookahead_ms: la, release_ms: release, true_peak: false, ..Settings::default() };
                    let y = run(&s, 48_000, |i| [drums(i), drums(i + 333) * 0.7]);
                    let peak = y.iter().fold(0.0f32, |m, v| m.max(v[0].abs()).max(v[1].abs()));
                    assert!(peak <= db_to_gain(-1.0) + 1e-6, "{mode:?} la {la} rel {release}: {}", gain_to_db(peak));
                    // and the clip at the end did not have to do the work
                    let mut l = Limiter::new(RATE);
                    l.set(&s);
                    for i in 0..48_000 {
                        l.process([drums(i), drums(i + 333) * 0.7]);
                    }
                    let clipped = l.caught;
                    assert!(clipped == 0, "{mode:?} la {la} rel {release}: the clip caught {clipped} samples");
                }
            }
        }
    }

    #[test]
    fn true_peak_stays_under() {
        // a hot high tone: its peaks fall between the samples
        let s = Settings { gain_db: 12.0, ceiling_db: -1.0, ..Settings::default() };
        let y = run(&s, 24_000, |i| {
            let v = (i as f32 / RATE * TAU * 12_000.0 + 0.785).sin() * 0.9;
            [v, v]
        });
        let left: Vec<f32> = y[4800..].iter().map(|v| v[0]).collect();
        let tp = gain_to_db(true_peak(&left));
        assert!(tp < -0.85, "true peak {tp}");
        // without true peak the samples obey but the waveform pokes over
        let s = Settings { true_peak: false, ..s };
        let y = run(&s, 24_000, |i| {
            let v = (i as f32 / RATE * TAU * 12_000.0 + 0.785).sin() * 0.9;
            [v, v]
        });
        let left: Vec<f32> = y[4800..].iter().map(|v| v[0]).collect();
        let tp = gain_to_db(true_peak(&left));
        assert!(tp > 0.5, "{tp}");
    }

    #[test]
    fn quiet_passes_untouched_after_the_delay() {
        let s = Settings::default();
        let mut l = Limiter::new(RATE);
        l.set(&s);
        let d = l.latency();
        let x: Vec<f32> = (0..4000).map(|i| (i as f32 * 0.01).sin() * 0.3).collect();
        let y: Vec<f32> = x.iter().map(|v| l.process([*v, *v])[0]).collect();
        for i in d..4000 {
            assert!((y[i] - x[i - d]).abs() < 1e-6);
        }
    }

    #[test]
    fn latency_does_not_follow_the_lookahead() {
        let mut l = Limiter::new(RATE);
        let a = l.latency();
        l.set(&Settings { lookahead_ms: 0.3, ..Settings::default() });
        assert_eq!(a, l.latency());
    }

    #[test]
    fn release_recovers_in_time() {
        let s = Settings { gain_db: 12.0, release_ms: 50.0, mode: Mode::Punch, ..Settings::default() };
        let mut l = Limiter::new(RATE);
        l.set(&s);
        for i in 0..24_000 {
            let v = (i as f32 / RATE * TAU * 100.0).sin() * 0.8;
            l.process([v, v]);
        }
        let held = l.reduction();
        assert!(held > 8.0, "{held}");
        for _ in 0..(RATE * 0.25) as usize {
            l.process([0.0, 0.0]);
        }
        assert!(l.reduction() < 0.1, "{}", l.reduction());
    }

    #[test]
    fn unity_takes_the_gain_back() {
        let s = Settings { gain_db: 12.0, unity: true, ..Settings::default() };
        let y = run(&s, 4000, |i| {
            let v = (i as f32 * 0.01).sin() * 0.05;
            [v, v]
        });
        let peak = y[1000..].iter().fold(0.0f32, |m, v| m.max(v[0].abs()));
        assert!((peak - 0.05).abs() < 0.002, "{peak}");
    }

    #[test]
    fn loudness_reads_a_sine_right() {
        // a 1 kHz sine at -20 dBFS in both channels reads -20 LUFS (the
        // K filter is +0.69 dB at 1 kHz; the -0.691 offset takes it off,
        // and two channels add 3 dB to a sine's -3 dB mean square)
        let mut m = Loudness::new(RATE);
        let a = db_to_gain(-20.0);
        for i in 0..(RATE * 10.0) as usize {
            let v = (i as f32 / RATE * TAU * 997.0).sin() * a;
            m.process([v, v]);
        }
        for (what, l) in [("momentary", m.momentary()), ("short", m.short_term()), ("integrated", m.integrated())] {
            assert!((l + 20.0).abs() < 0.1, "{what}: {l}");
        }
        assert!((gain_to_db(m.true_peak) + 20.0).abs() < 0.1);
    }

    #[test]
    fn integrated_gates_silence_out() {
        let mut m = Loudness::new(RATE);
        let a = db_to_gain(-20.0);
        for i in 0..(RATE * 20.0) as usize {
            // ten seconds of tone, ten of near silence
            let v = if i < (RATE * 10.0) as usize { (i as f32 / RATE * TAU * 997.0).sin() * a } else { 1e-5 };
            m.process([v, v]);
        }
        assert!((m.integrated() + 20.0).abs() < 0.2, "{}", m.integrated());
    }

    #[test]
    fn stays_finite() {
        let s = Settings { gain_db: 36.0, mode: Mode::Loud, ..Settings::default() };
        let y = run(&s, 20_000, |i| [if i % 1000 == 0 { 1e6 } else { 0.0 }, f32::MIN_POSITIVE]);
        assert!(y.iter().all(|v| v[0].is_finite() && v[1].is_finite()));
    }
}
