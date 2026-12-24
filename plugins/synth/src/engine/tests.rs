use super::*;
use crate::fx::spec::FxKind;
use crate::names::Warp;
use crate::patch::{Dest, Patch, Source};
use crate::spec::{env, filter, lfo, osc, ENV};
use spec::{e, f, o};

const RATE: f32 = 48000.0;

fn synth(p: &Patch) -> Synth {
    let mut s = Synth::new(RATE, Box::new(Program::new(p, RATE)));
    for (i, v) in p.values.iter().enumerate() {
        s.jump(i, *v);
    }
    s
}

fn run(s: &mut Synth, secs: f32) -> Vec<[f32; 2]> {
    let n = (secs * RATE) as usize;
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    for (a, b) in l.chunks_mut(400).zip(r.chunks_mut(400)) {
        s.process(a, b);
    }
    l.into_iter().zip(r).map(|(a, b)| [a, b]).collect()
}

fn rms(x: &[[f32; 2]]) -> f32 {
    10.0 * (x.iter().map(|v| v[0] * v[0] + v[1] * v[1]).sum::<f32>() / x.len() as f32 / 2.0).max(1e-14).log10()
}

/// Frequency by counting the upward crossings of the low-passed left side.
fn hz(x: &[[f32; 2]]) -> f32 {
    let (mut y, mut last, mut first, mut end, mut n) = (0.0f32, 0.0f32, 0.0, 0.0, 0);
    let mut z = 0.0f32;
    for (i, v) in x.iter().enumerate() {
        y += (v[0] - y) * 0.03;
        z += (y - z) * 0.03;
        if last < 0.0 && z >= 0.0 {
            let t = i as f32 - z / (z - last);
            if n == 0 {
                first = t;
            }
            end = t;
            n += 1;
        }
        last = z;
    }
    (n - 1) as f32 * RATE / (end - first)
}

#[test]
fn a_plain_patch_plays_in_tune_and_ends() {
    let mut s = synth(&Patch::default());
    s.note_on(69, 0, -1, 0.8);
    let x = run(&mut s, 0.5);
    let f = hz(&x[4800..]);
    assert!((f - 440.0).abs() < 0.5, "{f}");
    println!("one note at {:.1} dB, peak {:.2}", rms(&x[4800..]), x.iter().fold(0.0f32, |m, v| m.max(v[0].abs())));
    s.note_off(69, 0, -1, 0.0);
    run(&mut s, 1.0);
    assert!(!s.is_sounding());
    assert!(rms(&run(&mut s, 0.1)) < -120.0);
}

#[test]
fn legato_glides_and_goes_back() {
    let mut p = Patch::default();
    p.values[g::MONO] = 1.0;
    p.values[g::LEGATO] = 1.0;
    p.values[g::GLIDE] = 0.1;
    let mut s = synth(&p);
    s.note_on(57, 0, -1, 0.8);
    let a = hz(&run(&mut s, 0.4)[2400..]);
    s.note_on(69, 0, -1, 0.8);
    let on_the_way = hz(&run(&mut s, 0.05));
    let there = hz(&run(&mut s, 0.4)[4800..]);
    s.note_off(69, 0, -1, 0.0);
    run(&mut s, 0.2);
    let back = hz(&run(&mut s, 0.3));
    assert!((a - 220.0).abs() < 0.7 && (there - 440.0).abs() < 0.7 && (back - 220.0).abs() < 0.7, "{a} {there} {back}");
    assert!(on_the_way > 225.0 && on_the_way < 430.0, "{on_the_way}");
    assert_eq!(s.voices.iter().filter(|v| v.active).count(), 1);
}

#[test]
fn voices_are_limited_without_clicks_of_silence() {
    let mut p = Patch::default();
    p.values[g::POLY] = 4.0;
    let mut s = synth(&p);
    for k in 0..12 {
        s.note_on(50 + k, 0, -1, 0.8);
        run(&mut s, 0.02);
    }
    run(&mut s, 0.1);
    assert_eq!(s.voices.iter().filter(|v| v.active).count(), 4);
    // hundreds of fast notes never lose the last one
    for k in 0..300u32 {
        s.note_on((30 + k % 60) as u8, 0, -1, 0.8);
        s.note_off((30 + k % 60) as u8, 0, -1, 0.0);
    }
    s.note_on(100, 0, -1, 0.8);
    assert!(rms(&run(&mut s, 0.2)[4800..]) > -40.0);
}

#[test]
fn macros_reach_through_the_matrix_and_into_effects() {
    let mut p = Patch::default();
    p.values[filter(0, f::ON)] = 1.0;
    p.values[filter(0, f::CUTOFF)] = 0.2;
    p.modulate(Src::makro(0), Dest::Param(filter(0, f::CUTOFF)), 80.0);
    let u = p.add_fx(0, FxKind::Utility);
    p.modulate(Src::makro(1), Dest::Fx { uid: u, param: 1 }, -100.0);
    let mut s = synth(&p);
    s.note_on(45, 0, -1, 0.8);
    let bright = |x: &[[f32; 2]]| rms(&x.windows(2).map(|w| [w[1][0] - w[0][0], 0.0]).collect::<Vec<_>>());
    let dark = bright(&run(&mut s, 0.4)[9600..]);
    s.set(MACRO, 100.0);
    let open = bright(&run(&mut s, 0.4)[9600..]);
    assert!(open > dark + 12.0, "{dark} {open}");
    s.set(MACRO + 1, 100.0);
    let gone = rms(&run(&mut s, 0.4)[9600..]);
    assert!(gone < -70.0, "{gone}");
}

