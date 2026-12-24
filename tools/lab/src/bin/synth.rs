//! Synth measurements: tuning over the keyboard, aliasing of the wavetable
//! oscillator and its warps, filter slopes, envelope times, what the
//! factory presets cost.
//! `cargo run -p lab --release --bin synth [fine]`
use padisah_synth::engine::{Synth, Transport};
use padisah_synth::names::{FilterKind, Warp};
use padisah_synth::patch::Patch;
use padisah_synth::presets;
use padisah_synth::program::Program;
use padisah_synth::spec::cutoff_knob;
use rustfft::num_complex::Complex;
use rustfft::FftPlanner;
use std::f64::consts::TAU;
use std::time::Instant;

const RATE: f32 = 48_000.0;
const N: usize = 1 << 16;

fn synth(p: &Patch) -> Synth {
    let mut s = Synth::new(RATE, Box::new(Program::new(p, RATE)));
    for (i, v) in p.values.iter().enumerate() {
        s.jump(i, *v);
    }
    s.set_transport(Transport { tempo: 120.0, beat: Some(0.0), playing: true });
    s.set_fine(FINE.load(std::sync::atomic::Ordering::Relaxed));
    s
}

fn run(s: &mut Synth, n: usize) -> Vec<f32> {
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    for (a, b) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
        s.process(a, b);
    }
    l
}

/// Whether the voices run at the fine rate, for the whole run.
static FINE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The power of each bin of a held note, once it has settled.
fn spectrum(p: &Patch, key: u8) -> Vec<f64> {
    let mut s = synth(p);
    s.note_on(key, 0, -1, 1.0);
    run(&mut s, 12_000);
    let x = run(&mut s, N);
    // Blackman-Harris: its sidelobes stay under -92 dB
    let mut b: Vec<Complex<f64>> = x
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let a = TAU * i as f64 / N as f64;
            Complex::new(*v as f64 * (0.35875 - 0.48829 * a.cos() + 0.14128 * (2.0 * a).cos() - 0.01168 * (3.0 * a).cos()), 0.0)
        })
        .collect();
    FftPlanner::new().plan_fft_forward(N).process(&mut b);
    b[..N / 2].iter().map(|c| c.norm_sqr()).collect()
}

fn hz(key: u8) -> f64 {
    440.0 * 2f64.powf((key as f64 - 69.0) / 12.0)
}

/// The energy between `f` and its neighbourhood, a few bins each way.
fn line(s: &[f64], f: f64) -> f64 {
    let k = (f * N as f64 / RATE as f64).round() as usize;
    s[k.saturating_sub(4)..(k + 5).min(s.len())].iter().sum()
}

/// What isn't a harmonic of the note against what is, from 20 Hz to 20 kHz.
fn alias(p: &Patch, key: u8) -> f64 {
    let s = spectrum(p, key);
    let step = hz(key) * N as f64 / RATE as f64;
    let (mut good, mut bad) = (0.0, 1e-30);
    let top = (20_000.0 / RATE as f64 * N as f64) as usize;
    for (k, v) in s.iter().enumerate().take(top).skip(28) {
        let off = (k as f64 / step - (k as f64 / step).round()).abs() * step;
        if off <= 5.0 && k as f64 > step * 0.5 {
            good += v;
        } else {
            bad += v;
        }
    }
    10.0 * (bad / good).log10()
}

/// The initial patch without the randomness of the start.
fn plain() -> Patch {
    let mut p = Patch::default();
    p.set("a_rand", 0.0);
    p
}

