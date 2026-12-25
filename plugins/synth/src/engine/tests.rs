use super::*;
use crate::fx::spec::FxKind;
use crate::names::{LoopMode, OscKind, Warp};
use crate::patch::{Audio, Corner, Dest, Patch, Source};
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

/// A patch whose first oscillator plays a recorded A3 of three seconds (or
/// the piano), with everything on that a warp may listen to.
fn recorded(kind: OscKind) -> Patch {
    let wave: Vec<f32> = (0..132300).map(|i| (1..9).map(|k| (std::f32::consts::TAU * 220.0 * (k * i) as f32 / 44100.0).sin() / k as f32).sum::<f32>() * 0.4).collect();
    let mut p = Patch::default();
    p.samples[0] = Source { path: "A3".into(), audio: Some(std::sync::Arc::new(Audio { rate: 44100.0, channels: vec![wave], looped: None, root: Some(57.0) })) };
    p.multis[0].path = "own:Organ".into();
    p.values[osc(0, o::KIND)] = kind.index() as f32;
    p.values[osc(0, o::DENSITY)] = 40.0;
    p.values[osc(0, o::RAND)] = 0.0;
    p
}

#[test]
fn a_spectral_oscillator_plays_in_tune_in_every_loop() {
    for (note, want) in [(57, 220.0), (69, 440.0), (50, 146.83)] {
        for (mode, scan, back) in [(LoopMode::Off, 100.0, 0.0), (LoopMode::Forward, 200.0, 0.0), (LoopMode::PingPong, 200.0, 0.0), (LoopMode::Reverse, 200.0, 0.0), (LoopMode::Forward, 90.0, 1.0), (LoopMode::Off, 0.0, 0.0)] {
            let mut p = recorded(OscKind::Spectral);
            p.values[osc(0, o::LOOP)] = mode.index() as f32;
            p.values[osc(0, o::LOOP_START)] = 20.0;
            p.values[osc(0, o::LOOP_END)] = 50.0;
            p.values[osc(0, o::SCAN)] = scan;
            p.values[osc(0, o::REVERSE)] = back;
            let mut s = synth(&p);
            s.note_on(note, 0, -1, 0.8);
            let x = run(&mut s, 2.5);
            let f = hz(&x[4800..]);
            assert!((f - want).abs() < want * 0.003, "{note} {mode:?} {scan}: {f}");
            let level: Vec<f32> = x[4800..].chunks(1200).map(rms).collect();
            let (lo, hi) = level.iter().fold((f32::MAX, f32::MIN), |a, v| (a.0.min(*v), a.1.max(*v)));
            // where it turns back, the two directions may take from each other
            assert!(hi - lo < if mode == LoopMode::Forward || mode == LoopMode::Off { 2.0 } else { 6.0 }, "{note} {mode:?} {scan} {back}: {lo} to {hi} dB, {:?}", level.iter().map(|l| *l as i32).collect::<Vec<_>>());
        }
    }
    // it ends where the sample does
    let mut p = recorded(OscKind::Spectral);
    p.values[osc(0, o::END)] = 20.0;
    let mut s = synth(&p);
    s.note_on(57, 0, -1, 0.8);
    let x = run(&mut s, 1.0);
    assert!(rms(&x[2400..24000]) > -30.0 && rms(&x[33600..]) < -80.0, "{} {}", rms(&x[2400..24000]), rms(&x[33600..]));
}

#[test]
fn a_spectral_oscillator_at_rest_sounds_like_the_sample() {
    let render = |kind| {
        let mut s = synth(&recorded(kind));
        s.note_on(64, 0, -1, 0.8);
        run(&mut s, 0.5)
    };
    // two samples late at the engine's rate, so one at this one
    let (a, b) = (render(OscKind::Sample), render(OscKind::Spectral));
    let off = |by: usize| rms(&a[2400..20000].iter().zip(&b[2400 + by..]).map(|(a, b)| [a[0] - b[0], a[1] - b[1]]).collect::<Vec<_>>());
    println!("{} {:?}", rms(&a), (0..5).map(off).collect::<Vec<_>>());
    assert!((rms(&a) - rms(&b)).abs() < 0.3);
}

