**A synthesizer joins the six effects.** Padisah Synth plays wavetables, samples, grains and spectra, hosts all the Padisah effects, and opens Serum 2 presets. CLAP and VST3, for Linux, Windows and macOS. Still beta: parameter ids and saved settings may change before 1.0.

### Download

| | |
| --- | --- |
| **Linux** (x86_64) | [padisah-fx-linux.zip](https://github.com/Batushn/padisah-fx/releases/latest/download/padisah-fx-linux.zip) |
| **Windows** (x64) | [padisah-fx-windows.zip](https://github.com/Batushn/padisah-fx/releases/latest/download/padisah-fx-windows.zip) |
| **macOS** (Apple Silicon) | [padisah-fx-macos.zip](https://github.com/Batushn/padisah-fx/releases/latest/download/padisah-fx-macos.zip) |

Each zip has all seven plugins as CLAP and VST3.

### Install
- **Linux and macOS:** unzip, then run `bash install.sh` in the folder. It copies the plugins to your CLAP and VST3 folders (and on macOS lets the unsigned builds load).
- **Windows:** unzip, copy the `.clap` files to `C:\Program Files\Common Files\CLAP` and the `.vst3` folders to `C:\Program Files\Common Files\VST3`.

Then rescan plugins in your DAW.

| OS | CLAP | VST3 |
| --- | --- | --- |
| Linux | `~/.clap` | `~/.vst3` |
| Windows | `C:\Program Files\Common Files\CLAP` | `C:\Program Files\Common Files\VST3` |
| macOS | `~/Library/Audio/Plug-Ins/CLAP` | `~/Library/Audio/Plug-Ins/VST3` |

### New: Padisah Synth, with Tweak the octopus
- **Five kinds of oscillator** (wavetable, sample, multisample, granular, spectral), up to 16 unison voices each, over 90 warps and over 100 filter types.
- **Drag to modulate:** four envelopes, ten LFOs and eight macros onto any knob, the effects' knobs too. Tweak holds a macro in each arm.
- **Effects:** sixteen kinds plus the six Padisah effects with their presets, in a main rack and two send buses.
- **Morph:** five sounds on one pad. Drag between them, record a path that repeats in time, or roll the dice for four new sounds made from yours. Every voice can morph on its own.
- **Pure chords, Alive and Polish:** chords that retune as you play them, voices that drift like an old analog, and a last touch that tames harsh highs and stops peaks.
- **66 presets** with named macros.
- **Opens Serum 2 presets.** Drop a `.SerumPreset` on the window. If you own Serum 2, its tables and samples are found and used where they are. All 741 factory presets open and play; it is a close match, not a bit-exact one. Clips, modulation of single LFO points and multisample timbre shift aren't carried over yet, and the synth tells you when a preset uses them.

The six effects (Saturator, Reverb, Delay, Compressor, EQ, Limiter) sound as before; EQ bands now fade in and out when you switch them, without a click.

This project isn't connected to Xfer Records. Serum is their trademark, and none of their presets, tables or samples are included.

The code is MIT; the VST3 builds are GPLv3 (they link the GPLv3 VST3 bindings). Bugs and ideas: [open an issue](https://github.com/Batushn/padisah-fx/issues).
