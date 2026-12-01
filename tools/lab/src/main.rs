//! Padisah FX lab: measures a plugin's DSP offline and writes an HTML report.
//!
//! `cargo run -p lab --release` → `lab-out/saturator.html`
//!
//! - harmonics of a 1 kHz tone per model (what each one adds),
//! - aliasing of a hard-driven 7 kHz tone at each oversampling factor,
//! - small-signal frequency response per model,
//! - CPU cost as a real-time factor.

use rustfft::{num_complex::Complex, FftPlanner};
use std::fmt::Write as _;
use std::time::Instant;
use padisah_saturator::dsp::{Model, Settings, Saturator};

const RATE: f32 = 48_000.0;
const N: usize = 1 << 16;

/// A test tone. The phase is computed in f64: in f32 it loses precision
/// after a few seconds and the tone itself turns noisy.
fn sine(hz: f32, amp: f32, i: usize) -> f32 {
    ((std::f64::consts::TAU * hz as f64 * i as f64 / RATE as f64).sin() * amp as f64) as f32
}

/// Run `n` samples of a tone after a settle time, return the left channel.
fn render(s: &Settings, input: impl Fn(usize) -> f32, n: usize) -> Vec<f32> {
    let mut t = Saturator::new(RATE);
    t.set(s);
    t.reset();
    let settle = 8_192;
    (0..settle + n)
        .map(|i| t.process([input(i), input(i)])[0])
        .skip(settle)
        .collect()
}

/// Magnitude spectrum in dBFS (Blackman-Harris window), bins 0..N/2.
fn spectrum(x: &[f32]) -> Vec<f32> {
    let n = x.len();
    let w = |i: usize| {
        let a = std::f64::consts::TAU * i as f64 / (n - 1) as f64;
        0.35875 - 0.48829 * a.cos() + 0.14128 * (2.0 * a).cos() - 0.01168 * (3.0 * a).cos()
    };
    let gain: f64 = (0..n).map(w).sum::<f64>() / 2.0;
    let mut buf: Vec<Complex<f64>> = x
        .iter()
        .enumerate()
        .map(|(i, v)| Complex::new(*v as f64 * w(i), 0.0))
        .collect();
    FftPlanner::new().plan_fft_forward(n).process(&mut buf);
    buf[..n / 2]
        .iter()
        .map(|c| (20.0 * (c.norm() / gain).max(1e-12).log10()) as f32)
        .collect()
}

fn bin(hz: f32) -> usize {
    (hz / RATE * N as f32).round() as usize
}

/// Peak level around a frequency (window main lobe is a few bins wide).
fn level_at(spec: &[f32], hz: f32) -> f32 {
    let b = bin(hz);
    spec[b.saturating_sub(4)..(b + 5).min(spec.len())]
        .iter()
        .cloned()
        .fold(-240.0, f32::max)
}

struct Plot {
    svg: String,
    w: f32,
    h: f32,
    x: (f32, f32, bool),
    y: (f32, f32),
}

