//! The CLAP/VST3 plugin around [`crate::dsp`].

use crate::dsp::{self, Mode, Settings};
use nih_plug::prelude::*;
use nih_plug_egui::EguiState;
use std::sync::atomic::Ordering;
use std::sync::Arc;

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum ModeParam {
    Clean,
    Opto,
    #[name = "FET"]
    Fet,
    Glue,
}

impl From<ModeParam> for Mode {
    fn from(m: ModeParam) -> Self {
        Mode::ALL[m.to_index()]
    }
}

fn percent(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 1.0 })
        .with_unit("%")
        .with_value_to_string(formatters::v2s_f32_percentage(0))
        .with_string_to_value(formatters::s2v_f32_percentage())
}

fn db(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_step_size(0.1)
        .with_unit(" dB")
        .with_value_to_string(formatters::v2s_f32_rounded(1))
}

fn ms(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(
        name,
        default,
        FloatRange::Skewed {
            min,
            max,
            factor: FloatRange::skew_factor(-2.0),
        },
    )
    .with_unit(" ms")
    .with_value_to_string(Arc::new(|v| {
        if v < 10.0 {
            format!("{v:.2}")
        } else {
            format!("{v:.0}")
        }
    }))
}

/// Standalone development only: starting values from the environment
/// (`PFX_DEMO_MODE=0..3`, `PFX_DEMO_THRESHOLD=dB`, `PFX_DEMO_SMASH=0|1`,
/// `PFX_DEMO_COLOUR=0..1`) for screenshots.
#[allow(unused_variables)]
fn demo<T: std::str::FromStr>(key: &str, default: T) -> T {
    #[cfg(feature = "standalone")]
    if let Some(v) = std::env::var(key).ok().and_then(|v| v.parse().ok()) {
        return v;
    }
    default
}

#[derive(Params)]
pub struct CompressorParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<EguiState>,
    /// The preset last picked (shown in the editor).
    #[persist = "preset"]
    pub preset: Arc<std::sync::RwLock<String>>,

    #[id = "mode"]
    pub mode: EnumParam<ModeParam>,
    #[id = "threshold"]
    pub threshold: FloatParam,
    #[id = "ratio"]
    pub ratio: FloatParam,
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
    #[id = "knee"]
    pub knee: FloatParam,
    #[id = "makeup"]
    pub makeup: FloatParam,
    #[id = "automakeup"]
    pub auto_makeup: BoolParam,
    #[id = "autorelease"]
    pub auto_release: BoolParam,
    #[id = "smash"]
    pub smash: BoolParam,
    #[id = "schpf"]
    pub sc_hpf: FloatParam,
    #[id = "link"]
    pub link: FloatParam,
    #[id = "colour"]
    pub colour: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for CompressorParams {
    fn default() -> Self {
        let d = Settings::default();
        Self {
            editor_state: EguiState::from_size(crate::editor::WIDTH, crate::editor::HEIGHT),
            preset: Arc::new(std::sync::RwLock::new(String::new())),
            mode: EnumParam::new(
                "Mode",
                ModeParam::from_index(demo("PFX_DEMO_MODE", 0usize).min(3)),
            ),
            threshold: db(
                "Threshold",
                demo("PFX_DEMO_THRESHOLD", d.threshold_db),
                -60.0,
                0.0,
            ),
            ratio: FloatParam::new(
                "Ratio",
                d.ratio,
                FloatRange::Skewed {
                    min: 1.0,
                    max: 20.0,
                    factor: FloatRange::skew_factor(-1.5),
                },
            )
            .with_step_size(0.1)
            .with_unit(":1")
            .with_value_to_string(formatters::v2s_f32_rounded(1)),
            attack: ms("Attack", d.attack_ms, 0.05, 100.0),
            release: ms("Release", d.release_ms, 10.0, 2000.0),
            knee: db("Knee", d.knee_db, 0.0, 24.0),
            makeup: db("Makeup", d.makeup_db, -12.0, 24.0),
            auto_makeup: BoolParam::new("Auto gain", d.auto_makeup),
            auto_release: BoolParam::new("Auto release", d.auto_release),
            smash: BoolParam::new("Smash", demo("PFX_DEMO_SMASH", 0u8) == 1),
            sc_hpf: FloatParam::new(
                "SC HPF",
                d.sc_hpf_hz,
                FloatRange::Skewed {
                    min: 20.0,
                    max: 500.0,
                    factor: FloatRange::skew_factor(-1.5),
                },
            )
            // the unit lives in the text so "Off" stays "Off"
            .with_value_to_string(Arc::new(|v| {
                if v < 20.5 {
                    "Off".into()
                } else {
                    format!("{v:.0} Hz")
                }
            }))
            .with_string_to_value(Arc::new(|s| {
                let s = s.trim();
                if s.eq_ignore_ascii_case("off") {
                    Some(20.0)
                } else {
                    s.trim_end_matches("Hz").trim().parse().ok()
                }
            })),
            link: percent("Link", d.link),
            colour: percent("Colour", demo("PFX_DEMO_COLOUR", d.colour)),
            mix: percent("Mix", d.mix),
            output: db("Output", d.output_db, -18.0, 18.0),
        }
    }
}

