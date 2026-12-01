//! Reverb measurements: decay time accuracy per mode, stereo correlation,
//! echo density, tail colour, CPU. `cargo run -p lab --release --bin reverb`
use padisah_reverb::dsp::{Mode, Reverb, Settings};
use std::time::Instant;

const RATE: f32 = 48_000.0;

fn ir(s: &Settings, secs: f32) -> Vec<[f32; 2]> {
    let mut r = Reverb::new(RATE);
    r.set(&Settings { mix: 1.0, ..*s });
    r.reset();
    (0..(RATE * secs) as usize).map(|i| r.process(if i == 0 { [1.0, 1.0] } else { [0.0; 2] })).collect()
}

fn schroeder(ir: &[[f32; 2]]) -> Vec<f64> {
    let e: Vec<f64> = ir.iter().map(|f| (f[0] as f64).powi(2) + (f[1] as f64).powi(2)).collect();
    let mut acc = 0.0;
    let mut c = vec![0.0; e.len()];
    for i in (0..e.len()).rev() {
        acc += e[i];
        c[i] = acc;
    }
    let t = c[0];
    c.iter().map(|v| 10.0 * (v / t).log10()).collect()
}

fn t30(db: &[f64]) -> f32 {
    let a = db.iter().position(|v| *v < -5.0).unwrap();
    let b = db.iter().position(|v| *v < -35.0).unwrap_or(db.len() - 1);
    (b - a) as f32 / RATE * 2.0
}

/// Normalised echo density (Abel & Huang) over a 20 ms window at `at` s:
/// 1.0 means Gaussian-like, fully dense.
fn echo_density(ir: &[[f32; 2]], at: f32) -> f32 {
    let c = (at * RATE) as usize;
    let w = (0.02 * RATE) as usize;
    let seg: Vec<f32> = ir[c - w / 2..c + w / 2].iter().map(|f| f[0]).collect();
    let sd = (seg.iter().map(|v| v * v).sum::<f32>() / seg.len() as f32).sqrt();
    let outside = seg.iter().filter(|v| v.abs() > sd).count() as f32 / seg.len() as f32;
    outside / 0.3173
}

fn main() {
    println!("Padisah Reverb lab");
    println!("  decay accuracy (T30 vs set, damping off):");
    for mode in Mode::ALL {
        let mut row = format!("    {:6}", mode.name());
        for d in [0.5f32, 1.5, 4.0, 8.0] {
            let s = Settings { mode, decay_s: d, damping: 0.0, early: 0.0, predelay_ms: 0.0, low_cut_hz: 10.0, high_cut_hz: 22_000.0, ..Settings::default() };
            let t = t30(&schroeder(&ir(&s, d * 1.5 + 0.4)));
            row += &format!("  {d:>4.1}s→{t:>5.2}s");
        }
        println!("{row}");
    }
    println!("  density at 50/100/300 ms, L/R correlation of the tail:");
    for mode in Mode::ALL {
        let s = Settings { mode, early: 0.0, ..Settings::default() };
        let r = ir(&s, 2.0);
        let tail = &r[(0.1 * RATE) as usize..];
        let (mut lr, mut ll, mut rr) = (0.0f64, 0.0f64, 0.0f64);
        for f in tail {
            lr += f[0] as f64 * f[1] as f64;
            ll += (f[0] as f64).powi(2);
            rr += (f[1] as f64).powi(2);
        }
        println!(
            "    {:6} density {:.2} {:.2} {:.2}   corr {:+.2}",
            mode.name(),
            echo_density(&r, 0.05),
            echo_density(&r, 0.1),
            echo_density(&r, 0.3),
            lr / (ll * rr).sqrt()
        );
    }
    let mut r = Reverb::new(RATE);
    r.set(&Settings { mix: 0.5, ..Settings::default() });
    let n = (RATE * 10.0) as usize;
    let t0 = Instant::now();
    let mut acc = 0.0;
    for i in 0..n {
        let x = ((i as f32) * 0.01).sin() * 0.3;
        acc += r.process([x, -x])[0];
    }
    std::hint::black_box(acc);
    let rtf = 10.0 / t0.elapsed().as_secs_f32();
    println!("  CPU: {rtf:.0}x real time ({:.2}% of a core)", 100.0 / rtf);
}
