//! Saturator's sound: drive into one of four saturation models, run at up to
//! 8x oversampling with first-order antiderivative anti-aliasing (ADAA).
//!
//! Signal flow, per channel:
//!
//! ```text
//! in ─┬─ drive ─ focus tilt ─ (model pre) ─ 8x up ─ shape ─ down ─ (model post)
//!     │      ─ focus tilt⁻¹ ─ dc block ─ auto gain ─ tone ─┐
//!     └─ dry delay (= latency) ───────────────────── mix ──┴─ output
//! ```
//!
//! Focus tilts the spectrum before the shaper and exactly undoes it after,
//! so it moves *where* the distortion happens without changing the EQ.
//! Tone is a plain tilt of the result.

use padisah_fx_dsp::delay::Delay;
use padisah_fx_dsp::filter::{OnePole, Svf, SvfMode, Tilt};
use padisah_fx_dsp::oversample::{Oversampler, MAX_FACTOR};
use padisah_fx_dsp::smooth::{Envelope, Smooth};
use padisah_fx_dsp::{db_to_gain, undenormal};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Model {
    /// Smooth, round tanh warmth with a touch of even harmonics.
    Ember,
    /// A triode-like curve: the positive half levels off earlier than the
    /// negative one, so the second harmonic leads, and it blooms (more even
    /// harmonics) as you play harder.
    #[default]
    Tube,
    /// Slow, soft knee with pre/de-emphasis, a low head bump, and a top
    /// that softens the harder it is driven.
    Tape,
    /// Hard clipping that folds over as Character rises.
    Blaze,
}

impl Model {
    pub const ALL: [Model; 4] = [Model::Ember, Model::Tube, Model::Tape, Model::Blaze];

    pub fn name(self) -> &'static str {
        match self {
            Model::Ember => "Ember",
            Model::Tube => "Tube",
            Model::Tape => "Tape",
            Model::Blaze => "Blaze",
        }
    }

    /// What the Character control does in this model.
    pub fn character_hint(self) -> &'static str {
        match self {
            Model::Ember => "asymmetry",
            Model::Tube => "warmth & bloom",
            Model::Tape => "emphasis & bump",
            Model::Blaze => "fold",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub model: Model,
    /// 0..36 dB
    pub drive_db: f32,
    /// 0..1
    pub character: f32,
    /// -12..12 dB, positive drives the highs harder
    pub focus_db: f32,
    /// -6..6 dB tilt of the result
    pub tone_db: f32,
    /// 0..1 dry/wet
    pub mix: f32,
    /// -24..12 dB
    pub output_db: f32,
    pub auto_gain: bool,
    /// 1, 2, 4 or 8
    pub oversampling: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            model: Model::Tube,
            drive_db: 9.0,
            character: 0.35,
            focus_db: 0.0,
            tone_db: 0.0,
            mix: 1.0,
            output_db: 0.0,
            auto_gain: true,
            oversampling: 4,
        }
    }
}

/// `ln(cosh(z))` without overflow.
#[inline]
fn ln_cosh(z: f64) -> f64 {
    let a = z.abs();
    a + (-2.0 * a).exp().ln_1p() - std::f64::consts::LN_2
}

const FOLD_K: f64 = std::f64::consts::FRAC_PI_2;
/// Blaze: half the width of the clipper's knee.
const KNEE: f64 = 0.25;

/// A static transfer curve with its antiderivative. Every curve is smooth
/// (no corner, no jump in curvature at the origin), so a quiet signal gets
/// a short, steeply falling row of harmonics instead of a fizzy tail.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    model: Model,
    c: f64,
    /// Ember and Tube: the even (second-harmonic) part. `tanh - e·tanh²`
    /// stays monotonic up to e = 0.5; the positive half levels off at
    /// 1 - e, the negative at -1 - e.
    even: f64,
}

