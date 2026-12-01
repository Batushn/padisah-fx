<p align="center">
  <img src="docs/mascots.png" alt="Pep the habanero and Puff the cloud" width="760">
</p>

<h1 align="center">Padisah FX</h1>

<p align="center">
  Open-source mixing and effect plugins, <b>CLAP</b> and <b>VST3</b>, for Linux, Windows and macOS.<br>
  Each one is a poster with a mascot that listens to your sound.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/status-beta-f5a623" alt="beta">
  <img src="https://img.shields.io/badge/formats-CLAP%20%7C%20VST3-3e8ce4" alt="CLAP | VST3">
  <img src="https://img.shields.io/badge/license-MIT%20(VST3%20builds%20GPLv3)-6c6" alt="license">
</p>

---

> **Beta.** Two plugins are out and sound good, many more are on the way.
> Settings and parameter ids may still change between versions, so don't
> bet a finished mix on them yet. Bug reports and ideas are very welcome.

## The idea

Plugins that sound as good as the expensive ones and are a joy to look at.

- **Sound first.** Oversampling, anti-aliased curves, decay times that are
  what they say. Every claim below is measured by the `lab` tool in this
  repository.
- **A poster, not a rack.** Two flat colours, the main control as huge
  numerals you drag, plain words for choices. Colours glide, numbers roll
  like an odometer.
- **A mascot per effect.** Drawn flat, animated live, reacting to what the
  effect is doing.
