//! Limiter measurements: the ceiling held (samples and true peak) on hot
//! drums in every character, how much louder each gets, the loudness
//! meter's calibration, the latency, CPU.
//! `cargo run -p lab --release --bin limiter`
use padisah_fx_dsp::{db_to_gain, gain_to_db};
use padisah_limiter::dsp::{Limiter, Loudness, Mode, Settings};
use std::f32::consts::{PI, TAU};
use std::time::Instant;

const RATE: f32 = 48_000.0;

/// Hot drums with a bassline: sharp decaying hits over a low tone.
fn music(i: usize) -> [f32; 2] {
    let beat = i % 12_000;
    let env = (-(beat as f32) / 2400.0).exp();
    let n = (((i as u64).wrapping_mul(2654435761) >> 7) % 2000) as f32 / 1000.0 - 1.0;
    let kick = (beat as f32 / RATE * TAU * (50.0 + 90.0 * env)).sin() * env;
    let bass = (i as f32 / RATE * TAU * 55.0).sin() * 0.3;
    let hat = n * (-((i % 3000) as f32) / 300.0).exp() * 0.25;
    let l = 0.7 * kick + bass + hat;
    [l, 0.7 * kick + bass - hat]
}

/// The true peak by 8x band-limited interpolation (64 taps a side).
fn true_peak(y: &[f32]) -> f32 {
    let taps = 64i32;
    let mut peak = y.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    for i in taps as usize..y.len() - taps as usize {
        for p in 1..8 {
            let f = p as f32 / 8.0;
            let mut v = 0.0;
            for j in -taps..taps {
                let x = j as f32 - f;
                let w = 0.5 + 0.5 * (PI * x / (taps as f32 + 1.0)).cos();
                v += y[(i as i32 + j) as usize] * (PI * x).sin() / (PI * x) * w;
            }
            peak = peak.max(v.abs());
        }
    }
    peak
}

fn main() {
    let mut report = String::new();
    let mut say = |line: String| {
        println!("{line}");
        report += &line;
        report.push('\n');
    };

    let n = (RATE * 6.0) as usize;
    let dry: Vec<[f32; 2]> = (0..n).map(music).collect();
    let mut m = Loudness::new(RATE);
    dry.iter().for_each(|x| m.process(*x));
    say(format!("Drums and bass, 6 s: {:.1} LUFS, peak {:.1} dBFS", m.integrated(), gain_to_db(dry.iter().fold(0.0f32, |a, v| a.max(v[0].abs()).max(v[1].abs())))));
    say("\n+12 dB into a -1 dB ceiling: sample peak, true peak (8x), loudness".into());
    for mode in Mode::ALL {
        for tp in [false, true] {
            let s = Settings { mode, gain_db: 12.0, ceiling_db: -1.0, true_peak: tp, ..Settings::default() };
            let mut l = Limiter::new(RATE);
            l.set(&s);
            let y: Vec<[f32; 2]> = dry.iter().map(|x| l.process(*x)).collect();
            let left: Vec<f32> = y.iter().map(|v| v[0]).collect();
            let sp = left.iter().fold(0.0f32, |a, v| a.max(v.abs()));
            let mut m = Loudness::new(RATE);
            y.iter().for_each(|x| m.process(*x));
            say(format!(
                "  {:<6} true peak {:<3}  sample {:>6.2} dB   true {:>6.2} dB   {:>6.1} LUFS",
                mode.name(),
                if tp { "on" } else { "off" },
                gain_to_db(sp),
                gain_to_db(true_peak(&left)),
                m.integrated()
            ));
        }
    }

    say("\nLoudness meter: 1 kHz sine at -23 dBFS, both channels (EBU: -23.0 LUFS)".into());
    let mut m = Loudness::new(RATE);
    let a = db_to_gain(-23.0);
    for i in 0..(RATE * 20.0) as usize {
        let v = (i as f32 / RATE * TAU * 997.0).sin() * a;
        m.process([v, v]);
    }
    say(format!("  momentary {:.2}  short term {:.2}  integrated {:.2} LUFS", m.momentary(), m.short_term(), m.integrated()));

    let l = Limiter::new(RATE);
    say(format!("\nLatency: {} samples ({:.2} ms), whatever the look-ahead", l.latency(), l.latency() as f32 / RATE * 1000.0));

    say("\nCPU (one stereo instance, 48 kHz, with the loudness meter)".into());
    for tp in [false, true] {
        let s = Settings { gain_db: 12.0, true_peak: tp, ..Settings::default() };
        let mut l = Limiter::new(RATE);
        l.set(&s);
        let mut m = Loudness::new(RATE);
        let secs = 10;
        let t0 = Instant::now();
        let mut acc = 0.0;
        for i in 0..(RATE as usize * secs) {
            let y = l.process(dry[i % n]);
            m.process(y);
            acc += y[0];
        }
        let e = t0.elapsed().as_secs_f32();
        say(format!("  true peak {:<3} {:>5.2}% of a core   ({acc:.0})", if tp { "on" } else { "off" }, e / secs as f32 * 100.0));
    }

    std::fs::create_dir_all("lab-out").ok();
    std::fs::write("lab-out/limiter.txt", report).unwrap();
}
