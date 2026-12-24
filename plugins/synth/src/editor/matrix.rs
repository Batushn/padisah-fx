//! The matrix page: one line for everything that moves something else.

use super::kit::{at, fit, line, Kit};
use super::menu::Item;
use super::{Drawn, Sheet};
use crate::patch::{bent, Dest, Slot, Src};
use crate::plugin::section;
use crate::spec::{self, Show, AMOUNT, SLOTS};
use padisah_fx_ui::egui::{self, CursorIcon, Pos2, Rect, Response, Sense, Vec2};
use padisah_fx_ui::{mix, stroke};

const ROW: f32 = 36.0;

impl Kit<'_> {
    pub fn matrix(&mut self) {
        let b = at(20.0, 84.0, 1160.0, 522.0);
        for (x, t) in [(44.0, "Source"), (184.0, "Amount"), (372.0, "Moves"), (600.0, "Direction"), (704.0, "Scaled by"), (854.0, "Curves"), (990.0, "Rise"), (1052.0, "Fall")] {
            self.small(Pos2::new(x, 70.0), t);
        }
        let patch = self.patch.clone();
        let shown: Vec<usize> = (0..SLOTS).filter(|i| patch.slots[*i].src != Src::NONE || patch.slots[*i].dest != Dest::None).collect();
        let free = (0..SLOTS).find(|i| !shown.contains(i));
        let mut inner = self.ui.new_child(egui::UiBuilder::new().max_rect(b));
        inner.set_clip_rect(b);
        inner.spacing_mut().item_spacing = Vec2::ZERO;
        egui::ScrollArea::vertical().id_salt("matrix").auto_shrink([false, false]).show_rows(&mut inner, ROW, shown.len() + free.is_some() as usize, |ui, range| {
            for i in shown.iter().copied().chain(free).collect::<Vec<_>>()[range].iter().copied() {
                let (r, _) = ui.allocate_exact_size(Vec2::new(b.width() - 14.0, ROW), Sense::hover());
                self.on(ui).row(i, &patch.slots[i], Rect::from_min_max(r.min, r.max - Vec2::new(0.0, 4.0)));
            }
        });
        if shown.is_empty() {
            self.small(Pos2::new(44.0, 150.0), "Drag a source, such as an LFO, a macro or Velocity, onto any knob and its line appears here.");
        }
    }

    fn row(&mut self, i: usize, s: &Slot, r: Rect) {
        self.panel(r);
        let pal = self.pal;
        let p = self.paint();
        let (x, y, c) = (r.min.x, r.min.y + 4.0, r.center().y);
        let blank = s.src == Src::NONE && s.dest == Dest::None;

        let dot = at(x + 4.0, c - 10.0, 20.0, 20.0);
        let resp = self.ui.interact(dot, self.ui.id().with(("slot-on", i)), Sense::click());
        p.circle_stroke(dot.center(), 5.0, stroke(1.6, if blank { pal.faint() } else { pal.type_ }));
        if !s.off && s.used() {
            p.circle_filled(dot.center(), 5.0, pal.type_);
        }
        if resp.clicked() && !blank {
            self.edit(|p| p.slots[i].off = !p.slots[i].off);
        }

        let b = at(x + 28.0, y, 130.0, 24.0);
        if self.word_box(("slot-src", i), b, &if s.src == Src::NONE { "Add a source".into() } else { s.src.name() }) {
            let items = sources(s.src, move |k, src| {
                k.edit(|p| p.slots[i].src = src);
                if k.val(AMOUNT + i) == 0.0 {
                    k.put_param(AMOUNT + i, 25.0);
                }
            });
            self.open_menu(b, items);
        }
        self.amount(i, at(x + 164.0, y, 182.0, 24.0));
        let b = at(x + 352.0, y, 222.0, 24.0);
        let name = if s.dest == Dest::None { "Choose what it moves".into() } else { self.patch.dest_name(s.dest) };
        if self.word_box(("slot-dest", i), b, &name) {
            let items = self.targets(i, s.dest);
            self.open_menu(b, items);
        }
        if blank {
            return;
        }
        if self.button(("slot-both", i), at(x + 580.0, y, 98.0, 24.0), if s.bipolar { "Both ways" } else { "One way" }, s.bipolar) {
            self.edit(|p| p.slots[i].bipolar = !p.slots[i].bipolar);
        }
        let b = at(x + 684.0, y, 118.0, 24.0);
        if self.word_box(("slot-aux", i), b, &if s.aux == Src::NONE { "Nothing".into() } else { s.aux.name() }) {
            let mut items = sources(s.aux, move |k, src| k.edit(|p| p.slots[i].aux = src));
            if s.aux != Src::NONE {
                items.insert(1, Item::new(if s.aux_inverted { "Turn it the right way up" } else { "Turn it upside down" }, move |k| k.edit(|p| p.slots[i].aux_inverted = !p.slots[i].aux_inverted)).group("Shared"));
            }
            self.open_menu(b, items);
        }
        if let Some(v) = self.bend(i, false, at(x + 834.0, y - 1.0, 58.0, 26.0), s.curve, s.shape.is_some()) {
            self.edit(|p| p.slots[i].curve = v);
        }
        if s.aux != Src::NONE {
            if let Some(v) = self.bend(i, true, at(x + 898.0, y - 1.0, 58.0, 26.0), s.aux_curve, s.aux_shape.is_some()) {
                self.edit(|p| p.slots[i].aux_curve = v);
            }
        }
        for (k, v) in [s.rise, s.fall].into_iter().enumerate() {
            let secs = 2.0 * v * v;
            let text = if v == 0.0 { "At once".into() } else if secs < 1.0 { format!("{:.0} ms", secs * 1000.0) } else { format!("{secs:.2} s") };
            if let Some(v) = self.free_num(("slew", i, k), at(x + 968.0 + 62.0 * k as f32, y, 58.0, 24.0), v, &text) {
                self.edit(|p| *if k == 0 { &mut p.slots[i].rise } else { &mut p.slots[i].fall } = v);
            }
        }
        if self.button(("slot-x", i), at(x + 1094.0, y, 48.0, 24.0), "Clear", false) {
            self.unmodulate(i);
        }
    }

    fn word_box(&mut self, id: impl std::hash::Hash, r: Rect, text: &str) -> bool {
        let resp = self.ui.interact(r, self.ui.id().with(id), Sense::click());
        self.pick_face(&resp, r, text, false);
        resp.clicked()
    }

    /// A number the matrix keeps itself, 0..1. Returns it when it moves.
    fn free_num(&mut self, id: impl std::hash::Hash, r: Rect, v: f32, text: &str) -> Option<f32> {
        let resp = self.ui.interact(r, self.ui.id().with(id), Sense::click_and_drag());
        let pal = self.pal;
        let p = self.paint();
        p.rect_filled(r, 6.0, mix(pal.paper, pal.type_, if resp.hovered() || resp.dragged() { 0.17 } else { 0.09 }));
        fit(&p, r.center(), text, 12.5, pal.type_, r.width() - 6.0, true);
        self.drag(&resp, v, 0.006, 0.0, 1.0)
    }

    /// Dragging and double-clicking a plain number.
    fn drag(&mut self, resp: &Response, v: f32, speed: f32, lo: f32, hi: f32) -> Option<f32> {
        if resp.hovered() {
            self.ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }
        if resp.double_clicked() {
            return (v != 0.0).then_some(0.0);
        }
        if resp.dragged() {
            let k = if self.ui.input(|i| i.modifiers.shift) { speed * 0.15 } else { speed };
            let m = resp.drag_delta();
            let to = (v - m.y * k + m.x * k * 0.3).clamp(lo, hi);
            return (to != v).then_some(to);
        }
        None
    }

    /// The bend of a source, as a little picture.
    fn bend(&mut self, i: usize, aux: bool, r: Rect, v: f32, drawn: bool) -> Option<f32> {
        let resp = self.ui.interact(r, self.ui.id().with(("bend", i, aux)), Sense::click_and_drag());
        let which = if aux { Drawn::AuxShape(i) } else { Drawn::Shape(i) };
        let shape = if aux { self.patch.slots[i].aux_shape.clone() } else { self.patch.slots[i].shape.clone() };
        let p = self.plate(r);
        let b = r.shrink(4.0);
        let pts = (0..=20)
            .map(|k| {
                let t = k as f32 / 20.0;
                let y = shape.as_ref().map_or_else(|| bent(t, v * 0.5), |c| c.at(t));
                Pos2::new(b.min.x + b.width() * t, b.max.y - b.height() * y)
            })
            .collect();
        line(&p, pts, 1.8, self.pal.paper);
        if resp.hovered() {
            self.s.hint = "Drag to bend how the source answers. Right click to draw it by hand.";
        }
        if resp.secondary_clicked() {
            let title = format!("Curve of {}", if aux { self.patch.slots[i].aux } else { self.patch.slots[i].src }.name());
            let mut items = vec![Item::new("Draw it by hand", move |k| {
                k.edit(|p| {
                    let s = &mut p.slots[i];
                    if aux { &mut s.aux_shape } else { &mut s.shape }.get_or_insert_with(Default::default);
                });
                k.s.sheet = Some(Sheet::new(title.clone(), Vec::new()).with(vec![(which, "In from the left, out at the height of the line".into())]));
            })];
            if drawn {
                items.push(Item::new("Back to a plain bend", move |k| {
                    k.edit(|p| {
                        let s = &mut p.slots[i];
                        *if aux { &mut s.aux_shape } else { &mut s.shape } = None;
                    })
                }));
            }
            self.open_menu(r, items);
        }
        if drawn {
            return None;
        }
        self.drag(&resp, v, 0.012, -1.0, 1.0)
    }

    /// The amount: a bar from the middle.
    fn amount(&mut self, i: usize, r: Rect) {
        let d = Dest::Param(AMOUNT + i);
        let resp = self.ui.interact(r, self.ui.id().with(("amount", i)), Sense::click_and_drag());
        let pal = self.pal;
        let p = self.paint();
        let n = self.norm(d);
        p.rect_filled(r, 6.0, mix(pal.paper, pal.type_, 0.1));
        let mid = r.center().x;
        let x = r.min.x + r.width() * n;
        p.with_clip_rect(r).rect_filled(Rect::from_min_max(Pos2::new(mid.min(x), r.min.y), Pos2::new(mid.max(x), r.max.y)), 0.0, pal.ink.gamma_multiply(0.75));
        p.line_segment([Pos2::new(mid, r.min.y + 3.0), Pos2::new(mid, r.max.y - 3.0)], stroke(1.2, pal.type_));
        fit(&p, Pos2::new(r.min.x + if n > 0.5 { 26.0 } else { r.width() - 26.0 }, r.center().y), &self.text(d), 13.0, pal.type_, 50.0, true);
        if resp.drag_started() {
            self.begin(d);
        }
        if resp.dragged() {
            let fine = self.ui.input(|i| i.modifiers.shift);
            self.turn(d, n + resp.drag_delta().x / r.width() * if fine { 0.15 } else { 1.0 });
        }
        if resp.drag_stopped() {
            self.end(d);
        }
        if resp.double_clicked() {
            self.put(d, 0.0);
        }
        if resp.hovered() {
            self.ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
    }

    /// Everything a line can move.
    fn targets(&self, slot: usize, now: Dest) -> Vec<Item> {
        let mut v = Vec::new();
        let mut add = |d: Dest, label: String, group: String| {
            v.push(
                Item::new(label, move |k: &mut Kit| {
                    k.edit(|p| p.slots[slot].dest = d);
                    if k.val(AMOUNT + slot) == 0.0 {
                        k.put_param(AMOUNT + slot, 25.0);
                    }
                })
                .group(group)
                .on(d == now),
            );
        };
        for (i, s) in spec::specs().iter().enumerate() {
            if matches!(s.show, Show::Toggle | Show::Choice(_)) {
                continue;
            }
            let label = if i >= AMOUNT {
                let k = i - AMOUNT;
                if k == slot || !self.patch.slots[k].used() {
                    continue;
                }
                format!("{} on {}", self.patch.slots[k].src.name(), self.patch.dest_name(self.patch.slots[k].dest))
            } else {
                let group = section(i);
                if matches!(group, "Envelopes" | "LFOs" | "Macros" | "Global" | "Routing") {
                    s.name.clone()
                } else {
                    super::sound::short(i)
                }
            };
            add(Dest::Param(i), label, section(i).into());
        }
        for (r, rack) in self.patch.racks.iter().enumerate() {
            for m in rack {
                for (param, q) in m.kind.params().iter().enumerate() {
                    if !matches!(q.spec.show, Show::Toggle | Show::Choice(_)) {
                        add(Dest::Fx { uid: m.uid, param }, q.spec.name.clone(), format!("{}{}", m.kind.name(), ["", ", bus 1", ", bus 2"][r]));
                    }
                }
            }
        }
        v
    }
}

fn sources(now: Src, act: impl for<'x, 'y> Fn(&'y mut Kit<'x>, Src) + Clone + Send + Sync + 'static) -> Vec<Item> {
    Src::menu()
        .into_iter()
        .map(|s| {
            let act = act.clone();
            let group = match s.0 {
                2..=5 => "Envelopes",
                6..=15 | 39..=48 => "LFOs",
                25..=32 => "Macros",
                0 => "Shared",
                1 | 33..=36 | 18 | 19 => "Playing",
                16 | 17 | 37 => "Note",
                21..=24 | 59 => "Chance",
                _ => "The synth itself",
            };
            Item::new(s.name(), move |k: &mut Kit| act(k, s)).group(if s == Src::NONE { "Shared" } else { group }).on(s == now)
        })
        .collect()
}
