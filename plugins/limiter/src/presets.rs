//! Factory presets (plain values by parameter id; see
//! `padisah_fx_dsp::preset`). Mode: 0 Clean, 1 Punch, 2 Loud.

use padisah_fx_dsp::preset::Preset;

pub static PRESETS: &[Preset] = &[
    Preset { name: "Transparent Master", tag: "Master", values: &[("mode", 0.0), ("gain", 3.0), ("ceiling", -1.0), ("release", 120.0)] },
    Preset { name: "Streaming Safe", tag: "Master", values: &[("mode", 0.0), ("gain", 4.0), ("ceiling", -1.0), ("release", 100.0), ("lookahead", 3.0)] },
    Preset { name: "Punchy Master", tag: "Master", values: &[("mode", 1.0), ("gain", 6.0), ("ceiling", -0.5), ("release", 80.0)] },
    Preset { name: "Club Loud", tag: "Master", values: &[("mode", 2.0), ("gain", 9.0), ("ceiling", -0.3), ("release", 50.0)] },
    Preset { name: "Wide Master", tag: "Master", values: &[("mode", 0.0), ("gain", 4.0), ("ceiling", -1.0), ("link", 0.5)] },
    Preset { name: "Brickwall Safety", tag: "Bus", values: &[("mode", 0.0), ("gain", 0.0), ("ceiling", -0.3), ("release", 200.0)] },
    Preset { name: "Drum Bus Catch", tag: "Bus", values: &[("mode", 1.0), ("gain", 3.0), ("ceiling", -0.3), ("release", 30.0), ("lookahead", 1.0), ("truepeak", 0.0)] },
    Preset { name: "Pumping Smash", tag: "Creative", values: &[("mode", 2.0), ("gain", 16.0), ("ceiling", -0.3), ("release", 20.0), ("lookahead", 0.5)] },
];
