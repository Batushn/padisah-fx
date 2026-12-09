//! A small host-neutral effect interface, so apps (Padisah's mixer) can load
//! any Padisah FX effect into a slot, draw its controls from the parameter list
//! and run it, without knowing the effect.

/// How a parameter is shown and edited.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParamKind {
    /// A plain number with a unit.
    Linear(&'static str),
    /// Decibels.
    Db,
    /// 0..1 shown as percent.
    Percent,
    /// One of a list; the value is the index.
    Choice(&'static [&'static str]),
    /// Off/on; the value is 0 or 1.
    Toggle,
}

#[derive(Clone, Copy, Debug)]
pub struct ParamInfo {
    /// Stable id, used to save settings.
    pub id: &'static str,
    pub name: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub kind: ParamKind,
    /// The arc of a knob grows from the middle.
    pub bipolar: bool,
    /// The most important control: drawn big.
    pub main: bool,
}

impl ParamInfo {
    pub const fn new(id: &'static str, name: &'static str, min: f32, max: f32, default: f32, kind: ParamKind) -> Self {
        Self {
            id,
            name,
            min,
            max,
            default,
            kind,
            bipolar: false,
            main: false,
        }
    }

    pub const fn bipolar(mut self) -> Self {
        self.bipolar = true;
        self
    }

    pub const fn main(mut self) -> Self {
        self.main = true;
        self
    }

    pub fn clamp(&self, v: f32) -> f32 {
        let v = v.clamp(self.min, self.max);
        match self.kind {
            ParamKind::Choice(_) | ParamKind::Toggle => v.round(),
            _ => v,
        }
    }

    /// 0..1 position of a value.
    pub fn normalize(&self, v: f32) -> f32 {
        if self.max > self.min {
            ((v - self.min) / (self.max - self.min)).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    pub fn denormalize(&self, n: f32) -> f32 {
        self.clamp(self.min + n.clamp(0.0, 1.0) * (self.max - self.min))
    }

    /// The value as text, with its unit.
    pub fn format(&self, v: f32) -> String {
        match self.kind {
            // whole numbers once they are big enough ("375 ms", "120 Hz")
            ParamKind::Linear(unit) if v.abs() >= 100.0 => format!("{v:.0}{unit}"),
            ParamKind::Linear(unit) => format!("{v:.1}{unit}"),
            ParamKind::Db => {
                if v.abs() < 0.05 {
                    "0.0 dB".into()
                } else if self.min < 0.0 {
                    format!("{v:+.1} dB")
                } else {
                    format!("{v:.1} dB")
                }
            }
            ParamKind::Percent => format!("{:.0}%", v * 100.0),
            ParamKind::Choice(names) => names
                .get(v.round().max(0.0) as usize)
                .copied()
                .unwrap_or("?")
                .to_string(),
            ParamKind::Toggle => if v >= 0.5 { "On" } else { "Off" }.to_string(),
        }
    }
}

/// What an effect is.
#[derive(Debug)]
pub struct EffectInfo {
    /// Stable id ("saturator").
    pub id: &'static str,
    /// Product name ("Saturator").
    pub name: &'static str,
    /// What it does ("saturator").
    pub kind: &'static str,
    /// The family accent, RGB.
    pub accent: [u8; 3],
    pub params: &'static [ParamInfo],
    /// Factory presets, by parameter id.
    pub presets: &'static [crate::preset::Preset],
}

impl EffectInfo {
    pub fn param_index(&self, id: &str) -> Option<usize> {
        self.params.iter().position(|p| p.id == id)
    }

    /// Preset values outside their parameter's range (for tests). Ids the
    /// effect doesn't have are fine: they belong to the plugin.
    pub fn preset_problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        for pr in self.presets {
            for (id, v) in pr.values {
                if let Some(p) = self.params.iter().find(|p| p.id == *id) {
                    if *v < p.min - 1e-6 || *v > p.max + 1e-6 {
                        out.push(format!("{}: {id} = {v} outside {}..{}", pr.name, p.min, p.max));
                    }
                }
            }
        }
        out
    }
}

/// A running effect. All methods are real-time safe (no allocation, no
/// locks); construct and drop instances off the audio thread.
pub trait Effect: Send {
    fn info(&self) -> &'static EffectInfo;
    /// Set parameter `index` (into `info().params`) to a plain value.
    fn set_param(&mut self, index: usize, value: f32);
    /// Bypass without changing the latency (no clicks, nothing shifts).
    fn set_bypass(&mut self, bypass: bool);
    /// The host's tempo, for effects that sync to it. Ignored by default.
    fn set_tempo(&mut self, _bpm: f32) {}
    fn process(&mut self, x: [f32; 2]) -> [f32; 2];
    /// Latency in samples; constant for an instance.
    fn latency(&self) -> usize;
    fn reset(&mut self);
    /// How hard the effect is working right now, 0..1 (for a slot's glow).
    /// Reading resets it.
    fn activity(&mut self) -> f32 {
        0.0
    }
}
