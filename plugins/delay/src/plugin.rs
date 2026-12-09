//! The CLAP/VST3 plugin around [`crate::dsp`].

use crate::dsp::{self, Mode, Routing, Settings, Twist};
use nih_plug::prelude::*;
use nih_plug_egui::EguiState;
use std::sync::atomic::Ordering;
use std::sync::Arc;

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum ModeParam {
    Clean,
    Tape,
    Analog,
    Dub,
}

impl From<ModeParam> for Mode {
    fn from(m: ModeParam) -> Self {
        Mode::ALL[m.to_index()]
    }
}

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum RoutingParam {
    Stereo,
    #[name = "Ping-pong"]
    PingPong,
    Wide,
}

impl From<RoutingParam> for Routing {
    fn from(r: RoutingParam) -> Self {
        Routing::ALL[r.to_index()]
    }
}

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum TwistParam {
    Normal,
    Reverse,
    Crystal,
    Shimmer,
    Scatter,
}

impl From<TwistParam> for Twist {
    fn from(t: TwistParam) -> Self {
        Twist::ALL[t.to_index()]
    }
}

/// Note values; the order matches [`dsp::DIVISIONS`].
#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum Division {
    #[name = "1/32"]
    D32,
    #[name = "1/16T"]
    D16T,
    #[name = "1/16"]
    D16,
    #[name = "1/16."]
    D16D,
    #[name = "1/8T"]
    D8T,
    #[name = "1/8"]
    D8,
    #[name = "1/8."]
    D8D,
    #[name = "1/4T"]
    D4T,
    #[name = "1/4"]
    D4,
    #[name = "1/4."]
    D4D,
    #[name = "1/2"]
    D2,
    #[name = "1/2."]
    D2D,
    #[name = "1/1"]
    D1,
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
/// (`PFX_DEMO_MODE=0..3`, `PFX_DEMO_SYNC=0|1`, `PFX_DEMO_TIME=ms`,
/// `PFX_DEMO_FEEDBACK=0..1.1`, `PFX_DEMO_ROUTING=0..2`, `PFX_DEMO_HOLD=0|1`,
/// `PFX_DEMO_TWIST=0..4`)
/// for screenshots.
#[allow(unused_variables)]
fn demo<T: std::str::FromStr>(key: &str, default: T) -> T {
    #[cfg(feature = "standalone")]
    if let Some(v) = std::env::var(key).ok().and_then(|v| v.parse().ok()) {
        return v;
    }
    default
}

#[derive(Params)]
pub struct DelayParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<EguiState>,
    /// The preset last picked (shown in the editor).
    #[persist = "preset"]
    pub preset: Arc<std::sync::RwLock<String>>,

    #[id = "mode"]
    pub mode: EnumParam<ModeParam>,
    #[id = "routing"]
    pub routing: EnumParam<RoutingParam>,
    #[id = "time"]
    pub time: FloatParam,
    #[id = "sync"]
    pub sync: BoolParam,
    #[id = "division"]
    pub division: EnumParam<Division>,
    #[id = "feedback"]
    pub feedback: FloatParam,
    #[id = "wobble"]
    pub wobble: FloatParam,
    #[id = "grit"]
    pub grit: FloatParam,
    #[id = "lowcut"]
    pub low_cut: FloatParam,
    #[id = "highcut"]
    pub high_cut: FloatParam,
    #[id = "ducking"]
    pub ducking: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
    #[id = "hold"]
    pub hold: BoolParam,
    #[id = "twist"]
    pub twist: EnumParam<TwistParam>,
    #[id = "pitch"]
    pub pitch: FloatParam,
    #[id = "splice"]
    pub splice: FloatParam,

    /// The host tempo, written by the audio thread for the editor.
    pub tempo: Arc<AtomicF32>,
}

