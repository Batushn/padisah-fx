//! The CLAP/VST3 plugin around [`crate::dsp`].

use crate::dsp::{self, BandSettings, Mode, Place, Settings, Shape, MAX_BANDS, RANGE_DB};
use crate::spectrum::Tap;
use nih_plug::prelude::*;
use nih_plug_egui::EguiState;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum ModeParam {
    Clean,
    Console,
    Vintage,
}

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum ShapeParam {
    Bell,
    #[name = "Low shelf"]
    LowShelf,
    #[name = "High shelf"]
    HighShelf,
    #[name = "Low cut"]
    LowCut,
    #[name = "High cut"]
    HighCut,
    Notch,
    #[name = "Band pass"]
    BandPass,
    Tilt,
}

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum SlopeParam {
    #[name = "12 dB"]
    S12,
    #[name = "24 dB"]
    S24,
    #[name = "36 dB"]
    S36,
    #[name = "48 dB"]
    S48,
}

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum PlaceParam {
    Stereo,
    #[name = "L"]
    Left,
    #[name = "R"]
    Right,
    Mid,
    Side,
}

fn db(name: String, default: f32, range: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: -range, max: range })
        .with_step_size(0.1)
        .with_unit(" dB")
        .with_value_to_string(formatters::v2s_f32_rounded(1))
}

fn ms(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-2.0) })
        .with_unit(" ms")
        .with_value_to_string(Arc::new(|v| if v < 10.0 { format!("{v:.1}") } else { format!("{v:.0}") }))
}

#[derive(Params)]
pub struct BandParams {
    #[id = "used"]
    pub used: BoolParam,
    #[id = "bypass"]
    pub bypass: BoolParam,
    #[id = "shape"]
    pub shape: EnumParam<ShapeParam>,
    #[id = "freq"]
    pub freq: FloatParam,
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "q"]
    pub q: FloatParam,
    #[id = "slope"]
    pub slope: EnumParam<SlopeParam>,
    #[id = "place"]
    pub place: EnumParam<PlaceParam>,
    #[id = "range"]
    pub range: FloatParam,
    #[id = "thresh"]
    pub threshold: FloatParam,
}

impl BandParams {
    /// Band `n` (from 1), starting as `d`.
    fn new(n: usize, d: BandSettings) -> Self {
        let name = |what: &str| format!("Band {n} {what}");
        Self {
            used: BoolParam::new(name("on"), d.used),
            bypass: BoolParam::new(name("bypass"), d.bypass),
            shape: EnumParam::new(name("shape"), ShapeParam::from_index(d.shape as usize)),
            freq: FloatParam::new(name("freq"), d.hz, FloatRange::Skewed { min: 10.0, max: 22000.0, factor: FloatRange::skew_factor(-2.6) })
                .with_value_to_string(formatters::v2s_f32_hz_then_khz(2))
                .with_string_to_value(formatters::s2v_f32_hz_then_khz()),
            gain: db(name("gain"), d.db, RANGE_DB),
            q: FloatParam::new(name("Q"), d.q, FloatRange::Skewed { min: 0.1, max: 18.0, factor: FloatRange::skew_factor(-2.0) }).with_value_to_string(formatters::v2s_f32_rounded(2)),
            slope: EnumParam::new(name("slope"), SlopeParam::from_index((d.slope.clamp(1, 4) - 1) as usize)),
            place: EnumParam::new(name("placement"), PlaceParam::from_index(d.place as usize)),
            range: db(name("dynamic range"), d.range_db, RANGE_DB),
            threshold: FloatParam::new(name("threshold"), d.threshold_db, FloatRange::Linear { min: -60.0, max: 0.0 })
                .with_step_size(0.1)
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
        }
    }

    pub fn settings(&self) -> BandSettings {
        BandSettings {
            used: self.used.value(),
            bypass: self.bypass.value(),
            shape: Shape::ALL[self.shape.value().to_index()],
            hz: self.freq.value(),
            db: self.gain.value(),
            q: self.q.value(),
            slope: self.slope.value().to_index() as u8 + 1,
            place: Place::ALL[self.place.value().to_index()],
            range_db: self.range.value(),
            threshold_db: self.threshold.value(),
        }
    }
}

/// Standalone development only: `PFX_DEMO_MODE=0..2` and
/// `PFX_DEMO_PRESET=1` (a full set of bands) for screenshots.
#[allow(unused_variables)]
fn demo<T: std::str::FromStr>(key: &str, default: T) -> T {
    #[cfg(feature = "standalone")]
    if let Some(v) = std::env::var(key).ok().and_then(|v| v.parse().ok()) {
        return v;
    }
    default
}

/// No band selected / soloed.
pub const NONE: u8 = u8::MAX;

