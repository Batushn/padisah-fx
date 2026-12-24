//! The spectral oscillator: a sound taken apart into its partials forty
//! times a second or more and put together again, so that time, pitch and
//! the partials themselves can each be moved without the others.
//!
//! Every frame reads two stretches of the sample a short step apart. How a
//! partial turned between them says how it must turn between the last frame
//! that was sent out and this one, whatever the reading position did in the
//! meantime. The bins around each peak turn together, which keeps attacks
//! and the stereo picture whole (Puckette; Laroche and Dolson).
//!
//! The left and right channel travel as the real and the imaginary part of
//! one signal. For a bin `k` the pair (`X[k]`, conj `X[N-k]`) then holds both,
//! and whatever turns or scales both halves alike does the same to left and
//! right.
//!
//! All of it lives in one [`Spectral`] per voice, which is large and is made
//! away from the audio thread, see [`super::Synth`].

use super::osc::{Push, MAX_UNISON};
use crate::names::Warp;
use crate::program::look;
use rustfft::num_complex::Complex32 as C;
use rustfft::{Fft, FftPlanner};
use std::f32::consts::{PI, TAU};
use std::sync::{Arc, OnceLock};

/// Samples in a frame, and between two of them.
const N: usize = 2048;
const HOP: usize = N / 4;
const BINS: usize = N / 2;
/// Samples kept after they were heard, for modulation that reads back.
const PAST: usize = 1024;
/// The furthest a modulation may read from its place.
const REACH: f32 = (PAST / 2 - 8) as f32;
const NONE: C = C::new(0.0, 0.0);

struct Tools {
    there: Arc<dyn Fft<f32>>,
    back: Arc<dyn Fft<f32>>,
    /// A raised cosine.
    window: Vec<f32>,
    /// Fixed luck for every bin, -1..1.
    dice: Vec<f32>,
}

fn tools() -> &'static Tools {
    static T: OnceLock<Tools> = OnceLock::new();
    T.get_or_init(|| {
        let mut p = FftPlanner::new();
        let window: Vec<f32> = (0..N).map(|i| 0.5 - 0.5 * (TAU * i as f32 / N as f32).cos()).collect();
        let mut seed = 0x1234_5678u32;
        let dice = (0..BINS)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed as f32 / u32::MAX as f32 * 2.0 - 1.0
            })
            .collect();
        Tools { there: p.plan_fft_forward(N), back: p.plan_fft_inverse(N), window, dice }
    })
}

/// Left and right of a bin, as described above.
type Pair = [C; 2];

/// One unison voice.
struct Lane {
    /// What was heard, then a frame's worth being added up.
    out: Vec<[f32; 2]>,
    /// Where the reading is after [`PAST`], and how much there is complete.
    at: f32,
    ready: usize,
    /// The partials as last sent out, before any change of level.
    sent: Vec<Pair>,
    fresh: bool,
    /// The first frame is out, but not in `sent`.
    late: bool,
    /// Where the last frame was read.
    was: isize,
    /// The last sample, for warps that listen to themselves.
    last: f32,
}

pub struct Spectral {
    lanes: Vec<Lane>,
    now: Vec<C>,
    before: Vec<C>,
    scratch: Vec<C>,
    made: Vec<Pair>,
    power: Vec<f32>,
    gain: Vec<f32>,
    turn: Vec<C>,
    sums: Vec<f32>,
    /// The first frame's window, which stands in for the frames that would
    /// have come before it.
    edge: Vec<f32>,
    /// What the two vocoding warps hear, at half the engine's rate.
    heard: [Vec<f32>; 2],
    heard_at: usize,
    heard_power: [Vec<f32>; 2],
    /// Samples since those were measured.
    age: usize,
    /// The unison voice that began in this block, where and how; those that
    /// begin alike take its first frame.
    began: Option<(usize, isize, f32, [(Warp, f32); 2])>,
    seed: u32,
}

/// What a unison voice plays in a block. Places are samples of `data`.
pub struct Ask<'a> {
    pub data: [&'a [f32]; 2],
    /// Its rate, and the pitch it was recorded at.
    pub rate: f32,
    pub tone: f32,
    /// The part that sounds.
    pub range: [isize; 2],
    pub round: Option<Round>,
    /// Kind and amount of the warps.
    pub warps: [(Warp, f32); 2],
    /// The band that is heard, in Hz of the recording; with soft edges, and
    /// applied to where the warps put a partial.
    pub band: [f32; 2],
    pub soft: bool,
    pub late: bool,
    /// 257 points of a drawn filter (or none), how far it is moved (-1..1)
    /// and how much of it is heard.
    pub mask: &'a [f32],
    pub shift: f32,
    pub mix: f32,
    /// How many samples pass per sample played, which makes the pitch.
    pub step: f32,
    /// Where it is, how far that moves per sample played, and whether it is
    /// read backwards.
    pub at: f64,
    pub scan: f64,
    pub back: bool,
}

