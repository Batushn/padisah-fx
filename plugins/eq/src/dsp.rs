//! Padisah EQ's sound: up to eight bands in series, each with its own
//! shape, stereo placement and optional dynamics, and three characters.
//!
//! ```text
//! in ─ band 1 ─ band 2 ─ … ─ band 8 ─ (solo) ─ colour ─ output ─ out
//!        │ placement: stereo, left, right, mid or side
//!        └ dynamics: a band-pass detector moves the band's gain
//! ```
//!
//! Every band is one or more linear trapezoidal SVFs, so the curve the
//! editor draws ([`response`]) is exactly what you hear. The characters
//! change the curves and add their own colour:
//!
//! - **Clean**: the curves as drawn, nothing added.
//! - **Console**: proportional Q (a bell narrows as you push it, the way
//!   console EQs feel), shelves with a little overshoot, and a soft
//!   console stage (odd harmonics, very low).
//! - **Vintage**: a passive valve EQ: broad bells, gentle shelves, the
//!   famous dip just above a boosted low shelf, and even harmonics from a
//!   valve stage.
//!
//! A **dynamic** band has a threshold and a range: when its own frequency
//! region (a band-pass of the band's input) goes over the threshold, the
//! band's gain moves by up to the range: down to tame a harsh resonance
//! only when it rings, up to bring something out only when it plays.

use padisah_fx_dsp::filter::{Svf, SvfMode};
use padisah_fx_dsp::smooth::Smooth;
use padisah_fx_dsp::{db_to_gain, gain_to_db, undenormal};

pub const MAX_BANDS: usize = 8;
/// A band's gain range, dB.
pub const RANGE_DB: f32 = 24.0;
/// How often a dynamic band retunes, samples.
const CONTROL: u32 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Clean,
    Console,
    Vintage,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Clean, Mode::Console, Mode::Vintage];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Clean => "Clean",
            Mode::Console => "Console",
            Mode::Vintage => "Vintage",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Shape {
    #[default]
    Bell,
    LowShelf,
    HighShelf,
    LowCut,
    HighCut,
    Notch,
    BandPass,
    Tilt,
}

impl Shape {
    pub const ALL: [Shape; 8] = [Shape::Bell, Shape::LowShelf, Shape::HighShelf, Shape::LowCut, Shape::HighCut, Shape::Notch, Shape::BandPass, Shape::Tilt];