- **Plain Rust DSP.** Each effect's sound is a dependency-free module, so
  any app can host it. The [Padisah](https://github.com/Batushn) sampler
  runs these effects directly in its mixer.

| Plugin | Colour | Mascot | State |
| --- | --- | --- | --- |
| **Padisah Saturator** | tomato | Pep, a habanero | beta |
| **Padisah Reverb** | sky | Puff, a cloud | beta |
| Padisah EQ | teal | a tuning-fork bird | planned |
| Padisah Compressor | grape | a squishy accordion | planned |
| Padisah Limiter | navy | a stout little wall | planned |
| Padisah Delay | mint | a snail that repeats itself | planned |

## Padisah Reverb

<p align="center"><img src="docs/reverb.webp" alt="Padisah Reverb with Puff" width="860"></p>

A 16-line feedback delay network: input diffusion, early reflections,
pre-delay, and lines that drift slowly and independently so the tail stays
smooth and never rings metallic.

- **Four spaces**: Room, Hall, Plate and Cloud (huge, slow, drifting).
- **Era**: Now, 1990s, 1980s, 1970s. The older eras run the wet signal the
  way vintage digital reverbs did: a lower sample rate with its aliasing
  grit, 12 bits, a narrower band, more chorus-like drift, and in the 70s a
  little saturation and hiss.
- **Shimmer** feeds an octave up back into the tail, so it rises and glows.
- **Ducking** pulls the reverb down while the dry plays and lets it bloom in
  the gaps.
- **Freeze** holds the tail forever.
- Damping, Drift (modulation), Early level, low/high cut and width on the wet.
  Mix keeps the dry at full level up to 50%, like a send.

**Puff** sits on the Decay numerals. When the tail swells it calls out
"huu!", and echo clouds drift off behind it: more, and further, the longer
the decay. Frozen, it frosts over and the echoes hang in the air; in older
eras it goes sepia.

<p align="center"><img src="docs/reverb-cloud-1970s.png" alt="Cloud mode in the 1970s era" width="640"></p>

Measured (`cargo run -p lab --release --bin reverb`): decay within ±1% of
the setting from 0.5 to 8 s in every mode, full echo density by 100 ms,
left/right correlation about 0, about 2.7% of one core.

## Padisah Saturator

<p align="center"><img src="docs/saturator.webp" alt="Padisah Saturator with Pep" width="860"></p>

Drive into one of four characters:

- **Ember**: round tanh warmth. Character adds asymmetry (even harmonics).
- **Tube**: an asymmetric triode curve. The 2nd harmonic leads, and the bias
  follows the level, so it blooms as you play harder.
- **Tape**: a slow, soft knee inside pre/de-emphasis (highs saturate first),
  a low head bump and a softened top.
- **Blaze**: hard clipping that folds over as Character rises.

**Focus** tilts the spectrum before the shaper and undoes it after, which
moves *where* the distortion happens without changing the EQ. **Tone**
tilts the result, and **Auto gain** keeps the level steady while you drive.

Under the hood:

- linear-phase halfband oversampling, 1x to 8x;
- first-order anti-derivative anti-aliasing (ADAA) on every curve;
- a latency-matched dry/wet mix;
- a fixed latency (about 1.2 ms), so changing oversampling never shifts your
  tracks.

At 4x, aliasing sits at −74 dB; at 8x, −104 dB.

**Pep** stands on the Drive numerals and gets hotter as the shaper works:
it turns from amber to orange, knits its brows, shouts, raises its fists
and steams. It bounces to the beat, follows your pointer and jumps when you
click it.

<p align="center"><img src="docs/saturator-blaze.png" alt="Blaze model" width="640"></p>

## Install

Builds are not published yet. Every push builds Linux, Windows and macOS
bundles in [GitHub Actions](../../actions): open the latest run and
download the `padisah-fx-<os>` artifact. Or build them yourself (below).

Copy the bundles to:

| OS | CLAP | VST3 |
| --- | --- | --- |
| Linux | `~/.clap` | `~/.vst3` |
| Windows | `C:\Program Files\Common Files\CLAP` | `C:\Program Files\Common Files\VST3` |
| macOS | `~/Library/Audio/Plug-Ins/CLAP` | `~/Library/Audio/Plug-Ins/VST3` |

The macOS builds are unsigned, so you may have to allow them in System
Settings → Privacy & Security.

## Build

You need a recent stable Rust. On Linux, install the ALSA, JACK, X11/XCB
and OpenGL development packages as well (the exact list is in
[`.github/workflows/build.yml`](.github/workflows/build.yml)).

```sh
cargo xtask bundle padisah-reverb --release      # → target/bundled/*.clap, *.vst3
cargo xtask bundle padisah-saturator --release

# standalone apps, handy for trying things out
cargo run -p padisah-reverb --features standalone --release

cargo test --workspace --release
cargo run -p lab --release                 # saturator: harmonics, aliasing, CPU
cargo run -p lab --release --bin reverb    # reverb: decay, density, stereo, CPU
cargo run -p lab --release --bin puff      # mascot poses as SVG
```

### Using the DSP in your own app

Each plugin crate builds without the plugin and GUI parts:

```toml
padisah-reverb = { git = "https://github.com/Batushn/padisah-fx", default-features = false }
```

`dsp::effect` implements the host-neutral `padisah_fx_dsp::effect::Effect`
trait: a parameter list to draw controls from, plus `process([l, r])`.
Mascots are plain vector shapes (`padisah_fx_art::Mascot`) that any
renderer can draw.

## Layout

```
crates/pfx-dsp     shared DSP: oversampling, filters, smoothing, the Effect trait
crates/pfx-art     flat vector drawing for the mascots, fonts
crates/pfx-ui      the poster look for egui: palettes, numerals, knobs, choices
plugins/saturator  dsp.rs (no deps), pep.rs (the mascot), the plugin and editor
plugins/reverb     dsp.rs (no deps), puff.rs (the mascot), the plugin and editor
tools/lab          offline measurements and mascot sheets
xtask              bundler (NIH-plug)
```

## Roadmap

- [x] Saturator and Pep
- [x] Reverb and Puff, with eras, shimmer and ducking
- [ ] EQ, Compressor, Limiter, Delay, each with its own mascot
- [ ] Presets
- [ ] Signed release builds
- [ ] Fixes for the remaining `clap-validator` state tests (an upstream
      NIH-plug issue: 40 of 44 pass)

## Contributing

Issues and pull requests are welcome, from bug reports to whole new
effects. Please run `cargo test --workspace` and `cargo clippy --workspace`
before sending a change. A DSP claim should come with a `lab` measurement.

## License

The code is MIT. The VST3 builds link the GPLv3 VST3 bindings that
NIH-plug uses, so the **VST3 binaries** are distributed under GPLv3. The
CLAP builds and the DSP crates are MIT.

The fonts are Anton and Barlow, under the SIL Open Font License
(`crates/pfx-art/assets/fonts`).
