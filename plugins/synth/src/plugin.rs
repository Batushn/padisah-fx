//! The CLAP/VST3 instrument around [`crate::engine`].

use crate::engine::{Synth, Transport};
use crate::link::Link;
use crate::patch::Patch;
use crate::spec::{self, o, COUNT, OSCS};
use nih_plug::params::persist;
use nih_plug::prelude::*;
use nih_plug_egui::EguiState;
use std::collections::BTreeMap;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;

/// The host's parameters: the entries of [`spec::specs`] as knob positions,
/// so automation moves every control evenly.
pub struct SynthParams {
    pub editor_state: Arc<EguiState>,
    pub list: Vec<FloatParam>,
    pub link: Arc<Link>,
}

impl Default for SynthParams {
    fn default() -> Self {
        let list = spec::specs()
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let p = FloatParam::new(s.name.clone(), s.norm(s.default), FloatRange::Linear { min: 0.0, max: 1.0 })
                    .with_value_to_string(Arc::new(move |n| {
                        let s = &spec::specs()[i];
                        s.format(s.value(n))
                    }))
                    .with_string_to_value(Arc::new(move |t| {
                        let s = &spec::specs()[i];
                        s.parse(t).map(|v| s.norm(v))
                    }));
                if s.step {
                    p.with_step_size(1.0 / (s.max - s.min))
                } else {
                    p
                }
            })
            .collect();
        Self { editor_state: EguiState::from_size(crate::editor::WIDTH, crate::editor::HEIGHT), list, link: Arc::new(Link::default()) }
    }
}

impl SynthParams {
    /// A knob's value in its own units.
    pub fn value(&self, i: usize) -> f32 {
        spec::specs()[i].value(self.list[i].value())
    }

    /// The patch with the knobs where they are now.
    pub fn patch(&self) -> Patch {
        let mut p = self.link.patch();
        p.wheel = self.link.wheel();
        for (i, (v, s)) in p.values.iter_mut().zip(spec::specs()).enumerate() {
            // only what moved, so the rest keeps its exact numbers
            if (s.norm(*v) - self.list[i].value()).abs() > 1e-6 {
                *v = self.value(i);
            }
        }
        p
    }
}

/// The part of the synth a parameter belongs to.
pub fn section(i: usize) -> &'static str {
    if i < spec::OSC {
        "Global"
    } else if i < spec::NOISE {
        ["Osc A", "Osc B", "Osc C"][(i - spec::OSC) / o::LEN]
    } else if i < spec::SUB {
        "Noise"
    } else if i < spec::FILTER {
        "Sub"
    } else if i < spec::ENV {
        ["Filter 1", "Filter 2"][(i - spec::FILTER) / spec::f::LEN]
    } else if i < spec::LFO {
        "Envelopes"
    } else if i < spec::MACRO {
        "LFOs"
    } else if i < spec::ROUTE {
        "Macros"
    } else if i < spec::ARP {
        "Routing"
    } else if i < spec::EXTRA {
        "Arp"
    } else if i < spec::ZONE {
        "Morph"
    } else if i < spec::AMOUNT {
        "Keys"
    } else {
        "Matrix"
    }
}

// SAFETY: the pointers are into `list`, which is never touched after it is
// made and lives as long as this object.
unsafe impl Params for SynthParams {
    fn param_map(&self) -> Vec<(String, ParamPtr, String)> {
        // the macros first: they are what people automate
        let macros = spec::MACRO..spec::MACRO + spec::MACROS;
        macros.clone().chain((0..COUNT).filter(|i| !macros.contains(i))).map(|i| (spec::specs()[i].id.clone(), self.list[i].as_ptr(), section(i).to_string())).collect()
    }

    fn serialize_fields(&self) -> BTreeMap<String, String> {
        let mut m = BTreeMap::new();
        if let Ok(s) = persist::serialize_field(&*self.editor_state) {
            m.insert("editor-state".to_string(), s);
        }
        m.insert("patch".to_string(), self.patch().to_json());
        m.insert("fine".to_string(), self.link.fine.load(Relaxed).to_string());
        m
    }

