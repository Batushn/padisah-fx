use super::*;
use crate::patch::{Patch, Source};
use spec::{reverb, MIX};

const RATE: f32 = 48000.0;

/// Runs `x` through one module with some controls set.
fn run(kind: FxKind, set: &[(usize, f32)], x: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut p = Patch::default();
    p.racks[0].clear();
    let uid = p.add_fx(0, kind);
    let m = p.module_mut(uid).unwrap();
    for (i, v) in set {
        m.values[*i] = *v;
    }
    let mut prog = Program::new(&p, RATE);
    play(&mut prog, x)
}

fn play(prog: &mut Program, x: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let t = FxTick { v: &[], tempo: 120.0, note: 60.0, retrig: false };
    let mut scratch = vec![0.0; spec::MAX_PARAMS];
    let mut out = Vec::new();
    for b in x.chunks(TICK) {
        let mut l: Vec<f32> = b.iter().map(|v| v[0]).collect();
        let mut r: Vec<f32> = b.iter().map(|v| v[1]).collect();
        run_rack(prog, 0, &t, &[0.0, 0.0, 0.0, 0.0, 1.0], &[], &mut scratch, &mut l, &mut r);
        out.extend(l.iter().zip(&r).map(|(a, b)| [*a, *b]));
    }
    out
}

fn saw(hz: f32, db: f32, secs: f32) -> Vec<[f32; 2]> {
    let a = 10f32.powf(db / 20.0) * 3f32.sqrt();
    (0..(secs * RATE) as usize).map(|i| ((i as f32 * hz / RATE).fract() * 2.0 - 1.0) * a).map(|v| [v, v]).collect()
}

fn rms(x: &[[f32; 2]]) -> f32 {
    let x = &x[x.len() / 3..];
    10.0 * (x.iter().map(|v| v[0] * v[0] + v[1] * v[1]).sum::<f32>() / x.len() as f32 / 2.0).max(1e-12).log10()
}

#[test]
fn everything_survives_extremes() {
    std::thread::scope(|s| {
        for chunk in FxKind::ALL.chunks(4) {
            s.spawn(move || {
                for kind in chunk {
                    for end in 0..3 {
                        let set: Vec<_> = kind.params().iter().enumerate().skip(1).map(|(i, p)| (i, [p.spec.min, p.spec.max, p.spec.default][end])).chain([(MIX, 100.0)]).filter(|(i, _)| *i != 1).collect();
                        let y = run(*kind, &set, &saw(110.0, -9.0, 0.6));
                        let top = y.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs()));
                        assert!(top.is_finite() && top < 60.0, "{} at {end} reaches {top}", kind.name());
                    }
                }
            });
        }
    });
}

#[test]
fn an_effect_that_is_off_changes_nothing() {
    let x = saw(220.0, -12.0, 0.1);
    for kind in FxKind::ALL {
        let mut p = Patch::default();
        p.racks[0].clear();
        let uid = p.add_fx(0, kind);
        p.module_mut(uid).unwrap().on = false;
        let y = play(&mut Program::new(&p, RATE), &x);
        // only late by the unit's own latency
        let worst = (0..600).map(|d| (2000..3500).map(|i| (y[i][0] - x[i - d][0]).abs()).fold(0.0f32, f32::max)).fold(f32::MAX, f32::min);
        assert!(worst < 1e-3, "{}: {worst}", kind.name());
    }
}

#[test]
fn distortion_hits_its_levels() {
    use crate::names::DistMode;
    let x = saw(110.0, -17.0, 0.5);
    for (mode, drive, want) in [(DistMode::Tube, 50.0, -2.0), (DistMode::HardClip, 75.0, 2.5), (DistMode::Diode1, 25.0, 5.1), (DistMode::TapeSat, 100.0, 3.5), (DistMode::Rectify, 0.0, -6.0)] {
        let y = run(FxKind::Distortion, &[(spec::dist::MODE, mode.index() as f32), (spec::dist::DRIVE, drive)], &x);
        let got = rms(&y) + 17.0;
        assert!((got - want).abs() < 1.2, "{mode:?} at {drive}: {got} dB for {want}");
    }
}

#[test]
fn echoes_land_on_the_beat() {
    let mut x = vec![[0.0; 2]; 60000];
    x[0] = [1.0, 1.0];
    use spec::delay as d;
    // 1/4 at 120 is half a second; ping-pong crosses over
    for (mode, second) in [(0.0, 0), (1.0, 1)] {
        let y = run(FxKind::Delay, &[(MIX, 100.0), (d::MODE, mode), (d::FEED, 60.0)], &x);
        let peak = |from: usize, to: usize, c: usize| (from..to).max_by(|a, b| y[*a][c].abs().total_cmp(&y[*b][c].abs())).unwrap();
        let first = peak(100, 30000, 0);
        assert!((first as i32 - 24000).abs() < 20, "first at {first}");
        let next = peak(40000, 60000, second);
        assert!((next as i32 - 48000).abs() < 40, "second at {next}");
    }
}

