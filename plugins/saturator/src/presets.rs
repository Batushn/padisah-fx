//! Factory presets (plain values by parameter id; see
//! `padisah_fx_dsp::preset`). Model: 0 Ember, 1 Tube, 2 Tape, 3 Blaze.

use padisah_fx_dsp::preset::Preset;

pub static PRESETS: &[Preset] = &[
    Preset { name: "Warm Glue", tag: "Mix bus", values: &[("model", 2.0), ("drive", 4.0), ("character", 0.3), ("tone", -0.5)] },
    Preset { name: "Analog Sheen", tag: "Mix bus", values: &[("model", 1.0), ("drive", 6.0), ("character", 0.25), ("focus", 2.0), ("tone", 1.0)] },
    Preset { name: "Drum Crunch", tag: "Drums", values: &[("model", 0.0), ("drive", 14.0), ("character", 0.5), ("focus", -3.0), ("mix", 0.7)] },
    Preset { name: "Snare Bite", tag: "Drums", values: &[("model", 1.0), ("drive", 16.0), ("character", 0.4), ("focus", 6.0), ("tone", 1.5), ("mix", 0.8)] },
    Preset { name: "808 Growl", tag: "Drums", values: &[("model", 0.0), ("drive", 20.0), ("character", 0.6), ("focus", -8.0), ("tone", -1.0), ("mix", 0.6)] },
    Preset { name: "Vocal Warmth", tag: "Vocals", values: &[("model", 1.0), ("drive", 8.0), ("character", 0.3), ("focus", 3.0), ("mix", 0.5)] },
    Preset { name: "Radio Voice", tag: "Vocals", values: &[("model", 3.0), ("drive", 18.0), ("character", 0.4), ("focus", 8.0), ("tone", -2.0)] },
    Preset { name: "Tape Bass", tag: "Instruments", values: &[("model", 2.0), ("drive", 10.0), ("character", 0.35), ("focus", -4.0)] },
    Preset { name: "Lo-fi Keys", tag: "Instruments", values: &[("model", 2.0), ("drive", 14.0), ("character", 0.5), ("tone", -4.0)] },
    Preset { name: "Fuzz Box", tag: "Instruments", values: &[("model", 3.0), ("drive", 30.0), ("character", 0.7), ("tone", 2.0)] },
];