    fn deserialize_fields(&self, saved: &BTreeMap<String, String>) {
        if let Some(s) = saved.get("editor-state") {
            if let Ok(s) = persist::deserialize_field::<EguiState>(s) {
                persist::PersistentField::set(&self.editor_state, s);
            }
        }
        if let Some(Ok(f)) = saved.get("fine").map(|f| f.parse()) {
            self.link.fine.store(f, Relaxed);
        }
        if let Some(Ok(p)) = saved.get("patch").map(|p| Patch::from_json(p)) {
            self.link.set_wheel(p.wheel);
            self.link.restore(p);
        }
    }
}

pub struct PadisahSynth {
    params: Arc<SynthParams>,
    synth: Option<Synth>,
    /// Knob positions as last seen, to spot what moved.
    last: Vec<f32>,
    keys: [u8; 128],
    /// Where the engine has the wheels.
    bend: f32,
    wheel: f32,
    old: Option<(Box<crate::program::Program>, Option<Vec<f32>>)>,
    /// Samples since the last sound.
    quiet: u32,
    /// The host is writing a file and has all the time it wants.
    offline: bool,
    #[cfg(feature = "standalone")]
    demo: Option<Demo>,
}

impl Default for PadisahSynth {
    fn default() -> Self {
        Self {
            params: Arc::new(SynthParams::default()),
            synth: None,
            last: vec![f32::NAN; COUNT],
            keys: [0; 128],
            bend: 0.0,
            wheel: 0.0,
            old: None,
            quiet: 0,
            offline: false,
            #[cfg(feature = "standalone")]
            demo: Demo::from_env(),
        }
    }
}

/// Standalone development only: `PFX_DEMO_NOTES="48:0:0.5 55:0.5:0.5"` loops
/// these notes (key, start and length in seconds) for screenshots.
#[cfg(feature = "standalone")]
struct Demo {
    events: Vec<(usize, u8, bool)>,
    len: usize,
    at: usize,
}

#[cfg(feature = "standalone")]
impl Demo {
    fn from_env() -> Option<Self> {
        let text = std::env::var("PFX_DEMO_NOTES").ok()?;
        let mut events = Vec::new();
        let mut len = 0;
        for n in text.split_whitespace() {
            let v: Vec<f32> = n.split(':').filter_map(|x| x.parse().ok()).collect();
            let [key, start, length] = v[..] else { continue };
            let at = |s: f32| (s * 48000.0) as usize;
            events.push((at(start), key as u8, true));
            events.push((at(start + length), key as u8, false));
            len = len.max(at(start + length) + 1);
        }
        events.sort();
        (!events.is_empty()).then_some(Self { events, len, at: 0 })
    }
}

impl PadisahSynth {
    /// Picks up edits: a new program, moved knobs, the editor's keyboard.
    fn update(&mut self) {
        let Some(s) = &mut self.synth else { return };
        let link = &self.params.link;
        if let Some(old) = self.old.take() {
            self.old = link.discard(old).err();
        }
        if self.old.is_none() {
            if let Some(n) = link.take_next() {
                let old = s.swap(n.program, n.values.is_some());
                if let Some(v) = &n.values {
                    for (i, v) in v.iter().enumerate() {
                        s.jump(i, *v);
                    }
                    link.loading.store(false, Relaxed);
                }
                self.old = link.discard((old, n.values)).err();
            }
        }
        if !link.loading.load(Relaxed) {
            let specs = spec::specs();
            for (i, (p, last)) in self.params.list.iter().zip(&mut self.last).enumerate() {
                let n = p.value();
                if n != *last {
                    let v = specs[i].value(n);
                    s.set(i, v);
                    link.keep(i, v);
                    // what an oscillator plays decides what has to be loaded
                    let k = i.wrapping_sub(spec::OSC);
                    if k < OSCS * o::LEN && matches!(k % o::LEN, o::ON | o::KIND) && !last.is_nan() {
                        link.mark_stale();
                    }
                    *last = n;
                }
            }
        }
        s.set_fine(self.offline || link.fine.load(Relaxed));
        if link.panic.swap(false, Relaxed) {
            s.silence();
        }
        // the editor's wheels
        let (bend, wheel) = (link.bend(), link.wheel());
        if bend != self.bend {
            s.bend(0, bend);
            self.bend = bend;
        }
        if wheel != self.wheel {
            s.wheel(wheel);
            self.wheel = wheel;
        }
        for (k, (now, was)) in link.keys.iter().zip(&mut self.keys).enumerate() {
            let now = now.load(Relaxed);
            if now != *was {
                if now > 0 {
                    s.note_on(k as u8, 0, -2, now as f32 / 127.0);
                } else {
                    s.note_off(k as u8, 0, -2, 0.0);
                }
                *was = now;
            }
        }
    }
}