/// A loop.
#[derive(Clone, Copy)]
pub struct Round {
    pub from: isize,
    pub to: isize,
    pub fade: f32,
    /// It has been round at least once.
    pub wrapped: bool,
    /// Turns back at the start, at the end.
    pub bounce: [bool; 2],
}

impl Ask<'_> {
    /// Left and right at a place, loops and all.
    fn read(&self, mut p: isize) -> [f32; 2] {
        let get = |p: isize| {
            if p < self.range[0] || p >= self.range[1] {
                return [0.0; 2];
            }
            self.data.map(|d| d.get(p as usize).copied().unwrap_or(0.0))
        };
        let Some(r) = self.round else { return get(p) };
        let len = r.to - r.from;
        let wrap = |p: isize| r.from + (p - r.from).rem_euclid(len);
        // past the end it turns to, and before the one it came from
        if p < r.from && (self.back || r.wrapped) {
            p = if r.bounce[0] { 2 * r.from - p } else { wrap(p) };
        } else if p >= r.to && (!self.back || r.wrapped) {
            p = if r.bounce[1] { 2 * r.to - 1 - p } else { wrap(p) };
        }
        if self.back {
            return get(p);
        }
        let y = get(p);
        let over = p as f32 - (r.to as f32 - r.fade);
        if r.fade > 1.0 && over > 0.0 && !r.bounce[1] {
            // the end of the loop dissolves into what leads to its start
            let z = self.data.map(|d| usize::try_from(p - len).ok().and_then(|p| d.get(p).copied()).unwrap_or(0.0));
            let m = (over / r.fade).min(1.0);
            return [y[0] + (z[0] - y[0]) * m, y[1] + (z[1] - y[1]) * m];
        }
        y
    }

    /// A windowed stretch from `p` on, its middle at the front.
    fn load(&self, to: &mut [C], p: isize, window: &[f32]) {
        let end = p + N as isize;
        let whole = p >= self.range[0].max(0)
            && end <= self.range[1].min(self.data[0].len() as isize)
            && self.round.is_none_or(|r| (p >= r.from || !r.wrapped) && end as f32 <= r.to as f32 - r.fade);
        let (late, early) = to.split_at_mut(N / 2);
        if whole && !self.back {
            let [l, r] = self.data.map(|d| &d[p as usize..end as usize]);
            for (out, k) in [(early, 0), (late, N / 2)] {
                for ((z, w), (l, r)) in out.iter_mut().zip(&window[k..]).zip(l[k..].iter().zip(&r[k..])) {
                    *z = C::new(l * w, r * w);
                }
            }
        } else {
            for (out, k) in [(early, 0), (late, N / 2)] {
                for (i, (z, w)) in out.iter_mut().zip(&window[k..]).enumerate() {
                    let i = (i + k) as isize;
                    let y = self.read(if self.back { p - i } else { p + i });
                    *z = C::new(y[0] * w, y[1] * w);
                }
            }
        }
    }
}

/// How a warp moves a partial: copies of it, each at a frequency (in bins)
/// and a level.
struct Copies {
    n: usize,
    at: [(f32, f32); 4],
}

impl Copies {
    fn one(f: f32) -> Self {
        Self { n: 1, at: [(f, 1.0); 4] }
    }

    fn of(w: Warp, amount: f32, f: f32, tone: f32, hz: f32) -> Self {
        let dice = &tools().dice;
        let a = amount;
        let mut c = Self::one(f);
        match w {
            // semitones apart, neighbours of a partial move with it
            Warp::SpecDetune => c.at[0].0 = f * (1.0 + 0.045 * a * a * dice[((f.max(1.0).log2() * 9.0) as usize * 7 + 3) % dice.len()]),
            // everything but the fundamental moves outwards
            Warp::SpecSpread => c.at[0].0 = f + (f - tone).max(0.0) * a,
            Warp::SpecShift => c.at[0].0 = f + a * a * 3000.0 / hz,
            Warp::SpecPitch => c.at[0].0 = f * 4f32.powf(a),
            // onto the harmonics of the note
            Warp::SpecRobot => c.at[0].0 = f + ((f / tone).round().max(1.0) * tone - f) * a,
            Warp::SpecAddHarm | Warp::SpecAddSub => {
                let up = w == Warp::SpecAddHarm;
                c.n = 4;
                for k in 1..4 {
                    let m = (k + 1) as f32;
                    c.at[k] = (if up { f * m } else { f / m }, (a * 1.5 - 0.25 * k as f32 + 0.25).clamp(0.0, 1.0) * a.min(0.25) * 4.0 / m.sqrt());
                }
            }
            // the spectrum upside down around 1.5 kHz
            Warp::Mirror => {
                c.n = 2;
                c.at[0].1 = 1.0 - a;
                c.at[1] = (3000.0 / hz - f, a);
            }
            _ => {}
        }
        c
    }
}

impl Default for Spectral {
    fn default() -> Self {
        Self::new()
    }
}