#[test]
fn an_lfo_moves_the_pitch_both_ways() {
    let mut p = Patch::default();
    p.values[lfo(0, l::SYNC)] = 0.0;
    p.values[lfo(0, l::RATE)] = 1.0;
    let i = p.modulate(Src::lfo(0), Dest::Param(osc(0, o::SEMI)), 50.0).unwrap();
    p.slots[i].bipolar = true;
    let mut s = synth(&p);
    s.note_on(69, 0, -1, 0.8);
    let x = run(&mut s, 2.0);
    let all: Vec<f32> = x.chunks(4800).map(hz).collect();
    let (lo, hi) = all.iter().fold((f32::MAX, 0.0f32), |a, v| (a.0.min(*v), a.1.max(*v)));
    assert!(lo < 380.0 && hi > 520.0, "{lo} {hi}");
}

#[test]
fn every_warp_mode_and_voice_count_is_finite() {
    std::thread::scope(|sc| {
        for part in Warp::ALL.chunks(8) {
            sc.spawn(move || {
                for w in part {
                    for (amount, voices) in [(100.0, 1.0), (45.0, 7.0)] {
                        let mut p = Patch::default();
                        p.values[osc(1, o::ON)] = 1.0;
                        p.values[osc(0, o::WARP1)] = w.index() as f32;
                        p.values[osc(0, o::AMT1)] = amount;
                        p.values[osc(0, o::UNISON)] = voices;
                        let mut s = synth(&p);
                        s.note_on(100, 0, -1, 1.0);
                        s.note_on(28, 0, -1, 1.0);
                        let x = run(&mut s, 0.12);
                        let top = x.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs()));
                        assert!(top > 1e-3 && top < 7.0, "{w:?} at {amount}: {top}");
                    }
                }
            });
        }
    });
}

#[test]
fn a_new_program_keeps_the_note_going() {
    let mut p = Patch::default();
    p.add_fx(0, FxKind::Reverb);
    let mut s = synth(&p);
    s.note_on(60, 0, -1, 0.8);
    let before = rms(&run(&mut s, 0.5)[12000..]);
    p.waves[0] = Source::named("S2 Tables/Default Shapes.wav");
    let old = s.swap(Box::new(Program::new(&p, RATE)), false);
    drop(old);
    let x = run(&mut s, 0.3);
    assert!((rms(&x[..2400]) - before).abs() < 6.0);
}

#[test]
fn the_arp_plays_by_itself() {
    let mut p = Patch::default();
    p.values[spec::ARP + spec::a::ON] = 1.0;
    p.values[env(0, e::SUSTAIN)] = 0.0;
    p.values[env(0, e::DECAY)] = 0.05;
    let mut s = synth(&p);
    s.note_on(48, 0, -1, 0.8);
    s.note_on(55, 0, -1, 0.8);
    let x = run(&mut s, 2.0);
    let level: Vec<f32> = x.chunks(960).map(rms).collect();
    let hits = level.windows(2).filter(|w| w[0] < w[1] - 6.0).count();
    assert!(hits >= 6, "{hits}");
    s.note_off(48, 0, -1, 0.0);
    s.note_off(55, 0, -1, 0.0);
    run(&mut s, 1.5);
    assert!(!s.is_sounding());
}

#[test]
fn free_patches_never_blow_up() {
    // knobs at random: whatever comes out must be a number
    std::thread::scope(|sc| {
        for t in 0..8u32 {
            sc.spawn(move || {
                let mut seed = 77 + t * 7919;
                let mut roll = move || {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    seed as f32 / u32::MAX as f32
                };
                for _ in 0..6 {
                    let mut p = Patch::default();
                    for (v, s) in p.values.iter_mut().zip(spec::specs()) {
                        if roll() < 0.5 {
                            *v = s.value(roll());
                        }
                    }
                    p.values[ENV + e::ATTACK] = 0.001;
                    for _ in 0..3 {
                        let k = FxKind::ALL[(roll() * 21.0) as usize];
                        let u = p.add_fx(0, k);
                        for (v, s) in p.module_mut(u).unwrap().values.iter_mut().zip(k.params()) {
                            *v = s.spec.value(roll());
                        }
                    }
                    for _ in 0..12 {
                        p.modulate(Src((roll() * (Src::COUNT - 1) as f32) as u8), Dest::Param((roll() * (spec::COUNT - 1) as f32) as usize), roll() * 200.0 - 100.0);
                    }
                    let mut s = synth(&p);
                    s.note_on(40, 0, -1, 0.9);
                    s.note_on(67, 0, -1, 0.5);
                    let x = run(&mut s, 0.4);
                    assert!(x.iter().flatten().all(|v| v.is_finite()));
                }
            });
        }
    });
}

/// How much of a core heavy patches need. Run with `--ignored --nocapture`.
#[test]
#[ignore]
fn speed() {
    for (name, voices, warp, filters, notes) in [("plain", 1.0, 0, 0.0, 1), ("8 notes, 7 voices, 2 oscs, filter", 7.0, 1, 1.0, 8), ("8 notes, 16 voices, 3 oscs", 16.0, 1, 1.0, 8)] {
        let mut p = Patch::default();
        for i in 0..if voices > 10.0 { 3 } else if voices > 1.0 { 2 } else { 1 } {
            p.values[osc(i, o::ON)] = 1.0;
            p.values[osc(i, o::UNISON)] = voices;
            p.values[osc(i, o::WARP1)] = warp as f32;
            p.values[osc(i, o::AMT1)] = 30.0;
        }
        p.values[filter(0, f::ON)] = filters;
        let mut s = synth(&p);
        for k in 0..notes {
            s.note_on(40 + 5 * k, 0, -1, 0.8);
        }
        let t = std::time::Instant::now();
        run(&mut s, 4.0);
        println!("{name}: {:.1}% of a core", t.elapsed().as_secs_f32() / 4.0 * 100.0);
    }
}
