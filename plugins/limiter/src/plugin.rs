//! The CLAP/VST3 plugin around [`crate::dsp`].

use crate::dsp::{self, Loudness, Mode, Settings};
use nih_plug::prelude::*;
use nih_plug_egui::EguiState;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum ModeParam {
    Clean,
    Punch,
    Loud,
}

impl From<ModeParam> for Mode {
    fn from(m: ModeParam) -> Self {
        Mode::ALL[m.to_index()]
    }
}

fn db(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_step_size(0.1)
        .with_unit(" dB")
        .with_value_to_string(formatters::v2s_f32_rounded(1))
}

fn ms(name: &str, default: f32, min: f32, max: f32, skew: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(skew) })
        .with_unit(" ms")
        .with_value_to_string(Arc::new(|v| if v < 10.0 { format!("{v:.1}") } else { format!("{v:.0}") }))
}

/// Standalone development only: starting values from the environment
/// (`PFX_DEMO_MODE=0..2`, `PFX_DEMO_GAIN=dB`) for screenshots.
#[allow(unused_variables)]
fn demo<T: std::str::FromStr>(key: &str, default: T) -> T {
    #[cfg(feature = "standalone")]
    if let Some(v) = std::env::var(key).ok().and_then(|v| v.parse().ok()) {
        return v;
    }
    default
}

#[derive(Params)]
pub struct LimiterParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<EguiState>,
    /// The preset last picked (shown in the editor).
    #[persist = "preset"]
    pub preset: Arc<std::sync::RwLock<String>>,

    #[id = "mode"]
    pub mode: EnumParam<ModeParam>,
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "ceiling"]
    pub ceiling: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
    #[id = "lookahead"]
    pub lookahead: FloatParam,
    #[id = "truepeak"]
    pub true_peak: BoolParam,
    #[id = "link"]
    pub link: FloatParam,
    #[id = "unity"]
    pub unity: BoolParam,
}

impl Default for LimiterParams {
    fn default() -> Self {
        let d = Settings::default();
        Self {
            editor_state: EguiState::from_size(crate::editor::WIDTH, crate::editor::HEIGHT),
            preset: Arc::new(std::sync::RwLock::new(String::new())),
            mode: EnumParam::new("Mode", ModeParam::from_index(demo("PFX_DEMO_MODE", 0usize).min(2))),
            gain: db("Gain", demo("PFX_DEMO_GAIN", d.gain_db), 0.0, 24.0),
            ceiling: db("Ceiling", d.ceiling_db, -12.0, 0.0),
            release: ms("Release", d.release_ms, 1.0, 1000.0, -2.0),
            lookahead: ms("Look-ahead", d.lookahead_ms, 0.1, dsp::MAX_LOOKAHEAD_MS, -1.0),
            true_peak: BoolParam::new("True peak", d.true_peak),
            link: FloatParam::new("Link", d.link, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_unit("%")
                .with_value_to_string(formatters::v2s_f32_percentage(0))
                .with_string_to_value(formatters::s2v_f32_percentage()),
            unity: BoolParam::new("Unity gain", d.unity),
        }
    }
}

impl LimiterParams {
    pub fn settings(&self) -> Settings {
        Settings {
            mode: self.mode.value().into(),
            gain_db: self.gain.value(),
            ceiling_db: self.ceiling.value(),
            release_ms: self.release.value(),
            lookahead_ms: self.lookahead.value(),
            true_peak: self.true_peak.value(),
            link: self.link.value(),
            unity: self.unity.value(),
        }
    }
}

/// Levels shared with the editor.
#[derive(Default)]
pub struct Meters {
    pub input: AtomicF32,
    pub output: AtomicF32,
    pub reduction: AtomicF32,
    pub momentary: AtomicF32,
    pub short_term: AtomicF32,
    pub integrated: AtomicF32,
    pub true_peak: AtomicF32,
    /// The editor asks for the loudness to start over.
    pub reset: AtomicBool,
}

impl Meters {
    fn raise(a: &AtomicF32, v: f32) {
        if v > a.load(Ordering::Relaxed) {
            a.store(v, Ordering::Relaxed);
        }
    }