impl Spectral {
    pub fn new() -> Self {
        let t = tools();
        let lane = || Lane { out: vec![[0.0; 2]; PAST + N], at: 0.0, ready: 0, sent: vec![[NONE; 2]; BINS], fresh: true, late: false, was: 0, last: 0.0 };
        Self {
            lanes: (0..MAX_UNISON).map(|_| lane()).collect(),
            now: vec![NONE; N],
            before: vec![NONE; N],
            scratch: vec![NONE; t.there.get_inplace_scratch_len().max(t.back.get_inplace_scratch_len())],
            made: vec![[NONE; 2]; BINS],
            power: vec![0.0; BINS],
            gain: vec![1.0; BINS],
            turn: vec![NONE; BINS],
            sums: vec![0.0; BINS + 1],
            edge: vec![0.0; N],
            heard: [vec![0.0; N], vec![0.0; N]],
            heard_at: 0,
            heard_power: [vec![0.0; BINS], vec![0.0; BINS]],
            age: N,
            began: None,
            seed: 1,
        }
    }

    /// A new note.
    pub fn start(&mut self, seed: u32) {
        self.seed = seed | 1;
        self.heard.iter_mut().for_each(|h| h.fill(0.0));
        self.age = N;
        self.began = None;
        for l in &mut self.lanes {
            l.fresh = true;
        }
    }

    /// Takes in what the vocoding warp `k` listens to.
    pub fn listen(&mut self, k: usize, x: &[f32]) {
        for (i, two) in x.chunks_exact(2).enumerate() {
            self.heard[k][(self.heard_at + i) % N] = 0.5 * (two[0] + two[1]);
        }
    }

    /// A block of `n` samples has gone by.
    pub fn passed(&mut self, n: usize) {
        self.heard_at = (self.heard_at + n / 2) % N;
        self.age = self.age.saturating_add(n);
        self.began = None;
    }

    /// The next samples of a unison voice.
    pub fn play(&mut self, u: usize, a: &Ask, push: Option<&Push>, out: &mut [[f32; 2]]) {
        let round = a.rate / a.tone;
        for (i, y) in out.iter_mut().enumerate() {
            if self.lanes[u].fresh {
                self.frame(u, a, a.at);
            }
            let (mut speed, mut off) = (a.step, 0.0);
            if let Some(p) = push {
                speed *= p.speed[i];
                off = ((p.off[i] + p.own[i] * self.lanes[u].last) * round).clamp(-REACH, REACH);
            }
            while self.lanes[u].at + off >= self.lanes[u].ready as f32 {
                // where the sound will be once this frame is heard
                let ahead = (self.lanes[u].ready as f32 - self.lanes[u].at) / a.step;
                self.frame(u, a, a.at + a.scan * (i as f64 + ahead as f64));
            }
            let l = &mut self.lanes[u];
            let p = PAST as f32 + l.at + off;
            let k = p as usize;
            let t = p - k as f32;
            let d = &l.out[k - 3..k + 1];
            *y = std::array::from_fn(|c| {
                let (a, b, c, e) = (d[0][c], d[1][c], d[2][c], d[3][c]);
                let c1 = 0.5 * (c - a);
                let c2 = a - 2.5 * b + 2.0 * c - 0.5 * e;
                let c3 = 0.5 * (e - a) + 1.5 * (b - c);
                ((c3 * t + c2) * t + c1) * t + b
            });
            l.last = 0.5 * (y[0] + y[1]);
            l.at += speed;
        }
    }

