//! Harmonic tails: how fast the harmonics fall off for each model at a
//! gentle and a hard setting. Smooth curves fall steeply; kinks leave a
//! long, fizzy tail.
use padisah_saturator::dsp::{Model, Saturator, Settings};
use rustfft::{num_complex::Complex, FftPlanner};

const RATE: f32 = 48_000.0;
const N: usize = 1 << 16;

fn spectrum(x: &[f32]) -> Vec<f32> {
    let n = x.len();
    let w = |i: usize| {
        let a = std::f64::consts::TAU * i as f64 / (n - 1) as f64;
        0.35875 - 0.48829 * a.cos() + 0.14128 * (2.0 * a).cos() - 0.01168 * (3.0 * a).cos()
    };
    let mut buf: Vec<Complex<f64>> = x.iter().enumerate().map(|(i, v)| Complex::new(*v as f64 * w(i), 0.0)).collect();
    FftPlanner::new().plan_fft_forward(n).process(&mut buf);
    buf[..n / 2].iter().map(|c| (20.0 * c.norm().max(1e-12).log10()) as f32).collect()
}

fn main() {
    let f0 = 187.5; // exactly on a bin
    for (label, drive, amp) in [("gentle", 6.0f32, 0.1f32), ("hard", 18.0, 0.3)] {
        println!("{label}: drive {drive} dB, input {:.0} dBFS", 20.0 * amp.log10());
        for model in Model::ALL {
            let mut t = Saturator::new(RATE);
            t.set(&Settings { model, drive_db: drive, ..Settings::default() });
            t.reset();
            let y: Vec<f32> = (0..N + 8192)
                .map(|i| t.process([((std::f64::consts::TAU * f0 as f64 * i as f64 / RATE as f64).sin() * amp as f64) as f32; 2])[0])
                .skip(8192)
                .collect();
            let s = spectrum(&y);
            let at = |k: usize| {
                let b = (f0 * k as f32 / RATE * N as f32).round() as usize;
                s[b.saturating_sub(3)..b + 4].iter().cloned().fold(-300.0, f32::max)
            };
            let fund = at(1);
            let h: Vec<String> = (2..=16).map(|k| format!("{:5.0}", at(k) - fund)).collect();
            println!("  {:6} {}", model.name(), h.join(""));
        }
    }
}