impl Shape {
    pub fn new(model: Model, character: f32) -> Self {
        let c = character.clamp(0.0, 1.0) as f64;
        let even = match model {
            Model::Ember => 0.12 * c,
            Model::Tube => 0.16 + 0.26 * c,
            _ => 0.0,
        };
        Self { model, c, even }
    }

    /// Tube: more even harmonics as the level rises (clamped to stay
    /// monotonic).
    fn with_bloom(mut self, bloom: f64) -> Self {
        self.even = (self.even + bloom).min(0.5);
        self
    }

    /// Blaze's soft-kneed clipper: linear, a parabolic knee, then flat.
    #[inline]
    fn knee_clip(x: f64) -> f64 {
        let a = x.abs();
        let y = if a <= 1.0 - KNEE {
            a
        } else if a < 1.0 + KNEE {
            let d = a - (1.0 - KNEE);
            a - d * d / (4.0 * KNEE)
        } else {
            1.0
        };
        y.copysign(x)
    }

    #[inline]
    fn knee_clip_integral(x: f64) -> f64 {
        let a = x.abs();
        if a <= 1.0 - KNEE {
            0.5 * a * a
        } else if a < 1.0 + KNEE {
            let d = a - (1.0 - KNEE);
            0.5 * a * a - d * d * d / (12.0 * KNEE)
        } else {
            let top = 1.0 + KNEE;
            0.5 * top * top - 2.0 * KNEE * KNEE / 3.0 + (a - top)
        }
    }

    /// The curve.
    #[inline]
    pub fn eval(&self, x: f64) -> f64 {
        match self.model {
            Model::Ember | Model::Tube => {
                let t = x.tanh();
                t - self.even * t * t
            }
            Model::Tape => x / (1.0 + x * x).sqrt(),
            Model::Blaze => {
                let clip = Self::knee_clip(x);
                let fold = (FOLD_K * x).sin() / FOLD_K;
                clip + (fold - clip) * self.c
            }
        }
    }

    /// Antiderivative of [`Shape::eval`], zero at zero.
    #[inline]
    fn integral(&self, x: f64) -> f64 {
        match self.model {
            Model::Ember | Model::Tube => ln_cosh(x) - self.even * (x - x.tanh()),
            Model::Tape => (1.0 + x * x).sqrt() - 1.0,
            Model::Blaze => {
                let clip = Self::knee_clip_integral(x);
                let fold = (1.0 - (FOLD_K * x).cos()) / (FOLD_K * FOLD_K);
                clip + (fold - clip) * self.c
            }
        }
    }

    /// Gain that brings a -12 dBFS signal driven by `drive` back to -12 dBFS.
    pub fn makeup(&self, drive: f32) -> f32 {
        let r = 0.25;
        let d = drive as f64;
        let level = 0.5 * (self.eval(r * d) - self.eval(-r * d));
        (r / level.abs().max(1e-9)) as f32
    }
}

/// First-order antiderivative anti-aliasing for one channel.
#[derive(Clone, Copy, Debug, Default)]
struct Adaa {
    xp: f64,
}

impl Adaa {
    #[inline]
    fn process(&mut self, s: &Shape, x: f64) -> f64 {
        let xp = self.xp;
        self.xp = x;
        let d = x - xp;
        if d.abs() < 1e-5 {
            s.eval(0.5 * (x + xp))
        } else {
            (s.integral(x) - s.integral(xp)) / d
        }
    }
}

const FOCUS_PIVOT: f32 = 1_000.0;
const TONE_PIVOT: f32 = 1_200.0;
const TAPE_PIVOT: f32 = 3_000.0;

struct Channel {
    os: Oversampler,
    adaa: Adaa,
    focus_pre: Tilt,
    focus_post: Tilt,
    emph_pre: Tilt,
    emph_post: Tilt,
    bump: Svf,
    hf: OnePole,
    dc: OnePole,
    tone: Tilt,
    dry: Delay,
    /// Tops the oversampler's latency up to the fixed total.
    wet_pad: Delay,
    /// Tube bias follower.
    env: Envelope,
    heat_in: Envelope,
    heat_out: Envelope,
}

