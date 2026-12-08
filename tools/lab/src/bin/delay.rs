//! Delay measurements: echo timing, how much each pass keeps per mode, how
//! runaway feedback settles, wow depth, CPU.
//! `cargo run -p lab --release --bin delay`
use padisah_delay::dsp::{self, Delay, Mode, Routing, Settings, Twist};
use std::time::Instant;

const RATE: f32 = 48_000.0;

fn run(s: &Settings, secs: f32, input: impl Fn(usize) -> f32) -> Vec<[f32; 2]> {
    let mut d = Delay::new(RATE);
    d.set(s);
    d.reset();
    (0..(RATE * secs) as usize)
        .map(|i| {
            let x = input(i);
            d.process([x, x])
        })
        .collect()
}

fn main() {
    let mut report = String::new();
    let mut say = |line: String| {
        println!("{line}");
        report += &line;
        report.push('\n');
    };

    say("Echo timing (Clean, no wobble): where the first echo's peak lands".into());
    for ms in [1.0f32, 37.0, 250.0, 1000.0, 2000.0] {
        let s = Settings { mode: Mode::Clean, wobble: 0.0, grit: 0.0, sync: false, time_ms: ms, feedback: 0.0, mix: 1.0, low_cut_hz: 10.0, high_cut_hz: 20_000.0, ..Settings::default() };
        let y = run(&s, ms * 0.001 + 0.05, |i| if i == 0 { 1.0 } else { 0.0 });
        let (i, _) = y.iter().enumerate().map(|(i, f)| (i, f[0].abs())).fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
        let want = ms * 0.001 * RATE;
        say(format!("  {ms:>6.0} ms  → {:>9.2} ms  (error {:+.2} samples)", i as f32 / RATE * 1000.0, i as f32 - want.max(2.0)));
    }

    say("\nWhat one pass keeps at 1 kHz, and the repeats until -60 dB at 50% feedback".into());
    for mode in Mode::ALL {
        let s = Settings { mode, feedback: 0.5, ..Settings::default() };
        let g = dsp::pass_gain(&s, RATE);
        let n = dsp::echoes(&s, 200).len();
        say(format!("  {:<7} {:>6.2} dB per pass, {n:>2} audible repeats", mode.name(), 20.0 * g.log10()));
    }

    say("\nFeedback at 110%: the loop runs away and settles (peak over the last second)".into());
    for mode in Mode::ALL {
        let s = Settings { mode, feedback: 1.1, grit: 0.25, sync: false, time_ms: 120.0, mix: 1.0, ..Settings::default() };
        let y = run(&s, 8.0, |i| if i < 2400 { (i as f32 * 0.08).sin() * 0.5 } else { 0.0 });
        let late = y[y.len() - RATE as usize..].iter().map(|f| f[0].abs().max(f[1].abs())).fold(0.0f32, f32::max);
        say(format!("  {:<7} settles at {:>6.2} dBFS", mode.name(), 20.0 * late.max(1e-9).log10()));
    }

    say("\nWow: pitch sway of a held 1 kHz tone through one echo (Wobble 100%)".into());
    for mode in Mode::ALL {
        let s = Settings { mode, wobble: 1.0, feedback: 0.0, sync: false, time_ms: 300.0, mix: 1.0, low_cut_hz: 10.0, high_cut_hz: 20_000.0, ..Settings::default() };
        let y = run(&s, 4.0, |i| (i as f32 / RATE * std::f32::consts::TAU * 1000.0).sin() * 0.25);
        // zero crossings per 10 ms window → frequency
        let w = (RATE * 0.01) as usize;
        let mut lo = f32::MAX;
        let mut hi = f32::MIN;
        for k in ((RATE * 1.0) as usize..y.len() - w).step_by(w) {
            let z = (k..k + w).filter(|&i| y[i][0] <= 0.0 && y[i + 1][0] > 0.0).count() as f32;
            let first = (k..k + w).find(|&i| y[i][0] <= 0.0 && y[i + 1][0] > 0.0);
            let last = (k..k + w).rev().find(|&i| y[i][0] <= 0.0 && y[i + 1][0] > 0.0);
            if let (Some(a), Some(b)) = (first, last) {
                if z > 1.0 {
                    let f = (z - 1.0) / ((b - a) as f32 / RATE);
                    lo = lo.min(f);
                    hi = hi.max(f);
                }
            }
        }
        let cents = 1200.0 * (hi / lo).log2() * 0.5;
        say(format!("  {:<7} ±{cents:>5.1} cents", mode.name()));
    }

    say("\nTwist: a 300 Hz tone through one echo, measured pitch".into());
    for (twist, st) in [(Twist::Shimmer, 12.0), (Twist::Shimmer, 7.0), (Twist::Crystal, 12.0), (Twist::Crystal, -12.0), (Twist::Reverse, 0.0)] {
        let s = Settings { mode: Mode::Clean, wobble: 0.0, twist, pitch_st: st, feedback: 0.0, sync: false, time_ms: 250.0, mix: 1.0, low_cut_hz: 10.0, high_cut_hz: 20_000.0, ..Settings::default() };
        let y = run(&s, 2.0, |i| (i as f32 / RATE * std::f32::consts::TAU * 300.0).sin() * 0.3);
        let seg = &y[(RATE * 0.8) as usize..];
        let n = seg.windows(2).filter(|w| w[0][0] <= 0.0 && w[1][0] > 0.0).count() as f32;
        let hz = n / (seg.len() as f32 / RATE);
        let want = 300.0 * 2f32.powf(st / 12.0);
        say(format!("  {:<8} {st:>+5.0} st → {hz:>6.1} Hz (expected {want:.1})", twist.name()));
    }

    say("\nCPU (one stereo instance, 48 kHz)".into());
    for (mode, routing) in [(Mode::Clean, Routing::Stereo), (Mode::Tape, Routing::PingPong), (Mode::Dub, Routing::Wide)] {
        let s = Settings { mode, routing, ..Settings::default() };
        let mut d = Delay::new(RATE);
        d.set(&s);
        let n = (RATE * 10.0) as usize;
        let t0 = Instant::now();
        let mut acc = 0.0;
        for i in 0..n {
            let x = ((i % 997) as f32 / 997.0 - 0.5) * 0.3;
            acc += d.process([x, -x])[0];
        }
        let secs = t0.elapsed().as_secs_f32();
        say(format!("  {:<7} {:<8} {:>5.2}% of a core   ({acc:.0})", mode.name(), format!("{routing:?}"), secs / 10.0 * 100.0));
    }

    std::fs::create_dir_all("lab-out").ok();
    std::fs::write("lab-out/delay.txt", report).unwrap();
}