fn event(s: &mut Synth, link: &Link, e: NoteEvent<()>) {
    let id = |v: Option<i32>| v.unwrap_or(-1);
    match e {
        NoteEvent::NoteOn { note, .. } => link.seen.held[note as usize & 127].store(1, Relaxed),
        NoteEvent::NoteOff { note, .. } | NoteEvent::Choke { note, .. } => link.seen.held[note as usize & 127].store(0, Relaxed),
        NoteEvent::MidiPitchBend { channel: 0, value, .. } => link.set_bend(value * 2.0 - 1.0),
        NoteEvent::MidiCC { cc: control_change::MODULATION_MSB, value, .. } => link.set_wheel(value),
        _ => {}
    }
    match e {
        NoteEvent::NoteOn { voice_id, channel, note, velocity, .. } => s.note_on(note, channel, id(voice_id), velocity),
        NoteEvent::NoteOff { voice_id, channel, note, velocity, .. } => s.note_off(note, channel, id(voice_id), velocity),
        NoteEvent::Choke { voice_id, channel, note, .. } => s.note_off(note, channel, id(voice_id), 1.0),
        NoteEvent::PolyPressure { voice_id, note, pressure, .. } => s.expression(note, id(voice_id), |v| v.pressure = pressure),
        NoteEvent::PolyVolume { voice_id, note, gain, .. } => s.expression(note, id(voice_id), |v| v.gain = gain),
        NoteEvent::PolyPan { voice_id, note, pan, .. } => s.expression(note, id(voice_id), |v| v.pan = pan),
        NoteEvent::PolyTuning { voice_id, note, tuning, .. } => s.expression(note, id(voice_id), |v| v.tuning = tuning),
        NoteEvent::PolyBrightness { voice_id, note, brightness, .. } => s.expression(note, id(voice_id), |v| v.bright = brightness),
        NoteEvent::MidiChannelPressure { channel, pressure, .. } => s.pressure(channel, pressure),
        NoteEvent::MidiPitchBend { channel, value, .. } => s.bend(channel, value * 2.0 - 1.0),
        NoteEvent::MidiCC { channel, cc, value, .. } => match cc {
            control_change::MODULATION_MSB => s.wheel(value),
            control_change::DAMPER_PEDAL => s.sustain(value >= 0.5),
            74 => s.slide(channel, value),
            control_change::ALL_SOUND_OFF | control_change::ALL_NOTES_OFF => {
                link.seen.held.iter().for_each(|h| h.store(0, Relaxed));
                if cc == control_change::ALL_SOUND_OFF {
                    s.silence();
                } else {
                    s.release_all();
                }
            }
            _ => {}
        },
        _ => {}
    }
}