impl Channel {
    fn new(rate: f32) -> Self {
        Self {
            os: Oversampler::new(1),
            adaa: Adaa::default(),
            focus_pre: Tilt::new(FOCUS_PIVOT, 0.0, rate),
            focus_post: Tilt::new(FOCUS_PIVOT, 0.0, rate),
            emph_pre: Tilt::new(TAPE_PIVOT, 0.0, rate),
            emph_post: Tilt::new(TAPE_PIVOT, 0.0, rate),
            bump: Svf::new(SvfMode::Bell, 75.0, 0.9, 0.0, rate),
            hf: OnePole::new(20_000.0, rate),
            dc: OnePole::new(7.0, rate),
            tone: Tilt::new(TONE_PIVOT, 0.0, rate),
            dry: Delay::new(1024),
            wet_pad: Delay::new(1024),
            env: Envelope::new(4.0, 140.0, rate),
            heat_in: Envelope::new(10.0, 250.0, rate),
            heat_out: Envelope::new(10.0, 250.0, rate),
        }
    }

    fn reset(&mut self) {
        self.os.reset();
        self.adaa = Adaa::default();
        self.focus_pre.reset();
        self.focus_post.reset();
        self.emph_pre.reset();
        self.emph_post.reset();
        self.bump.reset();
        self.hf.reset();
        self.dc.reset();
        self.tone.reset();
        self.dry.reset();
        self.wet_pad.reset();
        self.env.reset();
        self.heat_in.reset();
        self.heat_out.reset();
    }
}

/// Levels for the UI, gathered since the last [`Saturator::take_meters`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Meters {
    pub input: f32,
    pub output: f32,
    /// How hard the shaper is working, 0..1.
    pub heat: f32,
    /// The driven signal level reaching the shaper (peak).
    pub drive_level: f32,
}

pub struct Saturator {
    rate: f32,
    target: Settings,
    model: Model,
    factor: usize,
    drive: Smooth,
    character: Smooth,
    focus: Smooth,
    tone: Smooth,
    mix: Smooth,
    output: Smooth,
    auto: Smooth,
    /// Fades the wet signal out and back in around model and oversampling
    /// switches.
    duck: Smooth,
    ch: [Channel; 2],
    meters: Meters,
    /// Coefficient sets were last computed for these values.
    last_focus: f32,
    last_tone: f32,
    last_char: f32,
    /// Tape: the top's corner when quiet.
    tape_top: f32,
}

impl Saturator {
    pub fn new(rate: f32) -> Self {
        let s = Settings::default();
        let mut t = Self {
            rate,
            target: s,
            model: s.model,
            factor: 0,
            drive: Smooth::new(s.drive_db, 25.0, rate),
            character: Smooth::new(s.character, 25.0, rate),
            focus: Smooth::new(s.focus_db, 25.0, rate),
            tone: Smooth::new(s.tone_db, 25.0, rate),
            mix: Smooth::new(s.mix, 15.0, rate),
            output: Smooth::new(db_to_gain(s.output_db), 15.0, rate),
            auto: Smooth::new(1.0, 15.0, rate),
            duck: Smooth::new(1.0, 2.0, rate),
            ch: [Channel::new(rate), Channel::new(rate)],
            meters: Meters::default(),
            last_focus: f32::NAN,
            last_tone: f32::NAN,
            last_char: f32::NAN,
            tape_top: 20_000.0,
        };
        t.apply_factor(s.oversampling);
        t.update_filters(true);
        t
    }

    pub fn rate(&self) -> f32 {
        self.rate
    }

