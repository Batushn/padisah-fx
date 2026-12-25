<p align="center">
  <img src="docs/mascots.png" alt="Pep the habanero, Puff the cloud, Loop the snail, Squeeze the accordion, Trill the songbird, Brick the brick and Tweak the octopus" width="1000">
</p>

<h1 align="center">Padisah FX</h1>

<p align="center">
  Open-source effects and a synthesizer, <b>CLAP</b> and <b>VST3</b>, for Linux, Windows and macOS.<br>
  Each one is a poster with a mascot that listens to your sound.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/status-beta-f5a623" alt="beta">
  <img src="https://img.shields.io/badge/formats-CLAP%20%7C%20VST3-3e8ce4" alt="CLAP | VST3">
  <img src="https://img.shields.io/badge/license-MIT%20(VST3%20builds%20GPLv3)-6c6" alt="license">
</p>

<p align="center">
  <b>Download:</b>
  <a href="https://github.com/Batushn/padisah-fx/releases/latest/download/padisah-fx-linux.zip">Linux</a> ·
  <a href="https://github.com/Batushn/padisah-fx/releases/latest/download/padisah-fx-windows.zip">Windows</a> ·
  <a href="https://github.com/Batushn/padisah-fx/releases/latest/download/padisah-fx-macos.zip">macOS</a>
  (all seven plugins, CLAP and VST3; <a href="#install">how to install</a>)
</p>

---