    /// Adds a frame to a voice, read from `pos` on.
    fn frame(&mut self, u: usize, a: &Ask, pos: f64) {
        let t = tools();
        let first = self.lanes[u].fresh;
        if first {
            let place = pos.round() as isize;
            if let Some((k, at, step, warps)) = self.began.filter(|b| b.0 < u) {
                if at == place && warps == a.warps && (0.9..1.1).contains(&(a.step / step)) {
                    let (done, new) = self.lanes.split_at_mut(u);
                    let (from, l) = (&done[k], &mut new[0]);
                    l.out.copy_from_slice(&from.out);
                    (l.at, l.ready, l.fresh, l.late, l.was, l.last) = (0.0, from.ready, false, true, at, 0.0);
                    return;
                }
            }
            self.began = Some((u, place, a.step, a.warps));
        }
        // the voices of a chord should not all be due at once, so the first
        // hop may be short
        let next = if first { ((0.15 + 0.85 * dice(&mut self.seed)) * HOP as f32) as usize } else { HOP };
        let l = &mut self.lanes[u];
        let hop = if first {
            l.out.fill([0.0; 2]);
            l.sent.fill([NONE; 2]);
            l.at = 0.0;
            l.last = 0.0;
            0
        } else {
            // what was heard makes room
            let hop = l.ready;
            l.out.copy_within(hop.., 0);
            let end = l.out.len();
            l.out[end - hop..].fill([0.0; 2]);
            l.at -= hop as f32;
            hop
        };
        l.ready = next;
        l.fresh = false;
        let dir = if a.back { -1 } else { 1 };
        // at the sample's own speed the frames join without a seam
        let near = l.was + dir * hop as isize;
        let mut off = pos - near as f64;
        let mut at = near;
        if let Some(r) = a.round {
            let len = (r.to - r.from) as f64;
            let rounds = (off / len).round();
            off -= rounds * len;
            at += (rounds * len) as isize;
        }
        if first || off.abs() >= 1.5 {
            at = pos.round() as isize;
        }
        l.was = at;

        // beyond the end there is nothing to work on
        let (lo, hi) = if a.back { (at - N as isize, at) } else { (at - hop as isize, at + N as isize) };
        if a.round.is_none() && (hi < a.range[0] || lo >= a.range[1]) {
            l.sent.fill([NONE; 2]);
            return;
        }

        let late = std::mem::replace(&mut l.late, first);
        let mut old = 0.0;
        if first {
            for (i, e) in self.edge.iter_mut().enumerate() {
                *e = (i + HOP - next..N).step_by(HOP).map(|j| t.window[j] * t.window[j]).sum::<f32>().sqrt();
            }
            a.load(&mut self.now, at, &self.edge);
        } else {
            a.load(&mut self.now, at - dir * hop as isize, &t.window);
            t.there.process_with_scratch(&mut self.now, &mut self.scratch);
            if late {
                // the first frame as it would be without its edge; it can
                // wait until here, when a chord has begun
                let (_, most) = self.measure();
                self.partials(u, a, hop, true, most);
                std::mem::swap(&mut self.lanes[u].sent, &mut self.made);
            }
            std::mem::swap(&mut self.now, &mut self.before);
            old = self.before.iter().map(|z| z.norm_sqr()).sum();
            a.load(&mut self.now, at, &t.window);
        }
        t.there.process_with_scratch(&mut self.now, &mut self.scratch);
        let (all, most) = self.measure();
        if most < 1e-9 {
            self.lanes[u].sent.fill([NONE; 2]);
            return;
        }
        // an attack starts with the phases it was recorded with
        self.partials(u, a, hop, first || all > 4.0 * old, most);
        if !first {
            std::mem::swap(&mut self.lanes[u].sent, &mut self.made);
        }
        self.levels(u, a, first);

        // and back, in the place of `now`
        let highest = ((0.3 / a.step * N as f32) as usize).clamp(8, BINS);
        let nyquist = self.now[BINS];
        self.now.fill(NONE);
        if highest == BINS {
            self.now[BINS] = nyquist * self.gain[BINS - 1];
        }
        let from = if first { &self.made } else { &self.lanes[u].sent };
        self.now[0] = from[0][0] * self.gain[0];
        for k in 1..highest {
            let turn = self.turn[k] * self.gain[k];
            self.now[k] = from[k][0] * turn;
            self.now[N - k] = (from[k][1] * turn).conj();
        }
        t.back.process_with_scratch(&mut self.now, &mut self.scratch);
        let scale = 1.0 / (1.5 * N as f32);
        let window = if first { &self.edge } else { &t.window };
        for (i, (o, w)) in self.lanes[u].out[PAST..].iter_mut().zip(window).enumerate() {
            let y = self.now[(i + N / 2) % N] * (scale * w);
            o[0] += y.re;
            o[1] += y.im;
        }
    }

    /// The power of every bin of `now`: all of it, and the most in one.
    fn measure(&mut self) -> (f32, f32) {
        let (mut all, mut most) = (0.0f32, 0.0f32);
        for (k, p) in self.power.iter_mut().enumerate() {
            *p = self.now[k].norm_sqr() + self.now[(N - k) % N].norm_sqr();
            all += *p;
            most = most.max(*p);
        }
        (all, most)
    }

