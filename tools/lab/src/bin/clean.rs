//! How clean the synth stays while its controls move: a low sine plays, one
//! LFO turns one knob, and whatever appears above 1.5 kHz between the
//! harmonics is dirt (steps from one tick to the next, folding).
//! `cargo run -p lab --release --bin clean [effects]`
use padisah_synth::engine::{Synth, Transport};
use padisah_synth::fx::spec::FxKind;
use padisah_synth::names::{FilterKind, Warp};
use padisah_synth::patch::{Dest, Patch, Src};
use padisah_synth::program::Program;
use padisah_synth::spec;
use rustfft::num_complex::Complex;
use rustfft::FftPlanner;
use std::f64::consts::TAU;

const RATE: f32 = 48_000.0;
const N: usize = 1 << 16;

/// Energy above 1.5 kHz that is no harmonic of the note, against all of it.
fn dirt(p: &Patch) -> f64 {
    let mut s = Synth::new(RATE, Box::new(Program::new(p, RATE)));
    for (i, v) in p.values.iter().enumerate() {
        s.jump(i, *v);
    }
    s.set_transport(Transport { tempo: 120.0, beat: Some(0.0), playing: true });
    s.note_on(57, 0, -1, 1.0);
    let (mut l, mut r) = (vec![0.0; N + 24_000], vec![0.0; N + 24_000]);
    for (a, b) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
        s.process(a, b);
    }
    if let Ok(path) = std::env::var("CLEAN_RAW") {
        std::fs::write(path, l.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
    }
    let mut total = 1e-30;
    let mut bad = 1e-30;
    for x in [&l[24_000..], &r[24_000..]] {
        let mut b: Vec<Complex<f64>> = x
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let a = TAU * i as f64 / N as f64;
                Complex::new(*v as f64 * (0.35875 - 0.48829 * a.cos() + 0.14128 * (2.0 * a).cos() - 0.01168 * (3.0 * a).cos()), 0.0)
            })
            .collect();
        FftPlanner::new().plan_fft_forward(N).process(&mut b);
        for (k, c) in b[..N / 2].iter().enumerate() {
            let hz = k as f64 * RATE as f64 / N as f64;
            let e = c.norm_sqr();
            total += e;
            let off = hz - (hz / 220.0).round() * 220.0;
            if hz > 1500.0 && off.abs() > 45.0 {
                bad += e;
            }
        }
    }
    10.0 * (bad / total).log10()
}

fn sine() -> Patch {
    let mut p = Patch::default();
    p.set("a_pos", 32.0).set("a_rand", 0.0).set("lfo1_sync", 0.0).set("lfo1_rate", 4.0);
    p
}