fn main() {
    FINE.store(std::env::args().any(|a| a == "fine"), std::sync::atomic::Ordering::Relaxed);
    let mut report = String::new();
    let mut say = |line: String| {
        println!("{line}");
        report += &line;
        report.push('\n');
    };

    say("Tuning: the saw from A0 to C8, how far the fundamental is off".into());
    let mut worst = (0.0f64, 0);
    for key in (21..=108).step_by(3) {
        let s = spectrum(&plain(), key);
        let at = hz(key) * N as f64 / RATE as f64;
        let k = (at.round() as usize - 2..=at.round() as usize + 2).max_by(|a, b| s[*a].total_cmp(&s[*b])).unwrap();
        // the window's main lobe is close to a parabola in decibels
        let (a, b, c) = (s[k - 1].ln(), s[k].ln(), s[k + 1].ln());
        let f = (k as f64 + 0.5 * (a - c) / (a - 2.0 * b + c)) * RATE as f64 / N as f64;
        let cents = 1200.0 * (f / hz(key)).log2();
        if cents.abs() > worst.0.abs() {
            worst = (cents, key);
        }
    }
    say(format!("  at most {:.2} cents (key {})", worst.0.abs(), worst.1));

    say("\nAliasing: everything up to 20 kHz that isn't a harmonic, against the harmonics".into());
    say(format!("  {:<22} {:>8} {:>8} {:>8} {:>8} {:>8}", "", "C1", "C3", "C5", "C6", "C7"));
    for (name, warp, amount) in [
        ("saw", Warp::Off, 0.0),
        ("saw, Sync 40%", Warp::Sync, 0.4),
        ("saw, Bend + 60%", Warp::BendPos, 0.6),
        ("saw, Mirror 100%", Warp::Mirror, 1.0),
        ("saw, PWM 50%", Warp::Pwm, 0.5),
        ("saw, Flip 30%", Warp::Flip, 0.3),
        ("saw, Asym + 60%", Warp::AsymPos, 0.6),
        ("saw, Remap 4 100%", Warp::Remap4, 1.0),
        ("saw, Quantize 60%", Warp::Quantize, 0.6),
        ("saw, Tube 50%", Warp::Tube, 0.5),
        ("saw, Hard clip 50%", Warp::HardClip, 0.5),
        ("saw, Sine fold 50%", Warp::SinFold, 0.5),
    ] {
        let mut p = plain();
        p.set("a_warp1", warp.index() as f32);
        p.set("a_amt1", amount);
        let v: Vec<String> = [24, 48, 72, 84, 96].iter().map(|k| format!("{:>5.0} dB", alias(&p, *k))).collect();
        say(format!("  {name:<22} {}", v.join(" ")));
    }

    say("\nFilters at 500 Hz on a low saw: the fall from 2 to 4 kHz".into());
    let dry = spectrum(&plain(), 33);
    for kind in [FilterKind::ALL[0], FilterKind::ALL[1], FilterKind::ALL[2], FilterKind::ALL[3]] {
        let mut p = plain();
        p.set("f1_on", 1.0);
        p.set("f1_kind", kind.index() as f32);
        p.set("f1_cutoff", cutoff_knob(500.0));
        p.set("f1_reso", 0.0);
        let wet = spectrum(&p, 33);
        let g = |f: f64| 10.0 * (line(&wet, (f / hz(33)).round() * hz(33)) / line(&dry, (f / hz(33)).round() * hz(33))).log10();
        say(format!("  {:<10} {:>6.1} dB", kind.show(), g(4000.0) - g(2000.0)));
    }

    say("\nEnvelope: attack to the top, and the release to the end".into());
    for (a, r) in [(0.01f32, 0.05f32), (0.1, 0.2), (1.0, 1.0)] {
        let mut p = plain();
        p.set("env1_attack", a);
        p.set("env1_release", r);
        let mut s = synth(&p);
        s.note_on(81, 0, -1, 1.0);
        let x = run(&mut s, (RATE * (a + 0.3)) as usize);
        // the loudest of each cycle or so
        let level: Vec<f32> = x.chunks(48).map(|c| c.iter().fold(0.0f32, |m, v| m.max(v.abs()))).collect();
        let top = level.iter().rev().take(200).fold(0.0f32, |m, v| m.max(*v));
        let up = level.iter().position(|v| *v > top * 0.985).unwrap_or(0);
        s.note_off(81, 0, -1, 0.0);
        let mut n = 0;
        while s.is_sounding() && n < 100_000 {
            run(&mut s, 48);
            n += 1;
        }
        say(format!("  attack {:>5.0} ms: {up:>5} ms    release {:>5.0} ms: {n:>5} ms", a * 1000.0, r * 1000.0));
    }

    say("\nCPU: the factory presets, one held note or a chord of four, 48 kHz".into());
    let mut cost: Vec<(f32, &str)> = presets::list()
        .iter()
        .map(|f| {
            let p = f.patch();
            let mut s = synth(&p);
            let keys: &[u8] = if p.get("mono") > 0.5 { &[41] } else { &[53, 60, 65, 69] };
            keys.iter().for_each(|k| s.note_on(*k, 0, -1, 0.8));
            run(&mut s, 4800);
            let t = Instant::now();
            run(&mut s, RATE as usize);
            (t.elapsed().as_secs_f32() * 100.0, f.name)
        })
        .collect();
    cost.sort_by(|a, b| a.0.total_cmp(&b.0));
    say(format!("  {} presets, half of them under {:.1}% of a core", cost.len(), cost[cost.len() / 2].0));
    for (c, name) in cost.iter().rev().take(3) {
        say(format!("  {name:<16} {c:>5.1}%"));
    }

    std::fs::create_dir_all("lab-out").ok();
    std::fs::write("lab-out/synth.txt", report).unwrap();
}
