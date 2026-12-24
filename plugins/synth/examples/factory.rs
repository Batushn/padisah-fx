//! Plays every factory preset into WAV files, for listening through them and
//! for setting their levels: `factory <folder> [name]`.

use padisah_synth::engine::{Synth, Transport};
use padisah_synth::presets;
use padisah_synth::program::Program;

const RATE: f32 = 44100.0;

fn play(f: &presets::Factory) -> (Vec<f32>, f32) {
    let patch = f.patch();
    let mut s = Synth::new(RATE, Box::new(Program::new(&patch, RATE)));
    for (i, v) in patch.values.iter().enumerate() {
        s.jump(i, *v);
    }
    s.wheel(patch.wheel);
    // a line for the ones that play one note, two chords for the rest
    let line: &[(f32, f32, &[u8])] = if f.name == "Riser" {
        &[(0.0, 5.0, &[53])]
    } else if patch.get("mono") > 0.5 && matches!(f.group, "Bass" | "Drums & effects") {
        &[(0.0, 0.9, &[48]), (1.0, 0.45, &[48]), (1.5, 0.45, &[55]), (2.0, 0.9, &[53]), (3.0, 0.9, &[46])]
    } else if f.group == "Bass" || f.name == "Night Drive" {
        &[(0.0, 0.9, &[48, 55]), (1.0, 0.45, &[48]), (1.5, 0.45, &[55]), (2.0, 0.9, &[53, 60]), (3.0, 0.9, &[46])]
    } else if patch.get("mono") > 0.5 {
        &[(0.0, 0.9, &[65]), (1.0, 0.45, &[68]), (1.5, 0.45, &[72]), (2.0, 0.9, &[70]), (3.0, 0.9, &[60])]
    } else {
        &[(0.0, 1.9, &[53, 60, 65, 68]), (2.0, 1.9, &[51, 58, 63, 67])]
    };
    let len = (6.0 * RATE) as usize;
    let mut events = Vec::new();
    for (at, long, keys) in line {
        for k in *keys {
            events.push(((at * RATE) as usize, true, *k));
            events.push((((at + long) * RATE) as usize, false, *k));
        }
    }
    events.sort();
    s.set_transport(Transport { tempo: 120.0, beat: Some(0.0), playing: true });
    let (mut l, mut r) = (vec![0.0f32; len], vec![0.0f32; len]);
    let t = std::time::Instant::now();
    let (mut at, mut k) = (0, 0);
    while at < len {
        while k < events.len() && events[k].0 <= at {
            if events[k].1 {
                s.note_on(events[k].2, 0, -1, 0.8);
            } else {
                s.note_off(events[k].2, 0, -1, 0.0);
            }
            k += 1;
        }
        let end = events.get(k).map_or(len, |e| e.0.min(len)).min(at + 256).max(at + 1);
        s.process(&mut l[at..end], &mut r[at..end]);
        at = end;
    }
    let load = t.elapsed().as_secs_f32() / 6.0;
    (l.iter().zip(&r).flat_map(|(a, b)| [*a, *b]).collect(), load)
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    std::fs::create_dir_all(&a[0]).expect("the folder can be made");
    let list: Vec<_> = presets::list().iter().filter(|f| a.get(1).is_none_or(|n| f.name.contains(n.as_str()))).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| loop {
                let Some(f) = list.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) else { return };
                let (x, load) = play(f);
                println!("{}\t{}\t{:.1}", f.group, f.name, load * 100.0);
                let data = (x.len() * 4) as u32;
                let mut out = Vec::with_capacity(44 + x.len() * 4);
                out.extend(b"RIFF");
                out.extend((36 + data).to_le_bytes());
                out.extend(b"WAVEfmt ");
                out.extend(16u32.to_le_bytes());
                out.extend(3u16.to_le_bytes());
                out.extend(2u16.to_le_bytes());
                out.extend((RATE as u32).to_le_bytes());
                out.extend((RATE as u32 * 8).to_le_bytes());
                out.extend(8u16.to_le_bytes());
                out.extend(32u16.to_le_bytes());
                out.extend(b"data");
                out.extend(data.to_le_bytes());
                x.iter().for_each(|v| out.extend(v.to_le_bytes()));
                std::fs::write(format!("{}/{}.wav", a[0], f.name), out).expect("the file can be written");
            });
        }
    });
}
