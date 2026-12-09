//! The CLAP/VST3 plugin around [`crate::dsp`].

use crate::dsp::{self, Model, Settings};
use nih_plug::prelude::*;
use nih_plug_egui::EguiState;
use std::sync::atomic::Ordering;
use std::sync::Arc;

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum ModelParam {
    Ember,
    Tube,
    Tape,
    Blaze,
}

impl From<ModelParam> for Model {
    fn from(m: ModelParam) -> Self {
        match m {
            ModelParam::Ember => Model::Ember,
            ModelParam::Tube => Model::Tube,
            ModelParam::Tape => Model::Tape,
            ModelParam::Blaze => Model::Blaze,
        }
    }
}

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum Oversampling {
    #[name = "1x"]
    X1,
    #[name = "2x"]
    X2,
    #[name = "4x"]
    X4,
    #[name = "8x"]
    X8,
}

impl Oversampling {
    pub fn factor(self) -> usize {
        match self {
            Oversampling::X1 => 1,
            Oversampling::X2 => 2,
            Oversampling::X4 => 4,
            Oversampling::X8 => 8,
        }
    }
}

fn db(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_step_size(0.1)
        .with_unit(" dB")
        .with_value_to_string(Arc::new(|v| {
            if v.abs() < 0.05 {
                "0.0".into()
            } else {
                format!("{v:+.1}")
            }
        }))
}

fn percent(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 1.0 })
        .with_unit("%")
        .with_value_to_string(formatters::v2s_f32_percentage(0))
        .with_string_to_value(formatters::s2v_f32_percentage())
}

/// The starting model; the standalone takes `PFX_DEMO_MODEL=0..3` for
/// development screenshots.
fn demo_model() -> ModelParam {
    #[cfg(feature = "standalone")]
    if let Ok(i) = std::env::var("PFX_DEMO_MODEL") {
        if let Ok(i) = i.parse::<usize>() {
            return ModelParam::from_index(i.min(3));
        }
    }
    ModelParam::Tube
}

/// The starting drive; the standalone takes `PFX_DEMO_DRIVE=dB`.
fn demo_drive(default: f32) -> f32 {
    #[cfg(feature = "standalone")]
    if let Some(v) = std::env::var("PFX_DEMO_DRIVE").ok().and_then(|v| v.parse::<f32>().ok()) {
        return v.clamp(0.0, 36.0);
    }
    default
}

#[derive(Params)]
pub struct SaturatorParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<EguiState>,
    /// The preset last picked (shown in the editor).
    #[persist = "preset"]
    pub preset: Arc<std::sync::RwLock<String>>,

    #[id = "model"]
    pub model: EnumParam<ModelParam>,
    #[id = "drive"]
    pub drive: FloatParam,
    #[id = "character"]
    pub character: FloatParam,
    #[id = "focus"]
    pub focus: FloatParam,
    #[id = "tone"]
    pub tone: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
    #[id = "auto"]
    pub auto_gain: BoolParam,
    #[id = "os"]
    pub oversampling: EnumParam<Oversampling>,
}

impl Default for SaturatorParams {
    fn default() -> Self {
        let d = Settings::default();
        Self {
            editor_state: EguiState::from_size(crate::editor::WIDTH, crate::editor::HEIGHT),
            preset: Arc::new(std::sync::RwLock::new(String::new())),
            model: EnumParam::new("Model", demo_model()),
            drive: FloatParam::new(
                "Drive",
                demo_drive(d.drive_db),
                FloatRange::Skewed {
                    min: 0.0,
                    max: 36.0,
                    factor: 0.8,
                },
            )
            .with_step_size(0.1)
            .with_unit(" dB")
            .with_value_to_string(Arc::new(|v| format!("{v:.1}"))),
            character: percent("Character", d.character),
            focus: db("Focus", 0.0, -12.0, 12.0),
            tone: db("Tone", 0.0, -6.0, 6.0),
            mix: percent("Mix", 1.0),
            output: db("Output", 0.0, -24.0, 12.0),
            auto_gain: BoolParam::new("Auto Gain", true),
            oversampling: EnumParam::new("Oversampling", Oversampling::X4)
                .non_automatable(),
        }
    }
}

impl SaturatorParams {
    pub fn settings(&self) -> Settings {
        Settings {
            model: self.model.value().into(),
            drive_db: self.drive.value(),
            character: self.character.value(),
            focus_db: self.focus.value(),
            tone_db: self.tone.value(),
            mix: self.mix.value(),
            output_db: self.output.value(),
            auto_gain: self.auto_gain.value(),
            oversampling: self.oversampling.value().factor(),
        }
    }
}