impl Plot {
    fn new(title: &str, x: (f32, f32, bool), y: (f32, f32)) -> Self {
        let (w, h) = (760.0, 300.0);
        let mut svg = format!(
            r##"<svg viewBox="0 0 {w} {h}" width="{w}" height="{h}" xmlns="http://www.w3.org/2000/svg"><rect width="100%" height="100%" rx="10" fill="#1d1916"/><text x="16" y="22" fill="#9e9283" font-size="12" font-family="monospace" letter-spacing="1.5">{title}</text>"##
        );
        let p = Plot { svg: String::new(), w, h, x, y };
        // grid
        let step = if y.1 - y.0 <= 24.0 { 2.0 } else { 20.0 };
        let mut yv = (y.0 / step).ceil() * step;
        while yv <= y.1 {
            let py = p.py(yv);
            let _ = write!(svg, r##"<line x1="50" x2="{}" y1="{py}" y2="{py}" stroke="#3e362f" stroke-width="1"/><text x="44" y="{}" fill="#625950" font-size="10" text-anchor="end" font-family="monospace">{yv}</text>"##, w - 14.0, py + 3.0);
            yv += step;
        }
        if x.2 {
            for f in [20.0, 50.0, 100.0, 200.0, 500.0, 1e3, 2e3, 5e3, 1e4, 2e4] {
                if f >= x.0 && f <= x.1 {
                    let px = p.px(f);
                    let label = if f >= 1e3 { format!("{}k", f / 1e3) } else { format!("{f}") };
                    let _ = write!(svg, r##"<line x1="{px}" x2="{px}" y1="34" y2="{}" stroke="#2a2420"/><text x="{px}" y="{}" fill="#625950" font-size="10" text-anchor="middle" font-family="monospace">{label}</text>"##, h - 26.0, h - 10.0);
                }
            }
        }
        Plot { svg, ..p }
    }

    fn px(&self, x: f32) -> f32 {
        let k = if self.x.2 {
            (x.max(1e-3).ln() - self.x.0.ln()) / (self.x.1.ln() - self.x.0.ln())
        } else {
            (x - self.x.0) / (self.x.1 - self.x.0)
        };
        50.0 + k * (self.w - 64.0)
    }

    fn py(&self, y: f32) -> f32 {
        let k = (y.clamp(self.y.0, self.y.1) - self.y.0) / (self.y.1 - self.y.0);
        self.h - 26.0 - k * (self.h - 60.0)
    }

    fn line(&mut self, pts: &[(f32, f32)], color: &str, label: &str, slot: usize) {
        let mut d = String::new();
        for (i, (x, y)) in pts.iter().enumerate() {
            let _ = write!(d, "{}{:.1},{:.1}", if i == 0 { "M" } else { "L" }, self.px(*x), self.py(*y));
        }
        let lx = self.w - 140.0;
        let ly = 22.0 + slot as f32 * 14.0;
        let _ = write!(
            self.svg,
            r##"<path d="{d}" fill="none" stroke="{color}" stroke-width="1.6"/><rect x="{lx}" y="{}" width="10" height="3" fill="{color}"/><text x="{}" y="{}" fill="#f2eade" font-size="11" font-family="sans-serif">{label}</text>"##,
            ly - 4.0,
            lx + 16.0,
            ly
        );
    }

    fn bars(&mut self, values: &[(f32, f32)], color: &str, offset: f32) {
        for (x, y) in values {
            let px = self.px(*x) + offset;
            let _ = write!(
                self.svg,
                r##"<rect x="{:.1}" y="{:.1}" width="6" height="{:.1}" fill="{color}"/>"##,
                px - 3.0,
                self.py(*y),
                (self.py(self.y.0) - self.py(*y)).max(0.0)
            );
        }
    }

    fn finish(mut self) -> String {
        self.svg.push_str("</svg>");
        self.svg
    }
}

const COLORS: [&str; 4] = ["#ffc470", "#dcff2a", "#26c6ba", "#e84254"];

fn main() {
    let mut html = String::from(
        r#"<!doctype html><meta charset="utf-8"><title>Padisah FX lab: Saturator</title><style>body{background:#09090b;color:#f2eade;font:14px system-ui,sans-serif;max-width:800px;margin:24px auto;padding:0 16px}h1{font-weight:500}h2{font-weight:500;color:#dcff2a;margin-top:32px}table{border-collapse:collapse}td,th{padding:4px 12px;border-bottom:1px solid #3e362f;text-align:right}th{color:#9e9283;font-weight:400}p{color:#9e9283}</style><h1>Padisah FX lab · Saturator</h1>"#,
    );
    println!("Padisah FX lab: Saturator");

    // 1. harmonics
    let mut plot = Plot::new("HARMONICS OF 1 kHz AT -12 dBFS, DRIVE 12 dB (dB REL. FUNDAMENTAL)", (0.5, 10.5, false), (-120.0, 0.0));
    let _ = write!(html, "<h2>Harmonics</h2><table><tr><th>model</th><th>THD</th><th>H2</th><th>H3</th><th>H4</th><th>H5</th></tr>");
    for (mi, model) in Model::ALL.into_iter().enumerate() {
        let s = Settings { model, drive_db: 12.0, ..Settings::default() };
        let y = render(&s, |i| sine(1000.0, 0.25, i), N);
        let spec = spectrum(&y);
        let f0 = level_at(&spec, 1000.0);
        let h: Vec<f32> = (1..=10).map(|k| level_at(&spec, 1000.0 * k as f32) - f0).collect();
        let thd = h[1..].iter().map(|d| 10f32.powf(d / 10.0)).sum::<f32>().sqrt() * 100.0;
        plot.bars(
            &h.iter().enumerate().skip(1).map(|(k, d)| ((k + 1) as f32, *d)).collect::<Vec<_>>(),
            COLORS[mi],
            (mi as f32 - 1.5) * 7.0,
        );
        plot.line(&[], COLORS[mi], model.name(), mi);
        let _ = write!(
            html,
            "<tr><td>{}</td><td>{thd:.2}%</td><td>{:.1}</td><td>{:.1}</td><td>{:.1}</td><td>{:.1}</td></tr>",
            model.name(), h[1], h[2], h[3], h[4]
        );
        println!("  {:6} THD {thd:6.2}%  H2 {:6.1}  H3 {:6.1} dB", model.name(), h[1], h[2]);
    }
    html.push_str("</table>");
    html.push_str(&plot.finish());

    // 2. aliasing
    let mut plot = Plot::new("BLAZE, 7.3 kHz AT -6 dBFS, DRIVE 18 dB: SPECTRUM", (20.0, 24_000.0, true), (-160.0, 0.0));
    let _ = write!(html, "<h2>Aliasing</h2><p>Everything that is not a harmonic of 7.3 kHz is aliasing folded back into the audio band.</p><table><tr><th>oversampling</th><th>worst alias</th><th>alias energy</th></tr>");
    let hz = 7_300.0;
    for (k, os) in [1usize, 2, 4, 8].into_iter().enumerate() {
        let s = Settings { model: Model::Blaze, drive_db: 18.0, character: 0.0, oversampling: os, ..Settings::default() };
        let y = render(&s, |i| sine(hz, 0.5, i), N);
        let spec = spectrum(&y);
        let f0 = level_at(&spec, hz);
        let is_harmonic = |b: usize| {
            let f = b as f32 * RATE / N as f32;
            let k = (f / hz).round();
            k >= 1.0 && (f - k * hz).abs() < 40.0
        };
        let (mut worst, mut energy) = (-240.0f32, 0.0f64);
        // the audible band only: above 20 kHz the final filter's transition band
        // lets folded content through, which nobody hears
        for (b, db) in spec.iter().enumerate().take(bin(20_000.0)).skip(bin(20.0)) {
            if !is_harmonic(b) {
                worst = worst.max(*db - f0);
                energy += 10f64.powf((*db - f0) as f64 / 10.0);
            }
        }
        // a sparse polyline is plenty at this width
        let pts: Vec<(f32, f32)> = spec
            .chunks(16)
            .enumerate()
            .map(|(i, c)| (((i * 16 + 8) as f32 * RATE / N as f32), c.iter().cloned().fold(-240.0, f32::max)))
            .filter(|(f, _)| *f >= 20.0)
            .collect();
        plot.line(&pts, COLORS[(3 - k) % 4], &format!("{os}x"), k);
        let edb = 10.0 * energy.max(1e-30).log10();
        let _ = write!(html, "<tr><td>{os}x</td><td>{worst:.1} dB</td><td>{edb:.1} dB</td></tr>");
        println!("  {os}x: worst alias {worst:6.1} dB, alias energy {edb:6.1} dB");
    }
    html.push_str("</table>");
    html.push_str(&plot.finish());

    // 3. small-signal response
    let mut plot = Plot::new("SMALL-SIGNAL RESPONSE AT -50 dBFS, DEFAULT SETTINGS (dB)", (20.0, 22_000.0, true), (-6.0, 6.0));
    html.push_str("<h2>Frequency response</h2>");
    for (mi, model) in Model::ALL.into_iter().enumerate() {
        let s = Settings { model, ..Settings::default() };
        let mut pts = Vec::new();
        let mut f = 20.0f32;
        while f < 22_000.0 {
            let amp = 10f32.powf(-50.0 / 20.0);
            let y = render(&s, |i| sine(f, amp, i), 9_600);
            let peak = y.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            pts.push((f, 20.0 * (peak / amp).log10()));
            f *= 1.25;
        }
        let lo = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min);
        let hi = pts.iter().map(|p| p.1).fold(f32::MIN, f32::max);
        println!("  {:6} response {lo:+.2} .. {hi:+.2} dB", model.name());
        plot.line(&pts, COLORS[mi], model.name(), mi);
    }
    html.push_str(&plot.finish());

    // 4. CPU
    html.push_str("<h2>CPU</h2><table><tr><th>oversampling</th><th>real-time factor (stereo)</th><th>% of one core</th></tr>");
    for os in [1usize, 2, 4, 8] {
        let mut t = Saturator::new(RATE);
        t.set(&Settings { oversampling: os, ..Settings::default() });
        t.reset();
        let secs = 10.0;
        let n = (RATE * secs) as usize;
        let start = Instant::now();
        let mut acc = 0.0f32;
        for i in 0..n {
            let x = sine(220.0, 0.5, i);
            acc += t.process([x, -x])[0];
        }
        let took = start.elapsed().as_secs_f32();
        std::hint::black_box(acc);
        let rtf = secs / took;
        let _ = write!(html, "<tr><td>{os}x</td><td>{rtf:.0}×</td><td>{:.2}%</td></tr>", 100.0 / rtf);
        println!("  {os}x: {rtf:.0}x real time ({:.2}% of a core)", 100.0 / rtf);
    }
    html.push_str("</table>");

    std::fs::create_dir_all("lab-out").unwrap();
    std::fs::write("lab-out/saturator.html", html).unwrap();
    println!("wrote lab-out/saturator.html");
}
