//! The morph page: a pad with a sound in every corner, dice that fill them,
//! and three things that make any sound better.

use super::kit::{at, fit, line, Kit};
use super::menu::Item;
use crate::names::{LfoKind, LfoMode};
use crate::patch::{Corner, Dest, Patch, Src};
use crate::spec::{self, l, lfo, x, EXTRA};
use crate::vary::{self, Dice, LEANS, PARTS};
use padisah_fx_ui::egui::{Align2, CursorIcon, Pos2, Rect, Sense, Vec2};
use padisah_fx_ui::{bold, mix, sans, stroke};

const X: Dest = Dest::Param(EXTRA + x::MORPH_X);
const Y: Dest = Dest::Param(EXTRA + x::MORPH_Y);
const PAD: f32 = 386.0;

/// What the page remembers.
pub struct Morph {
    far: f32,
    parts: [bool; 6],
    seed: u32,
    /// The dice are rolling: for which sound, and what comes of it.
    rolling: Option<(String, Vec<std::thread::JoinHandle<(usize, Option<Corner>)>>)>,
    /// The next drag is recorded, and what there is of it.
    armed: bool,
    path: Vec<(f64, [f32; 2])>,
}

impl Default for Morph {
    fn default() -> Self {
        Self { far: 0.5, parts: [true; 6], seed: 0, rolling: None, armed: false, path: Vec::new() }
    }
}

