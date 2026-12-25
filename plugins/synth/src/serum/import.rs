//! A Serum 2 preset as a [`Patch`]. Serum stores only what differs from its
//! defaults, in real units, by name; the tables below pair those names with
//! this synth's parameters.

use super::cbor::Value;
use super::file;
use crate::fx::spec::{self as fx, FxKind};
use crate::names::*;
use crate::patch::*;
use crate::spec::{self, a, e, f, filter, g, l, lfo, n, o, osc, r, route, s, x, z, zone, Show};
use std::sync::Arc;

pub struct Imported {
    pub patch: Patch,
    /// What the preset has that this synth reads differently or not at all.
    pub notes: Vec<String>,
}

/// Serum's names for the fields every oscillator engine shares.
const OSC_PARAMS: &[(&str, usize)] = &[
    ("kParamEnable", o::ON),
    ("kParamVolume", o::LEVEL),
    ("kParamLevel", o::LEVEL),
    ("kParamPan", o::PAN),
    ("kParamOctave", o::OCT),
    ("kParamSemitone", o::SEMI),
    ("kParamSemi", o::SEMI),
    ("kParamFine", o::FINE),
    ("kParamCoarsePit", o::COARSE),
    ("kParamPitch", o::COARSE),
    ("kParamHzOffset", o::HZ),
    ("kParamPitchTrack", o::TRACK),
    ("kParamUnison", o::UNISON),
    ("kParamDetune", o::DETUNE),
    ("kParamDetuneWid", o::BLEND),
    ("kParamUnisonStereo", o::WIDTH),
    ("kParamUnisonRange", o::RANGE),
    ("kParamDetuneMode", o::MODE),
    ("kParamUnisonStack", o::STACK),
    ("kParamUnisonSpan", o::SPAN),
    ("kParamUnisonTablePos", o::SPAN),
    ("kParamUnisonWarp", o::SPREAD1),
    ("kParamUnisonWarp2", o::SPREAD2),
    ("kParamUnisonRandStart", o::UNI_START),
    ("kParamUnisonRandomStart", o::UNI_START),
    ("kParamStart", o::START),
    ("kParamEnd", o::END),
    ("kParamReverse", o::REVERSE),
    ("kParamLoopMode", o::LOOP),
    ("kParamLoopStart", o::LOOP_START),
    ("kParamLoopEnd", o::LOOP_END),
    ("kParamLoopCrossfade", o::LOOP_FADE),
    ("kParamScanRate", o::SCAN),
    ("kParamPosition", o::SCAN_POS),
    ("kParamScanKeyTrack", o::SCAN_KEY),
];

/// The fields of the nested engine (`WTOsc0` and its siblings).
const ENGINE_PARAMS: &[(&str, usize)] = &[
    ("kParamTablePos", o::POS),
    ("kParamSmoothInterp", o::SMOOTH),
    ("kParamInterpolate", o::SMOOTH),
    ("kParamInitialPhase", o::PHASE),
    ("kParamRandomPhase", o::RAND),
    ("kParamWarpMenu", o::WARP1),
    ("kParamWarp", o::AMT1),
    ("kParamWarpVar", o::VAR1),
    ("kParamWarpMenu2", o::WARP2),
    ("kParamWarp2", o::AMT2),
    ("kParamWarpVar2", o::VAR2),
    ("kParamDensity", o::DENSITY),
    ("kParamGrainLength", o::GRAIN),
    ("kParamWindowShape", o::WINDOW),
    ("kParamWindowParam", o::WINDOW_AMT),
    ("kParamWindowSkew", o::WINDOW_SKEW),
    ("kParamRandomOffset", o::R_OFFSET),
    ("kParamRandomDir", o::R_DIR),
    ("kParamRandomPitch", o::R_PITCH),
    ("kParamRandomGrainLength", o::R_LENGTH),
    ("kParamRandomPan", o::R_PAN),
    ("kParamRandomGain", o::R_GAIN),
    ("kParamFreqLo", o::FREQ_LO),
    ("kParamFreqHi", o::FREQ_HI),
    ("kParamSpecFltShift", o::SFLT_SHIFT),
    ("kParamSpecFltWetDry", o::SFLT_MIX),
    ("kParamLoHiIsSmooth", o::BAND_SOFT),
    ("kParamLoHiIsPost", o::BAND_LATE),
    ("kParamGrainReverse", o::REVERSE),
];

/// Serum's White is far quieter than ours at the same knob. A recording of a
/// preset that uses it leaves room for at most this much: 22 dB less, as a
/// factor on the knob, which is squared.
const WHITE: f32 = 0.28;

/// Serum's convolution evens files out as ours does, but louder. The sounds
/// made with it turn cabinets and halls of very different gain down by about
/// the same amount, and come out as loud as all others with this many dB.
const IMPULSE: f32 = 12.0;

const NOISE_PARAMS: &[(&str, usize)] = &[
    ("kParamEnable", n::ON),
    ("kParamVolume", n::LEVEL),
    ("kParamLevel", n::LEVEL),
    ("kParamPan", n::PAN),
    ("kParamNoiseType", n::KIND),
    ("kParamColor", n::COLOR),
    ("kParamFine", n::FINE),
    ("kParamInitialPhase", n::START),
    ("kParamRandomPhase", n::RAND),
    ("kParamOneShot", n::ONE_SHOT),
    ("kParamPitchTrack", n::TRACK),
];

const SUB_PARAMS: &[(&str, usize)] = &[
    ("kParamEnable", s::ON),
    ("kParamVolume", s::LEVEL),
    ("kParamLevel", s::LEVEL),
    ("kParamPan", s::PAN),
    ("kParamShape", s::SHAPE),
    ("kParamOctave", s::OCT),
    ("kParamCoarsePit", s::COARSE),
    ("kParamPitchTrack", s::TRACK),
];

const FILTER_PARAMS: &[(&str, usize)] = &[
    ("kParamEnable", f::ON),
    ("kParamType", f::KIND),
    ("kParamFreq", f::CUTOFF),
    ("kParamReso", f::RESO),
    ("kParamDrive", f::DRIVE),
    ("kParamVar", f::VAR),
    ("kParamWet", f::MIX),
    ("kParamLevelOut", f::LEVEL),
    ("kParamStereo", f::PAN),
    ("kParamKeyTrack", f::TRACK),
];