#[derive(Params)]
pub struct EqParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<EguiState>,
    /// The preset last picked (shown in the editor).
    #[persist = "preset"]
    pub preset: Arc<std::sync::RwLock<String>>,
    /// The band the numerals and the panel show.
    #[persist = "band"]
    pub band: Arc<AtomicU8>,
    /// 0 off, 1 output, 2 input and output.
    #[persist = "analyser"]
    pub analyser: Arc<AtomicU8>,
    /// The band being listened to alone (not saved).
    pub solo: Arc<AtomicU8>,

    #[id = "mode"]
    pub mode: EnumParam<ModeParam>,
    #[id = "output"]
    pub output: FloatParam,
    #[id = "scale"]
    pub scale: FloatParam,
    #[id = "autogain"]
    pub auto_gain: BoolParam,
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
    #[nested(array, group = "Band")]
    pub bands: [BandParams; MAX_BANDS],
}

impl Default for EqParams {
    fn default() -> Self {
        let d = Settings::default();
        let starts = if demo("PFX_DEMO_PRESET", 0u8) == 1 { demo_bands() } else { [BandSettings::default(); MAX_BANDS] };
        Self {
            editor_state: EguiState::from_size(crate::editor::WIDTH, crate::editor::HEIGHT),
            preset: Arc::new(std::sync::RwLock::new(String::new())),
            band: Arc::new(AtomicU8::new(if starts[0].used { demo("PFX_DEMO_BAND", 3u8) } else { NONE })),
            analyser: Arc::new(AtomicU8::new(2)),
            solo: Arc::new(AtomicU8::new(NONE)),
            mode: EnumParam::new("Mode", ModeParam::from_index(demo("PFX_DEMO_MODE", 0usize).min(2))),
            output: db("Output".into(), d.output_db, 18.0),
            scale: FloatParam::new("Scale", 1.0, FloatRange::Linear { min: -1.0, max: 2.0 })
                .with_unit("%")
                .with_value_to_string(formatters::v2s_f32_percentage(0))
                .with_string_to_value(formatters::s2v_f32_percentage()),
            auto_gain: BoolParam::new("Auto gain", d.auto_gain),
            attack: ms("Attack", d.attack_ms, 0.5, 200.0),
            release: ms("Release", d.release_ms, 10.0, 2000.0),
            bands: std::array::from_fn(|i| BandParams::new(i + 1, starts[i])),
        }
    }
}

/// The standalone's demo: a full mix move, one band dynamic, one on the
/// sides only.
fn demo_bands() -> [BandSettings; MAX_BANDS] {
    let b = |shape, hz, db, q| BandSettings { used: true, shape, hz, db, q, threshold_db: -30.0, ..BandSettings::default() };
    let mut out = [BandSettings::default(); MAX_BANDS];
    out[0] = b(Shape::LowCut, 30.0, 0.0, 0.707);
    out[1] = b(Shape::LowShelf, 110.0, 4.5, 0.707);
    out[2] = b(Shape::Bell, 320.0, -4.0, 1.6);
    out[3] = BandSettings { range_db: -6.0, ..b(Shape::Bell, 2800.0, 3.0, 1.0) };
    out[4] = b(Shape::HighShelf, 9000.0, 3.5, 0.707);
    out[5] = BandSettings { place: Place::Side, ..b(Shape::Notch, 6200.0, 0.0, 6.0) };
    out
}

impl EqParams {
    pub fn settings(&self) -> Settings {
        let solo = self.solo.load(Ordering::Relaxed);
        Settings {
            mode: Mode::ALL[self.mode.value().to_index()],
            bands: std::array::from_fn(|i| self.bands[i].settings()),
            scale: self.scale.value(),
            output_db: self.output.value(),
            auto_gain: self.auto_gain.value(),
            attack_ms: self.attack.value(),
            release_ms: self.release.value(),
            solo: (solo != NONE).then_some(solo as usize),
        }
    }

    /// The selected band, if it exists.
    pub fn selected(&self) -> Option<usize> {
        let b = self.band.load(Ordering::Relaxed) as usize;
        (b < MAX_BANDS && self.bands[b].used.value()).then_some(b)
    }
}

/// Levels shared with the editor.
#[derive(Default)]
pub struct Meters {
    pub input: AtomicF32,
    pub output: AtomicF32,
    /// Each band's dynamic gain right now, dB.
    pub offsets: [AtomicF32; MAX_BANDS],
}

impl Meters {
    fn raise(a: &AtomicF32, v: f32) {
        if v > a.load(Ordering::Relaxed) {
            a.store(v, Ordering::Relaxed);
        }
    }

    pub fn take(&self) -> dsp::Meters {
        dsp::Meters { input: self.input.swap(0.0, Ordering::Relaxed), output: self.output.swap(0.0, Ordering::Relaxed) }
    }

    pub fn offsets(&self) -> [f32; MAX_BANDS] {
        std::array::from_fn(|i| self.offsets[i].load(Ordering::Relaxed))
    }
}

/// The analyser's taps: before and after the EQ.
#[derive(Default)]
pub struct Taps {
    pub pre: Tap,
    pub post: Tap,
}