impl CompressorParams {
    pub fn settings(&self) -> Settings {
        Settings {
            mode: self.mode.value().into(),
            threshold_db: self.threshold.value(),
            ratio: self.ratio.value(),
            attack_ms: self.attack.value(),
            release_ms: self.release.value(),
            knee_db: self.knee.value(),
            makeup_db: self.makeup.value(),
            auto_makeup: self.auto_makeup.value(),
            auto_release: self.auto_release.value(),
            smash: self.smash.value(),
            sc_hpf_hz: self.sc_hpf.value(),
            link: self.link.value(),
            colour: self.colour.value(),
            mix: self.mix.value(),
            output_db: self.output.value(),
        }
    }
}

/// Levels shared with the editor.
#[derive(Default)]
pub struct Meters {
    pub input: AtomicF32,
    pub output: AtomicF32,
    pub reduction: AtomicF32,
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

pub struct Compressor {
    params: Arc<CompressorParams>,
    meters: Arc<Meters>,
    dsp: Option<dsp::Compressor>,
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
            let s: Vec<f32> = data.as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c) as f32 / 32768.0)
                .collect();
            return Some(
                s.chunks_exact(ch.max(1))
                    .map(|f| [f[0], *f.get(1).unwrap_or(&f[0])])
                    .collect(),
            );
        }
        i += 8 + len + (len & 1);
    }
    None
}

impl Default for Compressor {
    fn default() -> Self {
        Self {
            params: Arc::new(CompressorParams::default()),
            meters: Arc::new(Meters::default()),
            dsp: None,
            #[cfg(feature = "standalone")]
            demo: std::env::var("PFX_DEMO_WAV")
                .ok()
                .and_then(|p| read_wav16(&p))
                .map(|f| (f, 0)),
        }
    }
}

impl Plugin for Compressor {
    const NAME: &'static str = "Padisah Compressor";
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

    fn initialize(
        &mut self,
        _layout: &AudioIOLayout,
        config: &BufferConfig,
        _context: &mut impl InitContext<Self>,
    ) -> bool {
        let mut d = dsp::Compressor::new(config.sample_rate);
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
        Meters::raise(&self.meters.output, m.output);
        Meters::raise(&self.meters.reduction, m.reduction);
        ProcessStatus::Normal
    }
}

impl ClapPlugin for Compressor {
    const CLAP_ID: &'static str = "com.padisah.fx.compressor";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Clean, opto, FET and glue compression");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Compressor,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for Compressor {
    const VST3_CLASS_ID: [u8; 16] = *b"PadisahFxComp001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nih_export_clap!(Compressor);
nih_export_vst3!(Compressor);

#[cfg(test)]
mod preset_tests {
    #[test]
    fn factory_presets_fit_the_parameters() {
        let params = super::CompressorParams::default();
        padisah_fx_ui::presets::check(&params, crate::presets::PRESETS).unwrap();
        let wrong = crate::dsp::effect::INFO.preset_problems();
        assert!(wrong.is_empty(), "{wrong:?}");
    }
}
