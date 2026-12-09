//! Factory presets (plain values by parameter id; see
//! `padisah_fx_dsp::preset`). Mode: 0 Room, 1 Hall, 2 Plate, 3 Cloud.
//! Era: 0 Now, 1 1990s, 2 1980s, 3 1970s.

use padisah_fx_dsp::preset::Preset;

pub static PRESETS: &[Preset] = &[
    Preset { name: "Small Room", tag: "Rooms", values: &[("mode", 0.0), ("decay", 0.8), ("size", 0.35), ("predelay", 8.0), ("damping", 0.5), ("early", 0.7), ("mix", 0.18)] },
    Preset { name: "Drum Room", tag: "Rooms", values: &[("mode", 0.0), ("decay", 1.2), ("size", 0.5), ("predelay", 4.0), ("damping", 0.4), ("early", 0.8), ("lowcut", 200.0), ("mix", 0.22)] },
    Preset { name: "Vintage Chamber", tag: "Rooms", values: &[("mode", 0.0), ("decay", 2.2), ("size", 0.6), ("predelay", 12.0), ("era", 3.0), ("mix", 0.28)] },
    Preset { name: "Vocal Plate", tag: "Vocals", values: &[("mode", 2.0), ("decay", 1.8), ("predelay", 30.0), ("damping", 0.35), ("lowcut", 250.0), ("highcut", 9000.0), ("ducking", 0.4), ("mix", 0.2)] },
    Preset { name: "80s Snare Plate", tag: "Vocals", values: &[("mode", 2.0), ("decay", 1.6), ("predelay", 10.0), ("era", 2.0), ("lowcut", 180.0), ("mix", 0.3)] },
    Preset { name: "Big Hall", tag: "Halls", values: &[("mode", 1.0), ("decay", 3.5), ("size", 0.85), ("predelay", 25.0), ("mix", 0.28)] },
    Preset { name: "Cathedral", tag: "Halls", values: &[("mode", 1.0), ("decay", 8.0), ("size", 1.0), ("predelay", 40.0), ("damping", 0.55), ("mix", 0.35)] },
    Preset { name: "Dub Space", tag: "Halls", values: &[("mode", 2.0), ("decay", 4.0), ("lowcut", 300.0), ("ducking", 0.6), ("mix", 0.35)] },
    Preset { name: "Ambient Cloud", tag: "Ambient", values: &[("mode", 3.0), ("decay", 12.0), ("size", 1.0), ("mod", 0.8), ("width", 1.3), ("mix", 0.45)] },
    Preset { name: "Shimmer Pad", tag: "Ambient", values: &[("mode", 3.0), ("decay", 9.0), ("size", 0.9), ("shimmer", 0.5), ("mix", 0.4)] },
];
