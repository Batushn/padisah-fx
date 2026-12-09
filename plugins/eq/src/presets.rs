//! Factory presets (plain values by parameter id; see
//! `padisah_fx_dsp::preset`). Band ids end in the band number (`freq_1`).
//! Shape: 0 bell, 1 low shelf, 2 high shelf, 3 low cut, 4 high cut, 5 notch,
//! 6 band pass, 7 tilt. Slope: 0 12 dB .. 3 48 dB. Place: 0 stereo, 1 L,
//! 2 R, 3 mid, 4 side. Mode: 0 Clean, 1 Console, 2 Vintage.
//!
//! [`CLASSIC`] are the same sounds for the fixed six-band layout Padisah's
//! mixer uses (see `dsp::effect`).

use padisah_fx_dsp::preset::Preset;

pub static PRESETS: &[Preset] = &[
    Preset { name: "Vocal Clarity", tag: "Vocals", values: &[("used_1", 1.0), ("shape_1", 3.0), ("freq_1", 90.0), ("gain_1", 0.0), ("q_1", 0.707), ("slope_1", 1.0), ("used_2", 1.0), ("shape_2", 0.0), ("freq_2", 300.0), ("gain_2", -3.0), ("q_2", 1.2), ("used_3", 1.0), ("shape_3", 0.0), ("freq_3", 3000.0), ("gain_3", 2.5), ("q_3", 0.9), ("used_4", 1.0), ("shape_4", 2.0), ("freq_4", 10000.0), ("gain_4", 3.0), ("q_4", 0.707), ("used_5", 1.0), ("shape_5", 0.0), ("freq_5", 6500.0), ("gain_5", 0.0), ("q_5", 2.0), ("range_5", -6.0), ("thresh_5", -30.0)] },
    Preset { name: "Vocal De-mud", tag: "Vocals", values: &[("used_1", 1.0), ("shape_1", 3.0), ("freq_1", 120.0), ("gain_1", 0.0), ("q_1", 0.707), ("slope_1", 1.0), ("used_2", 1.0), ("shape_2", 0.0), ("freq_2", 250.0), ("gain_2", -4.0), ("q_2", 1.4), ("range_2", -3.0), ("thresh_2", -32.0), ("used_3", 1.0), ("shape_3", 0.0), ("freq_3", 5000.0), ("gain_3", 2.0), ("q_3", 0.8)] },
    Preset { name: "De-esser", tag: "Vocals", values: &[("used_1", 1.0), ("shape_1", 0.0), ("freq_1", 7000.0), ("gain_1", 0.0), ("q_1", 2.5), ("range_1", -8.0), ("thresh_1", -34.0)] },
    Preset { name: "Kick Thump", tag: "Drums", values: &[("used_1", 1.0), ("shape_1", 0.0), ("freq_1", 60.0), ("gain_1", 4.0), ("q_1", 1.2), ("used_2", 1.0), ("shape_2", 0.0), ("freq_2", 350.0), ("gain_2", -5.0), ("q_2", 1.5), ("used_3", 1.0), ("shape_3", 0.0), ("freq_3", 4000.0), ("gain_3", 3.0), ("q_3", 1.5)] },
    Preset { name: "Snare Crack", tag: "Drums", values: &[("used_1", 1.0), ("shape_1", 3.0), ("freq_1", 80.0), ("gain_1", 0.0), ("q_1", 0.707), ("used_2", 1.0), ("shape_2", 0.0), ("freq_2", 200.0), ("gain_2", 3.0), ("q_2", 1.2), ("used_3", 1.0), ("shape_3", 0.0), ("freq_3", 900.0), ("gain_3", -3.0), ("q_3", 2.0), ("used_4", 1.0), ("shape_4", 2.0), ("freq_4", 6000.0), ("gain_4", 3.0), ("q_4", 0.707)] },
    Preset { name: "Overheads Air", tag: "Drums", values: &[("mode", 1.0), ("used_1", 1.0), ("shape_1", 3.0), ("freq_1", 200.0), ("gain_1", 0.0), ("q_1", 0.707), ("slope_1", 1.0), ("used_2", 1.0), ("shape_2", 0.0), ("freq_2", 3500.0), ("gain_2", -2.0), ("q_2", 1.2), ("range_2", -4.0), ("thresh_2", -30.0), ("used_3", 1.0), ("shape_3", 2.0), ("freq_3", 12000.0), ("gain_3", 3.0), ("q_3", 0.707)] },
    Preset { name: "Bass Weight", tag: "Instruments", values: &[("used_1", 1.0), ("shape_1", 3.0), ("freq_1", 30.0), ("gain_1", 0.0), ("q_1", 0.707), ("slope_1", 2.0), ("used_2", 1.0), ("shape_2", 1.0), ("freq_2", 80.0), ("gain_2", 3.0), ("q_2", 0.707), ("used_3", 1.0), ("shape_3", 0.0), ("freq_3", 400.0), ("gain_3", -3.0), ("q_3", 1.0), ("used_4", 1.0), ("shape_4", 0.0), ("freq_4", 1200.0), ("gain_4", 2.0), ("q_4", 1.0)] },
    Preset { name: "Acoustic Guitar", tag: "Instruments", values: &[("used_1", 1.0), ("shape_1", 3.0), ("freq_1", 80.0), ("gain_1", 0.0), ("q_1", 0.707), ("used_2", 1.0), ("shape_2", 0.0), ("freq_2", 160.0), ("gain_2", 0.0), ("q_2", 1.2), ("range_2", -4.0), ("thresh_2", -28.0), ("used_3", 1.0), ("shape_3", 0.0), ("freq_3", 200.0), ("gain_3", -3.0), ("q_3", 1.0), ("used_4", 1.0), ("shape_4", 2.0), ("freq_4", 8000.0), ("gain_4", 2.5), ("q_4", 0.707)] },
    Preset { name: "Harshness Tamer", tag: "Instruments", values: &[("used_1", 1.0), ("shape_1", 0.0), ("freq_1", 3500.0), ("gain_1", 0.0), ("q_1", 1.5), ("range_1", -5.0), ("thresh_1", -30.0), ("used_2", 1.0), ("shape_2", 0.0), ("freq_2", 7000.0), ("gain_2", 0.0), ("q_2", 1.8), ("range_2", -4.0), ("thresh_2", -32.0)] },
    Preset { name: "Mix Bus Smile", tag: "Mix bus", values: &[("mode", 1.0), ("used_1", 1.0), ("shape_1", 1.0), ("freq_1", 100.0), ("gain_1", 2.0), ("q_1", 0.707), ("used_2", 1.0), ("shape_2", 0.0), ("freq_2", 400.0), ("gain_2", -1.0), ("q_2", 0.7), ("used_3", 1.0), ("shape_3", 2.0), ("freq_3", 9000.0), ("gain_3", 2.0), ("q_3", 0.707)] },
    Preset { name: "Master Air", tag: "Mix bus", values: &[("mode", 2.0), ("used_1", 1.0), ("shape_1", 3.0), ("freq_1", 20.0), ("gain_1", 0.0), ("q_1", 0.707), ("slope_1", 2.0), ("used_2", 1.0), ("shape_2", 1.0), ("freq_2", 60.0), ("gain_2", 1.5), ("q_2", 0.707), ("used_3", 1.0), ("shape_3", 2.0), ("freq_3", 12000.0), ("gain_3", 2.0), ("q_3", 0.707)] },
    Preset { name: "Mono Low End", tag: "Mix bus", values: &[("used_1", 1.0), ("shape_1", 3.0), ("freq_1", 120.0), ("gain_1", 0.0), ("q_1", 0.707), ("slope_1", 1.0), ("place_1", 4.0), ("used_2", 1.0), ("shape_2", 2.0), ("freq_2", 10000.0), ("gain_2", 2.0), ("q_2", 0.707), ("place_2", 4.0)] },
    Preset { name: "Telephone", tag: "Creative", values: &[("used_1", 1.0), ("shape_1", 3.0), ("freq_1", 400.0), ("gain_1", 0.0), ("q_1", 0.707), ("slope_1", 1.0), ("used_2", 1.0), ("shape_2", 0.0), ("freq_2", 1500.0), ("gain_2", 6.0), ("q_2", 0.7), ("used_3", 1.0), ("shape_3", 4.0), ("freq_3", 3500.0), ("gain_3", 0.0), ("q_3", 0.707), ("slope_3", 1.0)] },
    Preset { name: "Dark Tilt", tag: "Creative", values: &[("mode", 2.0), ("used_1", 1.0), ("shape_1", 7.0), ("freq_1", 1000.0), ("gain_1", -3.0), ("q_1", 0.707)] },
];

