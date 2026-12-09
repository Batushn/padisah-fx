//! Padisah Compressor's sound: a feed-forward compressor with four
//! characters.
//!
//! ```text
//! in ─┬────────────────────────────── × gain ─ colour ─┬─ mix ─ out
//!     │                                    ▲            │
//!     └─ sidechain HPF ─ detector ─ curve ─ smoothing ──┘
//!                     (link)        (knee)  (attack/release)
//! ```
//!
//! The gain computer works in decibels with a quadratic soft knee; the
//! smoothing is the decoupled peak follower (release, then attack) so the
//! times mean what they say. The characters change the detector, the
//! timing and the colour:
//!
//! - **Clean**: peak detection, times as set, no colour of its own.
//! - **Opto**: a sluggish attack and a program-dependent release that gets
//!   slower the longer it has been compressing, like a light cell.
//! - **FET**: very fast, with odd harmonics that grow as it works.
//! - **Glue**: RMS detection and a wide knee, for buses.
//!
//! **Smash** is the "all buttons in" trick: a huge ratio, the fastest
//! attack and heavy distortion. **Auto release** lengthens the release
//! the harder and longer it compresses.

use padisah_fx_dsp::filter::{Svf, SvfMode};
use padisah_fx_dsp::smooth::Smooth;
use padisah_fx_dsp::{db_to_gain, gain_to_db, undenormal};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Clean,
    Opto,
    Fet,
    Glue,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Clean, Mode::Opto, Mode::Fet, Mode::Glue];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Clean => "Clean",
            Mode::Opto => "Opto",
            Mode::Fet => "FET",
            Mode::Glue => "Glue",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub mode: Mode,
    pub threshold_db: f32,
    /// 1..20 (:1).
    pub ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub knee_db: f32,
    pub makeup_db: f32,
    /// Make up about half the gain lost at full scale.
    pub auto_makeup: bool,
    /// Release follows how hard it has been working.
    pub auto_release: bool,
    /// All buttons in.
    pub smash: bool,
    /// Sidechain highpass, Hz (20 is off).
    pub sc_hpf_hz: f32,
    /// 0 each side on its own .. 1 both sides together.
    pub link: f32,
    /// 0..1 the character's saturation.
    pub colour: f32,
    pub mix: f32,
    pub output_db: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Clean,
            threshold_db: -18.0,
            ratio: 4.0,
            attack_ms: 10.0,
            release_ms: 120.0,
            knee_db: 6.0,
            makeup_db: 0.0,
            auto_makeup: true,
            auto_release: false,
            smash: false,
            sc_hpf_hz: 20.0,
            link: 1.0,
            colour: 0.0,
            mix: 1.0,
            output_db: 0.0,
        }
    }
}

impl Settings {
    /// Threshold, ratio and knee as they act (Smash and Glue change them).
    pub fn curve(&self) -> (f32, f32, f32) {
        let (mut ratio, mut knee) = (self.ratio.clamp(1.0, 20.0), self.knee_db.clamp(0.0, 24.0));
        if self.mode == Mode::Glue {
            knee = knee.max(10.0);
        }
        if self.smash {
            ratio = 20.0;
            knee = 0.0;
        }
        (self.threshold_db, ratio, knee)
    }

    /// Gain reduction in dB for a detector level in dB.
    pub fn reduction(&self, x: f32) -> f32 {
        let (t, r, w) = self.curve();
        let over = x - t;
        let y = if 2.0 * over < -w {
            x
        } else if 2.0 * over.abs() <= w && w > 0.0 {
            let k = over + w * 0.5;
            x + (1.0 / r - 1.0) * k * k / (2.0 * w)
        } else {
            t + over / r
        };
        (x - y).max(0.0)
    }

    /// The make-up gain in dB, automatic or set.
    pub fn makeup(&self) -> f32 {
        if self.auto_makeup {
            self.makeup_db + self.reduction(0.0) * 0.5
        } else {
            self.makeup_db
        }
    }
}

/// Levels since the last read.
#[derive(Clone, Copy, Debug, Default)]
pub struct Meters {
    pub input: f32,
    pub output: f32,
    /// Most gain reduction, dB (positive).
    pub reduction: f32,
}

#[inline]
fn coef(ms: f32, rate: f32) -> f32 {
    (-1.0 / (ms.max(0.005) * 0.001 * rate)).exp()
}