const ENV_PARAMS: &[(&str, usize)] = &[
    ("kParamAttack", e::ATTACK),
    ("kParamHold", e::HOLD),
    ("kParamDecay", e::DECAY),
    ("kParamSustain", e::SUSTAIN),
    ("kParamRelease", e::RELEASE),
    ("kParamCurve1", e::CURVE_A),
    ("kParamCurve2", e::CURVE_D),
    ("kParamCurve3", e::CURVE_R),
];

const LFO_PARAMS: &[(&str, usize)] = &[
    ("kParamType", l::KIND),
    ("kParamMode", l::MODE),
    ("kParamBeatSync", l::SYNC),
    ("kParamRate", l::RATE),
    ("kParamDotted", l::DOTTED),
    ("kParamTriplets", l::TRIPLET),
    ("kParamRate10x", l::X10),
    ("kParamPhase", l::PHASE),
    ("kParamDelay", l::DELAY),
    ("kParamRise", l::RISE),
    ("kParamSmooth", l::SMOOTH),
    ("kParamMono", l::MONO),
];

const ROUTE_PARAMS: &[(&str, usize)] = &[
    ("kParamRoutingDest", r::TO),
    ("kParamFilterBalance", r::BALANCE),
    ("kParamFXBus1Level", r::BUS1),
    ("kParamFXBus2Level", r::BUS2),
    ("kParamViaEnv1", r::ENV),
];

const ZONE_PARAMS: &[(&str, usize)] = &[("kParamKeyZoneMin", z::KEY_LO), ("kParamKeyZoneMax", z::KEY_HI), ("kParamVelocityZoneMin", z::VEL_LO), ("kParamVelocityZoneMax", z::VEL_HI)];

const GLOBAL_PARAMS: &[(&str, usize)] = &[
    ("kParamMasterVolume", g::VOLUME),
    ("kParamVoiceAmp", g::AMP),
    ("kParamTranspose", g::TRANSPOSE),
    ("kParamGlobalTuning", g::TUNING),
    ("kParamPolyCount", g::POLY),
    ("kParamPolyphony", g::POLY),
    ("kParamMonoToggle", g::MONO),
    ("kParamLegato", g::LEGATO),
    ("kParamPortamentoTime", g::GLIDE),
    ("kParamPortamentoCurve", g::GLIDE_CURVE),
    ("kParamPortaAlways", g::GLIDE_ALWAYS),
    ("kParamPortaScaled", g::GLIDE_SCALED),
    ("kParamBendRangeUp", g::BEND_UP),
    ("kParamBendRangeDn", g::BEND_DOWN),
    ("kParamDirectVol", g::DIRECT),
    ("kParamFXBus1Vol", g::BUS1),
    ("kParamFXBus2Vol", g::BUS2),
    ("kParamFXBus1Dest", g::BUS1_TO),
    ("kParamFXBus2Dest", g::BUS2_TO),
    ("kParamSwing", g::SWING),
    ("kParamLimitSameNotePolyphony", g::ONE_PER_NOTE),
];

const PANEL_PARAMS: &[(&str, usize)] = &[
    ("kParamGlobalScalingEnvTime", g::ENV_TIME),
    ("kParamGlobalScalingLfoTime", g::LFO_TIME),
    ("kParamGlobalRandomOscPan", g::R_PAN),
    ("kParamGlobalRandomOscDetune", g::R_DETUNE),
    ("kParamGlobalRandomEnvTime", g::R_ENV),
    ("kParamGlobalRandomFilterCutoff", g::R_CUTOFF),
];

const ARP_PARAMS: &[(&str, usize)] = &[
    ("kParamShape", a::SHAPE),
    ("kParamRate", a::RATE),
    ("kParamDotted", a::DOTTED),
    ("kParamTriplets", a::TRIPLET),
    ("kParamGate", a::GATE),
    ("kParamTransposeRange", a::RANGE),
    ("kParamTransposeShift", a::SHIFT),
    ("kParamOffset", a::OFFSET),
    ("kParamRepeats", a::REPEATS),
    ("kParamChance", a::CHANCE),
    ("kParamNoteLatch", a::LATCH),
    ("kParamVeloDecay", a::VELO),
    ("kParamVeloTarget", a::VELO_TO),
];

fn field(table: &[(&str, usize)], name: &str) -> Option<usize> {
    table.iter().find(|(k, _)| *k == name).map(|(_, i)| *i)
}

/// `Oscillator2` or the nested `WTOsc2`: the parameter list of a module.
fn params(module: &Value) -> &[(String, Value)] {
    module.get("plainParams").map()
}

fn param<'a>(module: &'a Value, name: &str) -> &'a Value {
    module.get("plainParams").get(name)
}

/// The index a menu name has in this synth.
fn choice(names: &'static [&'static str], text: &str) -> Option<usize> {
    if names == OscKind::NAMES {
        OscKind::from_serum(text).map(|v| v.index())
    } else if names == Warp::NAMES {
        Warp::read(text).map(|v| v.index())
    } else if names == FilterKind::NAMES {
        FilterKind::read(text).map(|v| v.index())
    } else if names == UniMode::NAMES {
        UniMode::from_serum(text).map(|v| v.index())
    } else if names == UniStack::NAMES {
        UniStack::from_serum(text).map(|v| v.index())
    } else if names == LoopMode::NAMES {
        LoopMode::from_serum(text).map(|v| v.index())
    } else if names == GrainWindow::NAMES {
        GrainWindow::from_serum(text).map(|v| v.index())
    } else if names == SubShape::NAMES {
        SubShape::from_serum(text).map(|v| v.index())
    } else if names == NoiseKind::NAMES {
        NoiseKind::from_serum(text).map(|v| v.index())
    } else if names == LfoKind::NAMES {
        LfoKind::from_serum(text).map(|v| v.index())
    } else if names == LfoMode::NAMES {
        LfoMode::from_serum(if text == "Trigger" { "Retrig" } else { text }).map(|v| v.index())
    } else if names == RouteTo::NAMES {
        RouteTo::from_serum(text).map(|v| v.index())
    } else if names == ArpShape::NAMES {
        ArpShape::from_serum(text).map(|v| v.index())
    } else if names == DistMode::NAMES {
        DistMode::from_serum(text).map(|v| v.index())
    } else if names == ReverbKind::NAMES {
        ReverbKind::from_serum(text).map(|v| v.index())
    } else {
        None
    }
}