    /// New targets. Cheap: call it per block or per sample.
    pub fn set(&mut self, s: &Settings) {
        self.target = *s;
        self.drive.set(s.drive_db.clamp(-12.0, 48.0));
        self.character.set(s.character.clamp(0.0, 1.0));
        self.focus.set(s.focus_db.clamp(-18.0, 18.0));
        self.tone.set(s.tone_db.clamp(-12.0, 12.0));
        self.mix.set(s.mix.clamp(0.0, 1.0));
        self.output.set(db_to_gain(s.output_db));
    }

    pub fn settings(&self) -> &Settings {
        &self.target
    }

    /// Latency in samples. It is the same for every oversampling factor
    /// (lower factors are padded), so switching never makes the host
    /// re-align tracks.
    pub fn latency(&self) -> usize {
        Self::fixed_latency()
    }

    pub fn fixed_latency() -> usize {
        static LATENCY: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        *LATENCY.get_or_init(|| Oversampler::new(MAX_FACTOR).latency())
    }

    pub fn reset(&mut self) {
        if self.target.oversampling != self.factor {
            self.apply_factor(self.target.oversampling);
        }
        for c in &mut self.ch {
            c.reset();
        }
        self.duck.reset(1.0);
        self.drive.reset(self.drive.target());
        self.character.reset(self.character.target());
        self.focus.reset(self.focus.target());
        self.tone.reset(self.tone.target());
        self.mix.reset(self.mix.target());
        self.output.reset(self.output.target());
        self.model = self.target.model;
        self.update_filters(true);
    }

    pub fn take_meters(&mut self) -> Meters {
        std::mem::take(&mut self.meters)
    }

    fn apply_factor(&mut self, factor: usize) {
        self.factor = factor;
        for c in &mut self.ch {
            c.os.set_factor(factor);
            c.adaa = Adaa::default();
            let total = Self::fixed_latency();
            c.dry.set_len(total);
            c.wet_pad.set_len(total - c.os.latency());
        }
    }

    fn update_filters(&mut self, force: bool) {
        let (f, t, c) = (self.focus.value(), self.tone.value(), self.character.value());
        let rate = self.rate;
        if force || f != self.last_focus {
            for ch in &mut self.ch {
                ch.focus_pre.set(FOCUS_PIVOT, f, rate);
                ch.focus_post.set(FOCUS_PIVOT, -f, rate);
            }
            self.last_focus = f;
        }
        if force || t != self.last_tone {
            for ch in &mut self.ch {
                ch.tone.set(TONE_PIVOT, t, rate);
            }
            self.last_tone = t;
        }
        if force || c != self.last_char {
            let tape = self.model == Model::Tape;
            let emph = if tape { 6.0 + 10.0 * c } else { 0.0 };
            let bump = if tape { 0.6 + 1.4 * c } else { 0.0 };
            let top = 22_000.0 - 6_000.0 * c;
            self.tape_top = top;
            for ch in &mut self.ch {
                ch.emph_pre.set(TAPE_PIVOT, emph, rate);
                ch.emph_post.set(TAPE_PIVOT, -emph, rate);
                ch.bump.set(SvfMode::Bell, 75.0, 0.9, bump, rate);
                ch.hf.set(top, rate);
            }
            self.last_char = c;
        }
    }

    /// Process one stereo frame.
    #[inline]
    pub fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        // switch models / oversampling behind a short fade of the wet path
        let switching =
            self.target.model != self.model || self.target.oversampling != self.factor;
        self.duck.set(if switching { 0.0 } else { 1.0 });
        let duck = self.duck.next();
        if switching && duck < 1e-3 {
            if self.target.oversampling != self.factor {
                self.apply_factor(self.target.oversampling);
                for c in &mut self.ch {
                    c.reset();
                }
            }
            self.model = self.target.model;
            self.update_filters(true);
        }

