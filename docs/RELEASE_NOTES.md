**Six plugins and presets.** Padisah FX is now a full mixing set, CLAP and VST3, for Linux, Windows and macOS. Still beta: parameter ids and saved settings may change before 1.0.

### Download

| | |
| --- | --- |
| **Linux** (x86_64) | [padisah-fx-linux.zip](https://github.com/Batushn/padisah-fx/releases/latest/download/padisah-fx-linux.zip) |
| **Windows** (x64) | [padisah-fx-windows.zip](https://github.com/Batushn/padisah-fx/releases/latest/download/padisah-fx-windows.zip) |
| **macOS** (Apple Silicon) | [padisah-fx-macos.zip](https://github.com/Batushn/padisah-fx/releases/latest/download/padisah-fx-macos.zip) |

Each zip has all six plugins as CLAP and VST3.

### Install
- **Linux and macOS:** unzip, then run `bash install.sh` in the folder. It copies the plugins to your CLAP and VST3 folders (and on macOS lets the unsigned builds load).
- **Windows:** unzip, copy the `.clap` folders to `C:\Program Files\Common Files\CLAP` and the `.vst3` folders to `C:\Program Files\Common Files\VST3`.

Then rescan plugins in your DAW.

| OS | CLAP | VST3 |
| --- | --- | --- |
| Linux | `~/.clap` | `~/.vst3` |
| Windows | `C:\Program Files\Common Files\CLAP` | `C:\Program Files\Common Files\VST3` |
| macOS | `~/Library/Audio/Plug-Ins/CLAP` | `~/Library/Audio/Plug-Ins/VST3` |

### New in this release
- **Padisah Delay** (Loop the snail): Clean, Tape, Analog and Dub echoes, tempo sync, ping-pong, feedback up to 110% for dub sirens, Hold, and Reverse, Crystal, Shimmer and Scatter twists.
- **Padisah Compressor** (Squeeze the accordion): Clean, Opto, FET and Glue, Smash, sidechain high-pass, Colour and Mix for parallel compression.
- **Padisah EQ** (Trill the songbird): a dynamic EQ with up to eight bands, cuts up to 48 dB/oct, mid/side and left/right per band, solo, Clean, Console and Vintage curves, and a live analyser.
- **Padisah Limiter** (Brick the brick): Clean, Punch and Loud, 8x true peak, and an EBU R128 loudness meter.
- **Presets** in every plugin: 63 factory presets grouped by use (Vocals, Drums, Mix bus, ...), and your own saved as files that [Padisah](https://github.com/Batushn/padisah)'s mixer shares.

The code is MIT; the VST3 builds are GPLv3 (they link the GPLv3 VST3 bindings). Bugs and ideas: [open an issue](https://github.com/Batushn/padisah-fx/issues).