struct Reader<'a> {
    body: &'a Value,
    patch: Patch,
    notes: Vec<String>,
}

impl Reader<'_> {
    fn note(&mut self, text: impl Into<String>) {
        let text = text.into();
        if !self.notes.contains(&text) {
            self.notes.push(text);
        }
    }

    /// Copies a module's parameters into the table from `base` on.
    fn copy(&mut self, module: &Value, table: &[(&str, usize)], base: usize) {
        for (name, v) in params(module) {
            let Some(at) = field(table, name) else { continue };
            let i = base + at;
            if let (Show::Choice(names), Some(text)) = (spec::specs()[i].show, v.text()) {
                match choice(names, text) {
                    Some(c) => self.patch.put(i, c as f32),
                    None if v.num().is_none() => self.note(format!("{} \"{}\" isn't known", spec::specs()[i].name, text.trim_start_matches('k'))),
                    None => {}
                }
                continue;
            }
            let Some(x) = v.num() else { continue };
            self.patch.put(i, x);
        }
    }

    /// Volumes are stored as the square of the knob they were set with (75% as
    /// 0.5625).
    fn level(&mut self, module: &Value, name: &str, at: usize) {
        if let Some(square) = param(module, name).num() {
            self.patch.put(at, square.max(0.0).sqrt());
        }
    }

    fn oscillators(&mut self) {
        for i in 0..spec::OSCS {
            let m = self.body.get(&format!("Oscillator{i}"));
            // what the slot plays decides which nested engine counts
            let kind = param(m, "kParamType").text().and_then(OscKind::from_serum).unwrap_or(OscKind::Wavetable);
            self.copy(m, OSC_PARAMS, osc(i, 0));
            self.level(m, "kParamVolume", osc(i, o::LEVEL));
            // the pitch only the matrix sees adds to the coarse one
            let pitch = param(m, "kParamPitch").num().unwrap_or(0.0) + param(m, "kParamCoarsePit").num().unwrap_or(0.0);
            let ratio = param(m, "kParamPitchRatio").num().unwrap_or(0.0).round();
            let coarse = param(m, "kParamCoarsePit").num().unwrap_or(0.0);
            let pitch = match param(m, "kParamPitchMode").text().unwrap_or("") {
                // 1 is 2:1, -1 is 1:2
                "Ratio" => {
                    let fixed = param(m, "kParamPitchTrack").num().is_some_and(|t| t < 0.5);
                    // without the keys it starts from the lowest note there is
                    pitch + 12.0 * if ratio >= 0.0 { (ratio + 1.0).log2() } else { -(1.0 - ratio).log2() } - if fixed { 60.0 } else { 0.0 }
                }
                "Harmonics" => {
                    let n = (pitch - coarse).round();
                    coarse + 12.0 * if n >= 0.0 { (n + 1.0).log2() } else { -(1.0 - n).log2() }
                }
                _ => pitch,
            };
            self.patch.put(osc(i, o::COARSE), pitch);
            if !param(m, "kParamPitchMode").text().is_some_and(|t| t == "Ratio") {
                self.patch.put(osc(i, o::HZ), 0.0);
            }
            self.patch.put(osc(i, o::KIND), kind.index() as f32);
            let nest = |name: &str| self.body.get(&format!("Oscillator{i}")).get(&format!("{name}{i}")).clone();
            let engine = nest(match kind {
                OscKind::Wavetable => "WTOsc",
                OscKind::Sample => "SampleOsc",
                OscKind::Multisample => "MultiSampleOsc",
                OscKind::Granular => "GranularOsc",
                OscKind::Spectral => "SpectralOsc",
            });
            self.copy(&engine, ENGINE_PARAMS, osc(i, 0));
            if kind != OscKind::Wavetable && param(&engine, "kParamRandomPhase").is_null() {
                self.patch.put(osc(i, o::RAND), 0.0);
            }
            for (name, at) in [("kParamFreqLo", o::FREQ_LO), ("kParamFreqHi", o::FREQ_HI)] {
                if let Some(hz) = param(&engine, name).num() {
                    self.patch.put(osc(i, at), spec::cutoff_knob(hz));
                }
            }

            let table = nest("WTOsc");
            if let Some(p) = table.get("relativePathToWT").text() {
                self.patch.waves[i] = Source::named(clean(p));
            } else if let Some(x) = audio(table.get("embedded_audio"), &table) {
                self.patch.waves[i] = Source { path: "Embedded table".into(), audio: Some(Arc::new(x)) };
            }
            for (k, c) in curves(table.get("flex")).into_iter().enumerate().take(2) {
                self.patch.remaps[i][k] = c;
            }

            // a filter of one point is none
            if let Some(c) = curves(nest("SpectralOsc").get("flex")).into_iter().next().filter(|c| c.points.len() > 1) {
                self.patch.masks[i] = c;
            }
            for (name, at) in [("kParamWarpMenu", o::WARP1), ("kParamWarpMenu2", o::WARP2)] {
                let w = Warp::at(self.patch.values[osc(i, at)]);
                let osc = ["A", "B", "C"][i];
                if w != Warp::Off && !w.suits(kind) {
                    self.note(format!("Warp \"{}\" of oscillator {osc} does nothing to a {} one here", w.show(), kind.show().to_lowercase()));
                }
                if let Some(t) = param(&engine, name).text().filter(|t| Warp::stands_in(t)) {
                    self.note(format!("Warp \"{}\" of oscillator {osc} plays as {}", t.trim_start_matches('k'), w.show()));
                }
            }

            for name in ["SampleOsc", "GranularOsc", "SpectralOsc"] {
                let sample = nest(name);
                let path = ["samplePath", "relativePathToSample", "samplePathRelative", "relativePath"].iter().find_map(|k| sample.get(k).text());
                let embedded = audio(sample.get("embedded_audio"), &sample).map(Arc::new);
                let wanted = kind != OscKind::Wavetable && kind != OscKind::Multisample && !engine.is_null() && engine == sample;
                if (path.is_some() || embedded.is_some()) && (self.patch.samples[i].is_empty() || wanted) {
                    let title = sample.get("embedded_audio").get("table_name").text().unwrap_or("Embedded sample");
                    self.patch.samples[i] = Source { path: path.map_or(title.to_string(), clean), audio: embedded };
                }
            }

            let multi = nest("MultiSampleOsc");
            let path = multi.get("sfzPathRelative").text().or(multi.get("sfzPath").text()).unwrap_or("");
            let sfz = multi.get("embedded_sfz").text().unwrap_or("");
            if !path.is_empty() || !sfz.is_empty() {
                let time = |k: &str| param(&multi, k).num();
                self.patch.multis[i] = Multi {
                    path: clean(path),
                    sfz: sfz.to_string(),
                    env: [time("kParamEnvAttack"), time("kParamEnvHold"), time("kParamEnvDecay"), time("kParamEnvSustain"), time("kParamEnvRelease")],
                    env_wins: param(&multi, "kParamEnvOverride").num().unwrap_or(0.0) > 0.5,
                    velocity: (param(&multi, "kParamVelTrackOverride").num().unwrap_or(0.0) > 0.5).then(|| param(&multi, "kParamVelTrack").num().unwrap_or(100.0)),
                    timbre: param(&multi, "kParamTimbreShift").num().unwrap_or(0.0),
                };
            }
        }

        let m = self.body.get("Oscillator3");
        let noise = m.get("NoiseOsc3");
        self.copy(m, NOISE_PARAMS, spec::NOISE);
        self.level(m, "kParamVolume", spec::NOISE + n::LEVEL);
        self.copy(noise, NOISE_PARAMS, spec::NOISE);
        let path = noise.get("relativePathToNoiseSample").text().unwrap_or("");
        let embedded = audio(noise.get("embedded_audio"), noise).map(Arc::new);
        if !path.is_empty() || embedded.is_some() {
            self.patch.noise = Source { path: clean(path), audio: embedded };
            if param(noise, "kParamNoiseType").is_null() {
                self.patch.put(spec::NOISE + n::KIND, NoiseKind::Sample.index() as f32);
            }
        }
        self.patch.values[spec::NOISE + n::LEVEL] *= self.white_trim();

        let m = self.body.get("Oscillator4");
        self.copy(m, SUB_PARAMS, spec::SUB);
        self.level(m, "kParamVolume", spec::SUB + s::LEVEL);
        self.copy(m.get("SubOsc4"), SUB_PARAMS, spec::SUB);
    }

    /// What the noise knob is turned by when Serum's White generator plays;
    /// see [`WHITE`].
    fn white_trim(&self) -> f32 {
        if NoiseKind::at(self.patch.values[spec::NOISE + n::KIND]) == NoiseKind::White { WHITE } else { 1.0 }
    }

    fn modules(&mut self) {
        for i in 0..spec::FILTERS {
            let m = self.body.get(&format!("VoiceFilter{i}"));
            self.copy(m, FILTER_PARAMS, filter(i, 0));
        }
        for i in 0..spec::ENVS {
            let m = self.body.get(&format!("Env{i}"));
            // the curves Serum means when it stores none
            for (at, bend) in [(e::CURVE_A, 40.0), (e::CURVE_D, 60.0), (e::CURVE_R, 60.0)] {
                self.patch.put(spec::env(i, at), bend);
            }
            self.copy(m, ENV_PARAMS, spec::env(i, 0));
        }
        for i in 0..spec::LFOS {
            let m = self.body.get(&format!("LFO{i}"));
            self.copy(m, LFO_PARAMS, lfo(i, 0));
            if let Some(c) = curve(m.get("curveData")) {
                self.patch.lfos[i].curve = c;
            }
            if let Some(c) = curve(m.get("pathData")) {
                self.patch.lfos[i].path = c.points.iter().map(|p| [p.x, p.y]).collect();
            }
        }
        for i in 0..spec::MACROS {
            let m = self.body.get(&format!("Macro{i}"));
            if let Some(v) = param(m, "kParamValue").num() {
                self.patch.put(spec::MACRO + i, v);
            }
            if let Some(t) = m.get("name").text() {
                self.patch.macros[i] = t.trim().to_string();
            }
        }
        for i in 0..spec::ZONES {
            let m = self.body.get(&format!("Oscillator{i}"));
            self.copy(m, ZONE_PARAMS, zone(i, 0));
            // untouched it says 126, and still plays the last key
            if self.patch.values[zone(i, z::KEY_HI)] == 126.0 {
                self.patch.put(zone(i, z::KEY_HI), 127.0);
            }
        }
        for i in 0..spec::SOURCES {
            let m = self.body.get(&format!("RoutingSlot{i}"));
            self.copy(m, ROUTE_PARAMS, route(i, 0));
        }
        let m = self.body.get("Global0");
        self.copy(m, GLOBAL_PARAMS, 0);
        self.level(m, "kParamMasterVolume", g::VOLUME);
        if let Some(v) = param(m, "kParamVoiceAmp").num() {
            // half way up is as loud as it was
            self.patch.put(g::AMP, v * 2.0);
        }
        if let Some(v) = param(m, "kParamModWheel").num() {
            self.patch.wheel = (v / 100.0).clamp(0.0, 1.0);
        }
        if let Some(v) = param(m, "kParamBendRangeDn").num() {
            self.patch.put(g::BEND_DOWN, v.abs());
        }
        self.copy(self.body.get("VoicePanel0"), PANEL_PARAMS, 0);
        for (k, name) in [("note", 0), ("velo", 1)] {
            if let Some(c) = curve(self.body.get("scalars").get(k)) {
                *if name == 0 { &mut self.patch.keys } else { &mut self.patch.velocity } = c;
            }
        }
    }

    fn arp(&mut self) {
        let m = self.body.get("Arp0");
        let id = param(m, "kParamActiveClipID").num().unwrap_or(0.0).clamp(0.0, 11.0) as usize;
        let clip = self.body.get(&format!("ArpClip{id}"));
        self.patch.put(spec::ARP + a::ON, param(m, "kParamEnabled").num().unwrap_or(0.0));
        if param(m, "kParamEnabled").num().unwrap_or(0.0) > 0.5 && param(clip, "kParamShape").is_null() {
            self.patch.put(spec::ARP + a::SHAPE, ArpShape::Up.index() as f32);
        }
        self.copy(m, &[("kParamKeyZoneMin", a::KEY_LO), ("kParamKeyZoneMax", a::KEY_HI)], spec::ARP);
        self.copy(clip, ARP_PARAMS, spec::ARP);
        let notes = clip.get("clip").get("notes");
        let mut out: Vec<ArpNote> = notes
            .list()
            .iter()
            .filter_map(|n| {
                Some(ArpNote {
                    start: n.get("timeStamp").num()?,
                    length: n.get("length").num().unwrap_or(0.25).max(0.01),
                    note: n.get("noteNum").num()? as i32 - 60,
                    velocity: n.get("velocity").num().map_or(1.0, |v| if v > 1.0 { v / 127.0 } else { v }),
                })
            })
            .take(512)
            .collect();
        out.sort_by(|a, b| a.start.total_cmp(&b.start));
        if !out.is_empty() {
            let end = out.iter().map(|n| n.start + n.length).fold(0.0, f32::max);
            self.patch.arp_beats = ["length", "loopLength", "clipLength"].iter().find_map(|k| clip.get("clip").get(k).num()).filter(|v| *v > 0.0).unwrap_or((end - 0.01).ceil().max(1.0)).min(64.0);
            self.patch.arp_notes = out;
        }
    }

    /// Loops of notes that Serum starts from the lowest octave of the keys.
    fn clips(&mut self) {
        let on = param(self.body.get("ClipPlayer0"), "kParamEnabled").num().unwrap_or(0.0) > 0.5;
        let n = (0..12).filter(|i| !self.body.get(&format!("MidiClip{i}")).get("clip").get("notes").list().is_empty()).count();
        if on && n > 0 {
            self.note(format!("{n} clip{} (note loops on the lowest keys) can't be started here yet; the keys play the sound", if n == 1 { "" } else { "s" }));
        }
    }

    fn racks(&mut self) {
        let mut uid = 1;
        for rack in 0..3 {
            let list = self.body.get(&format!("FXRack{rack}")).get("FX");
            for (pos, item) in list.list().iter().enumerate() {
                let known = item.map().iter().find_map(|(k, v)| FxKind::from_serum(k).map(|kind| (kind, v)));
                let kind = known.map(|(k, _)| k).or(item.get("type").num().and_then(|t| FxKind::ALL.get(t as usize).copied()).filter(|k| (*k as usize) < 16));
                // an unknown effect keeps its place, or the matrix would aim at
                // its neighbour
                let Some(kind) = kind else {
                    let mut m = Module::new(FxKind::Utility, uid);
                    m.on = false;
                    self.patch.racks[rack].push(m);
                    uid += 1;
                    self.note(format!("Effect {} of rack {} isn't known", pos + 1, rack + 1));
                    continue;
                };
                let body = known.map_or(&Value::Null, |(_, v)| v);
                let mut m = Module::new(kind, uid);
                uid += 1;
                fx_values(kind, body, &mut m, &mut self.notes);
                self.patch.racks[rack].push(m);
            }
        }
    }

    /// The parameter a matrix line points at.
    fn dest(&mut self, module: &str, id: usize, name: &str) -> Option<Dest> {
        let at = |table: &[(&str, usize)], base: usize| field(table, name).map(|i| Dest::Param(base + i));
        if module.starts_with("FX") {
            let (rack, pos) = (id / 100, id % 100);
            let m = self.patch.racks.get(rack)?.get(pos)?;
            return Some(Dest::Fx { uid: m.uid, param: m.kind.params().iter().position(|p| p.serum == name)? });
        }
        match module {
            "Oscillator" if id < 3 => at(OSC_PARAMS, osc(id, 0)),
            "Oscillator" if id == 3 => at(NOISE_PARAMS, spec::NOISE),
            "Oscillator" if id == 4 => at(SUB_PARAMS, spec::SUB),
            "WTOsc" | "SampleOsc" | "MultiSampleOsc" | "GranularOsc" | "SpectralOsc" if id < 3 => {
                // lines of an engine the slot isn't playing do nothing
                let kind = OscKind::at(self.patch.values[osc(id, o::KIND)]);
                let playing = matches!(
                    (module, kind),
                    ("WTOsc", OscKind::Wavetable) | ("SampleOsc", OscKind::Sample) | ("MultiSampleOsc", OscKind::Multisample) | ("GranularOsc", OscKind::Granular) | ("SpectralOsc", OscKind::Spectral)
                );
                playing.then(|| at(ENGINE_PARAMS, osc(id, 0)).or(at(OSC_PARAMS, osc(id, 0)))).flatten()
            }
            "NoiseOsc" => at(NOISE_PARAMS, spec::NOISE),
            "SubOsc" => at(SUB_PARAMS, spec::SUB),
            "VoiceFilter" | "Filter" if id < 2 => at(FILTER_PARAMS, filter(id, 0)),
            "Env" if id < 4 => at(ENV_PARAMS, spec::env(id, 0)),
            "LFO" if id < 10 => at(LFO_PARAMS, lfo(id, 0)),
            "Macro" if id < 8 => Some(Dest::Param(spec::MACRO + id)),
            "RoutingSlot" if id < 7 => at(ROUTE_PARAMS, route(id, 0)),
            "Global" if name == "kParamMasterTuning" => Some(Dest::Param(spec::EXTRA + x::PITCH)),
            "Global" => at(GLOBAL_PARAMS, 0),
            "VoicePanel" => at(PANEL_PARAMS, 0),
            "Arp" | "ArpClip" => at(ARP_PARAMS, spec::ARP),
            "ModSlot" if id < spec::SLOTS && name == "kParamAmount" => Some(Dest::Param(spec::AMOUNT + id)),
            _ => None,
        }
    }

    fn matrix(&mut self) {
        for i in 0..spec::SLOTS {
            let m = self.body.get(&format!("ModSlot{i}")).clone();
            let Some(module) = m.get("destModuleTypeString").text() else { continue };
            let name = m.get("destModuleParamName").text().unwrap_or("");
            let id = m.get("destModuleID").num().unwrap_or(0.0).max(0.0) as usize;
            let src = m.get("source").floats();
            let src: Vec<Src> = src.iter().map(|v| Src(if (0.0..Src::COUNT as f32).contains(v) { *v as u8 } else { 0 })).collect();
            let Some(first) = src.first().copied().filter(|s| *s != Src::NONE) else { continue };
            let Some(dest) = self.dest(module, id, name) else {
                self.note(format!("Matrix line {} ({} of {}) has no counterpart", i + 1, name.trim_start_matches("kParam"), module));
                continue;
            };
            let num = |k: &str| param(&m, k).num().unwrap_or(0.0);
            let flex = m.get("flex").list();
            let shape = |k: usize, flag: &str| (num(flag) > 0.5).then(|| flex.get(k).and_then(curve)).flatten().filter(|c| !c.is_line());
            let slot = Slot {
                src: first,
                aux: src.get(1).copied().unwrap_or(Src::NONE),
                aux_inverted: num("kParamAuxInverted") > 0.5,
                dest,
                bipolar: num("kParamBipolar") > 0.5,
                off: num("kParamBypass") > 0.5,
                curve: (num("kParamCurveIn") / 100.0).clamp(-1.0, 1.0),
                aux_curve: (num("kParamAuxCurve") / 100.0).clamp(-1.0, 1.0),
                shape: shape(0, "kParamMainCurveData"),
                aux_shape: shape(1, "kParamAuxCurveData"),
                rise: (num("kParamSmoothRise") / 100.0).clamp(0.0, 1.0),
                fall: (num("kParamSmoothFall") / 100.0).clamp(0.0, 1.0),
            };
            let trim = if dest == Dest::Param(spec::NOISE + n::LEVEL) { self.white_trim() } else { 1.0 };
            let out = param(&m, "kParamOut").num().map_or(1.0, |v| v / 100.0);
            self.patch.put(spec::AMOUNT + i, num("kParamAmount") * out * trim);
            self.patch.slots[i] = slot;
        }
    }
}