    /// Finds the partials in `now`, moves them, and turns each so that it
    /// carries on from the last frame. Leaves them in `made`.
    fn partials(&mut self, u: usize, a: &Ask, hop: usize, new: bool, most: f32) {
        let hz = a.rate / N as f32;
        let (tone, low, high) = ((a.tone / hz).max(0.5), a.band[0] / hz, a.band[1] / hz);
        let (p, now, before, sent, made) = (&self.power, &self.now, &self.before, &self.lanes[u].sent, &mut self.made);
        made.fill([NONE; 2]);
        let peak = |k: usize| {
            let v = p[k];
            v > most * 1e-12 && (k < 1 || v >= p[k - 1]) && (k < 2 || v >= p[k - 2]) && (k + 1 >= BINS || v > p[k + 1]) && (k + 2 >= BINS || v > p[k + 2])
        };
        let moves = a.warps.iter().any(|(w, v)| *v > 0.0 && moves(*w));
        // how loud a partial stays, by its strength
        let judge = |v: f32| {
            let mut g = 1.0;
            for (w, amount) in a.warps {
                match w {
                    Warp::SpecGate if amount > 0.0 => {
                        let floor = most * 10f32.powf(-9.0 * (1.0 - amount));
                        g *= v * v / (v * v + floor * floor);
                    }
                    Warp::SpecPeak if amount > 0.0 => g *= (v / most).powf(1.5 * amount * amount),
                    _ => {}
                }
            }
            g
        };
        // a soft edge falls 24 dB an octave
        let edge = if a.soft { 8 } else { 80 };
        let band = |f: f32| {
            let mut g = 1.0;
            if low > 1.0 {
                g /= (1.0 + (low / f.max(1.0)).powi(edge)).sqrt();
            }
            if high < BINS as f32 {
                g /= (1.0 + (f.max(0.0) / high).powi(edge)).sqrt();
            }
            g
        };
        let around = hop as f32 * TAU / N as f32;
        let mut k = 0;
        let mut start = 0;
        while k < BINS && !peak(k) {
            k += 1;
        }
        while k < BINS {
            // the region ends at the lowest bin before the next peak
            let (mut next, mut end) = (k + 1, k + 1);
            while next < BINS && !peak(next) {
                if p[next] < p[end] {
                    end = next;
                }
                next += 1;
            }
            if next >= BINS {
                end = BINS;
            }
            let region = start..end;
            let (top, this) = (k, k as f32);
            start = end;
            k = next;

            let mut level = judge(p[top]);
            if !a.late {
                level *= band(this);
            }
            if level < 1e-4 {
                continue;
            }
            let near = top.saturating_sub(2).max(region.start)..(top + 3).min(region.end);
            let mut f = this;
            if moves && !new {
                // how far it turned since the stretch before tells its
                // frequency to a fraction of a bin
                let c: C = near.clone().map(|j| now[j] * before[j].conj() + (now[(N - j) % N] * before[(N - j) % N].conj()).conj()).sum();
                let g = c.arg() / around;
                let turn = TAU / around;
                f = g + ((this - g) / turn).round() * turn;
            }
            let copies = |k: usize, f: f32| if moves { Copies::of(a.warps[k].0, a.warps[k].1, f, tone, hz) } else { Copies::one(f) };
            let first = copies(0, f);
            for (f1, g1) in &first.at[..first.n] {
                let second = copies(1, *f1);
                for (f2, g2) in &second.at[..second.n] {
                    let by = f2 - f;
                    let d = by.round() as isize;
                    let mut g = g1 * g2 * level * if a.late { band(*f2) } else { 1.0 };
                    let there = top as isize + d;
                    if g < 1e-4 || d != 0 && (there < 1 || there + 2 >= BINS as isize) {
                        continue;
                    }
                    // between two bins it is shared, which makes the frame a
                    // little narrower
                    let (low, part) = (by.floor() as isize, by - by.floor());
                    g /= 1.0 - 0.378 * part * (1.0 - part);
                    let turn = if new {
                        C::new(g, 0.0)
                    } else {
                        let c: C = near
                            .clone()
                            .filter_map(|j| {
                                let s = sent.get(usize::try_from(j as isize + d).ok()?)?;
                                Some(s[0] * before[j].conj() + s[1] * before[(N - j) % N])
                            })
                            .sum();
                        let size = c.norm();
                        if size > 1e-12 {
                            C::from_polar(g, by * around) * (c / size)
                        } else {
                            C::new(g, 0.0)
                        }
                    };
                    for (d, share) in [(low, 1.0 - part), (low + 1, part)] {
                        if share < 1e-4 {
                            continue;
                        }
                        let turn = turn * share;
                        let lo = (region.start as isize).max(1 - d).max(1) as usize;
                        let hi = (region.end as isize).min(BINS as isize - d).max(lo as isize) as usize;
                        for j in lo..hi {
                            let m = &mut made[(j as isize + d) as usize];
                            m[0] += now[j] * turn;
                            m[1] += now[N - j].conj() * turn;
                        }
                        if region.start == 0 && d == 0 {
                            made[0][0] += now[0] * (g * share);
                        }
                    }
                }
            }
        }
    }

