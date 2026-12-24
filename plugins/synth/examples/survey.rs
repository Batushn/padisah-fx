//! Plays every Serum 2 preset below a folder and prints a line for each, to
//! find what goes wrong with real ones: `survey <folder> [threads]`.
//! Columns: LUFS-ish RMS of the held chord, peak, side/mid, CPU, files that
//! weren't found, what the import had to say.

use padisah_synth::engine::{Synth, Transport};
use padisah_synth::program::Program;
use padisah_synth::serum;
use std::path::{Path, PathBuf};

fn all(d: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            all(&p, out)
        } else if p.extension().is_some_and(|x| x == "SerumPreset") {
            out.push(p)
        }
    }
}

fn one(p: &Path) -> String {
    let name = format!("{}/{}", p.parent().and_then(|d| d.file_name()).unwrap_or_default().to_string_lossy(), p.file_stem().unwrap_or_default().to_string_lossy());
    let Ok(i) = std::fs::read(p).map_err(|e| e.to_string()).and_then(|b| serum::import(&b)) else { return format!("{name}\tFAILED") };
    let rate = 44100.0;
    let program = Program::new(&i.patch, rate);
    let missing = program.missing.join(", ");
    let mut s = Synth::new(rate, Box::new(program));
    for (k, v) in i.patch.values.iter().enumerate() {
        s.jump(k, *v);
    }
    s.wheel(i.patch.wheel);
    s.set_transport(Transport { tempo: 120.0, beat: Some(0.0), playing: true });
    let len = (2.5 * rate) as usize;
    let (mut l, mut r) = (vec![0.0f32; len], vec![0.0f32; len]);
    let key = if name.to_lowercase().contains("bass") { 36 } else { 60 };
    s.note_on(key, 0, -1, 0.8);
    let t = std::time::Instant::now();
    let off = 2 * len / 3;
    for at in (0..len).step_by(256) {
        if at <= off && off < at + 256 {
            s.note_off(key, 0, -1, 0.0);
        }
        let e = (at + 256).min(len);
        s.process(&mut l[at..e], &mut r[at..e]);
    }
    let cpu = t.elapsed().as_secs_f32() / 2.5 * 100.0;
    let peak = l.iter().chain(&r).fold(0.0f32, |a, x| a.max(x.abs()));
    let bad = l.iter().chain(&r).any(|x| !x.is_finite());
    // the loudest 200 ms
    let w = (0.2 * rate) as usize;
    let rms = (0..len / w).map(|k| (k * w..(k + 1) * w).map(|j| l[j] * l[j] + r[j] * r[j]).sum::<f32>() / (2 * w) as f32).fold(0.0, f32::max);
    let dc = l.iter().sum::<f32>() / len as f32;
    format!("{name}\t{:.1}\t{:.2}\t{:.0}\t{:.3}\t{}\t{missing}\t{}", 10.0 * (rms + 1e-12).log10(), peak, cpu, dc, if bad { "NAN" } else { "" }, i.notes.join(" | "))
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut files = Vec::new();
    all(Path::new(&a[0]), &mut files);
    files.sort();
    let n: usize = a.get(1).and_then(|x| x.parse().ok()).unwrap_or(4);
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..n {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(p) = files.get(i) else { break };
                let line = std::panic::catch_unwind(|| one(p)).unwrap_or_else(|_| format!("{}\tPANIC", p.display()));
                println!("{line}");
            });
        }
    });
}