impl Kit<'_> {
    pub fn morph(&mut self) {
        self.dice_done();
        self.pad(at(20.0, 56.0, 548.0, 548.0));
        self.dice(at(580.0, 56.0, 600.0, 196.0));
        self.pure(at(580.0, 264.0, 192.0, 340.0));
        self.alive(at(784.0, 264.0, 192.0, 340.0));
        self.polish(at(988.0, 264.0, 192.0, 340.0));
    }

    /// The LFO that draws a path on the pad, with its two matrix lines.
    fn tracer(&self) -> Option<(usize, usize, usize)> {
        let find = |d: Dest, first: u8| self.patch.slots.iter().position(|s| s.used() && s.dest == d && (first..first + 9).contains(&s.src.0));
        let (a, b) = (find(X, 6)?, find(Y, 40)?);
        let i = self.patch.slots[a].src.0 as usize - 6;
        (self.patch.slots[b].src.0 as usize == 40 + i).then_some((i, a, b))
    }

    /// Where the pad stands: by its knobs, and with everything that moves it.
    fn place(&self) -> ([f32; 2], [f32; 2]) {
        let (x, y) = (self.norm(X), self.norm(Y));
        ([x, y], [self.moved(X).unwrap_or(x), self.moved(Y).unwrap_or(y)])
    }

    fn pad(&mut self, b: Rect) {
        self.panel(b);
        let pal = self.pal;
        self.title(b.min + Vec2::new(14.0, 20.0), "Morph");
        self.small(b.min + Vec2::new(78.0, 21.0), "The knobs are in the middle, another sound waits in every corner.");
        let pad = at(b.center().x - PAD * 0.5, b.min.y + 76.0, PAD, PAD);
        for i in 0..4 {
            let (right, down) = (i % 2 == 1, i >= 2);
            let w = 188.0;
            let r = at(if right { pad.max.x - w } else { pad.min.x }, if down { pad.max.y + 8.0 } else { pad.min.y - 32.0 }, w, 24.0);
            self.corner(i, r);
        }

        let p = self.plate(pad);
        let to = |v: [f32; 2]| Pos2::new(pad.min.x + 14.0 + v[0] * (PAD - 28.0), pad.max.y - 14.0 - v[1] * (PAD - 28.0));
        let from = |q: Pos2| [((q.x - pad.min.x - 14.0) / (PAD - 28.0)).clamp(0.0, 1.0), ((pad.max.y - 14.0 - q.y) / (PAD - 28.0)).clamp(0.0, 1.0)];
        let there: [bool; 4] = std::array::from_fn(|i| self.patch.corners[i].is_some());
        let (set, real) = self.place();
        // dots that grow the further a place is from the knobs
        const N: usize = 19;
        for i in 0..N * N {
            let v = [(i % N) as f32 / (N - 1) as f32, (i / N) as f32 / (N - 1) as f32];
            let away = 1.0 - crate::patch::morph_weights(v[0], v[1], there)[4];
            let near = (1.0 - (Vec2::new(v[0] - real[0], v[1] - real[1]).length() * 4.0)).max(0.0);
            p.circle_filled(to(v), 1.1 + 3.4 * away + 2.2 * near, mix(pal.type_, pal.paper, 0.26 + 0.34 * away + 0.4 * near));
        }
        if let Some((i, ..)) = self.tracer() {
            // the way it goes round
            let shape = crate::patch::LfoShape { curve: Default::default(), path: self.patch.lfos[i].path.clone() };
            let way = crate::engine::lfo::LfoTable::new(&shape);
            let pts = (0..=96).map(|k| way.on_path(k as f32 / 96.0)).map(|q| to([(q[0] - 0.5 + set[0]).clamp(0.0, 1.0), (q[1] - 0.5 + set[1]).clamp(0.0, 1.0)]));
            line(&p, pts.collect(), 2.0, pal.ink);
        }
        if self.s.morph.path.len() > 1 {
            line(&p, self.s.morph.path.iter().map(|q| to(q.1)).collect(), 3.0, pal.ink);
        }
        let (a, c) = (to(set), to(real));
        if a.distance(c) > 2.0 {
            p.circle_stroke(a, 9.0, stroke(2.0, mix(pal.type_, pal.paper, 0.6)));
            p.line_segment([a, c], stroke(1.5, mix(pal.type_, pal.paper, 0.5)));
        }
        p.circle_filled(c, 13.0, pal.type_);
        p.circle_filled(c, 11.0, pal.paper);
        p.circle_filled(c, 5.0, pal.ink);

        let resp = self.ui.interact(pad, self.ui.id().with("morph-pad"), Sense::click_and_drag());
        let armed = self.s.morph.armed;
        if resp.hovered() {
            self.ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            self.s.hint = if armed { "Draw with the button held. The pad will go that way again and again, in time with the song." } else { "Drag towards a corner to mix it in. Double click for the middle." };
        }
        if resp.drag_started() {
            self.begin(X);
            self.begin(Y);
            self.s.morph.path.clear();
        }
        if resp.is_pointer_button_down_on() || resp.clicked() {
            if let Some(v) = resp.interact_pointer_pos().map(from) {
                if resp.dragged() {
                    self.turn(X, v[0]);
                    self.turn(Y, v[1]);
                    if armed {
                        let now = self.now;
                        self.s.morph.path.push((now, v));
                    }
                } else if resp.clicked() && !armed {
                    let s = |d| self.spec(d).unwrap().max;
                    self.put(X, v[0] * s(X));
                    self.put(Y, v[1] * s(Y));
                }
            }
        }
        if resp.drag_stopped() {
            self.end(X);
            self.end(Y);
            if armed {
                self.record();
            }
        }
        if resp.double_clicked() {
            self.put(X, 50.0);
            self.put(Y, 50.0);
        }

        let y = b.max.y - 42.0;
        self.num(X, "Across", at(b.min.x + 14.0, y, 62.0, 32.0));
        self.num(Y, "Up", at(b.min.x + 80.0, y, 62.0, 32.0));
        let y = y + 4.0;
        if self.button("morph-keep", at(b.max.x - 136.0, y, 122.0, 25.0), "Keep this sound", true) {
            let new = self.p.patch().morphed(real[0], real[1]);
            self.settle(&new);
            self.say("The knobs are where the pad was, and the pad is back in the middle.");
        }
        let traced = self.tracer();
        let label = if armed { "Draw it now" } else if traced.is_some() { "Stop the path" } else { "Record a path" };
        if self.button("morph-path", at(b.max.x - 268.0, y, 124.0, 25.0), label, armed) {
            match traced {
                Some((_, a, b)) if !armed => {
                    self.unmodulate(a);
                    self.unmodulate(b);
                }
                _ => self.s.morph.armed = !armed,
            }
        }
    }

    /// One corner: what is in it, and what can be done with it.
    fn corner(&mut self, i: usize, r: Rect) {
        let name = self.patch.corners[i].as_ref().map(|c| if c.name.is_empty() { format!("Sound {}", i + 1) } else { c.name.clone() });
        let busy = self.s.morph.rolling.is_some();
        let resp = self.ui.interact(r, self.ui.id().with(("corner", i)), Sense::click());
        let text = match &name {
            _ if busy => "Rolling",
            Some(n) => n,
            None => "Empty",
        };
        self.pick_face(&resp, r, text, name.is_some());
        if resp.hovered() {
            self.s.hint = "Click to put a sound here, or to take this one.";
        }
        if !resp.clicked() || busy {
            return;
        }
        let mut items = vec![Item::new("Put the sound you hear here", move |k| {
            let (_, v) = k.place();
            let c = Corner::of(&k.p.patch().morphed(v[0], v[1]), format!("Sound {}", i + 1));
            k.edit(|p| p.corners[i] = Some(c));
        })];
        items.push(Item::new(format!("Roll a new one: {}", LEANS[i].to_lowercase()), move |k| k.roll(&[i])));
        if name.is_some() {
            items.push(Item::new("Go there", move |k| {
                k.put(X, if i % 2 == 1 { 100.0 } else { 0.0 });
                k.put(Y, if i < 2 { 100.0 } else { 0.0 });
            }));
            items.push(Item::new("Take it to the knobs", move |k| {
                let new = k.p.patch().morphed((i % 2) as f32, 1.0 - (i / 2) as f32);
                k.settle(&new);
            }));
            items.push(Item::new("Empty this corner", move |k| k.edit(|p| p.corners[i] = None)));
        }
        self.open_menu(r, items);
    }

    /// Turns the knobs until they are those of another patch that has the
    /// same parts. What sounds goes on.
    fn settle(&mut self, new: &Patch) {
        let now = self.p.patch();
        for (i, (a, b)) in now.values.iter().zip(&new.values).enumerate() {
            if a != b {
                self.put_param(i, *b);
            }
        }
        for m in new.racks.iter().flatten() {
            let Some(old) = now.module(m.uid) else { continue };
            for (param, (a, b)) in old.values.iter().zip(&m.values).enumerate() {
                if a != b {
                    self.put(Dest::Fx { uid: m.uid, param }, *b);
                }
            }
        }
    }

    /// Makes what was just drawn an LFO on the pad.
    fn record(&mut self) {
        let path = std::mem::take(&mut self.s.morph.path);
        self.s.morph.armed = false;
        let (Some(first), Some(last)) = (path.first(), path.last()) else { return };
        let secs = last.0 - first.0;
        if secs < 0.15 || path.len() < 4 {
            self.say("That was too short to go round.");
            return;
        }
        // its own LFO if it has one, or the last nobody uses
        let used = |i: usize| self.s.used.contains(&Src::lfo(i)) || self.s.used.contains(&Src(40 + i as u8));
        let Some(i) = self.tracer().map(|t| t.0).or_else(|| (0..9).rev().find(|i| !used(*i))) else {
            self.say("All LFOs that can draw a path are in use.");
            return;
        };
        let points = round_trip(&path, 96);
        // the length that fits the song best, from a beat up
        let beats = secs as f32 * self.s.glimpse.tempo.max(20.0) / 60.0;
        let k = (7.0 - beats.log2().round()).clamp(0.0, 7.0);
        for (f, v) in [(l::KIND, LfoKind::Path.index() as f32), (l::MODE, LfoMode::Free.index() as f32), (l::SYNC, 1.0), (l::DOTTED, 0.0), (l::TRIPLET, 0.0), (l::PHASE, 0.0), (l::DELAY, 0.0), (l::RISE, 0.0), (l::SMOOTH, 12.0), (l::MONO, 1.0)] {
            self.put_param(lfo(i, f), v);
            self.edit(|p| p.corners_put(lfo(i, f), v));
        }
        let rate = lfo(i, l::RATE);
        let v = spec::specs()[rate].value(k / 14.0);
        self.put_param(rate, v);
        self.edit(|p| {
            p.corners_put(rate, v);
            p.lfos[i].path = points;
        });
        if self.tracer().is_none() {
            for (src, d) in [(Src::lfo(i), X), (Src(40 + i as u8), Y)] {
                if let Some(s) = self.modulate(src, d, 100.0) {
                    self.edit(|p| p.slots[s].bipolar = true);
                }
            }
        }
        self.put(X, 50.0);
        self.put(Y, 50.0);
        let name = crate::engine::lfo::synced_name(k / 14.0);
        self.say(format!("LFO {} goes that way, once every {}.", i + 1, name.strip_prefix("1 ").unwrap_or(name)));
    }

    // -------------------------------------------------------------- dice

    fn dice(&mut self, b: Rect) {
        self.panel(b);
        let (x, y) = (b.min.x, b.min.y);
        self.title(Pos2::new(x + 14.0, y + 20.0), "Four new sounds");
        self.small(Pos2::new(x + 154.0, y + 21.0), "Made from this one, each leaning its own way.");
        // how far they go
        let pal = self.pal;
        let r = at(x + 16.0, y + 50.0, 210.0, 24.0);
        let resp = self.ui.interact(r.expand2(Vec2::new(0.0, 6.0)), self.ui.id().with("dice-far"), Sense::click_and_drag());
        if let Some(q) = resp.interact_pointer_pos().filter(|_| resp.is_pointer_button_down_on()) {
            self.s.morph.far = ((q.x - r.min.x - 8.0) / (r.width() - 16.0)).clamp(0.05, 1.0);
        }
        let far = self.s.morph.far;
        let p = self.paint();
        let bar = Rect::from_center_size(r.center(), Vec2::new(r.width(), 8.0));
        p.rect_filled(bar, 4.0, mix(pal.paper, pal.type_, 0.18));
        p.rect_filled(Rect::from_min_size(bar.min, Vec2::new(8.0 + (r.width() - 16.0) * far, 8.0)), 4.0, pal.type_);
        p.circle_filled(Pos2::new(r.min.x + 8.0 + (r.width() - 16.0) * far, r.center().y), 8.5, pal.type_);
        self.small(Pos2::new(r.min.x, r.max.y + 12.0), "Close");
        p.text(Pos2::new(r.max.x, r.max.y + 12.0), Align2::RIGHT_CENTER, "Far off", sans(12.5), pal.soft());
        if resp.hovered() {
            self.ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        let busy = self.s.morph.rolling.is_some();
        if self.button("dice", at(x + 16.0, y + 118.0, 210.0, 40.0), if busy { "Rolling" } else { "Roll the dice" }, true) && !busy {
            self.roll(&[0, 1, 2, 3]);
        }
        self.small(Pos2::new(x + 262.0, y + 58.0), "May change");
        for (i, name) in PARTS.iter().enumerate() {
            let on = self.s.morph.parts[i];
            let left = Pos2::new(x + 262.0 + 118.0 * (i % 3) as f32, y + 84.0 + 28.0 * (i / 3) as f32);
            if self.dot(self.ui.id().with(("dice-part", i)), on, name, left).clicked() {
                self.s.morph.parts[i] = !on;
            }
        }
        self.small(Pos2::new(x + 262.0, y + 142.0), "Pitch, routing and macros stay, and every new sound is");
        self.small(Pos2::new(x + 262.0, y + 159.0), "played once to make it as loud as this one.");
    }

    fn roll(&mut self, which: &[usize]) {
        let home = Patch { corners: Default::default(), ..self.p.patch() };
        // a different throw every time, also in a new window
        self.s.morph.seed = self.s.morph.seed.wrapping_mul(0x0019_660d).wrapping_add(0x3c6e_f35f) ^ (self.now * 1000.0) as u32;
        let dice = Dice { seed: self.s.morph.seed, far: self.s.morph.far, parts: self.s.morph.parts };
        let work = which
            .iter()
            .map(|i| {
                let (i, home) = (*i, home.clone());
                std::thread::spawn(move || (i, vary::corner(&home, i, &dice)))
            })
            .collect();
        self.s.morph.rolling = Some((self.patch.name.clone(), work));
    }

    fn dice_done(&mut self) {
        if !self.s.morph.rolling.as_ref().is_some_and(|r| r.1.iter().all(|h| h.is_finished())) {
            return;
        }
        let (name, work) = self.s.morph.rolling.take().unwrap();
        let new: Vec<(usize, Option<Corner>)> = work.into_iter().filter_map(|h| h.join().ok()).collect();
        // another preset may have been opened meanwhile
        if name != self.patch.name {
            return;
        }
        let found = new.iter().filter(|c| c.1.is_some()).count();
        self.edit(|p| {
            for (i, c) in new {
                if c.is_some() {
                    p.corners[i] = c;
                }
            }
        });
        self.say(match found {
            0 => "The dice found only silence. Try again, or not so far off.",
            1 => "A new sound. Drag the pad to its corner.",
            _ => "New sounds in the corners. Play, and drag the pad towards them.",
        });
    }

    // ------------------------------------------------------- finer things

    fn extra(&mut self, b: Rect, field: usize, title: &str, about: [&str; 3]) -> Rect {
        self.panel(b);
        let (x, y) = (b.min.x, b.min.y);
        self.title(Pos2::new(x + 14.0, y + 20.0), title);
        self.knob(Dest::Param(EXTRA + field), "Amount", Pos2::new(b.center().x, y + 78.0), 70.0);
        for (i, t) in about.into_iter().enumerate() {
            fit(&self.paint(), Pos2::new(b.center().x, b.max.y - 50.0 + 16.0 * i as f32), t, 12.5, self.pal.soft(), b.width() - 14.0, false);
        }
        at(x + 14.0, y + 150.0, b.width() - 28.0, 116.0)
    }

    /// Each note of the octave, and how far it is moved.
    fn pure(&mut self, b: Rect) {
        let r = self.extra(b, x::PURE, "Pure chords", ["Tunes every chord to itself:", "thirds and fifths stop beating,", "like singers do it."]);
        let p = self.plate(r);
        let pal = self.pal;
        let mid = r.center().y - 6.0;
        p.line_segment([Pos2::new(r.min.x + 6.0, mid), Pos2::new(r.max.x - 6.0, mid)], stroke(1.2, mix(pal.type_, pal.paper, 0.35)));
        let w = (r.width() - 12.0) / 12.0;
        for (i, name) in ["C", "", "D", "", "E", "F", "", "G", "", "A", "", "B"].into_iter().enumerate() {
            let x = r.min.x + 6.0 + w * (i as f32 + 0.5);
            let v = self.s.glimpse.pure[i];
            let on = v.is_some();
            p.text(Pos2::new(x, r.max.y - 9.0), Align2::CENTER_CENTER, name, if on { bold(11.0) } else { sans(11.0) }, mix(pal.type_, pal.paper, if on { 1.0 } else { 0.45 }));
            if let Some(v) = v {
                // 30 cents fill it
                let h = (v / 0.3 * 44.0).clamp(-44.0, 44.0);
                p.line_segment([Pos2::new(x, mid), Pos2::new(x, mid - h)], stroke(4.0, pal.paper));
                p.circle_filled(Pos2::new(x, mid - h), 4.0, pal.ink);
            }
        }
    }

    /// Where the voices have wandered.
    fn alive(&mut self, b: Rect) {
        let r = self.extra(b, x::ALIVE, "Alive", ["No two voices are built alike,", "and none holds still: pitch, filter", "and envelopes wander a little."]);
        let p = self.plate(r);
        let pal = self.pal;
        p.line_segment([Pos2::new(r.min.x + 6.0, r.center().y), Pos2::new(r.max.x - 6.0, r.center().y)], stroke(1.2, mix(pal.type_, pal.paper, 0.35)));
        let w = r.width() / 8.0;
        for (i, v) in self.s.glimpse.drift.into_iter().enumerate() {
            let c = Pos2::new(r.min.x + w * (i as f32 + 0.5), r.center().y - v / 8.0 * 46.0);
            p.circle_filled(c, if v == 0.0 { 2.5 } else { 5.5 }, mix(pal.type_, pal.paper, if v == 0.0 { 0.45 } else { 1.0 }));
        }
    }

    /// What is being held back.
    fn polish(&mut self, b: Rect) {
        let r = self.extra(b, x::POLISH, "Polish", ["Lows to the middle, sharp spots", "held back while they stick out,", "and a ceiling at -1 dB."]);
        let p = self.plate(r);
        let pal = self.pal;
        for (i, (v, name)) in self.s.glimpse.polish.into_iter().zip(["3 kHz", "7 kHz", "Peaks"]).enumerate() {
            let x = r.min.x + r.width() * (i as f32 + 0.5) / 3.0;
            let id = self.ui.id().with(("polish", i));
            let was: f32 = self.ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
            let v = if v > was { v } else { was + (v - was) * (self.dt * 8.0).min(1.0) };
            self.ui.data_mut(|d| d.insert_temp(id, v));
            let h = 74.0;
            let top = r.min.y + 12.0;
            p.rect_filled(at(x - 11.0, top, 22.0, h), 4.0, mix(pal.type_, pal.paper, 0.16));
            p.rect_filled(at(x - 11.0, top, 22.0, h * (v / 6.0).min(1.0)), 4.0, pal.paper);
            p.text(Pos2::new(x, r.max.y - 13.0), Align2::CENTER_CENTER, name, sans(11.0), mix(pal.type_, pal.paper, 0.7));
        }
    }
}

