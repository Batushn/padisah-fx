//! The CLAP/VST3 plugin around [`crate::dsp`].

use crate::dsp::{self, Era, Mode, Settings};
use nih_plug::prelude::*;
use nih_plug_egui::EguiState;
use std::sync::atomic::Ordering;
use std::sync::Arc;

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum ModeParam {
    Room,
    Hall,
    Plate,
    Cloud,
}

impl From<ModeParam> for Mode {
    fn from(m: ModeParam) -> Self {
        match m {
            ModeParam::Room => Mode::Room,
            ModeParam::Hall => Mode::Hall,
            ModeParam::Plate => Mode::Plate,
            ModeParam::Cloud => Mode::Cloud,
        }
    }
}

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum EraParam {
    Now,
    #[name = "1990s"]
    Nineties,
    #[name = "1980s"]
    Eighties,
    #[name = "1970s"]
    Seventies,
}

impl From<EraParam> for Era {
    fn from(e: EraParam) -> Self {
        Era::ALL[e.to_index()]
    }
}

fn percent(name: &str, default: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max })
        .with_unit("%")
        .with_value_to_string(formatters::v2s_f32_percentage(0))
        .with_string_to_value(formatters::s2v_f32_percentage())
}

fn hz(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(
        name,
        default,
        FloatRange::Skewed {
            min,
            max,
            factor: FloatRange::skew_factor(-2.0),
        },
    )
    .with_value_to_string(Arc::new(|v| {
        if v >= 1000.0 {
            format!("{:.1} kHz", v / 1000.0)
        } else {
            format!("{v:.0} Hz")
        }
    }))
    .with_string_to_value(formatters::s2v_f32_hz_then_khz())
}

/// Standalone development only: starting values from the environment
/// (`PFX_DEMO_MODE=0..3`, `PFX_DEMO_DECAY=s`) for screenshots.
#[allow(unused_variables)]
fn demo<T: std::str::FromStr>(key: &str, default: T) -> T {
    #[cfg(feature = "standalone")]
    if let Some(v) = std::env::var(key).ok().and_then(|v| v.parse().ok()) {
        return v;
    }
    default
}

#[derive(Params)]
pub struct ReverbParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<EguiState>,
    /// The preset last picked (shown in the editor).
    #[persist = "preset"]
    pub preset: Arc<std::sync::RwLock<String>>,

    #[id = "mode"]
    pub mode: EnumParam<ModeParam>,
    #[id = "decay"]
    pub decay: FloatParam,
    #[id = "size"]
    pub size: FloatParam,
    #[id = "predelay"]
    pub predelay: FloatParam,
    #[id = "damping"]
    pub damping: FloatParam,
    #[id = "mod"]
    pub modulation: FloatParam,
    #[id = "early"]
    pub early: FloatParam,
    #[id = "lowcut"]
    pub low_cut: FloatParam,
    #[id = "highcut"]
    pub high_cut: FloatParam,
    #[id = "width"]
    pub width: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "freeze"]
    pub freeze: BoolParam,
    #[id = "era"]
    pub era: EnumParam<EraParam>,
    #[id = "shimmer"]
    pub shimmer: FloatParam,
    #[id = "ducking"]
    pub ducking: FloatParam,
}

impl Default for ReverbParams {
    fn default() -> Self {
        let d = Settings::default();
        let mode = ModeParam::from_index(demo("PFX_DEMO_MODE", 1usize).min(3));
        Self {
            editor_state: EguiState::from_size(crate::editor::WIDTH, crate::editor::HEIGHT),
            preset: Arc::new(std::sync::RwLock::new(String::new())),
            mode: EnumParam::new("Mode", mode),
            decay: FloatParam::new(
                "Decay",
                demo("PFX_DEMO_DECAY", d.decay_s),
                FloatRange::Skewed {
                    min: 0.2,
                    max: 20.0,
                    factor: 0.35,
                },
            )
            .with_step_size(0.1)
            .with_unit(" s")
            .with_value_to_string(Arc::new(|v| format!("{v:.1}"))),
            size: percent("Size", d.size, 1.0),
            predelay: FloatParam::new("Pre-delay", d.predelay_ms, FloatRange::Skewed { min: 0.0, max: 250.0, factor: 0.5 })
                .with_step_size(0.5)
                .with_unit(" ms")
                .with_value_to_string(Arc::new(|v| format!("{v:.0}"))),
            damping: percent("Damping", d.damping, 1.0),
            modulation: percent("Modulation", d.modulation, 1.0),
            early: percent("Early", d.early, 1.0),
            low_cut: hz("Low cut", d.low_cut_hz, 20.0, 1_000.0),
            high_cut: hz("High cut", d.high_cut_hz, 1_000.0, 20_000.0),
            width: percent("Width", d.width, 1.5),
            mix: percent("Mix", d.mix, 1.0),
            freeze: BoolParam::new("Freeze", false),
            era: EnumParam::new("Era", EraParam::from_index(demo("PFX_DEMO_ERA", 0usize).min(3))),
            shimmer: percent("Shimmer", d.shimmer, 1.0),
            ducking: percent("Ducking", d.ducking, 1.0),
        }
    }
}