#[test]
fn every_warp_on_offer_changes_the_sound() {
    let render = |kind: OscKind, w: Warp, amount: f32| {
        let mut p = recorded(kind);
        for i in 1..OSCS {
            p.values[osc(i, o::ON)] = 1.0;
            p.values[osc(i, o::LEVEL)] = 0.0;
        }
        p.set("noise_on", 1.0).set("noise_level", 0.05).set("sub_on", 1.0).set("sub_level", 0.05);
        for i in 0..2 {
            p.values[filter(i, f::ON)] = 1.0;
            p.values[filter(i, f::CUTOFF)] = 0.7;
        }
        p.values[spec::route(0, spec::r::BALANCE)] = 50.0;
        p.values[osc(0, o::WARP1)] = w.index() as f32;
        p.values[osc(0, o::AMT1)] = amount;
        p.values[osc(0, o::POS)] = 40.0;
        p.remaps = std::array::from_fn(|_| std::array::from_fn(|_| crate::patch::Curve::triangle()));
        let mut s = synth(&p);
        s.note_on(52, 0, -1, 0.8);
        run(&mut s, 0.35)
    };
    let odd: Vec<String> = std::thread::scope(|sc| {
        let runs: Vec<_> = OscKind::ALL
            .iter()
            .flat_map(|k| Warp::ALL.chunks(50).map(|w| (*k, w)))
            .map(|(kind, warps)| {
                sc.spawn(move || {
                    let mut odd = Vec::new();
                    let plain = render(kind, Warp::Off, 0.0);
                    let level = rms(&plain);
                    for w in warps.iter().filter(|w| **w != Warp::Off && w.suits(kind)) {
                        // some need more than others before they are heard
                        let mut far = f32::MIN;
                        for amount in [0.35, 0.8] {
                            let x = render(kind, *w, amount);
                            let d: Vec<[f32; 2]> = x.iter().zip(&plain).map(|(a, b)| [a[0] - b[0], a[1] - b[1]]).collect();
                            far = far.max(rms(&d) - level);
                            let loud = rms(&x) - level;
                            if !(-55.0..18.0).contains(&loud) || !x.iter().flatten().all(|x| x.is_finite()) {
                                odd.push(format!("{} {amount} on {}: {loud:.0} dB louder", w.show(), kind.show()));
                            }
                        }
                        if far < -45.0 {
                            odd.push(format!("{} on {}: only {far:.0} dB away", w.show(), kind.show()));
                        }
                    }
                    odd
                })
            })
            .collect();
        runs.into_iter().flat_map(|r| r.join().unwrap()).collect()
    });
    assert!(odd.is_empty(), "{odd:#?}");
}

