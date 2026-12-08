//! Compressor measurements: the static curve against the maths, attack and
//! release times per character, what Colour adds, CPU.
//! `cargo run -p lab --release --bin compressor`
use padisah_compressor::dsp::{Compressor, Mode, Settings};
use std::f32::consts::TAU;
use std::time::Instant;

const RATE: f32 = 48_000.0;

fn sine(i: usize, hz: f32, amp: f32) -> f32 {
    (i as f32 / RATE * TAU * hz).sin() * amp
}

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

/// Peak of the last `secs` of the left channel.
fn tail_peak(y: &[[f32; 2]], secs: f32) -> f32 {
    y[y.len() - (RATE * secs) as usize..].iter().map(|f| f[0].abs()).fold(0.0, f32::max)
}

fn run(s: &Settings, n: usize, input: impl Fn(usize) -> f32) -> (Vec<[f32; 2]>, Vec<f32>) {
    let mut c = Compressor::new(RATE);
    c.set(s);
    c.reset();
    let mut gr = Vec::with_capacity(n);
    let y = (0..n)
        .map(|i| {
            let x = input(i);
            let y = c.process([x, x]);
            gr.push(c.reduction());
            y
        })
        .collect();
    (y, gr)
}

/// Milliseconds until `gr` first crosses `level` after sample `from`.
fn crossing(gr: &[f32], from: usize, level: f32, rising: bool) -> f32 {
    let i = gr[from..].iter().position(|g| if rising { *g >= level } else { *g <= level }).unwrap_or(gr.len() - from);
    i as f32 / RATE * 1000.0
}

fn main() {
    let mut report = String::new();
    let mut say = |line: String| {
        println!("{line}");
        report += &line;
        report.push('\n');
    };

    say("Static curve (Clean, -20 dB threshold, 4:1, hard knee): 1 kHz sine, steady gain reduction".into());
    let s = Settings { threshold_db: -20.0, ratio: 4.0, knee_db: 0.0, auto_makeup: false, attack_ms: 1.0, release_ms: 50.0, ..Settings::default() };
    for level in [-30.0f32, -20.0, -12.0, -6.0, 0.0] {
        let amp = 10f32.powf(level / 20.0);
        let (y, _) = run(&s, (RATE * 1.0) as usize, |i| sine(i, 1000.0, amp));
        let got = level - db(tail_peak(&y, 0.2));
        say(format!("  in {level:>5.0} dB → reduction {got:>5.2} dB (maths {:>5.2})", s.reduction(level)));
    }

    say("\nTiming: a -6 dB burst into -30 dB threshold, 10:1 (ms to 63% in, and back to 37% out)".into());
    for mode in Mode::ALL {
        let s = Settings { mode, threshold_db: -30.0, ratio: 10.0, knee_db: 0.0, attack_ms: 10.0, release_ms: 120.0, auto_makeup: false, ..Settings::default() };
        let on = (RATE * 1.0) as usize;
        let (_, gr) = run(&s, on * 4, |i| if i < on { sine(i, 1000.0, 0.5) } else { sine(i, 1000.0, 0.0005) });
        let full = gr[on - 1];
        let attack = crossing(&gr, 0, full * 0.63, true);
        let release = crossing(&gr, on, full * 0.37, false);
        say(format!("  {:<6} {full:>5.1} dB held · attack {attack:>6.2} ms · release {release:>7.1} ms", mode.name()));
    }
    let s = Settings { smash: true, threshold_db: -30.0, auto_makeup: false, ..Settings::default() };
    let on = (RATE * 1.0) as usize;
    let (_, gr) = run(&s, on * 4, |i| if i < on { sine(i, 1000.0, 0.5) } else { sine(i, 1000.0, 0.0005) });
    let full = gr[on - 1];
    say(format!("  Smash  {full:>5.1} dB held · attack {:>6.2} ms · release {:>7.1} ms", crossing(&gr, 0, full * 0.63, true), crossing(&gr, on, full * 0.37, false)));

    say("\nColour 100%: harmonics a -6 dB 200 Hz sine picks up (level of 2nd and 3rd)".into());
    for mode in Mode::ALL {
        let s = Settings { mode, colour: 1.0, threshold_db: -12.0, auto_makeup: false, ..Settings::default() };
        let n = (RATE * 2.0) as usize;
        let (y, _) = run(&s, n, |i| sine(i, 200.0, 0.5));
        let seg = &y[n / 2..];
        let h = |k: f32| {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (i, f) in seg.iter().enumerate() {
                let a = (i as f64 / RATE as f64) * std::f64::consts::TAU * (200.0 * k) as f64;
                re += f[0] as f64 * a.cos();
                im += f[0] as f64 * a.sin();
            }
            ((re * re + im * im).sqrt() * 2.0 / seg.len() as f64) as f32
        };
        let f = h(1.0);
        say(format!("  {:<6} 2nd {:>6.1} dB · 3rd {:>6.1} dB (re. fundamental)", mode.name(), db(h(2.0) / f), db(h(3.0) / f)));
    }

    say("\nCPU (one stereo instance, 48 kHz)".into());
    for mode in Mode::ALL {
        let s = Settings { mode, colour: 0.5, sc_hpf_hz: 120.0, auto_release: true, ..Settings::default() };
        let mut c = Compressor::new(RATE);
        c.set(&s);
        let n = (RATE * 10.0) as usize;
        let t0 = Instant::now();
        let mut acc = 0.0;
        for i in 0..n {
            let x = ((i % 997) as f32 / 997.0 - 0.5) * 0.8;
            acc += c.process([x, -x])[0];
        }
        let secs = t0.elapsed().as_secs_f32();
        say(format!("  {:<6} {:>5.2}% of a core   ({acc:.0})", mode.name(), secs / 10.0 * 100.0));
    }

    std::fs::create_dir_all("lab-out").ok();
    std::fs::write("lab-out/compressor.txt", report).unwrap();
}
