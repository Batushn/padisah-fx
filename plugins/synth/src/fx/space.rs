//! The reverb: Padisah Reverb's engine behind Serum's knobs.

use super::spec::reverb as k;
use super::{FxTick, Unit};
use crate::names::ReverbKind;
use padisah_reverb::dsp::{Era, Mode, Reverb, Settings};

pub struct Room {
    dsp: Reverb,
    set: Settings,
    gain: f32,
    feed: [f32; 2],
}

/// Straight lines through `(x, y)` points.
fn through(p: &[(f32, f32)], x: f32) -> f32 {
    let i = p.iter().rposition(|q| x >= q.0).unwrap_or(0).min(p.len() - 2);
    let (a, b) = (p[i], p[i + 1]);
    let t = ((x - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
    // decay times are heard as ratios
    (a.1.ln() + (b.1.ln() - a.1.ln()) * t).exp()
}

/// Seconds until the tail has fallen 60 dB.
pub fn rt60(kind: ReverbKind, size: f32, decay: f32) -> f32 {
    match kind {
        ReverbKind::Plate => through(&[(0.0, 0.2), (10.0, 0.4), (20.0, 0.94), (35.0, 3.05), (50.0, 7.9), (65.0, 11.9), (100.0, 11.9)], size),
        ReverbKind::Hall => through(&[(0.0, 3.0), (50.0, 3.2), (80.0, 5.5), (100.0, 7.0)], size).max(3.0 * ((decay - 30.0) / 35.0).exp()).min(60.0),
        ReverbKind::Vintage => through(&[(0.0, 0.5), (20.0, 0.9), (45.0, 1.8), (80.0, 6.3), (100.0, 9.0)], size),
        ReverbKind::Nitrous | ReverbKind::Basin => {
            let grid = [(0.0, [0.1, 1.2, 2.5]), (15.0, [0.23, 2.5, 5.1]), (34.0, [1.66, 5.7, 7.4]), (65.0, [5.0, 8.4, 12.1]), (100.0, [7.0, 11.0, 15.0])];
            let at = |c: usize| through(&grid.map(|g| (g.0, g.1[c])), size);
            through(&[(0.0, at(0)), (30.0, at(1)), (100.0, at(2))], decay)
        }
    }
}

impl Room {
    pub fn new(rate: f32) -> Self {
        Self { dsp: Reverb::new(rate), set: Settings::default(), gain: 1.0, feed: [0.0; 2] }
    }
}

impl Unit for Room {
    fn process(&mut self, t: &FxTick, l: &mut [f32], r: &mut [f32]) {
        let v = t.v;
        let kind = ReverbKind::at(v[k::KIND]);
        let size = v[k::SIZE] / 100.0;
        let (mode, era, early) = match kind {
            ReverbKind::Plate => (Mode::Plate, Era::Now, 0.0),
            ReverbKind::Hall => (Mode::Hall, Era::Now, 0.35),
            ReverbKind::Vintage => (Mode::Hall, Era::Nineties, 0.25),
            ReverbKind::Nitrous => (Mode::Cloud, Era::Now, 0.0),
            ReverbKind::Basin => (Mode::Room, Era::Now, 0.5),
        };
        let set = Settings {
            mode,
            size: 0.25 + 0.75 * size,
            decay_s: rt60(kind, v[k::SIZE], v[k::DECAY]),
            predelay_ms: v[k::PRE] * 1000.0,
            damping: 0.1 + 0.8 * v[k::DAMP] / 100.0,
            modulation: if kind == ReverbKind::Nitrous { 0.7 } else { 0.35 },
            early,
            low_cut_hz: 20.0 * 50f32.powf(v[k::LO_CUT] / 100.0),
            high_cut_hz: 20000.0 * 0.06f32.powf(v[k::HI_CUT] / 100.0),
            width: v[k::WIDTH] / 100.0,
            mix: 1.0,
            freeze: false,
            era,
            shimmer: 0.0,
            ducking: 0.0,
        };
        if set != self.set {
            self.set = set;
            self.dsp.set(&set);
        }
        self.gain = if kind == ReverbKind::Plate { 1.6 } else { 0.8 };
        let feed = v[k::FEED] / 100.0 * 0.6;
        for (l, r) in l.iter_mut().zip(r) {
            let y = self.dsp.process([*l + self.feed[0] * feed, *r + self.feed[1] * feed]);
            self.feed = y.map(|v| v.clamp(-1.5, 1.5));
            *l = y[0] * self.gain;
            *r = y[1] * self.gain;
        }
    }

    fn reset(&mut self) {
        self.dsp.reset();
        self.feed = [0.0; 2];
    }
}