> **Beta.** Six effects and a synthesizer are out and sound good, more are on the way.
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
  any app can host it. The [Padisah](https://github.com/Batushn/padisah) sampler
  runs these effects directly in its mixer.

| Plugin | Colour | Mascot | State |
| --- | --- | --- | --- |
| **Padisah Saturator** | tomato | Pep, a habanero | beta |
| **Padisah Reverb** | sky | Puff, a cloud | beta |
| **Padisah Delay** | mint | Loop, a snail that repeats itself | beta |
| **Padisah Compressor** | grape | Squeeze, a squishy accordion | beta |
| **Padisah EQ** | teal | Trill, a songbird with a tuning-fork tail | beta |
| **Padisah Limiter** | navy | Brick, a stout little wall | beta |
| **Padisah Synth** | marigold | Tweak, an octopus with a knob in every arm | beta, new |

### Presets

<p align="center"><img src="docs/presets.png" alt="The preset list on Padisah Compressor" width="640"></p>

Every effect comes with 8 to 14 factory presets, grouped by what they're
for (Vocals, Drums, Mix bus, Creative and so on). The picker sits at the
top of each poster:

- **‹ ›** step through the presets; click the name for the whole list.
- A `*` after the name means you have changed something since loading it.
- Type a name at the bottom of the list and **Save** to keep your own
  sound. Hover one of yours and click **×** to delete it.
- Your presets are small text files, shared by the plugins and
  [Padisah](https://github.com/Batushn/padisah)'s mixer:
  - Linux: `~/.config/padisah-fx/presets/<effect>/`
  - macOS: `~/Library/Application Support/Padisah FX/Presets/<effect>/`
  - Windows: `%APPDATA%\Padisah FX\Presets\<effect>\`

Presets set parameters through the host like a knob move, so loading one
can be undone and automated.

## Padisah Synth

<p align="center"><img src="docs/synth.png" alt="Padisah Synth with Tweak" width="900"></p>

A synthesizer with everything on one poster: three oscillators, two
filters, four envelopes, ten LFOs, eight macros, a 64-line matrix, an
arpeggiator and three effect racks. **Drop a Serum 2 preset on it and it
plays.**

- **Five kinds of oscillator**, each with up to 16 unison voices and two
  warps:
  - **Wavetable**: 40 tables of its own, or any WAV, FLAC or AIFF.
  - **Sample**, **Multisample** (ten built-in instruments, or an SFZ),
    **Granular** and **Spectral**.
- **Spectral** takes a recording apart into its partials, so you can hold
  one moment for as long as you like, scan it at any speed without changing
  its pitch, cut it with a curve you draw, or vocode it with another
  oscillator.
- **Over 90 warps**: sync, bend, mirror, remap curves you draw, phase
  and frequency modulation from any other source, wave shapers, and 26 that
  work on the spectrum. The menu shows the ones that suit the oscillator.
  Jumps and corners are rounded off between the samples, so they don't rasp
  up high.
- **Over 100 filter types**, from ladders and steep slopes to combs, vowels
  and phasers.
- **Drag to modulate.** Pull any source onto any knob, the effects' knobs
  too. The red arc shows how far it goes, and the Matrix page lists it all,
  with curves, a second source to scale by, and rise and fall.
- **Effects**: sixteen kinds, plus the six Padisah effects themselves with
  their presets, in a main rack and two send buses, in any order.
- **66 presets** made for it, each with named macros. A click hears one, the
  arrow keys walk through them.
- **Key and velocity ranges** for every oscillator and the arpeggiator, so
  one preset can hold a bass on the left and a lead on the right.
- **MPE**, glide, legato, per-note randomness and undo for everything.

<p align="center"><img src="docs/synth-pages.webp" alt="The Effects, Matrix, Play and Browse pages" width="900"></p>

**Tweak** sits beside the scope and holds the eight macros, one in each
arm. Turn one and that arm comes up, the pointer of its knob turning along,
while Tweak bites its tongue and watches. A macro moved by the matrix moves
its arm too. It sings along with what you play, follows your pointer, and
hops when you click it or open another preset.

### Morph

<p align="center"><img src="docs/synth-morph.webp" alt="The Morph page: a pad with a sound in each corner and a circle drawn across it" width="900"></p>

- **Five sounds at once.** The knobs are in the middle of the pad and
  another sound waits in every corner. Drag, and oscillators, filters,
  envelopes and effects all turn into the other sound together. Every voice
  morphs on its own, so velocity or an LFO can send each note somewhere else.
- **Record a path.** Draw on the pad once and it goes that way again and
  again, in time with the song.
- **Roll the dice.** Four new sounds made from yours: brighter, softer,
  moving and rougher. You choose how far off they may be and what may
  change. Each one is played once, unheard, to make it as loud as the
  original.
- **Pure chords** retunes every chord as you play it, so thirds and fifths
  stop beating, the way singers do it.
- **Alive** builds every voice a little differently and lets its pitch,
  filter and envelopes wander, like an old analog polysynth.
- **Polish** keeps the lows in the middle, holds back harsh highs only while
  they stick out, and stops peaks at -1 dB.

### Serum 2 presets

Drop a `.SerumPreset` on the window, open it from **Browse**, or copy the
file and press Ctrl+V. Oscillators, filters, envelopes, LFO shapes, matrix
lines, macros, key ranges, arpeggiator patterns and effects are carried
over. What has no counterpart is listed under "Plays differently here".

- **Tables and samples.** A preset only *names* the factory tables and
  recordings it plays; they stay in Serum's own folder. If you own Serum 2,
  the synth finds that folder by itself (`Documents/Xfer/Serum 2 Presets`,
  under Wine too) and uses them where they are. If it lies elsewhere, press
  **Show me Serum's folder** once. Without it a close relative steps in,
  the oscillator says "stand-in", and the sound is similar, not the same.
- **Tried with the whole factory library.** All 741 presets that come with
  Serum 2 open and play, and the rules for tuning, key tracking, levels and
  modulation were worked out from what they store. The engine is this
  project's own, so expect a close match, not a bit-exact one.
- **Not there yet:** clips (the note loops Serum starts from the lowest
  octave; 136 of the 741 have some, and their keys still play the sound),
  modulation of single LFO points, and a multisample's timbre shift.
  Presets built on very sparse grains can come out quieter than in Serum.
- Serum 1 presets (`.fxp`) aren't read. Load and save them in Serum 2 first.
- On Linux, some DAWs don't pass drops on to a plugin's window. Browse and
  Ctrl+V work everywhere.

This project isn't connected to Xfer Records. Serum is their trademark, and
none of their presets, tables or samples are included here.

Measured (`cargo run -p lab --release --bin synth fine`):
- In tune within 0.1 cents from A0 to C8.
- **Fine**, the switch under the meter, runs the voices at four times the
  sample rate instead of twice. It is on by default, and always on when the
  DAW bounces to a file.
- Aliasing below 20 kHz, for notes from C1 to C7: a plain saw stays at
  -88 dB or lower, synced it is between -75 and -91 dB. The hardest warps
  are louder up high: Mirror reaches -56 dB at C7.
- The filters fall 6, 12, 18 and 24 dB an octave as their names say.
- Moving a knob, a macro or the pad leaves no steps in the sound: what it
  adds is 85 dB or more below the tone.
- Half of the presets need less than 7.3% of one core for a held note or a
  four-note chord with all their effects, and the heaviest 16%. Without Fine
  it is 6% and 13%.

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

## Padisah Delay

<p align="center"><img src="docs/delay.webp" alt="Padisah Delay with Loop" width="860"></p>

A stereo echo with a feedback loop that colours every repeat: each pass runs
through the cut filters, the character's own colour and a soft saturator,
so the echoes get darker, thinner and rounder as they fade.

- **Four characters**: Clean (exact digital echoes), Tape (wow and flutter,
  a low head bump, highs fading each pass), Analog (a dark, chorusy bucket
  brigade) and Dub (a narrow band and heavy saturation).
- **Time** in milliseconds, or **Sync** to the host tempo in note values
  from 1/32 to a whole note, with dotted and triplet values. Changing the
  time glides, so the pitch bends like a tape machine changing speed.
- **Stereo**, **Ping-pong** (the echoes bounce between the sides) or
  **Wide** (the right side repeats at 1.5x, straight against dotted).
- **Feedback** goes to 110%: past 100% the loop swells into
  self-oscillation and the saturator holds it at a level, for dub sirens.
- **Hold** loops what is in the line forever and lets nothing new in.
- **Twist** changes how the line is read, with overlapping grains:
  - **Reverse**: every echo plays the last stretch of time backwards.
  - **Crystal**: short reversed grains shifted by **Pitch**; fed back, each
    repeat climbs (or falls) again, into glassy, glittering cascades.
  - **Shimmer**: forward grains shifted by Pitch, rising with every repeat.
  - **Scatter**: grains from random places, now forwards, now backwards.

  **Pitch** (±12 semitones) and **Splice** (the grain length, 20 to 500 ms)
  shape them.
- Wobble, Grit, low/high cut in the loop, Ducking, Mix and Output.

The right half draws the echoes one hit makes along a timeline, left side
up and right side down, and lights each one as you hear it.

**Loop** stands on the time numerals. Its shell's spiral turns faster as the
echoes get louder, ghost shells trail off behind it (more with more
Feedback, further apart with longer times), its eye stalks reach up when
it is loud, and the shell rusts with Grit. Held, it tucks in and dozes.
With Reverse and Crystal it turns round; Crystal makes its shell ice-glass
and Shimmer a golden one, both glittering; with Scatter the ghost shells
jump about.

<p align="center"><img src="docs/delay-twists.png" alt="Reverse, Crystal, Shimmer and Scatter" width="860"></p>

<p align="center"><img src="docs/delay-dub-pingpong.png" alt="Dub, ping-pong" width="640"></p>

Measured (`cargo run -p lab --release --bin delay`): echoes land on the
exact sample from 1 ms to 2 s, Feedback at 110% settles between -5 and
-13 dBFS depending on the character, Tape's wow sways about ±20 cents at
full Wobble, Crystal and Shimmer land exactly on the set pitch, about
0.5% of one core.

## Padisah Compressor

<p align="center"><img src="docs/compressor.webp" alt="Padisah Compressor with Squeeze" width="860"></p>

A compressor with a soft knee and four characters, from transparent to
loud and proud.

- **Clean**: exact peak detection, the attack and release you set.
- **Opto**: a light cell. Slower to grab, and the release stretches the
  longer it has been working, so it never pumps; Colour adds even harmonics.
- **FET**: five times faster attack and a quicker release, for snap and
  bite; Colour pushes the odd harmonics.
- **Glue**: RMS detection and a knee of at least 10 dB, to hold a bus
  together.
- **Smash** presses every button in: 20:1, no knee, an instant attack, a
  short release and drive, for parallel crush (use it with **Mix**).

Threshold, Ratio (1:1 to 20:1), Attack, Release, Knee, Makeup with
**Auto gain**, **Auto release** (program-dependent), a sidechain highpass
(**SC HPF**, so the kick doesn't pump the whole mix), stereo **Link**,
**Colour**, Mix and Output.

The Threshold is the poster's numerals: drag them. On the right, the
transfer curve as a thick ink stroke with a dot riding it where your
signal is, and the last few seconds of gain reduction hanging from the top
like a curtain over the input.

**Squeeze** stands on the Threshold and is the gain reduction meter: its
bellows fold up as the compressor works and puff air out as it lets go.
It squints when it is working hard, blushes with Colour and goes red and
shouts when smashed. Opto gives it a light bulb that glows with the
reduction, FET a lightning badge, and Glue a drip of glue.

<p align="center"><img src="docs/compressor-characters.png" alt="Opto, FET, Glue and Smash" width="860"></p>

Measured (`cargo run -p lab --release --bin compressor`): the static curve
lands within 0.02 dB of the maths, attack and release take the time they
say (10 ms in, about 130 ms out in Clean), Smash grabs in under 0.1 ms,
about 0.35% of one core.

## Padisah EQ

<p align="center"><img src="docs/eq.webp" alt="Padisah EQ with Trill" width="900"></p>

A dynamic EQ where the curve is the instrument: it fills the window, with
the live spectrum (input and output) behind it.

- **Up to eight bands.** Double-click the curve to add one where you
  clicked (a cut at the very ends, a bell anywhere else).
  - Drag a dot to move it; hold Shift to go slow.
  - Scroll on it for Q; Shift-scroll to make it dynamic.
  - Double-click a dot to bypass it.
  - Alt-click or middle-click it, or press Delete, to remove it.
  - Right-click it for everything else.
- **Shapes**: bell, low and high shelf, low and high cut (12, 24, 36 or
  48 dB/oct, Q sets the resonance), notch, band pass and tilt.
- **Placement** per band: stereo, left, right, mid or side, so you can,
  say, cut mud from the middle only or open up the sides' top end.
- **Dynamic bands.** Give a band a Range and a Threshold:
  - With a negative Range it cuts only when its own frequency region gets
    loud, which tames a harsh resonance or a boomy note only when it rings.
  - With a positive Range it lifts the band when it plays.
  - The dot shows the range as a bar and the live gain as a moving point,
    and the curve moves with it.
- **Solo** a band to hear just its region, and **Bypass** it to compare.
- **Global controls**:
  - **Scale** sets the size of every move at once (-100% to 200%).
  - **Auto gain** holds the loudness steady as the curve changes.
  - **Attack** and **Release** set how fast the dynamic bands move.
  - **Output** sets the level.
- **Readout.** The pointer shows its frequency, the nearest note and the
  gain, and the graph's range switches between ±6, ±12 and ±24 dB.

Three characters:

- **Clean**: the curves exactly as drawn, nothing added.
- **Console**: proportional Q (a bell narrows as you push it, the way
  console EQs feel), shelves with a little overshoot, and a desk's line
  stage (odd harmonics around -50 dB).
- **Vintage**: a passive valve EQ: broad bells, gentle shelves, the famous
  dip just above a boosted low shelf, and a valve stage (2nd harmonic
  leading, around -35 dB).

Every band is a linear trapezoidal state-variable filter, and the curve on
screen is computed from the same coefficients, so what you see is what
you hear.

**Trill** stands on the selected band's numerals and wears your EQ:
- Boost the lows and its belly fills out.
- Push the mids and it raises its wings.
- Lift the highs and its crest stands up; cut them and it droops.
- It sings with the level, notes floating up, and its tuning-fork tail
  rings.
- Console puts headphones on it, Vintage a bow tie.

<p align="center"><img src="docs/eq-console-vintage.png" alt="Console and Vintage" width="900"></p>

Measured (`cargo run -p lab --release --bin eq`):
- With eight bands, the drawn curve and the output agree within 0.05 dB
  from 25 Hz to 18 kHz in every character.
- The cuts fall exactly 12/24/36/48 dB an octave.
- A dynamic band leaves the signal alone under its threshold, works at
  4:1 above it and stops at its range.
- Eight dynamic bands use about 0.33% of one core.

In [Padisah](https://github.com/Batushn/padisah)'s mixer the same sound
runs with a simpler fixed layout: a low cut, a low shelf, two bells, a
high shelf and a high cut.

## Padisah Limiter

<p align="center"><img src="docs/limiter.webp" alt="Padisah Limiter with Brick" width="860"></p>

A look-ahead brickwall limiter for the end of the chain. Gain is the huge
numerals: drag them up and the track gets louder while nothing gets past
the Ceiling.

- **Three characters**:
  - **Clean**: the gain eases in over the whole look-ahead and the release
    lengthens while it keeps working, so dense mixes don't pump.
  - **Punch**: the gain comes in later, so the front of each hit gets
    through before the wall: punchier drums, a touch more edge.
  - **Loud**: a soft clipper shaves the peaks first and the release is
    quicker. The loudest, with some grit when pushed.
- **True peak** looks between the samples (8x), so the peaks a DAC or an
  MP3/AAC encoder would make stay under the ceiling too.
- **Ceiling**, **Release**, **Look-ahead** (0.1 to 5 ms) and stereo
  **Link**. The latency is fixed at 5 ms whatever the look-ahead, so
  changing it never shifts your timing.
- **Unity gain** takes the gain back off at the output: hear what the
  limiting does to the sound, not how much louder it got.
- **Loudness meter** (EBU R128): momentary, short-term and integrated
  LUFS and the true peak of the output. Click the integrated reading to
  start it over.

The right half shows the last few seconds: what hits the wall faint, what
comes out in ink, the ceiling dashed, and the gain reduction hanging below.

**Brick** stands on the numerals and holds back a wave. The harder the
limiter works the bigger the wave: Brick leans into it with a palm on
the water and a fist up, squints, sweats, and the spray flies over its
head. Punch puts boxing gloves on it, Loud a hard hat, and with true peak
on it wears a gold star.

<p align="center"><img src="docs/limiter-punch-loud.png" alt="Punch and Loud" width="860"></p>

Measured (`cargo run -p lab --release --bin limiter`), hot drums and bass
pushed 12 dB into a -1 dB ceiling:
- No sample ever passes the ceiling in any character, and with true peak
  on the 8x-interpolated waveform stays under it as well (worst -1.08
  dBTP).
- From -11.7 LUFS the track comes out at -8.9 (Clean), -7.7 (Punch) and
  -4.3 LUFS (Loud).
- The meter reads a -23 dBFS 1 kHz tone at exactly -23.0 LUFS.
- About 1.4% of one core with true peak and the meter, 0.9% without.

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

Download the zip for your system. Each has all seven plugins as CLAP and
VST3:

| | |
| --- | --- |
| **Linux** (x86_64) | [padisah-fx-linux.zip](https://github.com/Batushn/padisah-fx/releases/latest/download/padisah-fx-linux.zip) |
| **Windows** (x64) | [padisah-fx-windows.zip](https://github.com/Batushn/padisah-fx/releases/latest/download/padisah-fx-windows.zip) |
| **macOS** (Apple Silicon) | [padisah-fx-macos.zip](https://github.com/Batushn/padisah-fx/releases/latest/download/padisah-fx-macos.zip) |

- **Linux and macOS:** unzip, then run `bash install.sh` in the folder.
  It copies the plugins to your CLAP and VST3 folders.
- **Windows:** unzip and copy the bundles by hand (folders below).

Then rescan plugins in your DAW. All releases are on the
[releases page](https://github.com/Batushn/padisah-fx/releases), or build
them yourself (below).

| OS | CLAP | VST3 |
| --- | --- | --- |
| Linux | `~/.clap` | `~/.vst3` |
| Windows | `C:\Program Files\Common Files\CLAP` | `C:\Program Files\Common Files\VST3` |
| macOS | `~/Library/Audio/Plug-Ins/CLAP` | `~/Library/Audio/Plug-Ins/VST3` |

The macOS builds are unsigned. `install.sh` clears the quarantine flag; if
a DAW still refuses them, allow them under System Settings → Privacy &
Security.

## Build

You need a recent stable Rust. On Linux, install the ALSA, JACK, X11/XCB
and OpenGL development packages as well (the exact list is in
[`.github/workflows/build.yml`](.github/workflows/build.yml)).

```sh
cargo xtask bundle padisah-reverb --release      # → target/bundled/*.clap, *.vst3
cargo xtask bundle padisah-saturator --release
cargo xtask bundle padisah-delay --release
cargo xtask bundle padisah-compressor --release
cargo xtask bundle padisah-eq --release
cargo xtask bundle padisah-limiter --release
cargo xtask bundle padisah-synth --release

# standalone apps, handy for trying things out
cargo run -p padisah-reverb --features standalone --release

# two runs: every plugin exports the same entry points, and the synth contains the effects
cargo test --release --workspace --exclude padisah-synth --exclude lab
cargo test --release -p padisah-synth -p lab
cargo run -p lab --release                 # saturator: harmonics, aliasing, CPU
cargo run -p lab --release --bin reverb    # reverb: decay, density, stereo, CPU
cargo run -p lab --release --bin delay     # delay: timing, loop colour, runaway, wow, CPU
cargo run -p lab --release --bin compressor # compressor: static curve, timing, colour, CPU
cargo run -p lab --release --bin eq        # eq: drawn vs heard, slopes, dynamics, colour, CPU
cargo run -p lab --release --bin limiter   # limiter: ceiling, true peak, loudness, CPU
cargo run -p lab --release --bin synth fine # synth: tuning, aliasing, filter slopes, CPU (leave out fine for twice the rate)
# every Serum 2 preset in a folder: level, peak, CPU, what's missing
cargo run -p padisah-synth --release --example survey -- "$HOME/Documents/Xfer/Serum 2 Presets/Presets"
cargo run -p lab --release --bin puff      # mascot poses as SVG (also pep, loop, squeeze, trill, brick, tweak)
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
plugins/delay      dsp.rs (no deps), snail.rs (the mascot), the plugin and editor
plugins/compressor dsp.rs (no deps), squeeze.rs (the mascot), the plugin and editor
plugins/eq         dsp.rs (no deps), trill.rs (the mascot), spectrum.rs, the plugin and editor
plugins/limiter    dsp.rs (no deps, with the loudness meter), brick.rs (the mascot), the plugin and editor
plugins/synth      engine/ (the sound), serum/ (reading its presets), fx/, vary.rs (the dice), presets.txt, tweak.rs (the mascot), the plugin and editor
vendor             baseview and egui-baseview, changed to take dropped files
tools/lab          offline measurements and mascot sheets
xtask              bundler (NIH-plug)
```

## Roadmap

- [x] Saturator and Pep
- [x] Reverb and Puff, with eras, shimmer and ducking
- [x] Delay and Loop, with sync, ping-pong, runaway feedback, hold and
      reverse/crystal/shimmer/scatter twists
- [x] Compressor and Squeeze, with four characters and Smash
- [x] EQ and Trill: eight bands, dynamics, mid/side, solo, clean,
      console and vintage curves, analyser
- [x] Limiter and Brick: clean, punch and loud, true peak, loudness meter
- [x] Presets: factory sets for every plugin, your own saved as files
- [x] Synth and Tweak: wavetables, samples, grains and spectra, opens Serum 2 presets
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
