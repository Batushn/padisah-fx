//! The effects a rack can hold and their controls. The first sixteen kinds
//! mirror Serum 2's modules, so its racks load one to one; the rest are the
//! Padisah FX effects themselves.

use crate::names::{DistMode, FilterKind, ReverbKind};
use crate::spec::{Law, Show, Spec};
use padisah_fx_dsp::effect::{EffectInfo, ParamKind};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum FxKind {
    Distortion,
    Flanger,
    Phaser,
    Chorus,
    Delay,
    Compressor,
    Reverb,
    Eq,
    Filter,
    Hyper,
    Bode,
    Convolve,
    Utility,
    SplitLH,
    SplitLMH,
    SplitMS,
    PadisahSaturator,
    PadisahReverb,
    PadisahDelay,
    PadisahCompressor,
    PadisahEq,
    PadisahLimiter,
}

impl FxKind {
    pub const ALL: [FxKind; 22] = [
        FxKind::Distortion,
        FxKind::Flanger,
        FxKind::Phaser,
        FxKind::Chorus,
        FxKind::Delay,
        FxKind::Compressor,
        FxKind::Reverb,
        FxKind::Eq,
        FxKind::Filter,
        FxKind::Hyper,
        FxKind::Bode,
        FxKind::Convolve,
        FxKind::Utility,
        FxKind::SplitLH,
        FxKind::SplitLMH,
        FxKind::SplitMS,
        FxKind::PadisahSaturator,
        FxKind::PadisahReverb,
        FxKind::PadisahDelay,
        FxKind::PadisahCompressor,
        FxKind::PadisahEq,
        FxKind::PadisahLimiter,
    ];

    pub fn name(self) -> &'static str {
        [
            "Distortion",
            "Flanger",
            "Phaser",
            "Chorus",
            "Delay",
            "Compressor",
            "Reverb",
            "Equalizer",
            "Filter",
            "Hyper",
            "Bode",
            "Convolve",
            "Utility",
            "Split low/high",
            "Split low/mid/high",
            "Split mid/side",
            "Padisah Saturator",
            "Padisah Reverb",
            "Padisah Delay",
            "Padisah Compressor",
            "Padisah EQ",
            "Padisah Limiter",
        ][self as usize]
    }

    pub fn id(self) -> &'static str {
        [
            "distortion", "flanger", "phaser", "chorus", "delay", "compressor", "reverb", "eq", "filter", "hyper", "bode", "convolve", "utility", "split_lh", "split_lmh", "split_ms", "p_saturator", "p_reverb", "p_delay", "p_compressor", "p_eq",
            "p_limiter",
        ][self as usize]
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.id() == id)
    }

    /// Serum's module name.
    pub fn from_serum(name: &str) -> Option<Self> {
        Some(match name {
            "FXDistortion" => FxKind::Distortion,
            "FXFlanger" => FxKind::Flanger,
            "FXPhaser" => FxKind::Phaser,
            "FXChorus" => FxKind::Chorus,
            "FXDelay" => FxKind::Delay,
            "FXComp" => FxKind::Compressor,
            "FXReverb" => FxKind::Reverb,
            "FXEQ" => FxKind::Eq,
            "FXFilter" => FxKind::Filter,
            "FXHyperD" => FxKind::Hyper,
            "FXBode" => FxKind::Bode,
            "FXConv" => FxKind::Convolve,
            "FXUtils" => FxKind::Utility,
            "FXSplit" => FxKind::SplitLH,
            "FXSplit3" => FxKind::SplitLMH,
            "FXSplitMS" => FxKind::SplitMS,
            _ => return None,
        })
    }

    /// Branches of a splitter (0 for everything else).
    pub fn branches(self) -> usize {
        match self {
            FxKind::SplitLH | FxKind::SplitMS => 2,
            FxKind::SplitLMH => 3,
            _ => 0,
        }
    }

    /// The Padisah FX effect behind this kind.
    pub fn padisah(self) -> Option<&'static EffectInfo> {
        Some(match self {
            FxKind::PadisahSaturator => &padisah_saturator::dsp::effect::INFO,
            FxKind::PadisahReverb => &padisah_reverb::dsp::effect::INFO,
            FxKind::PadisahDelay => &padisah_delay::dsp::effect::INFO,
            FxKind::PadisahCompressor => &padisah_compressor::dsp::effect::INFO,
            FxKind::PadisahEq => &padisah_eq::dsp::effect::INFO,
            FxKind::PadisahLimiter => &padisah_limiter::dsp::effect::INFO,
            _ => return None,
        })
    }

    pub fn params(self) -> &'static [FxParam] {
        static TABLE: OnceLock<Vec<Vec<FxParam>>> = OnceLock::new();
        &TABLE.get_or_init(|| FxKind::ALL.iter().map(|k| build(*k)).collect())[self as usize]
    }

    pub fn param(self, id: &str) -> Option<usize> {
        self.params().iter().position(|p| p.spec.id == id)
    }

    pub fn defaults(self) -> Vec<f32> {
        self.params().iter().map(|p| p.spec.default).collect()
    }
}