    /// The warps and the filter that only change how loud a frequency is or
    /// when it comes: fills `gain` and `turn`.
    fn levels(&mut self, u: usize, a: &Ask, first: bool) {
        let from = if first { &self.made } else { &self.lanes[u].sent };
        let hz = a.rate / N as f32;
        let tone = (a.tone / hz).max(0.5);
        let gain = &mut self.gain;
        gain.fill(1.0);
        self.turn.fill(C::new(1.0, 0.0));
        // the mean power around a bin, from running sums
        if a.warps.iter().any(|(w, v)| *v > 0.0 && (matches!(w, Warp::SpecSmear | Warp::SpecFormant) || w.listens().is_some_and(|l| l.0))) {
            let mut s = 0.0;
            for (k, p) in from.iter().enumerate() {
                s += p[0].norm_sqr() + p[1].norm_sqr();
                self.sums[k + 1] = s;
            }
        }
        let sums = &self.sums;
        let mean = |k: f32, wide: f32| {
            let lo = (k - wide).max(0.0) as usize;
            let hi = ((k + wide) as usize + 1).min(BINS);
            if lo < hi {
                (sums[hi] - sums[lo]).max(0.0) / (hi - lo) as f32
            } else {
                0.0
            }
        };
        for (which, (w, v)) in a.warps.iter().enumerate() {
            let v = *v;
            if v <= 0.0 {
                continue;
            }
            // these set in fast, then move
            let some = (8.0 * v).min(1.0);
            match w {
                Warp::SpecSmear => {
                    for (k, p) in from.iter().enumerate().skip(1) {
                        let own = p[0].norm_sqr() + p[1].norm_sqr();
                        let g = (mean(k as f32, v * v * (3.0 + k as f32 * 0.4)) + 1e-20) / (own + 1e-20);
                        // loose phases add up to less than those of a sine
                        gain[k] *= g.sqrt().min(1e4) * (1.0 + 0.9 * v);
                        self.turn[k] *= C::from_polar(1.0, (dice(&mut self.seed) * 2.0 - 1.0) * PI * v);
                    }
                }
                Warp::SpecShepard => {
                    // one narrow band in every octave
                    for k in 1..BINS {
                        let x = (k as f32 / tone).log2() - v;
                        let x = (x - x.floor() - 0.5) / 0.14;
                        gain[k] *= 1.0 + ((-x * x).exp() * 1.6 - 1.0) * some;
                    }
                }
                Warp::SpecComb => {
                    let every = tone * 16.0 * 2f32.powf(-5.0 * v);
                    for k in 1..BINS {
                        gain[k] *= 1.0 - some * (0.5 - 0.5 * (TAU * k as f32 / every).cos());
                    }
                }
                Warp::SpecFormant => {
                    let up = 4f32.powf(v);
                    let wide = (tone * 0.8).max(3.0);
                    for k in 1..BINS {
                        let g = (mean(k as f32 / up, wide) + 1e-12) / (mean(k as f32, wide) + 1e-12);
                        gain[k] *= g.sqrt().min(30.0);
                    }
                }
                Warp::SpecTwist => {
                    // the higher, the later, up to a quarter of a frame
                    for k in 1..BINS {
                        self.turn[k] *= C::from_polar(1.0, -PI * 0.25 * v * (k * k) as f32 / BINS as f32);
                    }
                }
                _ => {
                    let Some((vocode, _)) = w.listens() else { continue };
                    if self.age > HOP {
                        self.age = 0;
                        hear(&self.heard, self.heard_at, &mut self.now, &mut self.scratch, &mut self.heard_power);
                    }
                    let m = &self.heard_power[which];
                    let most = m.iter().fold(1e-9f32, |a, b| a.max(*b));
                    for k in 1..BINS {
                        // the same frequency as it will be heard
                        let j = k as f32 * a.step * 2.0;
                        let wide = if vocode { 2.0 + j * 0.06 } else { 1.0 };
                        let (lo, hi) = ((j - wide).max(0.0) as usize, ((j + wide) as usize + 1).min(BINS));
                        let there = if lo < hi { m[lo..hi].iter().sum::<f32>() / (hi - lo) as f32 } else { 0.0 };
                        let g = if vocode { there / (mean(k as f32, (2.0 + k as f32 * 0.06).max(tone * 0.6)) + 1e-9) } else { (there / most * 30.0).min(1.0) };
                        gain[k] *= 1.0 + (g.sqrt().min(30.0) - 1.0) * v;
                    }
                }
            }
        }
        if !a.mask.is_empty() && a.mix > 0.0 {
            for (k, g) in gain.iter_mut().enumerate() {
                // 20 Hz to 20 kHz
                let x = (k.max(1) as f32 * hz / 20.0).log2() / 9.966 - a.shift;
                *g *= 1.0 + (look(a.mask, x) - 1.0) * a.mix;
            }
        }
    }
}

/// 0..1
fn dice(seed: &mut u32) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed as f32 / u32::MAX as f32
}

/// Warps that give partials other frequencies.
fn moves(w: Warp) -> bool {
    use Warp::*;
    matches!(w, SpecDetune | SpecSpread | SpecShift | SpecPitch | SpecRobot | SpecAddHarm | SpecAddSub | Mirror)
}