impl ReverbParams {
    pub fn settings(&self) -> Settings {
        Settings {
            mode: self.mode.value().into(),
            size: self.size.value(),
            decay_s: self.decay.value(),
            predelay_ms: self.predelay.value(),
            damping: self.damping.value(),
            modulation: self.modulation.value(),
            early: self.early.value(),
            low_cut_hz: self.low_cut.value(),
            high_cut_hz: self.high_cut.value(),
            width: self.width.value(),
            mix: self.mix.value(),
            freeze: self.freeze.value(),
            era: self.era.value().into(),
            shimmer: self.shimmer.value(),
            ducking: self.ducking.value(),
        }
    }
}

/// Levels shared with the editor.
#[derive(Default)]
pub struct Meters {
    pub input: AtomicF32,
    pub wet: AtomicF32,
    pub output: AtomicF32,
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
            wet: self.wet.swap(0.0, Ordering::Relaxed),
            output: self.output.swap(0.0, Ordering::Relaxed),
        }
    }
}

pub struct Reverb {
    params: Arc<ReverbParams>,
    meters: Arc<Meters>,
    dsp: Option<dsp::Reverb>,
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

impl Default for Reverb {
    fn default() -> Self {
        Self {
            params: Arc::new(ReverbParams::default()),
            meters: Arc::new(Meters::default()),
            dsp: None,
            #[cfg(feature = "standalone")]
            demo: std::env::var("PFX_DEMO_WAV").ok().and_then(|p| read_wav16(&p)).map(|f| (f, 0)),
        }
    }
}

impl Plugin for Reverb {
    const NAME: &'static str = "Padisah Reverb";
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
    ];

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        crate::editor::create(self.params.clone(), self.meters.clone())
    }

    fn initialize(&mut self, _layout: &AudioIOLayout, config: &BufferConfig, _context: &mut impl InitContext<Self>) -> bool {
        let mut d = dsp::Reverb::new(config.sample_rate);
        d.set(&self.params.settings());
        d.reset();
        self.dsp = Some(d);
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
        for mut frame in buffer.iter_samples() {
            let x = [*frame.get_mut(0).unwrap(), *frame.get_mut(1).unwrap()];
            let y = d.process(x);
            *frame.get_mut(0).unwrap() = y[0];
            *frame.get_mut(1).unwrap() = y[1];
        }
        let m = d.take_meters();
        Meters::raise(&self.meters.input, m.input);
        Meters::raise(&self.meters.wet, m.wet);
        Meters::raise(&self.meters.output, m.output);
        // a reverb keeps sounding after its input stops
        ProcessStatus::Tail(u32::MAX)
    }
}

impl ClapPlugin for Reverb {
    const CLAP_ID: &'static str = "com.padisah.fx.reverb";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("A lush, smooth reverb with four spaces");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Reverb, ClapFeature::Stereo];
}

impl Vst3Plugin for Reverb {
    const VST3_CLASS_ID: [u8; 16] = *b"PadisahFxReverb1";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Reverb];
}

nih_export_clap!(Reverb);
nih_export_vst3!(Reverb);

#[cfg(test)]
mod preset_tests {
    #[test]
    fn factory_presets_fit_the_parameters() {
        let params = super::ReverbParams::default();
        padisah_fx_ui::presets::check(&params, crate::presets::PRESETS).unwrap();
        let wrong = crate::dsp::effect::INFO.preset_problems();
        assert!(wrong.is_empty(), "{wrong:?}");
    }
}