/// Levels shared with the editor.
#[derive(Default)]
pub struct Meters {
    pub input: AtomicF32,
    pub output: AtomicF32,
    pub heat: AtomicF32,
    pub drive_level: AtomicF32,
}

impl Meters {
    fn raise(a: &AtomicF32, v: f32) {
        if v > a.load(Ordering::Relaxed) {
            a.store(v, Ordering::Relaxed);
        }
    }

    /// Read and clear (the editor calls this once per frame).
    pub fn take(&self) -> dsp::Meters {
        dsp::Meters {
            input: self.input.swap(0.0, Ordering::Relaxed),
            output: self.output.swap(0.0, Ordering::Relaxed),
            heat: self.heat.swap(0.0, Ordering::Relaxed),
            drive_level: self.drive_level.swap(0.0, Ordering::Relaxed),
        }
    }
}

pub struct Saturator {
    params: Arc<SaturatorParams>,
    meters: Arc<Meters>,
    dsp: Option<dsp::Saturator>,
    /// Standalone development only: a WAV file looped as the input
    /// (`PFX_DEMO_WAV=path`), to see the editor react without routing audio.
    #[cfg(feature = "standalone")]
    demo: Option<(Vec<[f32; 2]>, usize)>,
}

/// A 16-bit PCM WAV as stereo frames (just enough for the demo input).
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

impl Default for Saturator {
    fn default() -> Self {
        Self {
            params: Arc::new(SaturatorParams::default()),
            meters: Arc::new(Meters::default()),
            dsp: None,
            #[cfg(feature = "standalone")]
            demo: std::env::var("PFX_DEMO_WAV").ok().and_then(|p| read_wav16(&p)).map(|f| (f, 0)),
        }
    }
}

impl Plugin for Saturator {
    const NAME: &'static str = "Padisah Saturator";
    const VENDOR: &'static str = "Padisah FX";
    const URL: &'static str = env!("CARGO_PKG_HOMEPAGE");
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
    ];

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        crate::editor::create(self.params.clone(), self.meters.clone())
    }

    fn initialize(
        &mut self,
        _layout: &AudioIOLayout,
        config: &BufferConfig,
        context: &mut impl InitContext<Self>,
    ) -> bool {
        let mut d = dsp::Saturator::new(config.sample_rate);
        d.set(&self.params.settings());
        d.reset();
        context.set_latency_samples(d.latency() as u32);
        self.dsp = Some(d);
        true
    }

    fn reset(&mut self) {
        if let Some(d) = &mut self.dsp {
            d.reset();
        }
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let Some(d) = &mut self.dsp else {
            return ProcessStatus::Normal;
        };
        d.set(&self.params.settings());

        let stereo = buffer.channels() >= 2;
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
            if stereo {
                let x = [
                    *frame.get_mut(0).unwrap(),
                    *frame.get_mut(1).unwrap(),
                ];
                let y = d.process(x);
                *frame.get_mut(0).unwrap() = y[0];
                *frame.get_mut(1).unwrap() = y[1];
            } else if let Some(s) = frame.get_mut(0) {
                *s = d.process_mono(*s);
            }
        }

        let m = d.take_meters();
        Meters::raise(&self.meters.input, m.input);
        Meters::raise(&self.meters.output, m.output);
        Meters::raise(&self.meters.heat, m.heat);
        Meters::raise(&self.meters.drive_level, m.drive_level);
        ProcessStatus::Normal
    }
}

impl ClapPlugin for Saturator {
    const CLAP_ID: &'static str = "com.padisah.fx.saturator";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("A saturator with four characters");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Distortion,
        ClapFeature::Stereo,
        ClapFeature::Mono,
    ];
}

impl Vst3Plugin for Saturator {
    const VST3_CLASS_ID: [u8; 16] = *b"PadisahFxSatur01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Distortion];
}

nih_export_clap!(Saturator);
nih_export_vst3!(Saturator);

#[cfg(test)]
mod preset_tests {
    #[test]
    fn factory_presets_fit_the_parameters() {
        let params = super::SaturatorParams::default();
        padisah_fx_ui::presets::check(&params, crate::presets::PRESETS).unwrap();
        let wrong = crate::dsp::effect::INFO.preset_problems();
        assert!(wrong.is_empty(), "{wrong:?}");
    }
}