/// The spectra of what the vocoding warps hear, scaled like a sample's.
fn hear(heard: &[Vec<f32>; 2], at: usize, work: &mut [C], scratch: &mut [C], power: &mut [Vec<f32>; 2]) {
    let t = tools();
    for (i, (z, w)) in work.iter_mut().zip(&t.window).enumerate() {
        let j = (at + i) % N;
        *z = C::new(heard[0][j], heard[1][j]) * w;
    }
    t.there.process_with_scratch(work, scratch);
    for k in 1..BINS {
        let (a, b) = (work[k], work[N - k].conj());
        // a channel counts once in each half of a pair
        power[0][k] = (a + b).norm_sqr();
        power[1][k] = (a - b).norm_sqr();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 44100.0;

    fn ask(d: [&[f32]; 2]) -> Ask<'_> {
        Ask {
            data: d,
            rate: RATE,
            tone: 220.0,
            range: [0, d[0].len() as isize],
            round: None,
            warps: [(Warp::Off, 0.0); 2],
            band: [0.0, 1e6],
            soft: false,
            late: false,
            mask: &[],
            shift: 0.0,
            mix: 1.0,
            step: 1.0,
            at: 0.0,
            scan: 1.0,
            back: false,
        }
    }

    /// Plays on in blocks, as a voice does.
    fn play(s: &mut Spectral, a: &mut Ask, n: usize) -> Vec<[f32; 2]> {
        let mut y = vec![[0.0; 2]; n];
        for b in y.chunks_mut(32) {
            s.play(0, a, None, b);
            s.passed(b.len());
            a.at += a.scan * b.len() as f64;
        }
        y
    }

    /// Something with a pitch, an attack and noise, different on each side.
    fn sound(n: usize) -> [Vec<f32>; 2] {
        let mut seed = 77;
        std::array::from_fn(|c| {
            (0..n)
                .map(|i| {
                    let t = i as f32 / RATE;
                    let tone: f32 = (1..12).map(|k| (TAU * 220.0 * k as f32 * t + (k * c) as f32).sin() / k as f32).sum();
                    tone * 0.3 * (-t * 2.0).exp() + (dice(&mut seed) - 0.5) * 0.2 * (-t * 30.0).exp()
                })
                .collect()
        })
    }

    fn db(x: f32) -> f32 {
        20.0 * x.max(1e-9).log10()
    }

    /// The level of a sine in a signal, and of everything else.
    fn purity(y: &[f32], hz: f32) -> (f32, f32) {
        let n = y.len();
        let w = |i: usize| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
        let (mut c, mut s, mut p) = (0.0f64, 0.0f64, 0.0f64);
        for (i, v) in y.iter().enumerate() {
            let a = std::f64::consts::TAU * hz as f64 * i as f64 / RATE as f64;
            c += *v as f64 * w(i) * a.cos();
            s += *v as f64 * w(i) * a.sin();
            p += (*v as f64 * w(i)).powi(2);
        }
        let amp = 2.0 * (c * c + s * s).sqrt() / (n as f64 * 0.5);
        let own = amp * amp * 0.5 * n as f64 * 0.375;
        (db(amp as f32), 0.5 * db(((p - own).max(0.0) / own) as f32))
    }

    #[test]
    fn untouched_it_is_the_sample() {
        // two played samples for each recorded one, as at twice the rate
        let half = |d| Ask { step: 0.5, scan: 0.5, ..ask(d) };
        let [l, r] = sound(30000);
        let mut s = Spectral::new();
        s.start(5);
        let mut a = half([&l, &r]);
        let y = play(&mut s, &mut a, 56000);
        let far = (2..28000).map(|i| (y[2 * i][0] - l[i - 2]).abs().max((y[2 * i][1] - r[i - 2]).abs())).fold(0.0, f32::max);
        assert!(far < 2e-4, "{far}");
        // round a loop as well
        let mut a = half([&l, &r]);
        a.round = Some(Round { from: 5000, to: 9000, fade: 0.0, wrapped: false, bounce: [false; 2] });
        s.start(6);
        let mut y = Vec::new();
        for _ in 0..1600 {
            y.extend(play(&mut s, &mut a, 32));
            if a.at >= 9000.0 {
                a.at -= 4000.0;
                a.round.as_mut().unwrap().wrapped = true;
            }
        }
        let place = |i: usize| if i < 9000 { i } else { 5000 + (i - 5000) % 4000 };
        let far = (2..y.len() / 2).map(|i| (y[2 * i][0] - l[place(i - 2)]).abs()).fold(0.0, f32::max);
        assert!(far < 2e-4, "looped {far}");
        // and backwards
        let mut a = half([&l, &r]);
        (a.at, a.scan, a.back) = (29999.0, -0.5, true);
        s.start(7);
        let y = play(&mut s, &mut a, 56000);
        let far = (2..28000).map(|i| (y[2 * i][0] - l[29999 + 2 - i]).abs()).fold(0.0, f32::max);
        assert!(far < 2e-4, "backwards {far}");
    }

    #[test]
    fn pitch_and_time_are_free() {
        let hz = 523.7;
        let x: Vec<f32> = (0..88200).map(|i| (TAU * hz * i as f32 / RATE).sin() * 0.5).collect();
        for (step, scan) in [(1.0, 0.25), (1.0, 0.0), (0.5, 1.0), (1.4, 0.7), (1.0, 1.9)] {
            let mut s = Spectral::new();
            s.start(1);
            let mut a = ask([&x, &x]);
            (a.step, a.scan, a.at) = (step, scan as f64, 2000.0);
            let y: Vec<f32> = play(&mut s, &mut a, 40000)[8000..].iter().map(|y| y[0]).collect();
            let (level, rest) = purity(&y, hz * step);
            println!("pitch {step} time {scan}: {level:.2} dB, rest {rest:.1} dB");
            assert!((level + 6.02).abs() < 0.2 && rest < -40.0, "{step} {scan}: {level} {rest}");
        }
    }

    #[test]
    fn moved_partials_stay_pure() {
        let hz = 700.0;
        let x: Vec<f32> = (0..88200).map(|i| (TAU * hz * i as f32 / RATE).sin() * 0.5).collect();
        for (w, v, want) in [(Warp::SpecPitch, 0.41, hz * 4f32.powf(0.41)), (Warp::SpecShift, 0.3, hz + 270.0), (Warp::SpecShift, 0.317, hz + 0.317 * 0.317 * 3000.0), (Warp::SpecRobot, 1.0, 660.0), (Warp::SpecSpread, 0.5, hz + 240.0)] {
            let mut s = Spectral::new();
            s.start(1);
            let mut a = ask([&x, &x]);
            a.warps[1] = (w, v);
            let y: Vec<f32> = play(&mut s, &mut a, 60000)[8000..].iter().map(|y| y[0]).collect();
            let (level, rest) = purity(&y, want);
            println!("{} {v}: {level:.2} dB at {want:.1} Hz, rest {rest:.1} dB", w.show());
            assert!((level + 6.02).abs() < 0.4 && rest < -34.0, "{w:?} {v}: {level} {rest}");
        }
    }

    #[test]
    fn the_band_and_the_drawn_filter_cut() {
        let mask: Vec<f32> = (0..257).map(|i| if i < 128 { 1.0 } else { 0.5 }).collect();
        let x: Vec<f32> = (0..60000).map(|i| [400.0, 1600.0].iter().map(|hz| (TAU * hz * i as f32 / RATE).sin() * 0.25).sum()).collect();
        let levels = |half: bool, set: &dyn Fn(&mut Ask)| {
            let mut s = Spectral::new();
            s.start(1);
            let mut a = ask([&x, &x]);
            a.mask = if half { &mask } else { &[] };
            set(&mut a);
            let y: Vec<f32> = play(&mut s, &mut a, 50000)[8000..].iter().map(|y| y[0]).collect();
            [400.0, 800.0, 1600.0, 3200.0].map(|hz| purity(&y, hz).0 + 12.04)
        };
        let near = |a: f32, b: f32| (a - b).abs() < 1.0;
        let l = levels(false, &|a| a.band[1] = 800.0);
        assert!(near(l[0], 0.0) && l[2] < -80.0, "{l:?}");
        let l = levels(false, &|a| (a.band, a.soft) = ([800.0, 1e6], true));
        assert!(near(l[0], -24.1) && near(l[2], 0.0), "{l:?}");
        // an octave up, cut before or after
        let up = |late| levels(false, &move |a| (a.band[1], a.late, a.warps[0]) = (1000.0, late, (Warp::SpecPitch, 0.5)));
        assert!(near(up(false)[1], 0.0) && up(false)[3] < -80.0, "{:?}", up(false));
        let low = levels(false, &|a| (a.band[1], a.late, a.warps[0]) = (1000.0, true, (Warp::SpecPitch, 1.0)));
        assert!(low[2] < -40.0, "{low:?}");
        // half of everything above the middle, 632 Hz
        let l = levels(true, &|_| {});
        assert!(near(l[0], 0.0) && near(l[2], -6.0), "{l:?}");
        let l = levels(true, &|a| a.shift = 0.3);
        assert!(near(l[0], 0.0) && near(l[2], 0.0), "{l:?}");
    }

    #[test]
    fn every_spectral_warp_is_heard() {
        let [l, r] = sound(60000);
        let other: Vec<f32> = (0..60000).map(|i| (TAU * 440.0 * i as f32 / RATE).sin() * 0.2).collect();
        let run = |w: Warp, v: f32| {
            let mut s = Spectral::new();
            s.start(3);
            let mut a = ask([&l, &r]);
            a.warps[0] = (w, v);
            let mut y = Vec::new();
            for b in other.chunks(32).take(1500) {
                s.listen(0, b);
                y.extend(play(&mut s, &mut a, b.len()));
            }
            y
        };
        let plain = run(Warp::Off, 0.0);
        let power = |y: &[[f32; 2]]| y.iter().map(|y| y[0] * y[0] + y[1] * y[1]).sum::<f32>();
        let p = power(&plain);
        let mut silent = Vec::new();
        for w in Warp::ALL.iter().filter(|w| w.is_spectral() || **w == Warp::Mirror) {
            for v in [0.0, 0.5, 1.0] {
                let y = run(*w, v);
                assert!(y.iter().flatten().all(|y| y.is_finite()), "{w:?}");
                let d: Vec<[f32; 2]> = y.iter().zip(&plain).map(|(a, b)| [a[0] - b[0], a[1] - b[1]]).collect();
                let (loud, far) = (0.5 * db(power(&y) / p), 0.5 * db(power(&d) / p));
                println!("{} {v}: {loud:.1} dB, {far:.1} dB away", w.show());
                if (v == 0.0) != (far < -60.0) || loud > 8.0 || loud < -40.0 {
                    silent.push(format!("{} {v} {loud} {far}", w.show()));
                }
            }
        }
        assert!(silent.is_empty(), "{silent:#?}");
    }
}