pub struct Eq {
    params: Arc<EqParams>,
    meters: Arc<Meters>,
    taps: Arc<Taps>,
    dsp: Option<dsp::Eq>,
    #[cfg(feature = "standalone")]
    demo: Option<(Vec<[f32; 2]>, usize)>,
}

/// A 16-bit PCM WAV as stereo frames (the standalone's demo input).
#[cfg(feature = "standalone")]
fn read_wav16(path: &str) -> Option<Vec<[f32; 2]>> {
    let b = std::fs::read(path).ok()?;
    let ch = u16::from_le_bytes([b[22], b[23]]) as usize;
    let mut i = 12;
    while i + 8 <= b.len() {
        let len = u32::from_le_bytes([b[i + 4], b[i + 5], b[i + 6], b[i + 7]]) as usize;
        if &b[i..i + 4] == b"data" {
            let data = &b[i + 8..(i + 8 + len).min(b.len())];
            let s: Vec<f32> = data.as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c) as f32 / 32768.0).collect();
            return Some(s.chunks_exact(ch.max(1)).map(|f| [f[0], *f.get(1).unwrap_or(&f[0])]).collect());
        }
        i += 8 + len + (len & 1);
    }
    None
}

impl Default for Eq {
    fn default() -> Self {
        Self {
            params: Arc::new(EqParams::default()),
            meters: Arc::new(Meters::default()),
            taps: Arc::new(Taps::default()),
            dsp: None,
            #[cfg(feature = "standalone")]
            demo: std::env::var("PFX_DEMO_WAV").ok().and_then(|p| read_wav16(&p)).map(|f| (f, 0)),
        }
    }
}

impl Plugin for Eq {
    const NAME: &'static str = "Padisah EQ";
    const VENDOR: &'static str = "Padisah FX";
    const URL: &'static str = env!("CARGO_PKG_HOMEPAGE");
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: NonZeroU32::new(2),
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        crate::editor::create(self.params.clone(), self.meters.clone(), self.taps.clone())
    }

    fn initialize(&mut self, _layout: &AudioIOLayout, config: &BufferConfig, _context: &mut impl InitContext<Self>) -> bool {
        let mut d = dsp::Eq::new(config.sample_rate);
        d.set(&self.params.settings());
        d.reset();
        self.dsp = Some(d);
        for t in [&self.taps.pre, &self.taps.post] {
            t.rate.store(config.sample_rate, Ordering::Relaxed);
        }
        true
    }

    fn reset(&mut self) {
        if let Some(d) = &mut self.dsp {
            d.reset();
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let Some(d) = &mut self.dsp else {
            return ProcessStatus::Normal;
        };
        d.set(&self.params.settings());
        #[cfg(feature = "standalone")]
        if let Some((frames, pos)) = &mut self.demo {
            for mut frame in buffer.iter_samples() {
                let f = frames[*pos];
                *pos = (*pos + 1) % frames.len();
                for (c, s) in frame.iter_mut().enumerate() {
                    *s = f[c.min(1)];
                }
            }
        }
        let analyser = self.params.analyser.load(Ordering::Relaxed);
        if analyser >= 2 {
            let s = buffer.as_slice_immutable();
            self.taps.pre.write(s[0].iter().zip(s[1].iter()).map(|(l, r)| (l + r) * 0.5));
        }
        for mut frame in buffer.iter_samples() {
            let x = [*frame.get_mut(0).unwrap(), *frame.get_mut(1).unwrap()];
            let y = d.process(x);
            *frame.get_mut(0).unwrap() = y[0];
            *frame.get_mut(1).unwrap() = y[1];
        }
        if analyser >= 1 {
            let s = buffer.as_slice_immutable();
            self.taps.post.write(s[0].iter().zip(s[1].iter()).map(|(l, r)| (l + r) * 0.5));
        }
        let m = d.take_meters();
        Meters::raise(&self.meters.input, m.input);
        Meters::raise(&self.meters.output, m.output);
        for (a, v) in self.meters.offsets.iter().zip(d.offsets()) {
            a.store(v, Ordering::Relaxed);
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for Eq {
    const CLAP_ID: &'static str = "com.padisah.fx.eq";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("An eight-band dynamic EQ with clean, console and vintage curves");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Equalizer, ClapFeature::Stereo];
}

impl Vst3Plugin for Eq {
    const VST3_CLASS_ID: [u8; 16] = *b"PadisahFxEqual01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Eq];
}

nih_export_clap!(Eq);
nih_export_vst3!(Eq);

#[cfg(test)]
mod preset_tests {
    #[test]
    fn factory_presets_fit_the_parameters() {
        let params = super::EqParams::default();
        padisah_fx_ui::presets::check(&params, crate::presets::PRESETS).unwrap();
        let wrong = crate::dsp::effect::INFO.preset_problems();
        assert!(wrong.is_empty(), "{wrong:?}");
    }
}