#[test]
fn spectral_voices_get_what_they_need_and_give_it_back() {
    let mut p = recorded(OscKind::Spectral);
    p.values[g::POLY] = 32.0;
    let mut s = synth(&p);
    let own = s.program.spectral.len();
    for k in 0..200u32 {
        s.note_on((40 + k % 50) as u8, 0, -1, 0.8);
        run(&mut s, 0.004);
        s.note_off((40 + k % 50) as u8, 0, -1, 0.0);
        for v in s.voices.iter().filter(|v| v.active) {
            assert!(v.oscs[0].spectral.is_some());
        }
    }
    // an edit keeps what sounds, another preset nothing
    let old = s.swap(Box::new(Program::new(&p, RATE)), false);
    let held = s.voices.iter().filter(|v| v.active).count();
    assert!(held > 0 && old.spectral.len() == own - held, "{held} {}", old.spectral.len());
    run(&mut s, 0.05);
    s.swap(Box::new(Program::new(&Patch::default(), RATE)), true);
    assert!(s.voices.iter().flat_map(|v| &v.oscs).all(|o| o.spectral.is_none()));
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
fn keys_outside_its_range_pass_the_arp_by() {
    let mut p = Patch::default();
    // it would never play a note
    p.set("arp_on", 1.0).set("arp_chance", 0.0).set("arp_key_lo", 60.0).set("arp_key_hi", 71.0);
    for (k, heard) in [(59, true), (60, false), (71, false), (72, true)] {
        let mut s = synth(&p);
        s.note_on(k, 0, -1, 0.8);
        assert_eq!(rms(&run(&mut s, 0.3)) > -40.0, heard, "{k}");
        s.note_off(k, 0, -1, 0.0);
        run(&mut s, 0.5);
        assert!(!s.is_sounding());
    }
}

/// An LFO that opens the odds of an arpeggiator that would never play.
#[test]
fn the_matrix_reaches_the_arp() {
    let mut p = Patch::default();
    p.set("arp_on", 1.0).set("arp_chance", 0.0);
    let quiet = {
        let mut s = synth(&p);
        s.note_on(60, 0, -1, 0.8);
        rms(&run(&mut s, 2.0))
    };
    p.modulate(Src::lfo(0), Dest::Param(spec::find("arp_chance").unwrap()), 100.0);
    let mut s = synth(&p);
    s.note_on(60, 0, -1, 0.8);
    let loud = rms(&run(&mut s, 2.0));
    assert!(quiet < -100.0 && loud > -40.0, "{quiet} {loud}");
}

#[test]
fn a_tracking_filter_opens_at_the_note() {
    // a narrow band whose knob is all the way down hears the fundamental
    let mut p = Patch::default();
    p.set("f1_on", 1.0).set("f1_kind", crate::names::FilterKind::read("L24").unwrap().index() as f32).set("f1_cutoff", 0.0).set("f1_track", 1.0);
    let level = |p: &Patch, k: u8| {
        let mut s = synth(p);
        s.note_on(k, 0, -1, 0.8);
        rms(&run(&mut s, 0.4)[9600..])
    };
    let (a, b) = (level(&p, 36), level(&p, 84));
    assert!((a - b).abs() < 2.0 && a > -40.0, "{a} {b}");
    p.set("f1_track", 0.0);
    assert!(level(&p, 84) < a - 30.0);
}

#[test]
fn zones_choose_who_plays() {
    let mut p = Patch::default();
    p.set("a_key_lo", 48.0).set("a_key_hi", 59.0).set("a_vel_lo", 40.0);
    let level = |k: u8, v: f32| {
        let mut s = synth(&p);
        s.note_on(k, 0, -1, v);
        rms(&run(&mut s, 0.2))
    };
    assert!([(47, 0.8), (60, 0.8), (50, 0.2)].iter().all(|(k, v)| level(*k, *v) < -100.0));
    assert!([(48, 0.8), (59, 0.8), (50, 0.5)].iter().all(|(k, v)| level(*k, *v) > -40.0));
}

#[test]
fn a_shift_in_hertz_is_the_same_for_every_key() {
    let mut p = Patch::default();
    p.set("a_hz", 100.0);
    for (k, f) in [(57u8, 320.0), (69, 540.0)] {
        let mut s = synth(&p);
        s.note_on(k, 0, -1, 0.8);
        let x = hz(&run(&mut s, 0.5)[4800..]);
        assert!((x - f).abs() < 1.0, "{x} instead of {f}");
    }
}

#[test]
fn a_strip_without_envelope_1_ignores_its_shape() {
    let mut p = Patch::default();
    p.values[env(0, e::SUSTAIN)] = 0.0;
    p.values[env(0, e::DECAY)] = 0.05;
    let late = |p: &Patch| {
        let mut s = synth(p);
        s.note_on(60, 0, -1, 0.8);
        let held = rms(&run(&mut s, 0.6)[24000..]);
        s.note_off(60, 0, -1, 0.0);
        run(&mut s, 0.5);
        assert!(!s.is_sounding());
        held
    };
    assert!(late(&p) < -90.0);
    p.set("a_via_env", 0.0);
    assert!(late(&p) > -30.0);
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
    for (name, voices, note, notes) in [("spectral, one note", 1.0, 57, 1), ("spectral, an octave up", 1.0, 69, 1), ("spectral, two up", 1.0, 81, 1), ("spectral, 8 notes", 1.0, 50, 8), ("spectral, 8 notes, 4 voices", 4.0, 50, 8), ("spectral, 8 notes, 7 voices", 7.0, 50, 8)] {
        let mut p = recorded(OscKind::Spectral);
        p.values[osc(0, o::UNISON)] = voices;
        p.values[osc(0, o::LOOP)] = 1.0;
        let t = std::time::Instant::now();
        let program = Box::new(Program::new(&p, RATE));
        let made = t.elapsed().as_secs_f32() * 1e3;
        drop(program);
        // and the slowest stretch of 128 samples, which something else on the
        // computer may hold up now and then
        let (mut worst, mut all) = (f32::MAX, f32::MAX);
        for _ in 0..6 {
            let mut s = synth(&p);
            for k in 0..notes {
                s.note_on(note + 3 * k, 0, -1, 0.8);
            }
            let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
            let mut slow = 0.0f32;
            let t = std::time::Instant::now();
            for _ in 0..375 {
                let t = std::time::Instant::now();
                s.process(&mut l, &mut r);
                slow = slow.max(t.elapsed().as_secs_f32());
            }
            worst = worst.min(slow);
            all = all.min(t.elapsed().as_secs_f32());
        }
        println!("{name}: {:.1}% of a core, at worst {:.0}% of a buffer of 128; made in {made:.1} ms", all * 100.0, worst / (128.0 / RATE) * 100.0);
    }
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

/// How loud a sine at `hz` is in the left side, in dB of its amplitude.
fn tone(x: &[[f32; 2]], hz: f32) -> f32 {
    let n = x.len();
    let (mut c, mut s, mut w) = (0.0f64, 0.0f64, 0.0f64);
    for (i, v) in x.iter().enumerate() {
        let e = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
        let a = std::f64::consts::TAU * hz as f64 * i as f64 / RATE as f64;
        c += v[0] as f64 * a.cos() * e;
        s += v[0] as f64 * a.sin() * e;
        w += e;
    }
    20.0 * (2.0 * (c * c + s * s).sqrt() / w).max(1e-9).log10() as f32
}

/// Nothing but a sine of oscillator A.
fn sine() -> Patch {
    let mut p = Patch::default();
    p.set("a_pos", 32.0).set("a_rand", 0.0);
    p
}

/// The steps from one tick to the next would sound at 3 kHz and around.
#[test]
fn moving_controls_leave_no_steps() {
    let dest = |id: &str| Dest::Param(spec::find(id).unwrap());
    let mut wide = sine();
    wide.set("a_unison", 2.0).set("a_detune", 0.0);
    let mut split = sine();
    split.set("a_balance", 50.0).set("f1_on", 1.0).set("f1_cutoff", 0.3);
    let mut side = sine();
    side.set("a_to", 2.0);
    let mut sub = sine();
    sub.set("sub_on", 1.0).set("a_level", 0.0);
    let mut combed = sine();
    combed.set("f1_on", 1.0).set("f1_kind", crate::names::FilterKind::Comb2.index() as f32).set("f1_var", 50.0);
    let mut fx = sine();
    let uid = fx.add_fx(0, FxKind::Compressor);
    // from the knobs to an oscillator more, a filter and another place
    let mut pad = sine();
    let mut there = pad.clone();
    there.set("a_pan", 40.0).set("a_level", 0.4).set("f1_on", 1.0).set("f1_cutoff", 0.3).set("b_on", 1.0).set("b_level", 0.5).set("b_pos", 32.0).set("b_coarse", 12.0);
    for c in [1, 3] {
        pad.corners[c] = Some(Corner::off(&pad, &there, "There"));
    }
    let gain = FxKind::Compressor.params().iter().position(|p| p.spec.id == "gain").unwrap();
    for (what, p, dest) in [("pan", &sine(), dest("a_pan")), ("width", &wide, dest("a_width")), ("balance", &split, dest("a_balance")), ("direct", &side, dest("direct")), ("sub pan", &sub, dest("sub_pan")), ("morph", &pad, dest("morph_x")), ("comb", &combed, dest("f1_reso")), ("effect", &fx, Dest::Fx { uid, param: gain })] {
        let mut p = p.clone();
        p.set("lfo1_sync", 0.0).set("lfo1_rate", 4.0);
        p.modulate(Src::lfo(0), dest, 60.0);
        let mut s = synth(&p);
        s.note_on(57, 0, -1, 1.0);
        run(&mut s, 0.1);
        let x = run(&mut s, 1.0);
        let steps = tone(&x, 3000.0 - 220.0).max(tone(&x, 3000.0 + 220.0));
        assert!(steps < tone(&x, 220.0) - 85.0, "{what}: {steps} dB against {}", tone(&x, 220.0));
    }
}

/// An oscillator on another's level or on a cutoff works at every sample:
/// 1200 Hz on 220 Hz make 980 and 1420.
#[test]
fn sounds_in_the_matrix_work_at_audio_rate() {
    let note = |hz: f32| 69.0 + 12.0 * (hz / 440.0).log2() - 57.0;
    let mut p = sine();
    p.set("b_on", 1.0).set("b_level", 0.0).set("b_pos", 32.0).set("b_coarse", note(1200.0)).set("b_to", 1.0);
    let play = |p: &Patch| {
        let mut s = synth(p);
        s.note_on(57, 0, -1, 1.0);
        run(&mut s, 0.1);
        run(&mut s, 0.5)
    };
    let before = tone(&play(&p), 980.0);
    let mut am = p.clone();
    am.modulate(Src::OSC_A.next(1), Dest::Param(osc(0, o::LEVEL)), 25.0);
    let x = play(&am);
    assert!(before < -80.0 && tone(&x, 980.0) > -35.0 && tone(&x, 1420.0) > -35.0, "{before} {} {}", tone(&x, 980.0), tone(&x, 1420.0));
    assert!((tone(&x, 980.0) - tone(&x, 1420.0)).abs() < 1.0);
    let mut fm = p.clone();
    fm.modulate(Src::OSC_A.next(1), Dest::Param(osc(0, o::COARSE)), 3.0);
    // bending both ways by the same interval lifts the pitch a little
    let x = play(&fm);
    let side = (965..=982).map(|hz| tone(&x, hz as f32)).fold(-200.0, f32::max);
    assert!(side > -50.0, "{side}");
    let mut cut = p.clone();
    cut.set("f1_on", 1.0).set("f1_cutoff", crate::spec::cutoff_knob(300.0));
    cut.modulate(Src::OSC_A.next(1), Dest::Param(filter(0, f::CUTOFF)), 25.0);
    assert!(tone(&play(&cut), 980.0) > -45.0, "{}", tone(&play(&cut), 980.0));
}

#[test]
fn the_morph_pad_goes_from_sound_to_sound() {
    use crate::fx::spec::MIX;
    let mut p = Patch::default();
    p.values[osc(0, o::RAND)] = 0.0;
    let uid = p.add_fx(0, FxKind::Distortion);
    p.module_mut(uid).unwrap().values[MIX] = 0.0;
    let mut q = p.clone();
    q.values[filter(0, f::ON)] = 1.0;
    q.values[filter(0, f::CUTOFF)] = 0.45;
    q.values[osc(0, o::LEVEL)] = 0.9;
    q.module_mut(uid).unwrap().values[MIX] = 100.0;
    p.corners[1] = Some(Corner::of(&q, "There"));
    let sound = |p: &Patch, x: f32, y: f32| {
        let mut s = synth(p);
        s.jump(EXTRA + x::MORPH_X, x);
        s.jump(EXTRA + x::MORPH_Y, y);
        s.note_on(45, 0, -1, 0.8);
        run(&mut s, 0.3)
    };
    let apart = |a: &[[f32; 2]], b: &[[f32; 2]]| rms(&a.iter().zip(b).map(|(a, b)| [a[0] - b[0], a[1] - b[1]]).collect::<Vec<_>>()) - rms(b);
    let (home, there) = (sound(&p, 50.0, 50.0), sound(&p, 100.0, 100.0));
    assert!(apart(&home, &sound(&Patch { corners: Default::default(), ..p.clone() }, 0.0, 0.0)) < -90.0, "the middle is the knobs");
    assert!(apart(&there, &sound(&q, 50.0, 50.0)) < -60.0, "the corner is the other sound: {}", apart(&there, &sound(&q, 50.0, 50.0)));
    assert!(apart(&home, &there) > -10.0);
    assert!(apart(&sound(&p, 0.0, 0.0), &home) < -90.0, "an empty corner is the knobs too");

    // a voice can go there by itself, as hard as the key was struck
    p.velocity = crate::patch::Curve::line();
    p.modulate(Src::VELOCITY, Dest::Param(EXTRA + x::MORPH_X), 50.0);
    p.modulate(Src::VELOCITY, Dest::Param(EXTRA + x::MORPH_Y), 50.0);
    let mut s = synth(&p);
    s.note_on(45, 0, -1, 1.0);
    let hard = run(&mut s, 0.3);
    assert!(apart(&hard, &there) < -40.0, "{}", apart(&hard, &there));
}

#[test]
fn chords_are_pure_when_asked() {
    let p = Patch::default();
    let third = |pure: f32| {
        let mut p = p.clone();
        p.values[EXTRA + x::PURE] = pure;
        let mut s = synth(&p);
        for k in [48, 52, 55] {
            s.note_on(k, 0, -1, 0.8);
        }
        run(&mut s, 0.1);
        let g = s.glimpse();
        // cents from the root up
        (g.pure[4].unwrap() - g.pure[0].unwrap()) * 100.0
    };
    assert_eq!(third(0.0), 0.0);
    assert!((third(100.0) + 13.69).abs() < 0.02 && (third(50.0) + 6.84).abs() < 0.02);

    // the fifth harmonic of the root and the fourth of the third stop beating
    let beats = |pure: f32| {
        let mut p = p.clone();
        p.values[EXTRA + x::PURE] = pure;
        p.values[osc(0, o::RAND)] = 0.0;
        let mut s = synth(&p);
        s.note_on(48, 0, -1, 0.8);
        s.note_on(52, 0, -1, 0.8);
        let x = run(&mut s, 2.0);
        let at = 5.0 * 130.81;
        let level = |from: usize| {
            let (a, b) = x[from..from + 4800].iter().enumerate().fold((0.0f64, 0.0f64), |m, (i, v)| {
                let t = std::f64::consts::TAU * at * i as f64 / RATE as f64;
                let v = v[0] as f64 * (std::f64::consts::PI * i as f64 / 4800.0).sin().powi(2);
                (m.0 + v * t.cos(), m.1 + v * t.sin())
            });
            (a * a + b * b).sqrt()
        };
        let l: Vec<f64> = (2..18).map(|k| level(k * 4800)).collect();
        l.iter().fold(0.0f64, |m, v| m.max(*v)) / l.iter().fold(f64::MAX, |m, v| m.min(*v))
    };
    let (keyboard, pure) = (beats(0.0), beats(100.0));
    assert!(keyboard > 2.0 && pure < 1.3, "{keyboard:.2} {pure:.2}");
}

#[test]
fn living_voices_wander_a_little() {
    let mut p = Patch::default();
    p.values[EXTRA + x::ALIVE] = 100.0;
    let mut s = synth(&p);
    s.note_on(60, 0, -1, 0.8);
    s.note_on(64, 0, -1, 0.8);
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for _ in 0..200 {
        run(&mut s, 0.05);
        let d = s.glimpse().drift[0];
        (lo, hi) = (lo.min(d), hi.max(d));
    }
    assert!(hi - lo > 0.8 && hi < 8.5 && lo > -8.5, "{lo} to {hi} cents");
    assert_ne!(s.glimpse().drift[0], s.glimpse().drift[1]);
}

/// What the morph page sets up when a path is drawn on the pad.
#[test]
fn a_path_leads_the_pad() {
    let mut p = Patch::default();
    p.lfos[8].path = vec![[0.2, 0.7], [0.8, 0.7], [0.2, 0.7]];
    p.set("lfo9_kind", crate::names::LfoKind::Path.index() as f32).set("lfo9_mode", 0.0).set("lfo9_mono", 1.0);
    for (src, d) in [(Src::lfo(8), x::MORPH_X), (Src::lfo_y(8), x::MORPH_Y)] {
        let s = p.modulate(src, Dest::Param(EXTRA + d), 100.0).unwrap();
        p.slots[s].bipolar = true;
    }
    let mut s = synth(&p);
    s.note_on(60, 0, -1, 0.8);
    let (mut lo, mut hi) = (1.0f32, 0.0f32);
    for _ in 0..300 {
        run(&mut s, 0.01);
        let mut at = [0.0; 2];
        s.show_moves(|k, v| at[k] = v, |_, _| {});
        assert!((at[1] - 0.7).abs() < 0.01, "{at:?}");
        (lo, hi) = (lo.min(at[0]), hi.max(at[0]));
    }
    assert!(lo < 0.25 && hi > 0.75, "{lo} {hi}");
}