fn moved(p: &Patch, dest: Dest, amount: f32) -> Patch {
    let mut p = p.clone();
    let k = p.modulate(Src::lfo(0), dest, amount).unwrap();
    p.slots[k].bipolar = true;
    p
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("effects") {
        return effects();
    }
    let wide = |p: &mut Patch| {
        p.set("a_unison", 3.0).set("a_detune", 0.05);
    };
    let filter = |p: &mut Patch, k: FilterKind| {
        p.set("f1_on", 1.0).set("f1_kind", k.index() as f32).set("f1_cutoff", 0.55).set("f1_reso", 50.0).set("f1_var", 50.0).set("f1_drive", 40.0);
    };
    type Setup<'a> = Box<dyn Fn(&mut Patch) + 'a>;
    let mut list: Vec<(String, &str, f32, Setup)> = vec![
        ("level".into(), "a_level", 40.0, Box::new(|_| {})),
        ("pan".into(), "a_pan", 80.0, Box::new(|_| {})),
        ("fine".into(), "a_fine", 40.0, Box::new(|_| {})),
        ("unison width".into(), "a_width", 40.0, Box::new(wide)),
        ("unison blend".into(), "a_blend", 40.0, Box::new(wide)),
        ("unison detune".into(), "a_detune", 5.0, Box::new(wide)),
        ("position".into(), "a_pos", 10.0, Box::new(|p| { p.set("a_smooth", 1.0); })),
        ("bend".into(), "a_amt1", 40.0, Box::new(|p| { p.set("a_warp1", Warp::BendPos.index() as f32).set("a_amt1", 0.4); })),
        ("tube".into(), "a_amt1", 40.0, Box::new(|p| { p.set("a_warp1", Warp::Tube.index() as f32).set("a_amt1", 0.4); })),
        ("filter balance".into(), "a_balance", 80.0, Box::new(|p| { p.set("a_balance", 50.0).set("f1_on", 1.0).set("f1_cutoff", 0.3); })),
        ("send".into(), "a_send1", 80.0, Box::new(|p| { p.set("a_send1", 50.0); })),
        ("bus 1 volume".into(), "bus1", 60.0, Box::new(|p| { p.set("a_send1", 50.0); })),
        ("direct volume".into(), "direct", 60.0, Box::new(|p| { p.set("a_to", 2.0); })),
        ("voice amp".into(), "amp", 60.0, Box::new(|_| {})),
        ("volume".into(), "volume", 60.0, Box::new(|_| {})),
        ("sub level".into(), "sub_level", 40.0, Box::new(|p| { p.set("sub_on", 1.0).set("a_level", 0.0); })),
        ("sub pan".into(), "sub_pan", 80.0, Box::new(|p| { p.set("sub_on", 1.0).set("a_level", 0.0); })),
    ];
    for k in [FilterKind::MgL12, FilterKind::MgL24, FilterKind::German, FilterKind::Ladder, FilterKind::AcidLadder, FilterKind::L24, FilterKind::H12, FilterKind::B12, FilterKind::LH12, FilterKind::CombP, FilterKind::Phase24P, FilterKind::LowEq12, FilterKind::Formant1, FilterKind::French, FilterKind::Wasp, FilterKind::Combs, FilterKind::Reverb, FilterKind::BandReject, FilterKind::ScreamLp, FilterKind::DjMixer, FilterKind::Comb2, FilterKind::ExpMm] {
        for (what, id, a) in [("cutoff", "f1_cutoff", 30.0), ("reso", "f1_reso", 60.0), ("var", "f1_var", 60.0), ("drive", "f1_drive", 60.0)] {
            list.push((format!("{} {what}", k.show()), id, a, Box::new(move |p| filter(p, k))));
        }
    }
    let jobs: Vec<Job> = list
        .iter()
        .map(|(name, id, amount, set)| {
            let mut p = sine();
            set(&mut p);
            let moving = moved(&p, Dest::Param(spec::find(id).unwrap()), *amount);
            (name.clone(), p, moving)
        })
        .collect();
    let only = std::env::args().nth(1);
    show(jobs.into_iter().filter(|j| only.as_ref().is_none_or(|o| j.0 == *o)).collect(), true);
}

/// Name, the patch at rest, the patch in motion.
type Job = (String, Patch, Patch);

fn show(jobs: Vec<Job>, all: bool) {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::Mutex::new(vec![(0.0, 0.0); jobs.len()]);
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some((_, still, moving)) = jobs.get(i) else { break };
                let r = (dirt(still), dirt(moving));
                done.lock().unwrap()[i] = r;
            });
        }
    });
    println!("{:<34} {:>8} {:>8}", "", "still", "moving");
    for ((name, ..), (a, b)) in jobs.iter().zip(done.into_inner().unwrap()) {
        let bad = b > -90.0 && b > a + 6.0;
        if all || bad {
            println!("{name:<34} {a:>8.0} {b:>8.0}{}", if bad { "  !" } else { "" });
        }
    }
}

/// The same for every knob of every effect; only what gets dirty is shown.
fn effects() {
    let mut jobs = Vec::new();
    for kind in FxKind::ALL.into_iter().filter(|k| k.branches() == 0) {
        let mut p = sine();
        let uid = p.add_fx(0, kind);
        for (j, q) in kind.params().iter().enumerate().filter(|(_, q)| !q.spec.step) {
            jobs.push((format!("{} {}", kind.id(), q.spec.name), p.clone(), moved(&p, Dest::Fx { uid, param: j }, 50.0)));
        }
    }
    let only = std::env::args().nth(2);
    show(jobs.into_iter().filter(|j| only.as_ref().is_none_or(|o| j.0 == *o)).collect(), false);
}
