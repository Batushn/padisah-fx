//! EQ measurements: the drawn curve against what comes out, the cut
//! slopes, a dynamic band's gain against the level, each character's
//! harmonics, CPU.
//! `cargo run -p lab --release --bin eq`
use padisah_eq::dsp::{self, BandSettings, Eq, Mode, Place, Settings, Shape};
use std::f32::consts::TAU;
use std::time::Instant;

const RATE: f32 = 48_000.0;

/// Gain of a steady sine through the EQ, dB (RMS, exact at any frequency).
fn heard(s: &Settings, hz: f32, amp: f32) -> f32 {
    let mut e = Eq::new(RATE);
    e.set(s);
    e.reset();
    let n = (RATE * 0.8) as usize;
    let (mut sx, mut sy) = (0.0f64, 0.0f64);
    for i in 0..n {
        let x = (i as f32 / RATE * TAU * hz).sin() * amp;
        let y = e.process([x, x]);
        if i > n / 2 {
            sx += (x * x) as f64;
            sy += (y[0] * y[0]) as f64;
        }
    }
    10.0 * (sy / sx).log10() as f32
}

fn band(shape: Shape, hz: f32, db: f32, q: f32) -> BandSettings {
    BandSettings { used: true, shape, hz, db, q, ..BandSettings::default() }
}

fn busy(mode: Mode) -> Settings {
    let mut s = Settings { mode, ..Settings::default() };
    s.bands[0] = band(Shape::LowCut, 40.0, 0.0, 0.707);
    s.bands[1] = band(Shape::LowShelf, 90.0, 6.0, 0.707);
    s.bands[2] = band(Shape::Bell, 350.0, -7.0, 1.6);
    s.bands[3] = band(Shape::Bell, 3200.0, 4.5, 0.9);
    s.bands[4] = band(Shape::HighShelf, 9000.0, 3.0, 0.707);
    s.bands[5] = BandSettings { slope: 3, ..band(Shape::HighCut, 16000.0, 0.0, 0.707) };
    s.bands[6] = band(Shape::Notch, 60.0, 0.0, 6.0);
    s.bands[7] = band(Shape::Tilt, 1000.0, 1.5, 0.707);
    s
}

fn main() {
    let mut report = String::new();
    let mut say = |line: String| {
        println!("{line}");
        report += &line;
        report.push('\n');
    };

    say("Drawn vs heard: eight bands, 40 test tones from 25 Hz to 18 kHz at -30 dBFS (worst error)".into());
    for mode in Mode::ALL {
        let s = busy(mode);
        let worst = (0..40)
            .map(|i| 25.0 * (18000.0f32 / 25.0).powf(i as f32 / 39.0))
            .map(|hz| (dsp::response(&s, hz, RATE) - heard(&s, hz, 0.0316)).abs())
            .fold(0.0f32, f32::max);
        say(format!("  {:<8} {worst:.3} dB", mode.name()));
    }

    say("\nCut slopes (100 Hz low cut): the level one and two octaves down".into());
    for slope in 1..=4u8 {
        let mut s = Settings::default();
        s.bands[0] = BandSettings { slope, ..band(Shape::LowCut, 100.0, 0.0, 0.707) };
        say(format!("  {:>2} dB/oct   {:>6.1} / {:>6.1} dB", slope as u32 * 12, dsp::response(&s, 50.0, RATE), dsp::response(&s, 25.0, RATE)));
    }

    say("\nA dynamic bell (2 kHz, range -9 dB, threshold -30 dB): gain against the level".into());
    let mut s = Settings::default();
    s.bands[0] = BandSettings { range_db: -9.0, threshold_db: -30.0, ..band(Shape::Bell, 2000.0, 0.0, 1.5) };
    for level in [-50.0f32, -36.0, -30.0, -24.0, -18.0, -12.0, -6.0, 0.0] {
        let g = heard(&s, 2000.0, 10f32.powf(level / 20.0));
        say(format!("  in {level:>5.0} dBFS → {g:>6.2} dB"));
    }

    say("\nCharacter: harmonics of a -6 dBFS 100 Hz sine, flat (2nd, 3rd re. fundamental)".into());
    for mode in Mode::ALL {
        let mut s = Settings { mode, ..Settings::default() };
        // one band so the colour stage has something to colour
        s.bands[0] = band(Shape::Bell, 1000.0, 0.0, 1.0);
        let mut e = Eq::new(RATE);
        e.set(&s);
        let n = RATE as usize;
        let y: Vec<f32> = (0..n).map(|i| e.process([(i as f32 / RATE * TAU * 100.0).sin() * 0.5; 2])[0]).collect();
        let seg = &y[n / 2..];
        let h = |k: f32| {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (i, v) in seg.iter().enumerate() {
                let a = (i as f64 / RATE as f64) * std::f64::consts::TAU * (100.0 * k) as f64;
                re += *v as f64 * a.cos();
                im += *v as f64 * a.sin();
            }
            ((re * re + im * im).sqrt() * 2.0 / seg.len() as f64) as f32
        };
        let f = h(1.0);
        let db = |x: f32| 20.0 * (x / f).max(1e-9).log10();
        say(format!("  {:<8} 2nd {:>7.1} dB · 3rd {:>7.1} dB", mode.name(), db(h(2.0)), db(h(3.0))));
    }

    say("\nCPU (one stereo instance, 48 kHz)".into());
    let mut all_dynamic = busy(Mode::Console);
    for (i, b) in all_dynamic.bands.iter_mut().enumerate() {
        b.shape = Shape::Bell;
        b.range_db = -6.0;
        b.threshold_db = -40.0;
        b.place = Place::ALL[i % 5];
    }
    for (name, s) in [("eight static bands", busy(Mode::Clean)), ("eight dynamic bands, M/S/L/R", all_dynamic)] {
        let mut e = Eq::new(RATE);
        e.set(&s);
        let n = (RATE * 10.0) as usize;
        let t0 = Instant::now();
        let mut acc = 0.0;
        for i in 0..n {
            let x = ((i % 997) as f32 / 997.0 - 0.5) * 0.5;
            acc += e.process([x, -x * 0.7])[0];
        }
        let secs = t0.elapsed().as_secs_f32();
        say(format!("  {name:<30} {:>5.2}% of a core   ({acc:.0})", secs / 10.0 * 100.0));
    }

    std::fs::create_dir_all("lab-out").ok();
    std::fs::write("lab-out/eq.txt", report).unwrap();
}