        let drive = db_to_gain(self.drive.next());
        let character = self.character.next();
        self.focus.next();
        self.tone.next();
        self.update_filters(false);
        let mix = self.mix.next();
        let out_gain = self.output.next();
        let shape = Shape::new(self.model, character);
        let makeup = if self.target.auto_gain {
            // tape's emphasis lowers what most material drives the shaper
            // with; judge the makeup at roughly 1 kHz
            let emph = if self.model == Model::Tape {
                db_to_gain(-(6.0 + 10.0 * character) / 4.0)
            } else {
                1.0
            };
            shape.makeup(drive * emph) * emph
        } else {
            1.0
        };
        self.auto.set(makeup);
        let makeup = self.auto.next();

        let mut y = [0.0f32; 2];
        let mut hi = [0.0f32; MAX_FACTOR];
        let factor = self.factor;
        let (rate, tape_top) = (self.rate, self.tape_top);
        let model = self.model;
        for (i, c) in self.ch.iter_mut().enumerate() {
            let dry = c.dry.process(x[i]);
            let mut v = c.focus_pre.process(x[i] * drive);
            if model == Model::Tape {
                v = c.emph_pre.process(v);
            }
            let level = c.env.next(v);
            self.meters.drive_level = self.meters.drive_level.max(v.abs());

            // tube: the second harmonic blooms as the signal gets louder
            let s = if model == Model::Tube {
                shape.with_bloom((level as f64).min(3.0) * 0.06 * (0.4 + character as f64))
            } else {
                shape
            };

            c.os.up(v, &mut hi);
            for h in hi.iter_mut().take(factor) {
                *h = c.adaa.process(&s, *h as f64) as f32;
            }
            let mut w = c.wet_pad.process(c.os.down(&mut hi));

            if model == Model::Tape {
                w = c.emph_post.process(w);
                w = c.bump.process(w);
            }
            if model == Model::Tape {
                // driven tape loses its top: the corner falls with the level
                c.hf.set(tape_top / (1.0 + 0.55 * level.min(2.5)), rate);
                w = c.hf.lowpass(w);
            }
            w = c.focus_post.process(w);
            w = c.dc.highpass(w);

            let hin = c.heat_in.next(v);
            let hout = c.heat_out.next(w);
            if hin > 1e-4 {
                let squash = (1.0 - hout / hin).clamp(0.0, 1.0);
                self.meters.heat = self.meters.heat.max(squash);
            }

            w = c.tone.process(w * makeup);
            let o = undenormal((dry + (w - dry) * mix * duck) * out_gain);
            self.meters.input = self.meters.input.max(x[i].abs());
            self.meters.output = self.meters.output.max(o.abs());
            y[i] = o;
        }
        y
    }

    /// Process a mono sample (uses the left channel's state).
    #[inline]
    pub fn process_mono(&mut self, x: f32) -> f32 {
        self.process([x, x])[0]
    }
}

/// The static transfer curve for the UI: `x` in, `y` out, both -1..1 scaled
/// so the knee is visible, including drive and makeup gain.
pub fn curve(model: Model, character: f32, drive_db: f32, auto_gain: bool, x: f32) -> f32 {
    let s = Shape::new(model, character);
    let d = db_to_gain(drive_db);
    let g = if auto_gain { s.makeup(d) } else { 1.0 };
    (s.eval((x * d) as f64) as f32) * g
}

/// Saturator as a host-neutral [`padisah_fx_dsp::effect::Effect`].
pub mod effect {
    use super::{Model, Settings, Saturator};
    use padisah_fx_dsp::effect::{Effect, EffectInfo, ParamInfo, ParamKind};

    const MODELS: &[&str] = &["Ember", "Tube", "Tape", "Blaze"];
    const FACTORS: &[&str] = &["1x", "2x", "4x", "8x"];