#[test]
fn reverb_falls_at_its_rate() {
    let mut x = vec![[0.0; 2]; 48000 * 3];
    for (i, v) in x[..2400].iter_mut().enumerate() {
        *v = [((i * 7919) % 1013) as f32 / 506.0 - 1.0; 2];
    }
    for (kind, size) in [(0.0, 25.0), (1.0, 40.0), (2.0, 45.0), (4.0, 20.0)] {
        let y = run(FxKind::Reverb, &[(MIX, 100.0), (reverb::KIND, kind), (reverb::SIZE, size), (reverb::DAMP, 0.0), (reverb::HI_CUT, 0.0)], &x);
        let at = |s: f32| {
            let i = (s * RATE) as usize;
            10.0 * (y[i..i + 4800].iter().map(|v| v[0] * v[0] + v[1] * v[1]).sum::<f32>() + 1e-12).log10()
        };
        let want = space::rt60(crate::names::ReverbKind::at(kind), size, 30.6);
        let got = 60.0 / ((at(0.5) - at(0.5 + want * 0.35)) / (want * 0.35));
        assert!((got / want).ln().abs() < 0.45, "kind {kind}: {got} s for {want}");
        println!("reverb {kind}: {got:.2} s for {want:.2}, level {:.1}", at(0.2));
    }
}

#[test]
fn the_compressor_follows_its_table() {
    use spec::comp as c;
    let x = saw(110.0, -6.0, 1.0);
    // -17.2 dB threshold at 4:1 on a peak of about -1.2 dB
    let y = run(FxKind::Compressor, &[(c::THRESH, 0.482), (c::RATIO, 0.75), (c::ATTACK, 0.1), (c::RELEASE, 200.0)], &x);
    let cut = rms(&x) - rms(&y);
    assert!((9.0..13.5).contains(&cut), "{cut} dB");
    let multi = run(FxKind::Compressor, &[(c::MULTI, 1.0), (c::RATIO, 0.0)], &saw(110.0, -20.0, 1.0));
    assert!((rms(&multi) + 20.0).abs() < 7.0, "{}", rms(&multi));
}

#[test]
fn splitters_add_up_to_what_went_in() {
    let mut x = vec![[0.0; 2]; 4096];
    x[0] = [1.0, 0.5];
    for kind in [FxKind::SplitLH, FxKind::SplitLMH, FxKind::SplitMS] {
        let mut p = Patch::default();
        p.racks[0].clear();
        p.add_fx(0, kind);
        let y = play(&mut Program::new(&p, RATE), &x);
        let e: f32 = y.iter().map(|v| v[0] * v[0]).sum();
        assert!((e - 1.0).abs() < 0.03, "{}: energy {e}", kind.name());
    }
    // a muted branch takes its band away
    let mut p = Patch::default();
    p.racks[0].clear();
    let s = p.add_fx(0, FxKind::SplitLH);
    let u = p.add_fx(0, FxKind::Utility);
    p.module_mut(s).unwrap().branches = [0, 1, 0];
    p.module_mut(u).unwrap().values[1] = 0.0;
    let x: Vec<_> = (0..9600).map(|i| [(i as f32 * 0.785).sin() * 0.35; 2]).collect();
    let y = play(&mut Program::new(&p, RATE), &x);
    assert!(rms(&y) < -40.0, "{}", rms(&y));
}

#[test]
fn the_shifter_moves_every_partial_by_the_same() {
    use spec::bode as b;
    let x: Vec<[f32; 2]> = (0..24000).map(|i| [(std::f32::consts::TAU * 1000.0 * i as f32 / RATE).sin() * 0.5; 2]).collect();
    let y = run(FxKind::Bode, &[(MIX, 100.0), (b::SHIFT, 100.0), (b::RANGE, 200.0), (b::DIR, 100.0)], &x);
    let level = |hz: f32| {
        let (mut s, mut c) = (0.0f32, 0.0f32);
        for (i, v) in y[8000..20000].iter().enumerate() {
            let a = std::f32::consts::TAU * hz * i as f32 / RATE;
            s += v[0] * a.sin();
            c += v[0] * a.cos();
        }
        (s * s + c * c).sqrt() / 6000.0
    };
    let found: Vec<_> = (1..40).map(|k| (k * 50, level(k as f32 * 50.0))).filter(|v| v.1 > 0.02).collect();
    assert!(level(1200.0) > 0.4, "{found:?}");
    assert!(level(800.0) < 0.03 && level(1000.0) < 0.03, "{} {}", level(800.0), level(1000.0));
}

#[test]
fn a_named_impulse_is_optional() {
    let mut p = Patch::default();
    p.racks[0].clear();
    let u = p.add_fx(0, FxKind::Convolve);
    p.module_mut(u).unwrap().impulse = Source::named("Impulses/nope.wav");
    let y = play(&mut Program::new(&p, RATE), &saw(110.0, -12.0, 0.3));
    assert!(rms(&y) > -40.0);
}