/// A drawn path at `n` even moments, led back to where it began.
fn round_trip(path: &[(f64, [f32; 2])], n: usize) -> Vec<[f32; 2]> {
    let (t0, t1) = (path[0].0, path[path.len() - 1].0);
    let read = |t: f64| {
        let k = path.partition_point(|p| p.0 <= t).clamp(1, path.len() - 1);
        let (a, b) = (path[k - 1], path[k]);
        let f = ((t - a.0) / (b.0 - a.0).max(1e-6)).clamp(0.0, 1.0) as f32;
        [a.1[0] + (b.1[0] - a.1[0]) * f, a.1[1] + (b.1[1] - a.1[1]) * f]
    };
    (0..n)
        .map(|i| {
            let f = i as f32 / (n - 1) as f32;
            let v = read(t0 + (t1 - t0) * f as f64);
            // the last eighth goes home
            let back = ((f - 0.875) / 0.125).max(0.0);
            let back = back * back * (3.0 - 2.0 * back);
            [v[0] + (path[0].1[0] - v[0]) * back, v[1] + (path[0].1[1] - v[1]) * back]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_ends_where_it_began() {
        let p = [(0.0, [0.2, 0.2]), (0.5, [0.9, 0.2]), (1.0, [0.9, 0.9])];
        let r = round_trip(&p, 65);
        assert!((r[0][0] - 0.2).abs() + (r[64][0] - 0.2).abs() + (r[64][1] - 0.2).abs() < 1e-5);
        assert!((r[32][0] - 0.9).abs() < 1e-3 && (r[32][1] - 0.2).abs() < 1e-3);
    }
}