impl Plugin for PadisahSynth {
    const NAME: &'static str = "Padisah Synth";
    const VENDOR: &'static str = "Padisah FX";
    const URL: &'static str = env!("CARGO_PKG_HOMEPAGE");
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout { main_input_channels: None, main_output_channels: NonZeroU32::new(2), ..AudioIOLayout::const_default() }];
    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        crate::editor::create(self.params.clone())
    }

    fn initialize(&mut self, _layout: &AudioIOLayout, config: &BufferConfig, _context: &mut impl InitContext<Self>) -> bool {
        let link = &self.params.link;
        link.start();
        link.restore(self.params.patch());
        let program = link.program_now(config.sample_rate);
        let mut s = Synth::new(config.sample_rate, program);
        for (i, last) in self.last.iter_mut().enumerate() {
            *last = self.params.list[i].value();
            s.jump(i, self.params.value(i));
        }
        self.offline = config.process_mode == ProcessMode::Offline;
        s.set_fine(self.offline || link.fine.load(Relaxed));
        self.synth = Some(s);
        // the new engine's wheels are at rest
        (self.bend, self.wheel) = (0.0, 0.0);
        true
    }

    fn reset(&mut self) {
        if let Some(s) = &mut self.synth {
            s.silence();
        }
        self.keys = [0; 128];
        self.params.link.seen.held.iter().for_each(|h| h.store(0, Relaxed));
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        self.update();
        let Some(s) = &mut self.synth else { return ProcessStatus::Normal };
        let t = context.transport();
        s.set_transport(Transport { tempo: t.tempo.unwrap_or(120.0) as f32, beat: if t.playing { t.pos_beats() } else { None }, playing: t.playing });
        let len = buffer.samples();
        let out = buffer.as_slice();
        let (l, r) = out.split_at_mut(1);
        let (l, r) = (&mut *l[0], &mut *r[0]);
        let mut at = 0;
        let mut next = context.next_event();
        while at < len {
            while let Some(e) = next {
                if e.timing() as usize > at {
                    break;
                }
                event(s, &self.params.link, e);
                next = context.next_event();
            }
            #[allow(unused_mut)]
            let mut end = next.map_or(len, |e| (e.timing() as usize).min(len));
            #[cfg(feature = "standalone")]
            if let Some(d) = &mut self.demo {
                for e in d.events.iter().filter(|e| e.0 >= d.at && e.0 < d.at + end - at) {
                    self.params.link.seen.held[e.1 as usize & 127].store(e.2 as u8, Relaxed);
                    if e.2 {
                        s.note_on(e.1, 0, -3, 0.8);
                    } else {
                        s.note_off(e.1, 0, -3, 0.0);
                    }
                }
                d.at += end - at;
                if d.at >= d.len {
                    d.at = 0;
                }
            }
            end = end.max(at + 1).min(len);
            s.process(&mut l[at..end], &mut r[at..end]);
            at = end;
        }
        while let Some(e) = next {
            event(s, &self.params.link, e);
            next = context.next_event();
        }

        let link = &self.params.link;
        let seen = &link.seen;
        if self.params.editor_state.is_open() {
            let gl = s.glimpse();
            seen.show(&gl);
            seen.write_scope(l, r);
            s.show_moves(|i, v| seen.moved[i].store(v.to_bits(), Relaxed), |i, v| seen.fx_moved[i].store(v.to_bits(), Relaxed));
            seen.pitch.store(s.pitch_hz().to_bits(), Relaxed);
        }
        if s.is_sounding() || l.iter().chain(&*r).any(|x| x.abs() > 1e-5) {
            self.quiet = 0;
        } else {
            self.quiet = self.quiet.saturating_add(len as u32);
        }
        // long delays may be quiet for a while and then speak again
        if self.quiet < (s.rate() * 8.0) as u32 {
            ProcessStatus::KeepAlive
        } else {
            ProcessStatus::Normal
        }
    }
}

impl ClapPlugin for PadisahSynth {
    const CLAP_ID: &'static str = "com.padisah.fx.synth";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Wavetable, sample and granular synthesizer that opens Serum 2 presets");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::Instrument, ClapFeature::Synthesizer, ClapFeature::Sampler, ClapFeature::Granular, ClapFeature::Stereo];
}

impl Vst3Plugin for PadisahSynth {
    const VST3_CLASS_ID: [u8; 16] = *b"PadisahFxSynth01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth, Vst3SubCategory::Sampler];
}

nih_export_clap!(PadisahSynth);
nih_export_vst3!(PadisahSynth);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_survives_a_round_trip() {
        let a = SynthParams::default();
        a.link.restore({
            let mut p = Patch { name: "Test".into(), ..Patch::default() };
            p.add_fx(0, crate::fx::spec::FxKind::Reverb);
            p
        });
        let fields = a.serialize_fields();
        let b = SynthParams::default();
        b.deserialize_fields(&fields);
        assert_eq!(b.link.patch(), a.link.patch());
        assert_eq!(a.param_map().len(), COUNT);
    }

    #[test]
    fn knob_positions_come_back_as_the_same_values() {
        let p = SynthParams::default();
        for (i, s) in spec::specs().iter().enumerate() {
            let v = p.value(i);
            assert!((v - s.default).abs() <= 1e-3 * s.default.abs().max(1e-3), "{}: {v} for {}", s.id, s.default);
        }
    }
}