pub static CLASSIC: &[Preset] = &[
    Preset { name: "Vocal Clarity", tag: "Vocals", values: &[("lowcut", 90.0), ("lmgain", -3.0), ("lmfreq", 300.0), ("lmq", 1.2), ("hmgain", 2.5), ("hmfreq", 3000.0), ("highgain", 3.0), ("highfreq", 10000.0)] },
    Preset { name: "Kick Thump", tag: "Drums", values: &[("lowgain", 4.0), ("lowfreq", 60.0), ("lmgain", -5.0), ("lmfreq", 350.0), ("lmq", 1.5), ("hmgain", 3.0), ("hmfreq", 4000.0), ("hmq", 1.5)] },
    Preset { name: "Snare Crack", tag: "Drums", values: &[("lowcut", 80.0), ("lmgain", -3.0), ("lmfreq", 900.0), ("lmq", 2.0), ("highgain", 3.0), ("highfreq", 6000.0)] },
    Preset { name: "Bass Weight", tag: "Instruments", values: &[("lowcut", 30.0), ("lowgain", 3.0), ("lowfreq", 80.0), ("lmgain", -3.0), ("lmfreq", 400.0), ("hmgain", 2.0), ("hmfreq", 1200.0)] },
    Preset { name: "Acoustic Guitar", tag: "Instruments", values: &[("lowcut", 80.0), ("lmgain", -3.0), ("lmfreq", 200.0), ("highgain", 2.5), ("highfreq", 8000.0)] },
    Preset { name: "Mix Bus Smile", tag: "Mix bus", values: &[("mode", 1.0), ("lowgain", 2.0), ("lowfreq", 100.0), ("lmgain", -1.0), ("lmfreq", 400.0), ("lmq", 0.7), ("highgain", 2.0), ("highfreq", 9000.0)] },
    Preset { name: "Master Air", tag: "Mix bus", values: &[("mode", 2.0), ("lowgain", 1.5), ("lowfreq", 60.0), ("highgain", 2.0), ("highfreq", 12000.0)] },
    Preset { name: "Telephone", tag: "Creative", values: &[("lowcut", 400.0), ("lmgain", 6.0), ("lmfreq", 1500.0), ("lmq", 0.7), ("highcut", 3500.0)] },
];