/// A soft clipper, unity for small signals.
#[inline]
fn soft(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

pub struct Compressor {
    rate: f32,
    s: Settings,
    hpf: [Svf; 2],
    /// Mean square per side (Glue's RMS).
    ms: [f32; 2],
    /// Smoothed reduction per side, dB: the release stage and the result.
    rel: [f32; 2],
    gr: [f32; 2],
    /// Opto memory and auto-release memory: how hard it has been working.
    memory: f32,
    att: f32,
    rel_c: f32,
    rms_c: f32,
    makeup: Smooth,
    mix: Smooth,
    out: Smooth,
    drive: f32,
    meters: Meters,
}

impl Compressor {
    pub fn new(rate: f32) -> Self {
        let rate = rate.max(8_000.0);
        let s = Settings::default();
        let mut c = Self {
            rate,
            s,
            hpf: [Svf::default(); 2],
            ms: [0.0; 2],
            rel: [0.0; 2],
            gr: [0.0; 2],
            memory: 0.0,
            att: 0.0,
            rel_c: 0.0,
            rms_c: coef(10.0, rate),
            makeup: Smooth::new(1.0, 30.0, rate),
            mix: Smooth::new(1.0, 20.0, rate),
            out: Smooth::new(1.0, 20.0, rate),
            drive: 1.0,
            meters: Meters::default(),
        };
        c.set(&s);
        c.reset();
        c
    }

    pub fn set(&mut self, s: &Settings) {
        self.s = *s;
        let (attack, release) = self.times();
        self.att = coef(attack, self.rate);
        self.rel_c = coef(release, self.rate);
        let hz = s.sc_hpf_hz.clamp(10.0, self.rate * 0.4);
        for f in &mut self.hpf {
            f.set(SvfMode::Highpass, hz, 0.707, 0.0, self.rate);
        }
        self.makeup.set(db_to_gain(s.makeup()));
        self.mix.set(s.mix.clamp(0.0, 1.0));
        self.out.set(db_to_gain(s.output_db));
        let k = match s.mode {
            Mode::Clean => 1.5,
            Mode::Opto => 2.5,
            Mode::Fet => 4.0,
            Mode::Glue => 2.0,
        };
        self.drive = 1.0 + s.colour.clamp(0.0, 1.0) * k + if s.smash { 3.0 } else { 0.0 };
    }

    /// Attack and release as the character plays them, ms.
    fn times(&self) -> (f32, f32) {
        let s = &self.s;
        let (a, r) = (
            s.attack_ms.clamp(0.02, 300.0),
            s.release_ms.clamp(5.0, 5_000.0),
        );
        let (a, r) = match s.mode {
            Mode::Clean | Mode::Glue => (a, r),
            Mode::Opto => (a.max(5.0) * 2.0, r),
            Mode::Fet => (a * 0.2, r * 0.6),
        };
        if s.smash {
            (0.02, r.min(80.0))
        } else {
            (a, r)
        }
    }

    pub fn reset(&mut self) {
        for f in &mut self.hpf {
            f.reset();
        }
        self.ms = [0.0; 2];
        self.rel = [0.0; 2];
        self.gr = [0.0; 2];
        self.memory = 0.0;
        self.makeup.reset(self.makeup.target());
        self.mix.reset(self.mix.target());
        self.out.reset(self.out.target());
    }

    pub fn take_meters(&mut self) -> Meters {
        std::mem::take(&mut self.meters)
    }

    /// The current gain reduction, dB.
    pub fn reduction(&self) -> f32 {
        self.gr[0].max(self.gr[1])
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        let s = self.s;
        // detector: sidechain filter, peak or RMS, linked
        let mut det = [0.0f32; 2];
        for c in 0..2 {
            let h = if s.sc_hpf_hz > 20.5 {
                self.hpf[c].process(x[c])
            } else {
                x[c]
            };
            det[c] = if s.mode == Mode::Glue {
                self.ms[c] = undenormal(h * h + (self.ms[c] - h * h) * self.rms_c);
                // RMS reads 3 dB under a sine's peak; bring it level
                (self.ms[c] * 2.0).sqrt()
            } else {
                h.abs()
            };
        }
        let linked = det[0].max(det[1]);
        let link = s.link.clamp(0.0, 1.0);

        // program-dependent release for Opto and Auto release
        let rel_c = if s.mode == Mode::Opto || s.auto_release {
            let work = (self.reduction() / 12.0).min(1.0);
            let k = if work > self.memory {
                1.0 - coef(400.0, self.rate)
            } else {
                1.0 - coef(2500.0, self.rate)
            };
            self.memory += (work - self.memory) * k;
            let base = if s.auto_release { 60.0 } else { s.release_ms };
            coef(base * (1.0 + 5.0 * self.memory), self.rate)
        } else {
            self.rel_c
        };

        let makeup = self.makeup.next();
        let mix = self.mix.next();
        let out_g = self.out.next();
        let mut y = [0.0f32; 2];
        for c in 0..2 {
            let level = det[c] + (linked - det[c]) * link;
            let target = s.reduction(gain_to_db(level));
            // decoupled peak follower: release first, then attack
            self.rel[c] = undenormal(target.max(rel_c * self.rel[c] + (1.0 - rel_c) * target));
            self.gr[c] = undenormal(self.att * self.gr[c] + (1.0 - self.att) * self.rel[c]);
            let wet = x[c] * db_to_gain(-self.gr[c]) * makeup;
            // colour: the character's harmonics, more as it works harder
            let d = self.drive * (1.0 + self.gr[c] * 0.02);
            let coloured = if self.drive > 1.0001 {
                match s.mode {
                    // even harmonics: a little bias
                    Mode::Opto => (soft(wet * d + 0.15) - soft(0.15)) / d,
                    _ => soft(wet * d) / d,
                }
            } else {
                wet
            };
            y[c] = (x[c] + (coloured - x[c]) * mix) * out_g;
        }

        let m = &mut self.meters;
        m.input = m.input.max(x[0].abs().max(x[1].abs()));
        m.output = m.output.max(y[0].abs().max(y[1].abs()));
        m.reduction = m.reduction.max(self.gr[0].max(self.gr[1]));
        y
    }
}

/// Padisah FX's host-neutral interface (for Padisah's mixer).
pub mod effect {
    use super::{Compressor, Mode, Settings};
    use padisah_fx_dsp::effect::{Effect, EffectInfo, ParamInfo, ParamKind};

    const MODES: &[&str] = &["Clean", "Opto", "FET", "Glue"];

    pub static INFO: EffectInfo = EffectInfo {
        id: "compressor",
        name: "Compressor",
        kind: "compressor",
        accent: [168, 120, 236],
        params: &[
            ParamInfo::new("mode", "Mode", 0.0, 3.0, 0.0, ParamKind::Choice(MODES)),
            ParamInfo::new("threshold", "Threshold", -60.0, 0.0, -18.0, ParamKind::Db).main(),
            ParamInfo::new("ratio", "Ratio", 1.0, 20.0, 4.0, ParamKind::Linear(":1")),
            ParamInfo::new(
                "attack",
                "Attack",
                0.05,
                100.0,
                10.0,
                ParamKind::Linear(" ms"),
            ),
            ParamInfo::new(
                "release",
                "Release",
                10.0,
                2000.0,
                120.0,
                ParamKind::Linear(" ms"),
            ),
            ParamInfo::new("knee", "Knee", 0.0, 24.0, 6.0, ParamKind::Db),
            ParamInfo::new("makeup", "Makeup", -12.0, 24.0, 0.0, ParamKind::Db).bipolar(),
            ParamInfo::new("automakeup", "Auto gain", 0.0, 1.0, 1.0, ParamKind::Toggle),
            ParamInfo::new(
                "autorelease",
                "Auto release",
                0.0,
                1.0,
                0.0,
                ParamKind::Toggle,
            ),
            ParamInfo::new("smash", "Smash", 0.0, 1.0, 0.0, ParamKind::Toggle),
            ParamInfo::new(
                "schpf",
                "SC HPF",
                20.0,
                500.0,
                20.0,
                ParamKind::Linear(" Hz"),
            ),
            ParamInfo::new("link", "Link", 0.0, 1.0, 1.0, ParamKind::Percent),
            ParamInfo::new("colour", "Colour", 0.0, 1.0, 0.0, ParamKind::Percent),
            ParamInfo::new("mix", "Mix", 0.0, 1.0, 1.0, ParamKind::Percent),
            ParamInfo::new("output", "Output", -18.0, 18.0, 0.0, ParamKind::Db).bipolar(),
        ],
        presets: crate::presets::PRESETS,
    };

    pub struct CompressorEffect {
        dsp: Compressor,
        settings: Settings,
        bypass: bool,
    }

    impl CompressorEffect {
        pub fn new(rate: f32) -> Self {
            let mut e = Self {
                dsp: Compressor::new(rate),
                settings: Settings::default(),
                bypass: false,
            };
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
                Some("threshold") => s.threshold_db = v,
                Some("ratio") => s.ratio = v,
                Some("attack") => s.attack_ms = v,
                Some("release") => s.release_ms = v,
                Some("knee") => s.knee_db = v,
                Some("makeup") => s.makeup_db = v,
                Some("automakeup") => s.auto_makeup = v >= 0.5,
                Some("autorelease") => s.auto_release = v >= 0.5,
                Some("smash") => s.smash = v >= 0.5,
                Some("schpf") => s.sc_hpf_hz = v,
                Some("link") => s.link = v,
                Some("colour") => s.colour = v,
                Some("mix") => s.mix = v,
                Some("output") => s.output_db = v,
                _ => {}
            }
        }

        fn apply(&mut self) {
            let mut s = self.settings;
            if self.bypass {
                s.mix = 0.0;
                s.output_db = 0.0;
            }
            self.dsp.set(&s);
        }
    }

    impl Effect for CompressorEffect {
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

        /// How hard it squeezes: 12 dB of reduction is all the way.
        fn activity(&mut self) -> f32 {
            (self.dsp.take_meters().reduction / 12.0).min(1.0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    const RATE: f32 = 48_000.0;

    fn plain() -> Settings {
        Settings {
            knee_db: 0.0,
            auto_makeup: false,
            attack_ms: 1.0,
            release_ms: 80.0,
            ..Settings::default()
        }
    }

    /// The output peak (dBFS) of a steady 1 kHz sine at `level_db` peak.
    fn steady(s: &Settings, level_db: f32) -> f32 {
        let mut c = Compressor::new(RATE);
        c.set(s);
        let a = db_to_gain(level_db);
        let n = (RATE * 1.5) as usize;
        let mut peak: f32 = 0.0;
        for i in 0..n {
            let x = (i as f32 / RATE * TAU * 1000.0).sin() * a;
            let y = c.process([x, x]);
            if i > n - (RATE * 0.2) as usize {
                peak = peak.max(y[0].abs());
            }
        }
        gain_to_db(peak)
    }

    #[test]
    fn the_curve_follows_the_ratio() {
        let s = plain();
        // 12 dB over a -18 dB threshold at 4:1 comes out 3 dB over
        let out = steady(&s, -6.0);
        assert!((out - -15.0).abs() < 0.6, "{out}");
        // below the threshold, untouched
        let out = steady(&s, -30.0);
        assert!((out - -30.0).abs() < 0.05, "{out}");
    }

    #[test]
    fn the_knee_is_smooth_and_meets_the_lines() {
        let s = Settings {
            knee_db: 12.0,
            ..plain()
        };
        assert!(s.reduction(-30.0) < 1e-6);
        assert!((s.reduction(0.0) - plain().reduction(0.0)).abs() < 1e-4);
        let mut last = 0.0;
        for i in 0..200 {
            let x = -40.0 + i as f32 * 0.2;
            let r = s.reduction(x);
            assert!(r >= last - 1e-6);
            last = r;
        }
    }

    #[test]
    fn mix_at_zero_is_the_dry_signal() {
        let s = Settings {
            mix: 0.0,
            colour: 1.0,
            ..plain()
        };
        let mut c = Compressor::new(RATE);
        c.set(&s);
        c.reset();
        for i in 0..4800 {
            let x = (i as f32 * 0.01).sin() * 0.9;
            let y = c.process([x, -x]);
            assert!((y[0] - x).abs() < 1e-6 && (y[1] + x).abs() < 1e-6);
        }
    }

    #[test]
    fn attack_and_release_take_their_time() {
        let s = Settings {
            attack_ms: 20.0,
            release_ms: 200.0,
            ..plain()
        };
        let mut c = Compressor::new(RATE);
        c.set(&s);
        let step = |c: &mut Compressor, amp: f32, ms: f32| {
            for i in 0..(ms * 0.001 * RATE) as usize {
                let x = (i as f32 / RATE * TAU * 1000.0).sin() * amp;
                c.process([x, x]);
            }
            c.reduction()
        };
        step(&mut c, 0.01, 100.0);
        let full = s.reduction(gain_to_db(0.5));
        let after_attack = step(&mut c, 0.5, 20.0);
        // one time constant: about 63% of the way
        assert!(
            after_attack > full * 0.5 && after_attack < full * 0.8,
            "{after_attack} of {full}"
        );
        step(&mut c, 0.5, 400.0);
        let after_release = step(&mut c, 0.0, 200.0);
        assert!(
            after_release > full * 0.25 && after_release < full * 0.5,
            "{after_release} of {full}"
        );
    }

    #[test]
    fn auto_makeup_brings_the_level_back() {
        let s = Settings {
            auto_makeup: true,
            ..plain()
        };
        let out = steady(&s, -6.0);
        assert!(out > -15.0 + 5.0, "{out}");
    }

    #[test]
    fn every_mode_stays_finite_and_bounded() {
        for mode in Mode::ALL {
            for smash in [false, true] {
                let s = Settings {
                    mode,
                    smash,
                    colour: 1.0,
                    threshold_db: -60.0,
                    ratio: 20.0,
                    makeup_db: 24.0,
                    sc_hpf_hz: 300.0,
                    link: 0.3,
                    auto_release: true,
                    ..Settings::default()
                };
                let mut c = Compressor::new(RATE);
                c.set(&s);
                let mut rng = 1u32;
                for _ in 0..(RATE * 2.0) as usize {
                    rng ^= rng << 13;
                    rng ^= rng >> 17;
                    rng ^= rng << 5;
                    let x = (rng as f32 / u32::MAX as f32 - 0.5) * 3.0;
                    let y = c.process([x, x * 0.5]);
                    assert!(y[0].is_finite() && y[1].is_finite());
                    assert!(y[0].abs() < 40.0, "{mode:?} {smash}: {}", y[0]);
                }
            }
        }
    }
}