    pub fn name(self) -> &'static str {
        match self {
            Shape::Bell => "Bell",
            Shape::LowShelf => "Low shelf",
            Shape::HighShelf => "High shelf",
            Shape::LowCut => "Low cut",
            Shape::HighCut => "High cut",
            Shape::Notch => "Notch",
            Shape::BandPass => "Band pass",
            Shape::Tilt => "Tilt",
        }
    }

    /// The shape has a gain (and so can be dynamic).
    pub fn has_gain(self) -> bool {
        matches!(self, Shape::Bell | Shape::LowShelf | Shape::HighShelf | Shape::Tilt)
    }

    pub fn is_cut(self) -> bool {
        matches!(self, Shape::LowCut | Shape::HighCut)
    }

    /// A sensible shape for a band added at `hz`.
    pub fn for_hz(hz: f32) -> Shape {
        if hz < 35.0 {
            Shape::LowCut
        } else if hz > 16000.0 {
            Shape::HighCut
        } else {
            Shape::Bell
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Place {
    #[default]
    Stereo,
    Left,
    Right,
    Mid,
    Side,
}

impl Place {
    pub const ALL: [Place; 5] = [Place::Stereo, Place::Left, Place::Right, Place::Mid, Place::Side];

    pub fn name(self) -> &'static str {
        match self {
            Place::Stereo => "Stereo",
            Place::Left => "Left",
            Place::Right => "Right",
            Place::Mid => "Mid",
            Place::Side => "Side",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BandSettings {
    /// The band exists.
    pub used: bool,
    /// The band is there but switched off.
    pub bypass: bool,
    pub shape: Shape,
    pub hz: f32,
    pub db: f32,
    pub q: f32,
    /// Cuts: 1..4 is 12, 24, 36, 48 dB/oct.
    pub slope: u8,
    pub place: Place,
    /// Dynamics: how far the gain moves over the threshold, dB (0 is static).
    pub range_db: f32,
    pub threshold_db: f32,
}

impl Default for BandSettings {
    fn default() -> Self {
        Self { used: false, bypass: false, shape: Shape::Bell, hz: 1000.0, db: 0.0, q: 0.707, slope: 2, place: Place::Stereo, range_db: 0.0, threshold_db: -24.0 }
    }
}

impl BandSettings {
    pub fn active(&self) -> bool {
        self.used && !self.bypass
    }

    pub fn dynamic(&self) -> bool {
        self.shape.has_gain() && self.range_db.abs() > 0.05
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub mode: Mode,
    pub bands: [BandSettings; MAX_BANDS],
    /// Scales every band's gain (1 is as set, 0 flat, -1 inverted).
    pub scale: f32,
    pub output_db: f32,
    /// Keep the loudness steady as the curve changes.
    pub auto_gain: bool,
    pub attack_ms: f32,
    pub release_ms: f32,
    /// Listen to one band's region only.
    pub solo: Option<usize>,
}

impl Default for Settings {
    fn default() -> Self {
        Self { mode: Mode::Clean, bands: [BandSettings::default(); MAX_BANDS], scale: 1.0, output_db: 0.0, auto_gain: false, attack_ms: 10.0, release_ms: 120.0, solo: None }
    }
}

/// Peak levels since the last read.
#[derive(Clone, Copy, Debug, Default)]
pub struct Meters {
    pub input: f32,
    pub output: f32,
}

/// Butterworth Qs for cuts of order 2, 4, 6 and 8.
const BUTTER: [&[f32]; 4] = [&[std::f32::consts::FRAC_1_SQRT_2], &[0.541_196_1, 1.306_563], &[0.517_638_1, std::f32::consts::FRAC_1_SQRT_2, 1.931_851_6], &[0.509_795_6, 0.601_344_9, 0.899_976_2, 2.562_915_4]];

/// A band's filters, in series.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stages {
    f: [Svf; 4],
    n: usize,
}

impl Stages {
    fn push(&mut self, mode: SvfMode, hz: f32, q: f32, db: f32, rate: f32) {
        let hz = hz.clamp(10.0, rate * 0.45);
        self.f[self.n].set(mode, hz, q, db, rate);
        self.n += 1;
    }

    /// Gain (linear) at `hz`.
    pub fn magnitude(&self, hz: f32, rate: f32) -> f32 {
        self.f[..self.n].iter().map(|f| f.magnitude(hz, rate)).product()
    }

    #[inline]
    fn process(&mut self, mut x: f32) -> f32 {
        for f in &mut self.f[..self.n] {
            x = f.process(x);
        }
        x
    }

    /// New coefficients, the running state kept.
    fn retune(&mut self, to: &Stages) {
        for k in 0..4 {
            let old = self.f[k];
            self.f[k] = to.f[k];
            if k < self.n {
                self.f[k].take_state(&old);
            }
        }
        self.n = to.n;
    }

    fn reset(&mut self) {
        for f in &mut self.f {
            f.reset();
        }
    }
}

/// The filters for a band at gain `db` (already scaled, dynamics added).
pub fn design(b: &BandSettings, mode: Mode, db: f32, rate: f32) -> Stages {
    let mut st = Stages::default();
    let q = b.q.clamp(0.1, 18.0);
    let shelf_q = match mode {
        Mode::Clean => 0.707,
        Mode::Console => 1.0,
        Mode::Vintage => 0.55,
    } * q
        / 0.707;
    match b.shape {
        Shape::Bell => {
            let q = match mode {
                Mode::Clean => q,
                // narrower the harder it is pushed
                Mode::Console => q * (0.6 + db.abs() / 15.0),
                Mode::Vintage => q * 0.7,
            };
            st.push(SvfMode::Bell, b.hz, q, db, rate);
        }
        Shape::LowShelf => {
            st.push(SvfMode::LowShelf, b.hz, shelf_q, db, rate);
            // the passive trick: boost the lows and the mids just above dip
            if mode == Mode::Vintage && db > 0.01 {
                st.push(SvfMode::Bell, b.hz * 2.4, 0.8, -0.4 * db, rate);
            }
        }
        Shape::HighShelf => st.push(SvfMode::HighShelf, b.hz, shelf_q, db, rate),
        Shape::LowCut | Shape::HighCut => {
            let qs = BUTTER[(b.slope.clamp(1, 4) - 1) as usize];
            let mode = if b.shape == Shape::LowCut { SvfMode::Highpass } else { SvfMode::Lowpass };
            for (k, bq) in qs.iter().enumerate() {
                // Q sets the resonance of the sharpest section
                let bq = if k == qs.len() - 1 { bq * q / 0.707 } else { *bq };
                st.push(mode, b.hz, bq, 0.0, rate);
            }
        }
        Shape::Notch => st.push(SvfMode::Notch, b.hz, q, 0.0, rate),
        Shape::BandPass => st.push(SvfMode::BandpassNorm, b.hz, q, 0.0, rate),
        Shape::Tilt => {
            st.push(SvfMode::LowShelf, b.hz, 0.5, -0.5 * db, rate);
            st.push(SvfMode::HighShelf, b.hz, 0.5, 0.5 * db, rate);
        }
    }
    st
}

/// A band's static gain as it acts (Scale applied).
pub fn static_db(s: &Settings, b: &BandSettings) -> f32 {
    (b.db * s.scale).clamp(-RANGE_DB * 2.0, RANGE_DB * 2.0)
}

/// One band's gain at `hz`, dB, with `extra` dB of dynamics on top.
pub fn band_response(s: &Settings, i: usize, extra: f32, hz: f32, rate: f32) -> f32 {
    let b = &s.bands[i];
    gain_to_db(design(b, s.mode, static_db(s, b) + extra, rate).magnitude(hz, rate))
}

/// The static curve at `hz`, dB, without the output stage.
pub fn curve(s: &Settings, hz: f32, rate: f32) -> f32 {
    (0..MAX_BANDS).filter(|i| s.bands[*i].active()).map(|i| band_response(s, i, 0.0, hz, rate)).sum()
}

/// The make-up Auto gain applies: minus the curve's average over the
/// band where music lives.
pub fn auto_gain_db(s: &Settings, rate: f32) -> f32 {
    let n = 24;
    let sum: f32 = (0..n).map(|i| 50.0 * (12000.0f32 / 50.0).powf(i as f32 / (n - 1) as f32)).map(|hz| curve(s, hz, rate)).sum();
    (-sum / n as f32).clamp(-24.0, 24.0)
}

/// The whole curve at `hz`, dB, output and auto gain included.
pub fn response(s: &Settings, hz: f32, rate: f32) -> f32 {
    let auto = if s.auto_gain { auto_gain_db(s, rate) } else { 0.0 };
    curve(s, hz, rate) + s.output_db + auto
}

struct BandDsp {
    s: BandSettings,
    on: bool,
    static_db: f32,
    ch: [Stages; 2],
    det: [Svf; 2],
    env: f32,
    /// The dynamic gain applied now, dB.
    offset: f32,
    /// How much of the band is heard: it fades in and out when switched.
    part: f32,
}

impl Default for BandDsp {
    fn default() -> Self {
        Self { s: BandSettings::default(), on: false, static_db: 0.0, ch: [Stages::default(); 2], det: [Svf::default(); 2], env: 0.0, offset: 0.0, part: 0.0 }
    }
}

impl BandDsp {
    #[inline]
    fn detect(&mut self, x: f32, att: f32, rel: f32) {
        let k = if x > self.env { att } else { rel };
        self.env = undenormal(x + (self.env - x) * k);
    }
}

/// A soft saturator, unity slope at 0: x(27+x²)/(27+9x²).
#[inline]
fn soft(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

/// How hard the colour stages are driven: about -50 dB of 3rd harmonic
/// (Console) and -35 dB of 2nd (Vintage) at -6 dBFS.
const CONSOLE: f32 = 0.4;
const VALVE: f32 = 0.7;
const BIAS: f32 = 0.12;

/// The valve stage's small-signal gain, so it sits on the drawn curve.
fn valve_slope() -> f32 {
    let h = 1e-3;
    (soft(BIAS + h) - soft(BIAS - h)) / (2.0 * h)
}

fn coef(ms: f32, rate: f32) -> f32 {
    (-1.0 / (ms.max(0.05) * 0.001 * rate)).exp()
}

pub struct Eq {
    rate: f32,
    s: Settings,
    ready: bool,
    bands: [BandDsp; MAX_BANDS],
    solo: Option<usize>,
    solo_f: [Svf; 2],
    att: f32,
    rel: f32,
    tick: u32,
    valve: f32,
    out: Smooth,
    meters: Meters,
}

impl Eq {
    pub fn new(rate: f32) -> Self {
        let rate = rate.max(8_000.0);
        let mut e = Self {
            rate,
            s: Settings::default(),
            ready: false,
            bands: std::array::from_fn(|_| BandDsp::default()),
            solo: None,
            solo_f: [Svf::default(); 2],
            att: 0.0,
            rel: 0.0,
            tick: 0,
            valve: valve_slope(),
            out: Smooth::new(1.0, 20.0, rate),
            meters: Meters::default(),
        };
        e.set(&Settings::default());
        e.reset();
        e
    }

    pub fn settings(&self) -> &Settings {
        &self.s
    }

    pub fn rate(&self) -> f32 {
        self.rate
    }

    pub fn set(&mut self, s: &Settings) {
        if self.ready && *s == self.s {
            return;
        }
        let first = !self.ready;
        self.ready = true;
        let old = self.s;
        self.s = *s;
        let rate = self.rate;
        for (i, b) in self.bands.iter_mut().enumerate() {
            let n = s.bands[i];
            let was_on = b.on;
            b.on = n.active();
            if !b.on {
                b.offset = 0.0;
                continue;
            }
            let sd = static_db(s, &n);
            let changed = first || !was_on || n != b.s || s.mode != old.mode || sd != b.static_db;
            if !was_on && b.part == 0.0 || n.place != b.s.place || n.shape != b.s.shape {
                for c in &mut b.ch {
                    c.reset();
                }
                b.env = 0.0;
                b.offset = 0.0;
            }
            if !n.dynamic() {
                b.offset = 0.0;
            }
            b.s = n;
            b.static_db = sd;
            if changed {
                let proto = design(&n, s.mode, sd + b.offset, rate);
                for c in &mut b.ch {
                    c.retune(&proto);
                }
                let dq = if n.shape == Shape::Bell { n.q } else { 0.8 };
                for d in &mut b.det {
                    d.set(SvfMode::BandpassNorm, n.hz.clamp(10.0, rate * 0.45), dq, 0.0, rate);
                }
            }
        }
        let solo = s.solo.filter(|i| *i < MAX_BANDS && s.bands[*i].used);
        if solo != self.solo || solo.is_some_and(|i| s.bands[i] != old.bands[i]) {
            if let Some(i) = solo {
                let b = s.bands[i];
                let q = if b.shape == Shape::Bell || b.shape == Shape::Notch || b.shape == Shape::BandPass { b.q.max(0.5) } else { 0.8 };
                for f in &mut self.solo_f {
                    f.set(SvfMode::BandpassNorm, b.hz.clamp(20.0, rate * 0.45), q, 0.0, rate);
                }
            }
            if solo.is_none() || self.solo.is_none() {
                for f in &mut self.solo_f {
                    f.reset();
                }
            }
            self.solo = solo;
        }
        self.att = coef(s.attack_ms, rate);
        self.rel = coef(s.release_ms, rate);
        let auto = if s.auto_gain { auto_gain_db(s, rate) } else { 0.0 };
        self.out.set(db_to_gain(s.output_db + auto));
    }

    pub fn reset(&mut self) {
        for b in &mut self.bands {
            for c in &mut b.ch {
                c.reset();
            }
            for d in &mut b.det {
                d.reset();
            }
            b.env = 0.0;
            b.part = b.on as u8 as f32;
        }
        for f in &mut self.solo_f {
            f.reset();
        }
        self.out.reset(self.out.target());
    }

    pub fn take_meters(&mut self) -> Meters {
        std::mem::take(&mut self.meters)
    }

    /// Each band's dynamic gain right now, dB.
    pub fn offsets(&self) -> [f32; MAX_BANDS] {
        std::array::from_fn(|i| self.bands[i].offset)
    }

    /// The static curve's gain at `hz`, dB (not counting the colour stage).
    pub fn response(&self, hz: f32) -> f32 {
        response(&self.s, hz, self.rate)
    }

    /// Move the dynamic bands' gains (at control rate).
    fn dynamics(&mut self) {
        let (mode, rate) = (self.s.mode, self.rate);
        for b in &mut self.bands {
            if !b.on || !b.s.dynamic() {
                continue;
            }
            let over = gain_to_db(b.env.max(1e-6)) - b.s.threshold_db;
            let r = b.s.range_db;
            // 4:1 above the threshold, never past the range
            let target = if over > 0.0 { (over * 0.75).min(r.abs()) * r.signum() } else { 0.0 };
            if (target - b.offset).abs() > 0.02 {
                b.offset = target;
                let proto = design(&b.s, mode, b.static_db + target, rate);
                for c in &mut b.ch {
                    c.retune(&proto);
                }
            }
        }
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        self.tick = self.tick.wrapping_add(1);
        if self.tick.is_multiple_of(CONTROL) {
            self.dynamics();
        }
        let (att, rel) = (self.att, self.rel);
        let [mut l, mut r] = x;
        // 5 ms from nothing to all
        let fade = 200.0 / self.rate;
        for b in &mut self.bands {
            if !b.on && b.part == 0.0 {
                continue;
            }
            let before = [l, r];
            let dynamic = b.s.dynamic();
            match b.s.place {
                Place::Stereo => {
                    if dynamic {
                        let d = b.det[0].process(l).abs().max(b.det[1].process(r).abs());
                        b.detect(d, att, rel);
                    }
                    l = b.ch[0].process(l);
                    r = b.ch[1].process(r);
                }
                Place::Left => {
                    if dynamic {
                        let d = b.det[0].process(l).abs();
                        b.detect(d, att, rel);
                    }
                    l = b.ch[0].process(l);
                }
                Place::Right => {
                    if dynamic {
                        let d = b.det[1].process(r).abs();
                        b.detect(d, att, rel);
                    }
                    r = b.ch[1].process(r);
                }
                Place::Mid | Place::Side => {
                    let (m, s) = ((l + r) * 0.5, (l - r) * 0.5);
                    let (m, s) = if b.s.place == Place::Mid {
                        if dynamic {
                            let d = b.det[0].process(m).abs();
                            b.detect(d, att, rel);
                        }
                        (b.ch[0].process(m), s)
                    } else {
                        if dynamic {
                            let d = b.det[0].process(s).abs();
                            b.detect(d, att, rel);
                        }
                        (m, b.ch[0].process(s))
                    };
                    l = m + s;
                    r = m - s;
                }
            }
            if b.part != b.on as u8 as f32 {
                b.part = if b.on { (b.part + fade).min(1.0) } else { (b.part - fade).max(0.0) };
                l = before[0] + (l - before[0]) * b.part;
                r = before[1] + (r - before[1]) * b.part;
            }
        }
        if self.solo.is_some() {
            l = self.solo_f[0].process(l);
            r = self.solo_f[1].process(r);
        }
        let out = self.out.next();
        let mode = self.s.mode;
        let valve = self.valve;
        let colour = |v: f32| match mode {
            Mode::Clean => v,
            // a console line stage: a touch of odd harmonics
            Mode::Console => soft(v * CONSOLE) / CONSOLE,
            // a valve stage: biased, so even harmonics lead
            Mode::Vintage => (soft(v * VALVE + BIAS) - soft(BIAS)) / (VALVE * valve),
        };
        let y = [colour(l) * out, colour(r) * out];
        let m = &mut self.meters;
        m.input = m.input.max(x[0].abs().max(x[1].abs()));
        m.output = m.output.max(y[0].abs().max(y[1].abs()));
        y
    }
}

/// Padisah FX's host-neutral interface (for Padisah's mixer): the classic
/// layout of six fixed bands (low cut, low shelf, two bells, high shelf,
/// high cut) on top of the same sound.
pub mod effect {
    use super::{BandSettings, Eq, Mode, Place, Settings, Shape};
    use padisah_fx_dsp::effect::{Effect, EffectInfo, ParamInfo, ParamKind};

    const MODES: &[&str] = &["Clean", "Console", "Vintage"];
    const R: f32 = 18.0;
    /// The low cut is off at or below this, the high cut at or above `CUT_TOP`.
    pub const CUT_OFF: f32 = 20.0;
    pub const CUT_TOP: f32 = 20000.0;

    pub static INFO: EffectInfo = EffectInfo {
        id: "eq",
        name: "EQ",
        kind: "equaliser",
        accent: [64, 200, 190],
        params: &[
            ParamInfo::new("mode", "Mode", 0.0, 2.0, 0.0, ParamKind::Choice(MODES)),
            ParamInfo::new("lowcut", "Low cut", CUT_OFF, 1000.0, CUT_OFF, ParamKind::Linear(" Hz")),
            ParamInfo::new("lowgain", "Low", -R, R, 0.0, ParamKind::Db).bipolar(),
            ParamInfo::new("lowfreq", "Low freq", 20.0, 1000.0, 100.0, ParamKind::Linear(" Hz")),
            ParamInfo::new("lmgain", "Low mid", -R, R, 0.0, ParamKind::Db).bipolar().main(),
            ParamInfo::new("lmfreq", "LM freq", 60.0, 6000.0, 400.0, ParamKind::Linear(" Hz")),
            ParamInfo::new("lmq", "LM Q", 0.2, 8.0, 0.9, ParamKind::Linear("")),
            ParamInfo::new("hmgain", "High mid", -R, R, 0.0, ParamKind::Db).bipolar(),
            ParamInfo::new("hmfreq", "HM freq", 300.0, 18000.0, 2500.0, ParamKind::Linear(" Hz")),
            ParamInfo::new("hmq", "HM Q", 0.2, 8.0, 0.9, ParamKind::Linear("")),
            ParamInfo::new("highgain", "High", -R, R, 0.0, ParamKind::Db).bipolar(),
            ParamInfo::new("highfreq", "High freq", 1000.0, 20000.0, 8000.0, ParamKind::Linear(" Hz")),
            ParamInfo::new("highcut", "High cut", 1000.0, CUT_TOP, CUT_TOP, ParamKind::Linear(" Hz")),
            ParamInfo::new("output", "Output", -18.0, 18.0, 0.0, ParamKind::Db).bipolar(),
        ],
        presets: crate::presets::CLASSIC,
    };

    /// The six classic bands' slots.
    const LC: usize = 0;
    const LOW: usize = 1;
    const LM: usize = 2;
    const HM: usize = 3;
    const HIGH: usize = 4;
    const HC: usize = 5;

    fn classic() -> Settings {
        let mut s = Settings::default();
        let b = |shape, hz, q| BandSettings { used: true, shape, hz, q, place: Place::Stereo, ..BandSettings::default() };
        s.bands[LC] = BandSettings { used: false, ..b(Shape::LowCut, CUT_OFF, 0.707) };
        s.bands[LOW] = b(Shape::LowShelf, 100.0, 0.707);
        s.bands[LM] = b(Shape::Bell, 400.0, 0.9);
        s.bands[HM] = b(Shape::Bell, 2500.0, 0.9);
        s.bands[HIGH] = b(Shape::HighShelf, 8000.0, 0.707);
        s.bands[HC] = BandSettings { used: false, ..b(Shape::HighCut, CUT_TOP, 0.707) };
        s
    }

    pub struct EqEffect {
        dsp: Eq,
        settings: Settings,
        bypass: bool,
    }

    impl EqEffect {
        pub fn new(rate: f32) -> Self {
            let mut e = Self { dsp: Eq::new(rate), settings: classic(), bypass: false };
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
                Some("lowcut") => {
                    s.bands[LC].hz = v;
                    s.bands[LC].used = v > CUT_OFF + 0.5;
                }
                Some("lowgain") => s.bands[LOW].db = v,
                Some("lowfreq") => s.bands[LOW].hz = v,
                Some("lmgain") => s.bands[LM].db = v,
                Some("lmfreq") => s.bands[LM].hz = v,
                Some("lmq") => s.bands[LM].q = v,
                Some("hmgain") => s.bands[HM].db = v,
                Some("hmfreq") => s.bands[HM].hz = v,
                Some("hmq") => s.bands[HM].q = v,
                Some("highgain") => s.bands[HIGH].db = v,
                Some("highfreq") => s.bands[HIGH].hz = v,
                Some("highcut") => {
                    s.bands[HC].hz = v;
                    s.bands[HC].used = v < CUT_TOP - 1.0;
                }
                Some("output") => s.output_db = v,
                _ => {}
            }
            // a flat band costs nothing: leave it out
            for i in [LOW, LM, HM, HIGH] {
                s.bands[i].used = s.bands[i].db.abs() > 0.01;
            }
        }

        fn apply(&mut self) {
            let s = if self.bypass {
                // flat and clean: no clicks, no latency to keep
                Settings::default()
            } else {
                self.settings
            };
            self.dsp.set(&s);
        }
    }

    impl Effect for EqEffect {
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

        /// How loud it sings: the output level.
        fn activity(&mut self) -> f32 {
            (self.dsp.take_meters().output * 1.6).min(1.0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    const RATE: f32 = 48_000.0;

    /// Gain (dB) of a steady sine through the EQ, RMS over the second half:
    /// exact at any frequency, unlike peaks. `side` feeds L and -R.
    fn measure_with(s: &Settings, hz: f32, amp: f32, side: bool) -> f32 {
        let mut e = Eq::new(RATE);
        e.set(s);
        e.reset();
        let n = (RATE * 0.8) as usize;
        let (mut sum_x, mut sum_y) = (0.0f64, 0.0f64);
        for i in 0..n {
            let x = (i as f32 / RATE * TAU * hz).sin() * amp;
            let y = e.process([x, if side { -x } else { x }]);
            if i > n / 2 {
                sum_x += (x * x) as f64;
                sum_y += (y[0] * y[0]) as f64;
            }
        }
        10.0 * (sum_y / sum_x).log10() as f32
    }

    fn measure(s: &Settings, hz: f32) -> f32 {
        measure_with(s, hz, 0.05, false)
    }

    fn band(shape: Shape, hz: f32, db: f32, q: f32) -> BandSettings {
        BandSettings { used: true, shape, hz, db, q, ..BandSettings::default() }
    }

    fn busy() -> Settings {
        let mut s = Settings::default();
        s.bands[0] = BandSettings { slope: 2, ..band(Shape::LowCut, 40.0, 0.0, 0.707) };
        s.bands[1] = band(Shape::LowShelf, 100.0, 6.0, 0.707);
        s.bands[2] = band(Shape::Bell, 350.0, -8.0, 1.5);
        s.bands[3] = band(Shape::Bell, 3000.0, 5.0, 0.8);
        s.bands[4] = band(Shape::HighShelf, 8000.0, 4.0, 0.707);
        s.bands[5] = BandSettings { slope: 3, ..band(Shape::HighCut, 15000.0, 0.0, 0.707) };
        s.bands[6] = band(Shape::Notch, 60.0, 0.0, 8.0);
        s.bands[7] = band(Shape::Tilt, 1000.0, 2.0, 0.707);
        s
    }

    #[test]
    fn flat_is_transparent() {
        let mut e = Eq::new(RATE);
        for i in 0..2000 {
            let x = ((i * 7919) % 1000) as f32 / 1000.0 - 0.5;
            let y = e.process([x, -x]);
            assert!((y[0] - x).abs() < 1e-6 && (y[1] + x).abs() < 1e-6);
        }
    }

    #[test]
    fn the_drawn_curve_is_what_you_hear() {
        for mode in Mode::ALL {
            let s = Settings { mode, ..busy() };
            for hz in [30.0, 100.0, 350.0, 1000.0, 3000.0, 9000.0] {
                let drawn = response(&s, hz, RATE);
                let heard = measure(&s, hz);
                assert!((drawn - heard).abs() < 0.15, "{mode:?} {hz} Hz: drawn {drawn:.2}, heard {heard:.2}");
            }
        }
    }

    #[test]
    fn bands_land_where_set() {
        let mut s = Settings::default();
        s.bands[3] = band(Shape::Bell, 1000.0, 9.0, 2.0);
        assert!((measure(&s, 1000.0) - 9.0).abs() < 0.1);
        let mut s = Settings::default();
        s.bands[0] = band(Shape::HighShelf, 4000.0, -6.0, 0.707);
        assert!((measure(&s, 18000.0) + 6.0).abs() < 0.3);
        for (slope, per_octave) in [(1u8, 12.0f32), (2, 24.0), (4, 48.0)] {
            let mut s = Settings::default();
            s.bands[0] = BandSettings { slope, ..band(Shape::LowCut, 200.0, 0.0, 0.707) };
            assert!((measure(&s, 200.0) + 3.0).abs() < 0.2, "corner at slope {slope}");
            let down = measure(&s, 50.0);
            assert!((down + 2.0 * per_octave).abs() < 1.5, "slope {slope}: {down}");
        }
    }

    #[test]
    fn scale_and_auto_gain() {
        let mut s = Settings::default();
        s.bands[0] = band(Shape::Bell, 1000.0, 8.0, 1.0);
        s.scale = 0.5;
        assert!((measure(&s, 1000.0) - 4.0).abs() < 0.1);
        s.scale = -1.0;
        assert!((measure(&s, 1000.0) + 8.0).abs() < 0.1);
        let mut s = Settings { auto_gain: true, ..Settings::default() };
        s.bands[0] = band(Shape::LowShelf, 300.0, 9.0, 0.707);
        // a broad boost is made up for, roughly
        let avg: f32 = [100.0, 500.0, 2000.0, 6000.0].iter().map(|hz| measure(&s, *hz)).sum::<f32>() / 4.0;
        assert!(avg.abs() < 3.0, "{avg}");
    }

    #[test]
    fn mid_and_side_bands_touch_only_their_part() {
        let mut s = Settings::default();
        s.bands[0] = BandSettings { place: Place::Side, ..band(Shape::Bell, 1000.0, -12.0, 1.0) };
        // a mono signal has no side: untouched
        assert!(measure_with(&s, 1000.0, 0.05, false).abs() < 0.01);
        // a pure side signal gets the cut
        assert!((measure_with(&s, 1000.0, 0.05, true) + 12.0).abs() < 0.1);
        s.bands[0].place = Place::Mid;
        assert!((measure_with(&s, 1000.0, 0.05, false) + 12.0).abs() < 0.1);
        assert!(measure_with(&s, 1000.0, 0.05, true).abs() < 0.01);
    }

    #[test]
    fn left_band_leaves_the_right_alone() {
        let mut s = Settings::default();
        s.bands[0] = BandSettings { place: Place::Left, ..band(Shape::Bell, 1000.0, 10.0, 1.0) };
        let mut e = Eq::new(RATE);
        e.set(&s);
        for i in 0..4000 {
            let x = (i as f32 / RATE * TAU * 1000.0).sin() * 0.1;
            let y = e.process([x, x]);
            assert!((y[1] - x).abs() < 1e-6);
        }
    }

    #[test]
    fn a_dynamic_band_works_only_when_loud() {
        let mut s = Settings::default();
        s.bands[0] = BandSettings { range_db: -9.0, threshold_db: -30.0, ..band(Shape::Bell, 2000.0, 0.0, 1.5) };
        // quiet: under the threshold, nothing happens
        assert!(measure_with(&s, 2000.0, 0.01, false).abs() < 0.1);
        // loud: pulled down, but never more than the range
        let loud = measure_with(&s, 2000.0, 0.5, false);
        assert!(loud < -8.5 && loud > -9.1, "{loud}");
        // and only in its region
        assert!(measure_with(&s, 200.0, 0.5, false).abs() < 0.2);
        // upwards
        s.bands[0].range_db = 6.0;
        let up = measure_with(&s, 2000.0, 0.5, false);
        assert!((up - 6.0).abs() < 0.3, "{up}");
    }

    #[test]
    fn bypassed_and_soloed() {
        let mut s = Settings::default();
        s.bands[0] = BandSettings { bypass: true, ..band(Shape::Bell, 1000.0, 12.0, 1.0) };
        assert!(measure(&s, 1000.0).abs() < 0.01);
        // solo: the band's region passes, the rest is gone
        let mut s = Settings { solo: Some(0), ..Settings::default() };
        s.bands[0] = band(Shape::Bell, 1000.0, 0.0, 2.0);
        assert!(measure(&s, 1000.0).abs() < 0.1);
        assert!(measure(&s, 100.0) < -20.0);
    }

    #[test]
    fn console_narrows_and_vintage_dips() {
        let mut s = Settings::default();
        s.bands[0] = band(Shape::Bell, 1000.0, 12.0, 1.0);
        let k = Settings { mode: Mode::Console, ..s };
        // an octave away a narrower bell has lifted less
        assert!(response(&k, 2000.0, RATE) < response(&s, 2000.0, RATE) - 0.5);

        let mut s = Settings { mode: Mode::Vintage, ..Settings::default() };
        s.bands[0] = band(Shape::LowShelf, 60.0, 10.0, 0.707);
        let lowest = (0..60).map(|i| 80.0 * 1.04f32.powi(i)).map(|hz| response(&s, hz, RATE)).fold(f32::MAX, f32::min);
        assert!(lowest < -1.0, "the dip above the boost: {lowest}");
    }

    #[test]
    fn stays_bounded_and_clean_of_nans() {
        for mode in Mode::ALL {
            let mut s = busy();
            s.mode = mode;
            for b in &mut s.bands {
                b.db = RANGE_DB;
                b.q = 18.0;
                b.range_db = RANGE_DB;
                b.threshold_db = -60.0;
                b.slope = 4;
            }
            let mut e = Eq::new(RATE);
            e.set(&s);
            let mut peak = 0.0f32;
            for i in 0..(RATE as usize) {
                let x = if i % 4000 < 2 { 1.0 } else { 0.0 };
                let y = e.process([x, -x]);
                peak = peak.max(y[0].abs()).max(y[1].abs());
                assert!(y[0].is_finite() && y[1].is_finite());
            }
            // every band at +48 dB is absurd, but it must stay finite and
            // settle rather than run away
            println!("{mode:?}: peak {peak}");
            assert!(peak < 1e6, "{mode:?}: {peak}");
        }
    }

    #[test]
    fn the_classic_layout_for_padisah() {
        use padisah_fx_dsp::effect::Effect;
        let mut e = effect::EqEffect::new(RATE);
        let i = |id| effect::INFO.param_index(id).unwrap();
        e.set_param(i("lmgain"), 6.0);
        e.set_param(i("lmfreq"), 1000.0);
        let mut peak = 0.0f32;
        for n in 0..(RATE as usize / 2) {
            let x = (n as f32 / RATE * TAU * 1000.0).sin() * 0.05;
            let y = e.process([x, x]);
            if n > RATE as usize / 4 {
                peak = peak.max(y[0].abs());
            }
        }
        assert!((gain_to_db(peak / 0.05) - 6.0).abs() < 0.3);
    }
}
