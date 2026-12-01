**First public beta** of Padisah FX: two effect plugins, CLAP and VST3, for Linux, Windows and macOS. They sound good and are used daily, but they're young: parameter ids and saved settings may still change before 1.0, so don't rely on them for a finished mix yet.

### Plugins
- **Padisah Reverb** (with Puff the cloud): a 16-line FDN with Room, Hall, Plate and Cloud spaces; Era (Now, 1990s, 1980s, 1970s) for the sound of vintage digital reverbs; Shimmer, Ducking and Freeze. Decay is accurate to ±1%.
- **Padisah Saturator** (with Pep the habanero): Ember, Tube, Tape and Blaze, with 1–8x oversampling, anti-aliased curves, Focus, Tone and Auto gain.

### Install
Download the zip for your system below, unzip it, and copy the `.clap` and/or `.vst3` bundles to:

| OS | CLAP | VST3 |
| --- | --- | --- |
| Linux | `~/.clap` | `~/.vst3` |
| Windows | `C:\Program Files\Common Files\CLAP` | `C:\Program Files\Common Files\VST3` |
| macOS | `~/Library/Audio/Plug-Ins/CLAP` | `~/Library/Audio/Plug-Ins/VST3` |

Then rescan plugins in your DAW. The macOS builds are unsigned: if the DAW refuses to load them, allow them under *System Settings → Privacy & Security*, or run `xattr -dr com.apple.quarantine <bundle>`.

The code is MIT; the VST3 builds are GPLv3 (they link the GPLv3 VST3 bindings). Bugs and ideas: [open an issue](https://github.com/Batushn/padisah-fx/issues).
