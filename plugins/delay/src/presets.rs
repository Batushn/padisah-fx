//! Factory presets (plain values by parameter id; see
//! `padisah_fx_dsp::preset`). Mode: 0 Clean, 1 Tape, 2 Analog, 3 Dub.
//! Routing: 0 Stereo, 1 Ping-pong, 2 Wide. Note: 2 1/16, 5 1/8, 6 1/8.,
//! 8 1/4, 9 1/4. Twist: 0 Normal, 1 Reverse, 2 Crystal, 3 Shimmer, 4 Scatter.

use padisah_fx_dsp::preset::Preset;

pub static PRESETS: &[Preset] = &[
    Preset { name: "Slapback", tag: "Short", values: &[("mode", 1.0), ("time", 110.0), ("feedback", 0.1), ("wobble", 0.2), ("mix", 0.25)] },
    Preset { name: "Doubler", tag: "Short", values: &[("mode", 0.0), ("routing", 2.0), ("time", 24.0), ("feedback", 0.0), ("mix", 0.35)] },
    Preset { name: "Eighth Note", tag: "Rhythmic", values: &[("mode", 0.0), ("sync", 1.0), ("division", 5.0), ("feedback", 0.35), ("ducking", 0.3), ("mix", 0.22)] },
    Preset { name: "Dotted Ping-Pong", tag: "Rhythmic", values: &[("mode", 0.0), ("routing", 1.0), ("sync", 1.0), ("division", 6.0), ("feedback", 0.45), ("mix", 0.25)] },
    Preset { name: "Tape Echo", tag: "Rhythmic", values: &[("mode", 1.0), ("sync", 1.0), ("division", 8.0), ("feedback", 0.5), ("wobble", 0.45), ("grit", 0.3), ("mix", 0.3)] },
    Preset { name: "Analog Warmth", tag: "Rhythmic", values: &[("mode", 2.0), ("sync", 1.0), ("division", 6.0), ("feedback", 0.5), ("highcut", 5000.0), ("mix", 0.28)] },
    Preset { name: "Vocal Throw", tag: "Vocals", values: &[("mode", 1.0), ("sync", 1.0), ("division", 8.0), ("feedback", 0.4), ("lowcut", 300.0), ("ducking", 0.7), ("mix", 0.3)] },
    Preset { name: "Dub Siren", tag: "Creative", values: &[("mode", 3.0), ("sync", 1.0), ("division", 6.0), ("feedback", 1.02), ("grit", 0.5), ("mix", 0.4)] },
    Preset { name: "Reverse Swell", tag: "Creative", values: &[("mode", 0.0), ("twist", 1.0), ("sync", 1.0), ("division", 8.0), ("feedback", 0.4), ("mix", 0.35)] },
    Preset { name: "Crystal Shimmer", tag: "Creative", values: &[("mode", 0.0), ("twist", 2.0), ("sync", 1.0), ("division", 9.0), ("feedback", 0.55), ("mix", 0.3)] },
    Preset { name: "Scatter Glitch", tag: "Creative", values: &[("mode", 0.0), ("twist", 4.0), ("sync", 1.0), ("division", 2.0), ("feedback", 0.4), ("splice", 60.0), ("mix", 0.35)] },
];