/// An effect's values, with the few that are stored in another unit.
fn fx_values(kind: FxKind, body: &Value, m: &mut Module, notes: &mut Vec<String>) {
    for (name, v) in params(body) {
        match name.as_str() {
            "kParamEnable" => m.on = v.num().unwrap_or(1.0) > 0.5,
            "kParamModuleCount1" => m.branches[0] = v.num().unwrap_or(0.0).clamp(0.0, 32.0) as u8,
            "kParamModuleCount2" => m.branches[1] = v.num().unwrap_or(0.0).clamp(0.0, 32.0) as u8,
            "kParamModuleCount3" => m.branches[2] = v.num().unwrap_or(0.0).clamp(0.0, 32.0) as u8,
            _ => {
                let Some(i) = kind.params().iter().position(|p| p.serum == name) else { continue };
                let spec = &kind.params()[i].spec;
                let x = match (spec.show, v.text()) {
                    (Show::Choice(names), Some(t)) => match choice(names, t) {
                        Some(c) => c as f32,
                        None => {
                            notes.push(format!("{} type \"{}\" isn't known", kind.name(), t.trim_start_matches('k')));
                            continue;
                        }
                    },
                    _ => match v.num() {
                        Some(x) => x,
                        None => continue,
                    },
                };
                // a ratio of 4 is three quarters of the way to a limiter
                let x = if kind == FxKind::Compressor && i == fx::comp::RATIO { 1.0 - 1.0 / x.max(1.0) } else { x };
                m.values[i] = x.clamp(spec.min, spec.max);
            }
        }
    }
    match kind {
        FxKind::Reverb if m.values[fx::reverb::KIND].round() != 0.0 => {
            // only the plate has a width; elsewhere the field is something else
            m.values[fx::reverb::WIDTH] = 100.0;
        }
        FxKind::Distortion => {
            for (k, c) in curves(body.get("flex")).into_iter().enumerate().take(2) {
                m.shapers[k] = c;
            }
        }
        FxKind::Convolve => {
            let path = body.get("relativePathToIR").text().unwrap_or("");
            m.values[fx::conv::GAIN] += IMPULSE;
            m.impulse = Source { path: clean(path), audio: audio(body.get("embedded_audio"), body).map(Arc::new) };
        }
        _ => {}
    }
}