impl Default for DelayParams {
    fn default() -> Self {
        let d = Settings::default();
        Self {
            editor_state: EguiState::from_size(crate::editor::WIDTH, crate::editor::HEIGHT),
            preset: Arc::new(std::sync::RwLock::new(String::new())),
            mode: EnumParam::new("Mode", ModeParam::from_index(demo("PFX_DEMO_MODE", 1usize).min(3))),
            routing: EnumParam::new("Stereo", RoutingParam::from_index(demo("PFX_DEMO_ROUTING", 0usize).min(2))),
            time: FloatParam::new(
                "Time",
                demo("PFX_DEMO_TIME", d.time_ms),
                FloatRange::Skewed {
                    min: 1.0,
                    max: 2000.0,
                    factor: 0.4,
                },
            )
            .with_step_size(1.0)
            .with_unit(" ms")
            .with_value_to_string(Arc::new(|v| format!("{v:.0}"))),
            sync: BoolParam::new("Sync", demo("PFX_DEMO_SYNC", 1u8) == 1),
            division: EnumParam::new("Note", Division::from_index(d.division)),
            feedback: percent("Feedback", demo("PFX_DEMO_FEEDBACK", d.feedback), 1.1),
            wobble: percent("Wobble", d.wobble, 1.0),
            grit: percent("Grit", d.grit, 1.0),
            low_cut: hz("Low cut", d.low_cut_hz, 20.0, 2_000.0),
            high_cut: hz("High cut", d.high_cut_hz, 1_000.0, 20_000.0),
            ducking: percent("Ducking", d.ducking, 1.0),
            mix: percent("Mix", d.mix, 1.0),
            output: FloatParam::new("Output", 0.0, FloatRange::Linear { min: -18.0, max: 6.0 })
                .with_step_size(0.1)
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            hold: BoolParam::new("Hold", demo("PFX_DEMO_HOLD", 0u8) == 1),
            twist: EnumParam::new("Twist", TwistParam::from_index(demo("PFX_DEMO_TWIST", 0usize).min(4))),
            pitch: FloatParam::new("Pitch", d.pitch_st, FloatRange::Linear { min: -12.0, max: 12.0 })
                .with_step_size(1.0)
                .with_unit(" st")
                .with_value_to_string(Arc::new(|v| format!("{v:+.0}"))),
            splice: FloatParam::new("Splice", d.splice_ms, FloatRange::Skewed { min: 20.0, max: 500.0, factor: 0.5 })
                .with_step_size(1.0)
                .with_unit(" ms")
                .with_value_to_string(Arc::new(|v| format!("{v:.0}"))),
            tempo: Arc::new(AtomicF32::new(120.0)),
        }
    }
}

impl DelayParams {
    pub fn settings(&self) -> Settings {
        Settings {
            mode: self.mode.value().into(),
            routing: self.routing.value().into(),
            time_ms: self.time.value(),
            sync: self.sync.value(),
            division: self.division.value().to_index(),
            tempo: self.tempo.load(Ordering::Relaxed),
            feedback: self.feedback.value(),
            wobble: self.wobble.value(),
            grit: self.grit.value(),
            low_cut_hz: self.low_cut.value(),
            high_cut_hz: self.high_cut.value(),
            ducking: self.ducking.value(),
            mix: self.mix.value(),
            output_db: self.output.value(),
            hold: self.hold.value(),
            twist: self.twist.value().into(),
            pitch_st: self.pitch.value(),
            splice_ms: self.splice.value(),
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

pub struct Delay {
    params: Arc<DelayParams>,
    meters: Arc<Meters>,
    dsp: Option<dsp::Delay>,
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

impl Default for Delay {
    fn default() -> Self {
        Self {
            params: Arc::new(DelayParams::default()),
            meters: Arc::new(Meters::default()),
            dsp: None,
            #[cfg(feature = "standalone")]
            demo: std::env::var("PFX_DEMO_WAV").ok().and_then(|p| read_wav16(&p)).map(|f| (f, 0)),
        }
    }
}

impl Plugin for Delay {
    const NAME: &'static str = "Padisah Delay";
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

    fn initialize(&mut self, _layout: &AudioIOLayout, config: &BufferConfig, _context: &mut impl InitContext<Self>) -> bool {
        let mut d = dsp::Delay::new(config.sample_rate);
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

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let Some(d) = &mut self.dsp else {
            return ProcessStatus::Normal;
        };
        if let Some(bpm) = context.transport().tempo {
            self.params.tempo.store(bpm as f32, Ordering::Relaxed);
        }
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
        // the echoes keep sounding after the input stops
        ProcessStatus::Tail(u32::MAX)
    }
}

impl ClapPlugin for Delay {
    const CLAP_ID: &'static str = "com.padisah.fx.delay";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Tape, analog and dub echoes");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Delay, ClapFeature::Stereo];
}

impl Vst3Plugin for Delay {
    const VST3_CLASS_ID: [u8; 16] = *b"PadisahFxDelay01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Delay];
}

nih_export_clap!(Delay);
nih_export_vst3!(Delay);

#[cfg(test)]
mod preset_tests {
    #[test]
    fn factory_presets_fit_the_parameters() {
        let params = super::DelayParams::default();
        padisah_fx_ui::presets::check(&params, crate::presets::PRESETS).unwrap();
        let wrong = crate::dsp::effect::INFO.preset_problems();
        assert!(wrong.is_empty(), "{wrong:?}");
    }
}