/// The most controls one effect has.
pub const MAX_PARAMS: usize = 80;

pub struct FxParam {
    pub spec: Spec,
    /// Serum's name for it ("" where it has none).
    pub serum: &'static str,
}

/// The first two controls of every kind.
pub const MIX: usize = 0;
pub const LEVEL: usize = 1;

pub mod dist {
    pub const MODE: usize = 2;
    pub const DRIVE: usize = 3;
    pub const FILTER: usize = 4;
    pub const TYPE: usize = 5;
    pub const FREQ: usize = 6;
    pub const BW: usize = 7;
    pub const STAGES: usize = 8;
}
pub mod flanger {
    pub const RATE: usize = 2;
    pub const SYNC: usize = 3;
    pub const DEPTH: usize = 4;
    pub const FEED: usize = 5;
    pub const PHASE: usize = 6;
}
pub mod phaser {
    pub const RATE: usize = 2;
    pub const SYNC: usize = 3;
    pub const DEPTH: usize = 4;
    pub const DEPTH2: usize = 5;
    pub const FEED: usize = 6;
    pub const FREQ: usize = 7;
    pub const POLES: usize = 8;
    pub const PHASE: usize = 9;
}
pub mod chorus {
    pub const RATE: usize = 2;
    pub const SYNC: usize = 3;
    pub const DELAY1: usize = 4;
    pub const DELAY2: usize = 5;
    pub const DEPTH: usize = 6;
    pub const FEED: usize = 7;
    pub const FREQ: usize = 8;
    pub const HIGH: usize = 9;
}
pub mod delay {
    pub const MODE: usize = 2;
    pub const SYNC: usize = 3;
    pub const LEFT: usize = 4;
    pub const RIGHT: usize = 5;
    pub const OFF_L: usize = 6;
    pub const OFF_R: usize = 7;
    pub const LINK: usize = 8;
    pub const FEED: usize = 9;
    pub const FREQ: usize = 10;
    pub const BW: usize = 11;
}
pub mod comp {
    pub const THRESH: usize = 2;
    pub const RATIO: usize = 3;
    pub const ATTACK: usize = 4;
    pub const RELEASE: usize = 5;
    pub const GAIN: usize = 6;
    pub const MULTI: usize = 7;
    pub const BELOW: usize = 8;
    pub const LOW: usize = 9;
    pub const MID: usize = 10;
    pub const HIGH: usize = 11;
    pub const X_LOW: usize = 12;
    pub const X_HIGH: usize = 13;
}
pub mod reverb {
    pub const KIND: usize = 2;
    pub const SIZE: usize = 3;
    pub const DECAY: usize = 4;
    pub const PRE: usize = 5;
    pub const LO_CUT: usize = 6;
    pub const HI_CUT: usize = 7;
    pub const DAMP: usize = 8;
    pub const WIDTH: usize = 9;
    pub const FEED: usize = 10;
    pub const DIFF: usize = 11;
}
pub mod eq {
    pub const FREQ1: usize = 2;
    pub const Q1: usize = 3;
    pub const GAIN1: usize = 4;
    pub const TYPE1: usize = 5;
    pub const FREQ2: usize = 6;
    pub const Q2: usize = 7;
    pub const GAIN2: usize = 8;
    pub const TYPE2: usize = 9;
}
pub mod filt {
    pub const KIND: usize = 2;
    pub const CUTOFF: usize = 3;
    pub const RESO: usize = 4;
    pub const DRIVE: usize = 5;
    pub const VAR: usize = 6;
    pub const PAN: usize = 7;
    pub const TRACK: usize = 8;
}
pub mod hyper {
    pub const RATE: usize = 2;
    pub const DETUNE: usize = 3;
    pub const VOICES: usize = 4;
    pub const RETRIG: usize = 5;
    pub const DIM_SIZE: usize = 6;
    pub const DIM_MIX: usize = 7;
}
pub mod bode {
    pub const SHIFT: usize = 2;
    pub const RANGE: usize = 3;
    pub const DIR: usize = 4;
    pub const WIDTH: usize = 5;
    pub const DELAY: usize = 6;
    pub const FEED: usize = 7;
    pub const BLUR: usize = 8;
}
pub mod conv {
    pub const SIZE: usize = 2;
    pub const TONE: usize = 3;
    pub const PRE: usize = 4;
    pub const DECAY: usize = 5;
    pub const DAMP: usize = 6;
    pub const GAIN: usize = 7;
}
pub mod util {
    pub const HPF: usize = 2;
    pub const LPF: usize = 3;
    pub const WIDTH: usize = 4;
    pub const BALANCE: usize = 5;
    pub const MONO: usize = 6;
    pub const X_MONO: usize = 7;
    pub const FLIP_L: usize = 8;
    pub const FLIP_R: usize = 9;
}
pub mod split {
    pub const FREQ: usize = 2;
    pub const FREQ2: usize = 3;
}