/// Paths come with either slash, sometimes with one in front.
fn clean(p: &str) -> String {
    let p = p.replace('\\', "/");
    let absolute = p.as_bytes().get(1) == Some(&b':') || p.starts_with("//");
    if absolute {
        p
    } else {
        p.trim_start_matches('/').to_string()
    }
}

/// Points as Serum draws them: from the top down, so 1 is the bottom.
fn curve(v: &Value) -> Option<Curve> {
    let (x, y, c) = (v.get("xVals").floats(), v.get("yVals").floats(), v.get("curveVals").floats());
    if x.is_empty() || y.len() < x.len() {
        return None;
    }
    let mut points: Vec<Point> = Vec::with_capacity(x.len());
    for i in 0..x.len().min(4096) {
        let last = points.last().map_or(0.0, |p| p.x);
        points.push(Point { x: x[i].clamp(last, 1.0), y: (1.0 - y[i]).clamp(0.0, 1.0), bend: (c.get(i).copied().unwrap_or(0.5) - 0.5).clamp(-0.5, 0.5) });
    }
    Some(Curve { points })
}

/// One curve, or a list of them.
fn curves(v: &Value) -> Vec<Curve> {
    match v {
        Value::Map(_) => curve(v).into_iter().collect(),
        _ => v.list().iter().filter_map(curve).collect(),
    }
}