    pub static INFO: EffectInfo = EffectInfo {
        id: "saturator",
        name: "Saturator",
        kind: "saturator",
        accent: [120, 140, 255],
        params: &[
            ParamInfo::new("model", "Model", 0.0, 3.0, 1.0, ParamKind::Choice(MODELS)),
            ParamInfo::new("drive", "Drive", 0.0, 36.0, 9.0, ParamKind::Db).main(),
            ParamInfo::new("character", "Character", 0.0, 1.0, 0.35, ParamKind::Percent),
            ParamInfo::new("focus", "Focus", -12.0, 12.0, 0.0, ParamKind::Db).bipolar(),
            ParamInfo::new("tone", "Tone", -6.0, 6.0, 0.0, ParamKind::Db).bipolar(),
            ParamInfo::new("mix", "Mix", 0.0, 1.0, 1.0, ParamKind::Percent),
            ParamInfo::new("output", "Output", -24.0, 12.0, 0.0, ParamKind::Db).bipolar(),
            ParamInfo::new("auto", "Auto gain", 0.0, 1.0, 1.0, ParamKind::Toggle),
            ParamInfo::new("os", "Oversampling", 0.0, 3.0, 2.0, ParamKind::Choice(FACTORS)),
        ],
        presets: crate::presets::PRESETS,
    };

    pub struct SaturatorEffect {
        dsp: Saturator,
        settings: Settings,
        bypass: bool,
    }

