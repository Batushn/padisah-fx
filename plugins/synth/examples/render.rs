//! Plays notes through a preset into a WAV file:
//! `render <preset> <out.wav> <seconds> <tempo> <key:start:length[:velocity]>...`
//! (start and length in seconds). `-` as the preset plays the init patch.
//! `id@time=value` among the notes turns a knob: from its last value in a
//! straight line, as `macro1@4.4=0 macro1@7=100`.

use padisah_synth::engine::{Synth, Transport};
use padisah_synth::patch::Patch;
use padisah_synth::program::Program;
use padisah_synth::serum;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let rate = 44100.0f32;
    let bytes = if a[0] == "-" { Vec::new() } else { std::fs::read(&a[0]).expect("the preset opens") };
    let patch = if a[0] == "-" {
        Patch::default()
    } else if serum::is_serum2(&bytes) {
        let i = serum::import(&bytes).expect("a preset");
        for n in &i.notes {
            eprintln!("note: {n}");
        }
        i.patch
    } else {
        Patch::from_json(&String::from_utf8(bytes).expect("text")).expect("a patch")
    };
    let seconds: f32 = a[2].parse().unwrap();
    let tempo: f32 = a[3].parse().unwrap();
    let mut events = Vec::new();
    // parameter, seconds, value
    let mut turns: Vec<(usize, f32, f32)> = Vec::new();
    for n in &a[4..] {
        if let Some((id, rest)) = n.split_once('@') {
            let (at, v) = rest.split_once('=').expect("id@time=value");
            turns.push((padisah_synth::spec::find(id).expect("a parameter"), at.parse().unwrap(), v.parse().unwrap()));
            continue;
        }
        let v: Vec<f32> = n.split(':').map(|x| x.parse().unwrap()).collect();
        events.push(((v[1] * rate) as usize, true, v[0] as u8, v.get(3).copied().unwrap_or(0.8)));
        events.push((((v[1] + v[2]) * rate) as usize, false, v[0] as u8, 0.0));
    }
    // a note that ends where the next begins still overlaps it: legato
    events.sort_by_key(|e| (e.0, !e.1));
    let program = Program::new(&patch, rate);
    for m in &program.missing {
        eprintln!("missing: {m}");
    }
    let mut s = Synth::new(rate, Box::new(program));
    for (i, v) in patch.values.iter().enumerate() {
        s.jump(i, *v);
    }
    s.wheel(patch.wheel);
    let len = (seconds * rate) as usize;
    let (mut l, mut r) = (vec![0.0f32; len], vec![0.0f32; len]);
    s.set_transport(Transport { tempo, beat: Some(0.0), playing: true });
    let t = std::time::Instant::now();
    let mut at = 0;
    let mut k = 0;
    while at < len {
        while k < events.len() && events[k].0 <= at {
            let e = events[k];
            if e.1 {
                s.note_on(e.2, 0, -1, e.3);
            } else {
                s.note_off(e.2, 0, -1, 0.0);
            }
            k += 1;
        }
        let end = events.get(k).map_or(len, |e| e.0.min(len)).min(at + 256).max(at + 1);
        let now = at as f32 / rate;
        for (i, t, v) in &turns {
            // the point after this moment decides, with the one before it
            if *t < now && turns.iter().any(|u| u.0 == *i && u.1 >= now) || turns.iter().any(|u| u.0 == *i && u.1 >= now && u.1 < *t) {
                continue;
            }
            let before = turns.iter().filter(|u| u.0 == *i && u.1 < now).max_by(|a, b| a.1.total_cmp(&b.1));
            let v = match before {
                Some(b) if *t > now => b.2 + (v - b.2) * (now - b.1) / (t - b.1),
                None if *t > now => patch.values[*i],
                _ => *v,
            };
            s.set(*i, v);
        }
        s.process(&mut l[at..end], &mut r[at..end]);
        at = end;
    }
    let peak = l.iter().chain(&r).fold(0.0f32, |m, v| m.max(v.abs()));
    let rms = 10.0 * (l.iter().chain(&r).map(|v| v * v).sum::<f32>() / (2 * len) as f32).max(1e-12).log10();
    eprintln!("peak {peak:.3}, {rms:.1} dB, {:.0}% of a core", t.elapsed().as_secs_f32() / seconds * 100.0);
    let mut out = Vec::with_capacity(44 + len * 8);
    let data = (len * 8) as u32;
    out.extend(b"RIFF");
    out.extend((36 + data).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(3u16.to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend((rate as u32).to_le_bytes());
    out.extend((rate as u32 * 8).to_le_bytes());
    out.extend(8u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend(b"data");
    out.extend(data.to_le_bytes());
    for (a, b) in l.iter().zip(&r) {
        out.extend(a.to_le_bytes());
        out.extend(b.to_le_bytes());
    }
    std::fs::write(&a[1], out).expect("the file can be written");
}
