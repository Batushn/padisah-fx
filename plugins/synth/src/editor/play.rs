//! The play page: voices, glide, the arpeggiator, where the sound goes and
//! how it answers the hands.

use super::kit::{at, fit, Kit};
use super::Drawn;
use crate::engine::arp::{Arp, ArpEvent, Clock};
use crate::names::ArpShape;
use crate::patch::{ArpNote, Dest};
use crate::spec::{self, a, g, r, z, ARP};
use padisah_fx_ui::egui::{Align2, CursorIcon, Pos2, Rect, Sense, Vec2};
use padisah_fx_ui::{mix, sans, stroke};

const P: fn(usize) -> Dest = Dest::Param;

/// Rows of the pattern grid: steps of the chord, two octaves of a triad down
/// to one below.
const TOP: i32 = 10;
const ROWS: i32 = 14;

impl Kit<'_> {
    pub fn play(&mut self) {
        self.voices(at(20.0, 56.0, 372.0, 236.0));
        self.arp(at(404.0, 56.0, 776.0, 236.0));
        self.routing(at(20.0, 304.0, 474.0, 300.0));
        self.feel(at(506.0, 304.0, 296.0, 300.0));
        self.answers(at(814.0, 304.0, 366.0, 300.0));
    }

    fn voices(&mut self, b: Rect) {
        self.panel(b);
        let (x, y) = (b.min.x, b.min.y);
        self.title(Pos2::new(x + 14.0, y + 22.0), "Voices");
        let mut sx = x + 84.0;
        for (i, t) in [(g::MONO, "Mono"), (g::LEGATO, "Legato"), (g::ONE_PER_NOTE, "One per note")] {
            sx = self.switch(P(i), t, Pos2::new(sx, y + 22.0)).rect.max.x + 8.0;
        }
        for (k, (i, t)) in [(g::POLY, "Voices"), (g::TRANSPOSE, "Transpose"), (g::TUNING, "A is at"), (g::BEND_UP, "Bend up"), (g::BEND_DOWN, "Bend down")].into_iter().enumerate() {
            self.num(P(i), t, at(x + 14.0 + 69.6 * k as f32, y + 48.0, 65.6, 40.0));
        }
        self.title(Pos2::new(x + 14.0, y + 116.0), "Glide");
        self.knob(P(g::GLIDE), "Time", Pos2::new(x + 44.0, y + 164.0), 50.0);
        self.knob(P(g::GLIDE_CURVE), "Curve", Pos2::new(x + 114.0, y + 164.0), 50.0);
        self.switch(P(g::GLIDE_ALWAYS), "Between all notes", Pos2::new(x + 160.0, y + 150.0));
        self.switch(P(g::GLIDE_SCALED), "Longer for wider steps", Pos2::new(x + 160.0, y + 176.0));
        self.knob(P(g::AMP), "Voice amp", Pos2::new(x + 340.0, y + 164.0), 40.0);
    }

    fn arp(&mut self, b: Rect) {
        self.panel(b);
        let (x, y) = (b.min.x, b.min.y);
        let d = |k: usize| P(ARP + k);
        self.heading(d(a::ON), "Arpeggiator", Pos2::new(x + 14.0, y + 22.0), false);
        self.pick(d(a::SHAPE), at(x + 146.0, y + 10.0, 140.0, 24.0));
        let mut sx = x + 300.0;
        for (i, t) in [(a::DOTTED, "Dotted"), (a::TRIPLET, "Triplet"), (a::RETRIG, "Retrigger"), (a::LATCH, "Latch")] {
            sx = self.switch(d(i), t, Pos2::new(sx, y + 22.0)).rect.max.x + 8.0;
        }
        self.small(Pos2::new(x + 622.0, y + 22.0), "Keys");
        for (k, i) in [a::KEY_LO, a::KEY_HI].into_iter().enumerate() {
            self.num(d(i), "", at(x + 654.0 + 56.0 * k as f32, y + 10.5, 52.0, 23.0));
        }
        let knobs = [(a::RATE, "Rate"), (a::GATE, "Gate"), (a::RANGE, "Range"), (a::SHIFT, "Shift"), (a::CHANCE, "Chance"), (a::OFFSET, "Offset"), (a::REPEATS, "Repeats"), (a::VELO, "Velocity fade"), (a::VELO_TO, "Fades to")];
        for (k, (i, t)) in knobs.into_iter().enumerate() {
            self.knob(d(i), t, Pos2::new(x + 44.0 + 66.0 * (k % 5) as f32, y + 80.0 + 86.0 * (k / 5) as f32), 44.0);
        }
        self.knob(P(g::SWING), "Swing", Pos2::new(x + 44.0 + 66.0 * 4.0, y + 166.0), 44.0);

        let roll = at(x + 352.0, y + 46.0, 410.0, 178.0);
        if ArpShape::at(self.val(ARP + a::SHAPE)) == ArpShape::Pattern {
            self.pattern(roll);
        } else {
            self.run(roll);
        }
    }

    /// What the arpeggiator makes of a held chord, over two bars.
    fn run(&mut self, b: Rect) {
        let p = self.plate(b);
        let pal = self.pal;
        let v: Vec<f32> = (0..a::LEN).map(|k| self.val(ARP + k)).collect();
        let mut arp = Arp::default();
        for n in [60, 63, 67, 72] {
            arp.note_on(n, 0.8, &v);
        }
        let (beats, step) = (8.0f64, 1.0 / 48.0);
        let mut notes: Vec<(f32, f32, u8)> = Vec::new();
        let mut t = 0.0;
        while t < beats {
            arp.tick(&v, self.val(g::SWING), &[], 4.0, &Clock { beat: t, playing: true, step }, &mut |e| match e {
                ArpEvent::On(n, _) => notes.push((t as f32, beats as f32, n)),
                ArpEvent::Off(n) => {
                    if let Some(x) = notes.iter_mut().rev().find(|x| x.2 == n && x.1 == beats as f32) {
                        x.1 = t as f32;
                    }
                }
            });
            t += step;
        }
        let (lo, hi) = notes.iter().fold((72u8, 60u8), |m, n| (m.0.min(n.2), m.1.max(n.2)));
        let (lo, hi) = (lo as f32 - 1.0, hi as f32 + 2.0);
        let faint = mix(pal.type_, pal.paper, 0.17);
        for i in 1..8 {
            let x = b.min.x + b.width() * i as f32 / 8.0;
            p.line_segment([Pos2::new(x, b.min.y), Pos2::new(x, b.max.y)], stroke(if i == 4 { 1.8 } else { 1.0 }, faint));
        }
        let h = (b.height() / (hi - lo)).min(12.0);
        for (from, to, n) in notes {
            let x = |t: f32| b.min.x + b.width() * t / beats as f32;
            let y = b.max.y - b.height() * (n as f32 - lo + 0.5) / (hi - lo);
            let r = Rect::from_min_max(Pos2::new(x(from) + 0.5, y - h * 0.4), Pos2::new((x(to) - 1.0).max(x(from) + 2.5), y + h * 0.4));
            p.rect_filled(r, 2.0, pal.paper);
        }
    }

    /// The pattern: a click adds a step or takes it away.
    fn pattern(&mut self, b: Rect) {
        let p = self.plate(b);
        let pal = self.pal;
        let beats = self.patch.arp_beats.max(0.25);
        let cols = (beats * 4.0).round().max(1.0) as usize;
        let row = b.height() / ROWS as f32;
        let faint = mix(pal.type_, pal.paper, 0.14);
        for i in 1..cols {
            if cols <= 32 || i % 4 == 0 {
                let x = b.min.x + b.width() * i as f32 / cols as f32;
                p.line_segment([Pos2::new(x, b.min.y), Pos2::new(x, b.max.y)], stroke(if i % 4 == 0 { 1.8 } else { 0.8 }, faint));
            }
        }
        // the lowest held note, and its octaves
        let y = |n: i32| b.min.y + (TOP - n) as f32 * row;
        p.rect_filled(Rect::from_min_size(Pos2::new(b.min.x, y(0)), Vec2::new(b.width(), row)), 0.0, faint);
        let cell = |q: &ArpNote| Rect::from_min_size(Pos2::new(b.min.x + b.width() * q.start / beats, y(q.note)), Vec2::new((b.width() * q.length / beats - 1.0).max(3.0), row - 1.0));
        for q in &self.patch.arp_notes {
            p.rect_filled(cell(q), 2.5, mix(pal.type_, pal.paper, 0.45 + 0.55 * q.velocity));
        }
        let resp = self.ui.interact(b, self.ui.id().with("pattern"), Sense::click());
        if resp.hovered() {
            self.ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            self.s.hint = "Click to place notes. The marked row is the lowest key held, the ones above it the next keys.";
        }
        if resp.clicked() {
            if let Some(q) = resp.interact_pointer_pos() {
                let hit = self.patch.arp_notes.iter().position(|n| cell(n).contains(q));
                let start = ((q.x - b.min.x) / b.width() * cols as f32).floor().clamp(0.0, cols as f32 - 1.0) * 0.25;
                let note = TOP - ((q.y - b.min.y) / row).floor() as i32;
                self.edit(|p| match hit {
                    Some(i) => {
                        p.arp_notes.remove(i);
                    }
                    None => p.arp_notes.push(ArpNote { start, length: 0.1875, note, velocity: 0.8 }),
                });
            }
        }
        for (i, n) in [1.0f32, 2.0, 4.0, 8.0].into_iter().enumerate() {
            let label = ["1 beat", "2", "4", "8"][i];
            let w = if i == 0 { 50.0 } else { 26.0 };
            let x = b.max.x - 142.0 + if i == 0 { 0.0 } else { 26.0 + 28.0 * i as f32 };
            if self.button(("beats", i), at(x, b.min.y - 30.0, w, 22.0), label, (beats - n).abs() < 0.01) {
                self.edit(|p| p.arp_beats = n);
            }
        }
    }

    fn routing(&mut self, b: Rect) {
        self.panel(b);
        let (x, y) = (b.min.x, b.min.y);
        self.title(Pos2::new(x + 14.0, y + 20.0), if self.s.keys { "Who plays" } else { "Where it goes" });
        if self.button("keys", at(x + 118.0, y + 8.0, 76.0, 23.0), if self.s.keys { "Outputs" } else { "Key ranges" }, false) {
            self.s.keys = !self.s.keys;
        }
        let heads: &[(f32, &str)] = if self.s.keys { &[(212.0, "Lowest"), (279.0, "Highest"), (346.0, "Softest"), (413.0, "Hardest")] } else { &[(212.0, "Filter 1 to 2"), (300.0, "To bus 1"), (388.0, "To bus 2")] };
        for (cx, t) in heads {
            self.small(Pos2::new(x + cx, y + 21.0), t);
        }
        for (i, name) in ["Oscillator A", "Oscillator B", "Oscillator C", "Noise", "Sub", "Filter 1", "Filter 2"].into_iter().enumerate() {
            let yy = y + 36.0 + 26.0 * i as f32;
            self.paint().text(Pos2::new(x + 14.0, yy + 11.5), Align2::LEFT_CENTER, name, sans(14.0), self.pal.type_);
            if self.s.keys {
                self.switch(P(spec::route(i, r::ENV)), "By Env 1", Pos2::new(x + 108.0, yy + 11.5));
                for k in 0..if i < spec::ZONES { z::LEN } else { 0 } {
                    self.num(P(spec::zone(i, k)), "", at(x + 210.0 + 65.0 * k as f32, yy, 60.0, 23.0));
                }
                continue;
            }
            self.pick(P(spec::route(i, r::TO)), at(x + 108.0, yy, 94.0, 23.0));
            for (k, f) in [r::BALANCE, r::BUS1, r::BUS2].into_iter().enumerate() {
                // filters have nothing to balance
                if k > 0 || i < 5 {
                    self.num(P(spec::route(i, f)), "", at(x + 210.0 + 88.0 * k as f32, yy, 82.0, 23.0));
                }
            }
        }
        for (k, (i, t)) in [(g::DIRECT, "Direct"), (g::BUS1, "Bus 1"), (g::BUS2, "Bus 2")].into_iter().enumerate() {
            self.knob(P(i), t, Pos2::new(x + 38.0 + 62.0 * k as f32, y + 250.0), 38.0);
        }
        for (k, (i, t)) in [(g::BUS1_TO, "Bus 1 goes to"), (g::BUS2_TO, "Bus 2 goes to")].into_iter().enumerate() {
            let bx = x + 206.0 + 130.0 * k as f32;
            self.small(Pos2::new(bx + 8.0, y + 236.0), t);
            self.pick(P(i), at(bx, y + 247.0, 120.0, 24.0));
        }
    }

    fn feel(&mut self, b: Rect) {
        self.panel(b);
        let (x, y) = (b.min.x, b.min.y);
        self.title(Pos2::new(x + 14.0, y + 20.0), "A little loose");
        for (k, (i, t)) in [(g::R_PAN, "Pan"), (g::R_DETUNE, "Tuning"), (g::R_ENV, "Envelopes"), (g::R_CUTOFF, "Cutoff")].into_iter().enumerate() {
            self.knob(P(i), t, Pos2::new(x + 42.0 + 70.0 * k as f32, y + 72.0), 48.0);
        }
        self.small(Pos2::new(x + 14.0, y + 128.0), "Every note lands a little differently.");
        self.title(Pos2::new(x + 14.0, y + 172.0), "Speed of everything");
        self.knob(P(g::ENV_TIME), "Envelopes", Pos2::new(x + 50.0, y + 224.0), 50.0);
        self.knob(P(g::LFO_TIME), "LFOs", Pos2::new(x + 134.0, y + 224.0), 50.0);
    }

    fn answers(&mut self, b: Rect) {
        self.panel(b);
        let (x, y) = (b.min.x, b.min.y);
        self.title(Pos2::new(x + 14.0, y + 20.0), "How keys answer");
        for (i, (which, t)) in [(Drawn::Velocity, "Velocity, soft to hard"), (Drawn::Keys, "Note, low to high")].into_iter().enumerate() {
            let bx = x + 14.0 + 172.0 * i as f32;
            self.draw(which, at(bx, y + 40.0, 164.0, 164.0), (4, 4));
            fit(&self.paint(), Pos2::new(bx + 82.0, y + 218.0), t, 13.0, self.pal.soft(), 160.0, false);
        }
        self.small(Pos2::new(x + 14.0, y + 250.0), "They shape the Velocity and Note sources. Drag Velocity");
        self.small(Pos2::new(x + 14.0, y + 268.0), "onto a level to make soft notes quiet.");
    }
}