    impl SaturatorEffect {
        pub fn new(rate: f32) -> Self {
            let mut e = Self {
                dsp: Saturator::new(rate),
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
                Some("model") => s.model = Model::ALL[(v.round() as usize).min(3)],
                Some("drive") => s.drive_db = v,
                Some("character") => s.character = v,
                Some("focus") => s.focus_db = v,
                Some("tone") => s.tone_db = v,
                Some("mix") => s.mix = v,
                Some("output") => s.output_db = v,
                Some("auto") => s.auto_gain = v >= 0.5,
                Some("os") => s.oversampling = 1 << (v.round() as usize).min(3),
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

    impl Effect for SaturatorEffect {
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

        fn activity(&mut self) -> f32 {
            self.dsp.take_meters().heat
        }
    }
}

#[cfg(test)]
#[allow(clippy::needless_range_loop)]
mod tests {
    use super::*;

    #[test]
    fn effect_params_reach_the_settings() {
        use padisah_fx_dsp::effect::Effect;
        let mut e = effect::SaturatorEffect::new(48_000.0);
        let i = effect::INFO.param_index("model").unwrap();
        e.set_param(i, 3.0);
        let d = effect::INFO.param_index("drive").unwrap();
        e.set_param(d, 99.0);
        let y = (0..2000).map(|k| e.process([(k as f32 * 0.05).sin(), 0.0])[0]).last().unwrap();
        assert!(y.is_finite());
        assert_eq!(e.latency(), Saturator::fixed_latency());
    }

    #[test]
    fn integrals_match_their_curves() {
        for model in Model::ALL {
            for c in [0.0, 0.5, 1.0] {
                let s = Shape::new(model, c);
                for i in -40..40 {
                    let x = i as f64 * 0.11 + 0.013;
                    let h = 1e-5;
                    let num = (s.integral(x + h) - s.integral(x - h)) / (2.0 * h);
                    assert!(
                        (num - s.eval(x)).abs() < 1e-4,
                        "{model:?} c={c} x={x}: d/dx F = {num}, f = {}",
                        s.eval(x)
                    );
                }
                assert!(s.eval(0.0).abs() < 1e-12);
            }
        }
    }

    fn run(t: &mut Saturator, x: impl Fn(usize) -> f32, n: usize) -> Vec<f32> {
        (0..n).map(|i| t.process([x(i), x(i)])[0]).collect()
    }

    #[test]
    fn dry_mix_is_the_input_delayed() {
        for os in [1, 2, 4, 8] {
            let mut t = Saturator::new(48_000.0);
            t.set(&Settings {
                mix: 0.0,
                oversampling: os,
                ..Settings::default()
            });
            t.reset();
            let lat = t.latency();
            let input = |i: usize| ((i * 7919 % 997) as f32 / 498.0 - 1.0) * 0.5;
            let y = run(&mut t, input, 2000);
            for i in lat..2000 {
                assert!((y[i] - input(i - lat)).abs() < 1e-6, "os {os} at {i}");
            }
        }
    }

    /// At 50% mix the dry and wet paths must line up: a low-level signal
    /// (where the shaper is nearly linear) comes out as the delayed input.
    #[test]
    fn wet_is_aligned_with_dry() {
        for os in [2, 4, 8] {
            let mut t = Saturator::new(48_000.0);
            t.set(&Settings {
                model: Model::Ember,
                drive_db: 0.0,
                character: 0.0,
                mix: 0.5,
                oversampling: os,
                auto_gain: true,
                ..Settings::default()
            });
            t.reset();
            let lat = t.latency();
            let hz = 1_000.0;
            let input = |i: usize| (std::f32::consts::TAU * hz * i as f32 / 48_000.0).sin() * 0.001;
            let y = run(&mut t, input, 24_000);
            let mut err = 0.0f32;
            for i in 12_000..24_000 {
                err = err.max((y[i] - input(i - lat)).abs());
            }
            assert!(err < 0.001 * 0.06, "os {os}: error {err}");
        }
    }

    #[test]
    fn auto_gain_keeps_the_level() {
        for model in Model::ALL {
            let mut t = Saturator::new(48_000.0);
            t.set(&Settings {
                model,
                drive_db: 18.0,
                ..Settings::default()
            });
            t.reset();
            let input = |i: usize| (std::f32::consts::TAU * 220.0 * i as f32 / 48_000.0).sin() * 0.25;
            let y = run(&mut t, input, 48_000);
            let rms = (y[24_000..].iter().map(|v| v * v).sum::<f32>() / 24_000.0).sqrt();
            let db = padisah_fx_dsp::gain_to_db(rms / (0.25 / 2f32.sqrt()));
            assert!(db.abs() < 4.0, "{model:?}: {db} dB");
        }
    }

    #[test]
    fn stays_finite_when_pushed() {
        for model in Model::ALL {
            let mut t = Saturator::new(44_100.0);
            t.set(&Settings {
                model,
                drive_db: 36.0,
                character: 1.0,
                focus_db: 12.0,
                oversampling: 8,
                ..Settings::default()
            });
            t.reset();
            let y = run(&mut t, |i| if i % 50 < 25 { 4.0 } else { -4.0 }, 20_000);
            assert!(y.iter().all(|v| v.is_finite() && v.abs() < 20.0), "{model:?}");
        }
    }

    /// A high tone driven hard: aliasing (energy at non-harmonic
    /// frequencies) must stay far below the signal.
    #[test]
    fn aliasing_is_low_at_4x() {
        let rate = 48_000.0;
        let hz = 4_987.0;
        let mut t = Saturator::new(rate);
        t.set(&Settings {
            model: Model::Blaze,
            drive_db: 24.0,
            character: 0.0,
            oversampling: 4,
            ..Settings::default()
        });
        t.reset();
        let n = 16_384;
        let y = run(
            &mut t,
            |i| (std::f32::consts::TAU * hz * i as f32 / rate).sin() * 0.5,
            n + 4096,
        );
        let y = &y[4096..];
        // probe a few frequencies that are neither harmonics nor near them
        let probe = |f: f64| {
            let (mut c, mut s) = (0.0f64, 0.0f64);
            for (i, v) in y.iter().enumerate() {
                let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
                let p = std::f64::consts::TAU * f * i as f64 / rate as f64;
                c += *v as f64 * w * p.cos();
                s += *v as f64 * w * p.sin();
            }
            4.0 * (c * c + s * s).sqrt() / n as f64
        };
        let fundamental = probe(hz as f64);
        // 48k - 3*4987 = 33039 -> folds; 7*4987 = 34909 folds to 13091
        let alias = probe(48_000.0 - 7.0 * hz as f64);
        let rel = 20.0 * (alias / fundamental).log10();
        assert!(rel < -70.0, "alias at {rel} dB");
    }
}