/// Audio stored in the preset itself.
fn audio(v: &Value, module: &Value) -> Option<Audio> {
    let data = v.get("data");
    let channels: Vec<Vec<f32>> = match data {
        Value::Floats(l) => vec![l.clone()],
        _ => data.list().iter().map(|c| c.floats()).filter(|c| !c.is_empty()).take(2).collect(),
    };
    let len = channels.iter().map(|c| c.len()).min()?;
    let rate = v.get("sampleRate").num().or(module.get("sampleRate").num()).unwrap_or(44100.0).clamp(1000.0, 768000.0);
    let root = module.get("baseNote").num().filter(|n| (0.0..=127.0).contains(n));
    let fix = |mut c: Vec<f32>| {
        c.truncate(len);
        c.iter_mut().filter(|x| !x.is_finite()).for_each(|x| *x = 0.0);
        c
    };
    Some(Audio { rate, channels: channels.into_iter().map(fix).collect(), looped: None, root })
}

fn read(body: &Value) -> (Patch, Vec<String>) {
    let mut r = Reader { body, patch: Patch::default(), notes: Vec::new() };
    r.oscillators();
    r.modules();
    r.arp();
    r.clips();
    r.racks();
    r.matrix();
    (r.patch, r.notes)
}

/// Reads a `.SerumPreset`.
pub fn import(bytes: &[u8]) -> Result<Imported, String> {
    let f = file::open(bytes)?;
    let kind = f.header.get("fileType").and_then(|v| v.as_str()).unwrap_or("SerumPreset");
    if kind != "SerumPreset" {
        return Err(format!("this is a {kind} file, not a preset"));
    }
    let (mut patch, notes) = read(&f.body);
    let text = |k: &str| f.header.get(k).and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    patch.name = text("presetName");
    patch.author = text("presetAuthor");
    patch.about = text("presetDescription");
    patch.tags = f.header.get("tags").and_then(|t| t.as_array()).map(|t| t.iter().filter_map(|x| x.as_str()).map(String::from).collect()).unwrap_or_default();
    Ok(Imported { patch, notes })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_cleaned() {
        assert_eq!(clean("/S2 Tables\\Analog\\x.wav"), "S2 Tables/Analog/x.wav");
        assert_eq!(clean("F:\\SAMPLES\\a.wav"), "F:/SAMPLES/a.wav");
    }

    #[test]
    fn wrong_files_are_refused() {
        assert!(import(b"").is_err());
        assert!(import(b"XferJson\0").is_err());
        assert!(import(b"XferJson\0\x02\0\0\0\0\0\0\0{}\0\0\0\0\0\0\0\0junk").is_err());
        assert!(import(&[b"XferJson\0".as_slice(), &[0xff; 8]].concat()).is_err());
    }

    #[test]
    fn a_spectral_oscillator_comes_over() {
        let map = |l: Vec<(&str, Value)>| Value::Map(l.into_iter().map(|(k, v)| (k.to_string(), v)).collect());
        let text = |t: &str| Value::Text(t.into());
        let flex = map(vec![("xVals", Value::Floats(vec![0.0, 0.5, 1.0])), ("yVals", Value::Floats(vec![1.0, 0.0, 1.0])), ("curveVals", Value::Floats(vec![0.5; 3]))]);
        let engine = map(vec![
            (
                "plainParams",
                map(vec![
                    ("kParamWarpMenu", text("kMask_NOISE")),
                    ("kParamWarp", Value::Float(0.6)),
                    ("kParamWarpMenu2", text("kPeakOctaveUp")),
                    ("kParamFreqLo", Value::Float(200.0)),
                    ("kParamSpecFltShift", Value::Float(-25.0)),
                ]),
            ),
            ("flex", flex),
            ("samplePath", text("Tonal\\Bell.wav")),
        ]);
        let osc0 = map(vec![("plainParams", map(vec![("kParamType", text("kOsc_Spectral")), ("kParamScanRate", Value::Float(50.0))])), ("SpectralOsc0", engine)]);
        let bent = map(vec![("plainParams", map(vec![("kParamWarpMenu", text("kBendPos"))]))]);
        let osc1 = map(vec![("plainParams", map(vec![("kParamType", text("kOsc_Sample"))])), ("SampleOsc1", bent)]);
        let (p, notes) = read(&map(vec![("Oscillator0", osc0), ("Oscillator1", osc1)]));
        let v = |k: usize| p.values[osc(0, k)];
        assert_eq!(OscKind::at(v(o::KIND)), OscKind::Spectral);
        assert_eq!((Warp::at(v(o::WARP1)), v(o::AMT1)), (Warp::MaskNoise, 0.6));
        assert_eq!((v(o::SCAN), v(o::SFLT_SHIFT)), (50.0, -25.0));
        assert!((spec::cutoff_hz(v(o::FREQ_LO)) - 200.0).abs() < 1.0);
        assert_eq!(p.samples[0].path, "Tonal/Bell.wav");
        assert_eq!([0.0, 0.5, 1.0].map(|x| p.masks[0].at(x)), [0.0, 1.0, 0.0]);
        assert_eq!(Patch::from_json(&p.to_json()).unwrap().masks, p.masks);
        assert!(notes.iter().any(|n| n.contains("PeakOctaveUp")) && notes.iter().any(|n| n.contains("Bend +")), "{notes:?}");
    }

    /// What Serum's own window shows: an untouched oscillator reads 75% and
    /// -5 dB, one stored as 0.75 reads 87% and -2.5 dB, the untouched master
    /// 50% and -9 dB. The other numbers were set by dragging knobs, which move
    /// in steps of 1/228.
    #[test]
    fn levels_read_as_in_serum() {
        let map = |l: Vec<(&str, Value)>| Value::Map(l.into_iter().map(|(k, v)| (k.to_string(), v)).collect());
        let module = |name: &str, v: f64| map(vec![("plainParams", map(vec![(name, Value::Float(v))]))]);
        let volume = |v: f64| module("kParamVolume", v);
        let body = |master: Value| {
            map(vec![("Oscillator1", volume(0.75)), ("Oscillator2", volume(0.0)), ("Oscillator3", volume(0.008483379284678403)), ("Oscillator4", volume(0.355801772689702)), ("Global0", master)])
        };
        let (p, notes) = read(&body(module("kParamMasterVolume", 0.10251231181526155)));
        let shown = |i: usize| spec::specs()[i].format(p.values[i]);
        assert_eq!(shown(osc(0, o::LEVEL)), "-5.0 dB");
        assert_eq!(shown(osc(1, o::LEVEL)), "-2.5 dB");
        assert!((p.values[osc(1, o::LEVEL)] - 0.87).abs() < 0.005);
        assert_eq!(p.values[osc(2, o::LEVEL)], 0.0);
        for (at, steps) in [(spec::NOISE + n::LEVEL, 21.0 * WHITE), (spec::SUB + s::LEVEL, 136.0), (g::VOLUME, 73.0)] {
            assert!((p.values[at] * 228.0 - steps).abs() < 0.005, "{} instead of {steps}", p.values[at] * 228.0);
        }
        assert_eq!(shown(g::VOLUME), "-14.8 dB");
        let (p, _) = read(&body(module("kParamVoiceAmp", 0.5)));
        assert_eq!(spec::specs()[g::VOLUME].format(p.values[g::VOLUME]), "-9.0 dB");
        assert_eq!(p.values[g::AMP], spec::specs()[g::AMP].default);
        assert_eq!([e::CURVE_A, e::CURVE_D, e::CURVE_R].map(|k| p.values[spec::env(0, k)]), [40.0, 60.0, 60.0]);
        assert!(notes.is_empty(), "{notes:?}");
    }

    /// White comes in quieter, along with what the matrix adds to it; the
    /// other kinds keep their knob.
    #[test]
    fn white_noise_is_trimmed() {
        let map = |l: Vec<(&str, Value)>| Value::Map(l.into_iter().map(|(k, v)| (k.to_string(), v)).collect());
        let text = |t: &str| Value::Text(t.to_string());
        for (kind, trim) in [("White", WHITE), ("Pink", 1.0)] {
            let noise = map(vec![
                ("plainParams", map(vec![("kParamVolume", Value::Float(0.25))])),
                ("NoiseOsc3", map(vec![("plainParams", map(vec![("kParamNoiseType", text(kind))]))])),
            ]);
            let line = map(vec![
                ("destModuleTypeString", text("Oscillator")),
                ("destModuleID", Value::Float(3.0)),
                ("destModuleParamName", text("kParamVolume")),
                ("source", Value::List(vec![Value::Float(2.0), Value::Float(27.0)])),
                ("plainParams", map(vec![("kParamAmount", Value::Float(50.0))])),
            ]);
            let (p, _) = read(&map(vec![("Oscillator3", noise), ("ModSlot0", line)]));
            assert!((p.values[spec::NOISE + n::LEVEL] - 0.5 * trim).abs() < 1e-5, "{kind}");
            assert!((p.values[spec::AMOUNT] - 50.0 * trim).abs() < 1e-4, "{kind}");
        }
    }

    /// Rules found by reading Serum's own factory presets.
    #[test]
    fn pitch_modes_zones_and_routes_come_over() {
        let map = |l: Vec<(&str, Value)>| Value::Map(l.into_iter().map(|(k, v)| (k.to_string(), v)).collect());
        let text = |t: &str| Value::Text(t.to_string());
        let f = Value::Float;
        let module = |l: Vec<(&str, Value)>| map(vec![("plainParams", map(l))]);
        let ratio = module(vec![("kParamPitchMode", text("Ratio")), ("kParamPitchRatio", f(2.0)), ("kParamHzOffset", f(3.5)), ("kParamKeyZoneMin", f(36.0)), ("kParamVelocityZoneMax", f(90.0))]);
        let harmonic = module(vec![("kParamPitchMode", text("Harmonics")), ("kParamPitch", f(3.0))]);
        let grains = map(vec![("plainParams", map(vec![("kParamType", text("kOsc_Granular"))])), ("GranularOsc2", module(vec![("kParamDensity", f(20.0))]))]);
        let line = |out: f64| {
            map(vec![
                ("destModuleTypeString", text("Oscillator")),
                ("destModuleID", f(0.0)),
                ("destModuleParamName", text("kParamPan")),
                ("source", Value::List(vec![f(2.0), f(27.0)])),
                ("plainParams", map(vec![("kParamAmount", f(50.0)), ("kParamOut", f(out))])),
            ])
        };
        let (p, notes) = read(&map(vec![
            ("Oscillator0", ratio),
            ("Oscillator1", harmonic),
            ("Oscillator2", grains),
            ("RoutingSlot1", module(vec![("kParamViaEnv1", f(0.0))])),
            ("Global0", module(vec![("kParamModWheel", f(25.0))])),
            ("ModSlot0", line(50.0)),
        ]));
        let v = &p.values;
        assert!((v[osc(0, o::COARSE)] - 19.02).abs() < 0.01, "three to one: {}", v[osc(0, o::COARSE)]);
        assert_eq!(v[osc(0, o::HZ)], 3.5);
        assert_eq!([z::KEY_LO, z::VEL_HI].map(|k| v[zone(0, k)]), [36.0, 90.0]);
        assert_eq!(v[osc(1, o::COARSE)], 24.0);
        assert_eq!(v[osc(2, o::DENSITY)], 20.0);
        assert_eq!([0, 1].map(|i| v[route(i, r::ENV)]), [1.0, 0.0]);
        assert_eq!((p.wheel, v[spec::AMOUNT]), (0.25, 25.0));
        assert!(notes.is_empty(), "{notes:?}");
    }

    /// Reads every preset under `$PADISAH_SERUM_CORPUS` (not part of the
    /// repository) and reports what had no counterpart.
    #[test]
    fn corpus() {
        let Ok(dir) = std::env::var("PADISAH_SERUM_CORPUS") else { return };
        let mut dirs = vec![std::path::PathBuf::from(dir)];
        let (mut n, mut notes) = (0, std::collections::BTreeMap::new());
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|e| e == "SerumPreset") {
                    let i = import(&std::fs::read(&p).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
                    let back = Patch::from_json(&i.patch.to_json()).unwrap();
                    assert_eq!(back.values, i.patch.values, "{}", p.display());
                    assert_eq!(back.slots, i.patch.slots, "{}", p.display());
                    n += 1;
                    for t in i.notes {
                        *notes.entry(t).or_insert(0) += 1;
                    }
                }
            }
        }
        println!("{n} presets");
        for (t, c) in notes {
            println!("{c:5} {t}");
        }
        assert!(n > 0);
    }
}