#[derive(Default)]
struct Build {
    list: Vec<FxParam>,
}

impl Build {
    #[allow(clippy::too_many_arguments)]
    fn add(&mut self, id: &str, name: &str, serum: &'static str, min: f32, max: f32, default: f32, law: Law, show: Show) {
        let step = matches!(show, Show::Choice(_) | Show::Toggle);
        self.list.push(FxParam { spec: Spec { id: id.into(), name: name.into(), min, max, default, law, show, step }, serum });
    }
    fn pct(&mut self, id: &str, name: &str, serum: &'static str, default: f32) {
        self.add(id, name, serum, 0.0, 100.0, default, Law::Lin, Show::Num(0, "%"));
    }
    fn hz(&mut self, id: &str, name: &str, serum: &'static str, min: f32, max: f32, default: f32) {
        // a cubic knob spreads the audible octaves close to evenly
        self.add(id, name, serum, min, max, default, Law::Pow(3.0), Show::Num(0, " Hz"));
    }
    fn rate(&mut self, default: f32) {
        self.add("rate", "Rate", "kParamRate", 0.0, 20.0, default, Law::Pow(4.0), Show::Num(2, " Hz"));
        self.add("sync", "Tempo sync", "kParamBeatSync", 0.0, 1.0, 0.0, Law::Lin, Show::Toggle);
    }
    fn switch(&mut self, id: &str, name: &str, serum: &'static str, on: bool) {
        self.add(id, name, serum, 0.0, 1.0, on as u8 as f32, Law::Lin, Show::Toggle);
    }
    fn pick(&mut self, id: &str, name: &str, serum: &'static str, names: &'static [&'static str], default: usize) {
        self.add(id, name, serum, 0.0, (names.len() - 1) as f32, default as f32, Law::Lin, Show::Choice(names));
    }
}

fn build(kind: FxKind) -> Vec<FxParam> {
    let mut b = Build::default();
    let mix = match kind {
        FxKind::Chorus | FxKind::Hyper | FxKind::Convolve => 50.0,
        FxKind::Delay | FxKind::Reverb => 30.0,
        _ => 100.0,
    };
    b.pct("mix", "Mix", "kParamWet", mix);
    b.add("level", "Level", "kParamLevelOut", 0.0, 1.0, 0.5, Law::Lin, Show::Level(2.0, 4.0));
    match kind {
        FxKind::Distortion => {
            b.pick("mode", "Mode", "kParamMode", DistMode::NAMES, 0);
            b.pct("drive", "Drive", "kParamDrive", 25.0);
            b.pick("filter", "Filter", "kParamPrePost", &["Off", "Pre", "Post"], 0);
            b.add("type", "Low to high", "kParamLPHP", 0.0, 100.0, 0.0, Law::Lin, Show::Num(0, ""));
            b.add("freq", "Freq", "kParamFreq", 0.0, 1.0, 0.5, Law::Lin, Show::Cutoff);
            b.add("bw", "Width", "kParamBW", 0.075, 7.6, 3.8, Law::Lin, Show::Num(1, ""));
            b.add("stages", "Stages", "kParamNumStages", 1.0, 16.0, 2.0, Law::Lin, Show::Num(0, ""));
            b.list.last_mut().unwrap().spec.step = true;
        }
        FxKind::Flanger => {
            b.rate(0.078);
            b.pct("depth", "Depth", "kParamDepth", 100.0);
            b.pct("feed", "Feedback", "kParamFeedback", 50.0);
            b.add("phase", "Phase", "kParamWidth", 0.0, 360.0, 180.0, Law::Lin, Show::Num(0, "°"));
        }
        FxKind::Phaser => {
            b.rate(0.078);
            b.pct("depth", "Depth", "kParamDepth", 50.0);
            b.add("depth2", "Depth 2", "kParamDepth2", 0.0, 1.0, 0.5, Law::Lin, Show::Percent);
            b.pct("feed", "Feedback", "kParamFeedback", 60.0);
            b.hz("freq", "Freq", "kParamFreq", 20.0, 18000.0, 400.0);
            b.add("poles", "Poles", "kParamNumPoles", 1.0, 18.0, 6.0, Law::Lin, Show::Num(0, ""));
            b.list.last_mut().unwrap().spec.step = true;
            b.add("phase", "Phase", "kParamWidth", 0.0, 360.0, 180.0, Law::Lin, Show::Num(0, "°"));
        }
        FxKind::Chorus => {
            b.rate(0.078);
            b.add("delay1", "Delay 1", "kParamDelay", 0.0, 20.0, 5.0, Law::Pow(2.0), Show::Num(1, " ms"));
            b.add("delay2", "Delay 2", "kParamDelay2", 0.0, 20.0, 0.0, Law::Pow(2.0), Show::Num(1, " ms"));
            b.add("depth", "Depth", "kParamDepth", 0.0, 26.0, 26.0, Law::Lin, Show::Num(1, " ms"));
            b.pct("feed", "Feedback", "kParamFeedback", 10.0);
            b.hz("freq", "Filter", "kParamFilt", 50.0, 20000.0, 1000.0);
            b.switch("high", "High-pass", "kParamFiltMode", false);
        }
        FxKind::Delay => {
            b.pick("mode", "Mode", "kParamMode", &["Normal", "Ping-pong", "Tap to delay"], 0);
            b.switch("sync", "Tempo sync", "kParamBeatSync", true);
            b.add("left", "Left", "kParamTimeL", 0.001, 0.501, 0.0832, Law::Pow(4.0), Show::Time);
            b.add("right", "Right", "kParamTimeR", 0.001, 0.501, 0.0832, Law::Pow(4.0), Show::Time);
            b.add("off_l", "Left scale", "kParamOffsetL", 0.5, 1.5, 1.0, Law::Lin, Show::Num(3, "x"));
            b.add("off_r", "Right scale", "kParamOffsetR", 0.5, 1.5, 1.0, Law::Lin, Show::Num(3, "x"));
            b.switch("link", "Link", "kParamLink", false);
            b.pct("feed", "Feedback", "kParamFeedback", 40.0);
            b.hz("freq", "Freq", "kParamFreq", 40.0, 18000.0, 1000.0);
            b.add("bw", "Width", "kParamBW", 0.75, 8.25, 6.8, Law::Lin, Show::Num(1, ""));
        }
        FxKind::Compressor => {
            b.add("thresh", "Threshold", "kParamThresh", 0.0, 1.0, 0.5, Law::Lin, Show::Percent);
            b.add("ratio", "Ratio", "kParamRatio", 0.0, 1.0, 0.75, Law::Lin, Show::Percent);
            b.add("attack", "Attack", "kParamAttack", 0.1, 1000.0, 90.0, Law::Pow(2.0), Show::Num(1, " ms"));
            b.add("release", "Release", "kParamRelease", 0.1, 1000.0, 90.0, Law::Pow(2.0), Show::Num(1, " ms"));
            b.add("gain", "Gain", "kParamMakeup", 1.0, 32.0, 1.0, Law::Pow(2.0), Show::Level(1.0, 1.0));
            b.switch("multi", "Multiband", "kParamMultiband", false);
            b.add("below", "Below", "kParamRatioBelow", 0.0, 1.0, 0.0, Law::Lin, Show::Percent);
            for (id, name, s) in [("low", "Low", "kParamGain0"), ("mid", "Mid", "kParamGain1"), ("high", "High", "kParamGain2")] {
                b.add(id, name, s, -24.0, 24.0, 0.0, Law::Lin, Show::Num(1, " dB"));
            }
            b.hz("x_low", "Low split", "kParamXoverLow", 30.0, 5000.0, 88.3);
            b.hz("x_high", "High split", "kParamXoverHi", 300.0, 12000.0, 2500.0);
        }
        FxKind::Reverb => {
            b.pick("kind", "Type", "kParamType", ReverbKind::NAMES, 0);
            b.pct("size", "Size", "kParamSize", 35.0);
            b.add("decay", "Decay", "kParamDelay", 0.0, 250.0, 30.6, Law::Lin, Show::Num(0, ""));
            b.add("pre", "Pre-delay", "kParamPreDelay", 0.0, 2.5, 0.0, Law::Pow(3.0), Show::Time);
            b.pct("lo_cut", "Low cut", "kParamFreq", 0.0);
            b.pct("hi_cut", "High cut", "kParamFreqB", 35.0);
            b.pct("damp", "Damp", "kParamFreqC", 28.0);
            b.pct("width", "Width", "kParamWidth", 100.0);
            b.pct("feed", "Feedback", "kParamFeedback", 0.0);
            b.pct("diff", "Diffusion", "kParamVintageScale", 70.0);
        }
        FxKind::Eq => {
            b.hz("freq1", "Low freq", "kParamFreq1", 21.5, 20000.0, 213.0);
            b.pct("q1", "Low Q", "kParamReso1", 43.33);
            b.add("gain1", "Low gain", "kParamGain1", -24.0, 24.0, 0.0, Law::Lin, Show::Num(1, " dB"));
            b.pick("type1", "Low type", "kParamType1", &["Shelf", "Peak", "Pass"], 0);
            b.hz("freq2", "High freq", "kParamFreq2", 21.5, 20000.0, 2050.0);
            b.pct("q2", "High Q", "kParamReso2", 43.33);
            b.add("gain2", "High gain", "kParamGain2", -24.0, 24.0, 0.0, Law::Lin, Show::Num(1, " dB"));
            b.pick("type2", "High type", "kParamType2", &["Shelf", "Peak", "Pass"], 0);
        }
        FxKind::Filter => {
            b.pick("kind", "Type", "kParamType", FilterKind::NAMES, FilterKind::MgL6.index());
            b.add("cutoff", "Cutoff", "kParamFreq", 0.0, 1.0, 0.5, Law::Lin, Show::Cutoff);
            b.pct("reso", "Resonance", "kParamReso", 10.0);
            b.pct("drive", "Drive", "kParamDrive", 0.0);
            b.pct("var", "Variation", "kParamVar", 0.0);
            b.pct("pan", "Cutoff spread", "kParamStereo", 50.0);
            b.switch("track", "Key tracking", "kParamKeyTrack", false);
        }
        FxKind::Hyper => {
            b.pct("rate", "Rate", "kParamRate", 40.0);
            b.pct("detune", "Detune", "kParamDetune", 25.0);
            b.add("voices", "Unison", "kParamUnison", 0.0, 7.0, 4.0, Law::Lin, Show::Num(0, ""));
            b.list.last_mut().unwrap().spec.step = true;
            b.switch("retrig", "Retrigger", "kParamRetrig", false);
            b.pct("dim_size", "Dimension size", "kParamDimESize", 50.0);
            b.pct("dim_mix", "Dimension mix", "kParamDimEWet", 0.0);
        }
        FxKind::Bode => {
            b.add("shift", "Shift", "kParamShift", -100.0, 100.0, 0.0, Law::Lin, Show::Num(1, "%"));
            b.add("range", "Range", "kParamRange", 0.1, 5000.0, 100.0, Law::Pow(4.0), Show::Num(1, " Hz"));
            b.add("dir", "Direction", "kParamOutputMix", -100.0, 100.0, 0.0, Law::Lin, Show::Num(0, ""));
            b.pct("width", "Width", "kParamOutputWidth", 0.0);
            b.add("delay", "Delay", "kParamDelayTime", 0.0, 2.0, 0.0, Law::Pow(3.0), Show::Time);
            b.pct("feed", "Feedback", "kParamFeedback", 0.0);
            b.pct("blur", "Blur", "kParamBlur", 0.0);
        }
        FxKind::Convolve => {
            b.add("size", "Size", "kParamSize", 10.0, 1000.0, 100.0, Law::Pow(3.0), Show::Num(0, "%"));
            b.add("tone", "Tone", "kParamTone", -100.0, 100.0, 0.0, Law::Lin, Show::Num(0, ""));
            b.add("pre", "Pre-delay", "kParamPredelay", 0.0, 2.5, 0.0, Law::Pow(3.0), Show::Time);
            b.add("decay", "Decay", "kParamDecay", 0.0, 40.0, 40.0, Law::Pow(4.0), Show::Time);
            b.pct("damp", "Damp", "kParamDamping", 0.0);
            b.add("gain", "IR gain", "kParamIpTrim", -36.0, 24.0, 0.0, Law::Lin, Show::Num(1, " dB"));
        }
        FxKind::Utility => {
            b.hz("hpf", "High-pass", "kParamHPF", 0.0, 400.0, 0.0);
            b.hz("lpf", "Low-pass", "kParamLPF", 50.0, 20000.0, 20000.0);
            b.add("width", "Width", "kParamWidth", 0.0, 800.0, 100.0, Law::Pow(3.0), Show::Num(0, "%"));
            b.add("balance", "Balance", "kParamBalance", -100.0, 100.0, 0.0, Law::Lin, Show::Num(0, ""));
            b.switch("mono", "Mono lows", "kParamLFMono", false);
            b.hz("x_mono", "Mono below", "kParamLFXover", 20.0, 400.0, 150.0);
            b.switch("flip_l", "Flip left", "kParamPolarityL", false);
            b.switch("flip_r", "Flip right", "kParamPolarityR", false);
        }
        FxKind::SplitLH => b.hz("freq", "Split", "kParamFreq", 20.0, 20000.0, 1000.0),
        FxKind::SplitLMH => {
            b.hz("freq", "Low split", "kParamFreq", 20.0, 20000.0, 300.0);
            b.hz("freq2", "High split", "kParamFreq2", 20.0, 20000.0, 3000.0);
        }
        FxKind::SplitMS => {}
        _ => {
            for p in kind.padisah().unwrap().params {
                let show = match p.kind {
                    ParamKind::Linear(unit) => Show::Num(1, unit),
                    ParamKind::Db => Show::Num(1, " dB"),
                    ParamKind::Percent => Show::Percent,
                    ParamKind::Choice(names) => Show::Choice(names),
                    ParamKind::Toggle => Show::Toggle,
                };
                b.add(&format!("p_{}", p.id), p.name, "", p.min, p.max, p.default, Law::Lin, show);
            }
        }
    }
    assert!(b.list.len() <= MAX_PARAMS);
    b.list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_line_up() {
        let at = |k: FxKind, i: usize| k.params()[i].spec.id.clone();
        assert_eq!(at(FxKind::Distortion, dist::STAGES), "stages");
        assert_eq!(at(FxKind::Flanger, flanger::PHASE), "phase");
        assert_eq!(at(FxKind::Phaser, phaser::PHASE), "phase");
        assert_eq!(at(FxKind::Chorus, chorus::HIGH), "high");
        assert_eq!(at(FxKind::Delay, delay::BW), "bw");
        assert_eq!(at(FxKind::Compressor, comp::X_HIGH), "x_high");
        assert_eq!(at(FxKind::Reverb, reverb::DIFF), "diff");
        assert_eq!(at(FxKind::Eq, eq::TYPE2), "type2");
        assert_eq!(at(FxKind::Filter, filt::TRACK), "track");
        assert_eq!(at(FxKind::Hyper, hyper::DIM_MIX), "dim_mix");
        assert_eq!(at(FxKind::Bode, bode::BLUR), "blur");
        assert_eq!(at(FxKind::Convolve, conv::GAIN), "gain");
        assert_eq!(at(FxKind::Utility, util::FLIP_R), "flip_r");
        assert_eq!(at(FxKind::SplitLMH, split::FREQ2), "freq2");
    }

    #[test]
    fn defaults_fit_and_ids_are_unique() {
        for k in FxKind::ALL {
            let mut seen = std::collections::HashSet::new();
            for p in k.params() {
                assert!(seen.insert(&p.spec.id), "{} {}", k.name(), p.spec.id);
                assert!(p.spec.default >= p.spec.min && p.spec.default <= p.spec.max, "{} {}", k.name(), p.spec.id);
            }
            assert_eq!(FxKind::from_id(k.id()), Some(k));
        }
    }
}
