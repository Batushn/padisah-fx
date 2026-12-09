//! Factory presets (plain values by parameter id; see
//! `padisah_fx_dsp::preset`). Mode: 0 Clean, 1 Opto, 2 FET, 3 Glue.

use padisah_fx_dsp::preset::Preset;

pub static PRESETS: &[Preset] = &[
    Preset { name: "Vocal Leveler", tag: "Vocals", values: &[("mode", 1.0), ("threshold", -22.0), ("ratio", 3.0), ("attack", 10.0), ("release", 120.0), ("knee", 8.0), ("colour", 0.2)] },
    Preset { name: "Vocal Upfront", tag: "Vocals", values: &[("mode", 2.0), ("threshold", -18.0), ("ratio", 4.0), ("attack", 2.0), ("release", 60.0), ("colour", 0.3)] },
    Preset { name: "Drum Bus Glue", tag: "Drums", values: &[("mode", 3.0), ("threshold", -16.0), ("ratio", 4.0), ("attack", 10.0), ("release", 100.0), ("autorelease", 1.0), ("schpf", 90.0)] },
    Preset { name: "Kick Punch", tag: "Drums", values: &[("mode", 0.0), ("threshold", -14.0), ("ratio", 4.0), ("attack", 25.0), ("release", 70.0)] },
    Preset { name: "Snare Snap", tag: "Drums", values: &[("mode", 2.0), ("threshold", -16.0), ("ratio", 6.0), ("attack", 8.0), ("release", 50.0)] },
    Preset { name: "Drum Smash", tag: "Drums", values: &[("mode", 2.0), ("threshold", -24.0), ("ratio", 20.0), ("smash", 1.0), ("colour", 0.5), ("mix", 0.4)] },
    Preset { name: "Parallel Crush", tag: "Drums", values: &[("mode", 2.0), ("threshold", -30.0), ("ratio", 12.0), ("attack", 0.5), ("release", 80.0), ("colour", 0.4), ("mix", 0.35)] },
    Preset { name: "Bass Control", tag: "Bass & keys", values: &[("mode", 1.0), ("threshold", -20.0), ("ratio", 4.0), ("attack", 15.0), ("release", 150.0)] },
    Preset { name: "Mix Bus Glue", tag: "Mix bus", values: &[("mode", 3.0), ("threshold", -10.0), ("ratio", 2.0), ("attack", 30.0), ("release", 300.0), ("autorelease", 1.0), ("schpf", 60.0)] },
    Preset { name: "Gentle Master", tag: "Mix bus", values: &[("mode", 0.0), ("threshold", -8.0), ("ratio", 1.5), ("knee", 12.0), ("attack", 30.0), ("release", 200.0), ("autorelease", 1.0)] },
];