    pub fn take(&self) -> dsp::Meters {
        dsp::Meters {
            input: self.input.swap(0.0, Ordering::Relaxed),
            output: self.output.swap(0.0, Ordering::Relaxed),
            reduction: self.reduction.swap(0.0, Ordering::Relaxed),
        }
    }
}

pub struct Limiter {
    params: Arc<LimiterParams>,
    meters: Arc<Meters>,
    dsp: Option<dsp::Limiter>,
    loudness: Option<Loudness>,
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

impl Default for Limiter {
    fn default() -> Self {
        Self {
            params: Arc::new(LimiterParams::default()),
            meters: Arc::new(Meters::default()),
            dsp: None,
            loudness: None,
            #[cfg(feature = "standalone")]
            demo: std::env::var("PFX_DEMO_WAV").ok().and_then(|p| read_wav16(&p)).map(|f| (f, 0)),
        }
    }
}

impl Plugin for Limiter {
    const NAME: &'static str = "Padisah Limiter";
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
        crate::editor::create(self.params.clone(), self.meters.clone())
    }

    fn initialize(&mut self, _layout: &AudioIOLayout, config: &BufferConfig, context: &mut impl InitContext<Self>) -> bool {
        let mut d = dsp::Limiter::new(config.sample_rate);
        d.set(&self.params.settings());
        d.reset();
        context.set_latency_samples(d.latency() as u32);
        self.dsp = Some(d);
        self.loudness = Some(Loudness::new(config.sample_rate));
        true
    }

    fn reset(&mut self) {
        if let Some(d) = &mut self.dsp {
            d.reset();
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let (Some(d), Some(l)) = (&mut self.dsp, &mut self.loudness) else {
            return ProcessStatus::Normal;
        };
        d.set(&self.params.settings());
        if self.meters.reset.swap(false, Ordering::Relaxed) {
            l.reset();
        }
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
        for mut frame in buffer.iter_samples() {
            let x = [*frame.get_mut(0).unwrap(), *frame.get_mut(1).unwrap()];
            let y = d.process(x);
            l.process(y);
            *frame.get_mut(0).unwrap() = y[0];
            *frame.get_mut(1).unwrap() = y[1];
        }
        let m = d.take_meters();
        let s = &self.meters;
        Meters::raise(&s.input, m.input);
        Meters::raise(&s.output, m.output);
        Meters::raise(&s.reduction, m.reduction);
        s.momentary.store(l.momentary(), Ordering::Relaxed);
        s.short_term.store(l.short_term(), Ordering::Relaxed);
        s.integrated.store(l.integrated(), Ordering::Relaxed);
        s.true_peak.store(l.true_peak, Ordering::Relaxed);
        ProcessStatus::Normal
    }
}

impl ClapPlugin for Limiter {
    const CLAP_ID: &'static str = "com.padisah.fx.limiter";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Clean, punch and loud brickwall limiting with true peak and a loudness meter");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Limiter, ClapFeature::Mastering, ClapFeature::Stereo];
}

impl Vst3Plugin for Limiter {
    const VST3_CLASS_ID: [u8; 16] = *b"PadisahFxLimit01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics, Vst3SubCategory::Mastering];
}

nih_export_clap!(Limiter);
nih_export_vst3!(Limiter);

#[cfg(test)]
mod preset_tests {
    #[test]
    fn factory_presets_fit_the_parameters() {
        let params = super::LimiterParams::default();
        padisah_fx_ui::presets::check(&params, crate::presets::PRESETS).unwrap();
        let wrong = crate::dsp::effect::INFO.preset_problems();
        assert!(wrong.is_empty(), "{wrong:?}");
    }
}
