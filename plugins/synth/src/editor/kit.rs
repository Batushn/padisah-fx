//! The synth's own controls. Everything on its poster is placed by hand and
//! points at a [`Dest`], the same thing the matrix points at, so any control
//! can be turned, reset, read and modulated in one way.

use super::menu::Item;
use super::View;
use crate::link::{take, Live};
use crate::names::{OscKind, Warp};
use crate::patch::{Dest, Patch, Slot, Src};
use crate::plugin::SynthParams;
use crate::spec::{self, Show, Spec};
use nih_plug::prelude::ParamSetter;
use padisah_fx_ui::egui::{self, Align2, Color32, CursorIcon, Painter, Pos2, Rect, Response, Sense, Shape, Ui, Vec2};
use padisah_fx_ui::{approach, bold, display, mix, sans, stroke, Palette};
use std::f32::consts::PI;
use std::sync::Arc;

const START: f32 = 0.75 * PI;
const SWEEP: f32 = 1.5 * PI;

pub struct Kit<'a> {
    pub ui: &'a mut Ui,
    pub set: &'a ParamSetter<'a>,
    pub p: &'a SynthParams,
    pub s: &'a mut View,
    pub pal: Palette,
    /// The patch as of this frame. Knob values are in the parameters.
    pub patch: Arc<Patch>,
    pub live: Arc<Live>,
    pub dt: f32,
    pub now: f64,
    /// Whether the mouse wheel turns controls; where a page scrolls it
    /// doesn't.
    pub wheel: bool,
}

pub fn at(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h))
}

/// Points of an arc.
fn arc(p: &Painter, c: Pos2, r: f32, from: f32, to: f32, width: f32, col: Color32) {
    let n = (((to - from).abs() * r / 3.0).ceil() as usize).clamp(2, 90);
    let pts: Vec<Pos2> = (0..=n).map(|i| c + Vec2::angled(from + (to - from) * i as f32 / n as f32) * r).collect();
    p.add(Shape::line(pts, stroke(width, col)));
}

impl<'a> Kit<'a> {
    /// The same kit drawing into another `Ui` (a scroll area, a card).
    pub fn on<'b>(&'b mut self, ui: &'b mut Ui) -> Kit<'b> {
        Kit { ui, set: self.set, p: self.p, s: &mut *self.s, pal: self.pal, patch: self.patch.clone(), live: self.live.clone(), dt: self.dt, now: self.now, wheel: false }
    }

    pub fn paint(&self) -> Painter {
        self.ui.painter().clone()
    }

    // ------------------------------------------------------------ values

    pub fn spec(&self, d: Dest) -> Option<&'static Spec> {
        match d {
            Dest::None => None,
            Dest::Param(i) => spec::specs().get(i),
            Dest::Fx { uid, param } => self.patch.module(uid).and_then(|m| m.kind.params().get(param)).map(|p| &p.spec),
        }
    }

    /// The knob position.
    pub fn norm(&self, d: Dest) -> f32 {
        match d {
            Dest::None => 0.0,
            Dest::Param(i) => self.p.list[i].value(),
            Dest::Fx { .. } => self.spec(d).map_or(0.0, |s| s.norm(self.value(d))),
        }
    }

    pub fn value(&self, d: Dest) -> f32 {
        match d {
            Dest::None => 0.0,
            Dest::Param(i) => self.p.value(i),
            Dest::Fx { uid, param } => match self.live.knobs.iter().find(|k| k.0 == uid) {
                Some((_, k)) => k.get(param),
                None => self.patch.module(uid).and_then(|m| m.values.get(param).copied()).unwrap_or(0.0),
            },
        }
    }

    pub fn val(&self, i: usize) -> f32 {
        self.p.value(i)
    }

    pub fn text(&self, d: Dest) -> String {
        let Some(s) = self.spec(d) else { return String::new() };
        // some numbers mean something else when they follow the song
        if let Some(t) = self.synced_text(d) {
            return t;
        }
        s.format(self.value(d))
    }

    fn synced_text(&self, d: Dest) -> Option<String> {
        use crate::fx::spec as fx;
        use crate::fx::spec::FxKind;
        match d {
            Dest::Param(i) if (spec::LFO..spec::MACRO).contains(&i) && (i - spec::LFO) % spec::l::LEN == spec::l::RATE => {
                let b = i - spec::l::RATE;
                (self.val(b + spec::l::SYNC) > 0.5).then(|| {
                    let mut t = crate::engine::lfo::synced_name(self.norm(d)).to_string();
                    if self.val(b + spec::l::DOTTED) > 0.5 {
                        t.push('.');
                    }
                    if self.val(b + spec::l::TRIPLET) > 0.5 {
                        t.push('t');
                    }
                    t
                })
            }
            Dest::Fx { uid, param } => {
                let kind = self.patch.module(uid)?.kind;
                let v = |param| self.value(Dest::Fx { uid, param });
                match kind {
                    FxKind::Delay if (param == fx::delay::LEFT || param == fx::delay::RIGHT) && v(fx::delay::SYNC) > 0.5 => Some(crate::fx::time::echo_name(v(param)).into()),
                    FxKind::Chorus | FxKind::Phaser | FxKind::Flanger if param == 2 && v(3) > 0.5 => {
                        let beats = 2.0 / crate::fx::line::rate_hz(v(2), true, 120.0).max(1e-6);
                        Some(if beats > 1000.0 {
                            "Off".into()
                        } else if beats >= 4.0 {
                            format!("{:.4} bar", beats / 4.0).replace(".0000", "").replace("000 ", " ")
                        } else {
                            let n = 4.0 / beats;
                            if (n - n.round()).abs() < 0.01 {
                                format!("1/{n:.0}")
                            } else {
                                format!("{beats:.2} beats")
                            }
                        })
                    }
                    FxKind::Compressor if param == fx::comp::THRESH => Some(format!("{:.1} dB", crate::fx::dynamics::threshold_db(v(param)))),
                    FxKind::Compressor if param == fx::comp::RATIO => {
                        let r = v(param);
                        Some(if r > 0.99 { "Limit".into() } else { format!("{:.1}:1", 1.0 / (1.0 - r)) })
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    pub fn begin(&self, d: Dest) {
        self.s.touch();
        if let Dest::Param(i) = d {
            self.set.begin_set_parameter(&self.p.list[i]);
        }
    }

    pub fn end(&self, d: Dest) {
        self.s.touch();
        if let Dest::Param(i) = d {
            self.set.end_set_parameter(&self.p.list[i]);
        }
    }

    /// Moves a knob inside a begin/end pair.
    pub fn turn(&self, d: Dest, n: f32) {
        let n = n.clamp(0.0, 1.0);
        match d {
            Dest::None => {}
            Dest::Param(i) => self.set.set_parameter_normalized(&self.p.list[i], n),
            Dest::Fx { uid, param } => {
                if let Some(s) = self.spec(d) {
                    self.s.touch();
                    self.p.link.set_fx(uid, param, s.value(n));
                }
            }
        }
    }

    /// One complete move to a value.
    pub fn put(&self, d: Dest, value: f32) {
        if let Some(s) = self.spec(d) {
            self.begin(d);
            self.turn(d, s.norm(value));
            self.end(d);
        }
    }

    pub fn put_param(&self, i: usize, value: f32) {
        self.put(Dest::Param(i), value);
    }

    pub fn flip(&self, d: Dest) {
        self.put(d, if self.value(d) > 0.5 { 0.0 } else { 1.0 });
    }

    /// Changes the structure of the patch.
    pub fn edit<T>(&self, f: impl FnOnce(&mut Patch) -> T) -> T {
        self.s.touch();
        self.p.link.edit(f)
    }

    // -------------------------------------------------------- modulation

    /// Points a source at a control.
    pub fn modulate(&self, src: Src, d: Dest, amount: f32) -> Option<usize> {
        let k = self.edit(|p| p.modulate(src, d, amount))?;
        self.put_param(spec::AMOUNT + k, amount);
        Some(k)
    }

    pub fn unmodulate(&self, slot: usize) {
        self.edit(|p| {
            p.slots[slot] = Slot::default();
            p.corners_put(spec::AMOUNT + slot, 0.0);
        });
        self.put_param(spec::AMOUNT + slot, 0.0);
    }

    /// Where modulation has a control right now, as a knob position.
    pub fn moved(&self, d: Dest) -> Option<f32> {
        let seen = &self.p.link.seen;
        match d {
            Dest::None => None,
            Dest::Param(i) => self.live.targets.iter().position(|t| *t == i).map(|k| take(&seen.moved[k])).or_else(|| {
                let to = self.s.mixed.as_ref()?.0[i];
                ((to - self.norm(d)).abs() > 2e-3).then_some(to)
            }),
            Dest::Fx { uid, param } => {
                let home = self.norm(d);
                let at = self.mixed_fx(uid, param).unwrap_or(home);
                let by = self.live.fx_targets.iter().position(|t| *t == (uid, param)).map(|k| take(&seen.fx_moved[k]));
                (by.is_some() || (at - home).abs() > 2e-3).then(|| (at + by.unwrap_or(0.0)).clamp(0.0, 1.0))
            }
        }
    }

    /// Where the morph pad has a control of an effect.
    fn mixed_fx(&self, uid: u32, param: usize) -> Option<f32> {
        let (_, w) = self.s.mixed.as_ref()?;
        let m = self.patch.module(uid)?;
        let d = Dest::Fx { uid, param };
        let c = crate::program::fx_corners(&self.patch, m);
        let s = self.spec(d)?;
        Some(s.norm(crate::program::fx_blend(&c, w, param, s, self.value(d))))
    }

    /// A 0..1 value that eases on and off.
    pub fn glide(&self, id: egui::Id, on: bool, tau: f32) -> f32 {
        let target = on as u8 as f32;
        let v: f32 = self.ui.data(|d| d.get_temp(id)).unwrap_or(target);
        let v = v + (target - v) * approach(self.dt, tau);
        self.ui.data_mut(|d| d.insert_temp(id, v));
        v
    }

    /// Everything a control does under the mouse: drag, fine drag with
    /// Shift, reset by double click, the wheel, the menu on the right
    /// button, and a source dropped on it.
    pub fn handle(&mut self, resp: &Response, d: Dest, speed: f32) {
        let Some(s) = self.spec(d) else { return };
        let v = self.norm(d);
        let id = resp.id.with("acc");
        if resp.drag_started_by(egui::PointerButton::Primary) {
            self.begin(d);
            self.ui.data_mut(|m| m.insert_temp(id, v));
        }
        if resp.dragged_by(egui::PointerButton::Primary) {
            let fine = self.ui.input(|i| i.modifiers.shift || i.modifiers.command);
            let k = if fine { speed * 0.15 } else { speed };
            let acc: f32 = self.ui.data(|m| m.get_temp(id)).unwrap_or(v);
            let m = resp.drag_delta();
            let acc = (acc - m.y * k + m.x * k * 0.3).clamp(0.0, 1.0);
            self.ui.data_mut(|m| m.insert_temp(id, acc));
            let to = if s.step { s.norm(s.value(acc)) } else { acc };
            if to != v {
                self.turn(d, to);
            }
        }
        if resp.drag_stopped_by(egui::PointerButton::Primary) {
            self.end(d);
        }
        if resp.double_clicked() {
            self.put(d, s.default);
        }
        if resp.hovered() {
            let scroll = self.ui.input(|i| i.raw_scroll_delta.y);
            if scroll != 0.0 && self.wheel && self.s.menu.is_none() {
                let k = if s.step { scroll.signum() / (s.max - s.min) } else { scroll * 0.0008 };
                self.begin(d);
                self.turn(d, v + k);
                self.end(d);
            }
            self.ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }
        if resp.secondary_clicked() {
            self.control_menu(resp.rect, d);
        }
        self.receive(resp.rect, d);
    }

    /// Lets a carried source land here.
    fn receive(&mut self, rect: Rect, d: Dest) {
        let Some(src) = self.s.carry else { return };
        let here = |p: Pos2| rect.contains(p) && self.ui.clip_rect().contains(p) && self.ui.ctx().layer_id_at(p).is_none_or(|l| l == self.ui.layer_id());
        let over = self.ui.input(|i| i.pointer.latest_pos()).is_some_and(here);
        let p = self.ui.painter();
        if over {
            p.rect_stroke(rect.expand(1.0), 9.0, stroke(2.5, self.pal.ink), egui::StrokeKind::Outside);
            if self.ui.input(|i| i.pointer.any_released()) {
                let amount = if (spec::MACRO..spec::MACRO + spec::MACROS).contains(&dest_index(d)) && src == Src::makro(dest_index(d) - spec::MACRO) { 0.0 } else { 25.0 };
                if amount > 0.0 {
                    self.modulate(src, d, amount);
                    let what = self.patch.dest_name(d);
                    self.say(format!("{} moves {}", src.name(), what));
                }
                self.s.carry = None;
            }
        }
    }

    /// The menu on a control: what moves it, and how to stop that.
    fn control_menu(&mut self, rect: Rect, d: Dest) {
        let Some(s) = self.spec(d) else { return };
        let mut items = vec![Item::new(format!("Reset to {}", s.format(s.default)), move |k| {
            let v = k.spec(d).map_or(0.0, |s| s.default);
            k.put(d, v);
        })];
        if !s.is_choice() && self.synced_text(d).is_none() {
            let now = s.format(self.value(d));
            items.push(Item::new("Type a value", move |k| k.s.asking = Some((d, rect, now.clone()))));
        }
        for k in self.s.mods.get(&d).cloned().unwrap_or_default() {
            let src = self.patch.slots[k].src;
            let amount = self.val(spec::AMOUNT + k);
            items.push(Item::new(format!("Remove {} ({amount:.0}%)", src.name()), move |k2| k2.unmodulate(k)));
        }
        for src in Src::menu().into_iter().skip(1).filter(|s| s.0 != 40) {
            items.push(
                Item::new(src.name(), move |k| {
                    k.modulate(src, d, 25.0);
                })
                .group("Move it with"),
            );
        }
        self.open_menu(rect, items);
    }

    // ---------------------------------------------------------- controls

    /// A knob with a word under it that turns into the value.
    pub fn knob(&mut self, d: Dest, label: &str, c: Pos2, dia: f32) -> Response {
        let Some(s) = self.spec(d) else { return self.ui.interact(Rect::NOTHING, self.ui.id().with(d), Sense::hover()) };
        let w = (dia + 14.0).max(50.0);
        let rect = Rect::from_min_max(Pos2::new(c.x - w * 0.5, c.y - dia * 0.5 - 5.0), Pos2::new(c.x + w * 0.5, c.y + dia * 0.5 + 21.0));
        let resp = self.ui.interact(rect, self.ui.id().with(("knob", d)), Sense::click_and_drag());
        self.handle(&resp, d, 0.006);
        let show = self.glide(resp.id.with("show"), resp.hovered() || resp.dragged(), 0.06);
        let pal = self.pal;
        let p = self.paint();
        let r = dia * 0.5 - 3.0;
        let v = self.norm(d);
        let bipolar = s.min < 0.0 && (s.min + s.max).abs() < 1e-3;
        p.circle_filled(c, r - 1.0, mix(pal.paper, pal.type_, 0.06 + 0.12 * show));
        p.circle_stroke(c, r - 1.0, stroke(1.8, pal.type_));
        let ra = r + 3.5;
        arc(&p, c, ra, START, START + SWEEP, 1.8, pal.faint());
        let to = START + SWEEP * v;
        let from = if bipolar { START + SWEEP * 0.5 } else { START };
        if (to - from).abs() > 0.01 {
            arc(&p, c, ra, from.min(to), from.max(to), 2.6, pal.type_);
        }
        let dir = Vec2::angled(to);
        p.line_segment([c + dir * r * 0.2, c + dir * (r - 3.5)], stroke(2.2, pal.type_));
        self.rings(&p, d, c, ra + 4.0, v);
        // word and value share a line
        let y = c.y + dia * 0.5 + 12.0;
        let size = if dia < 36.0 { 11.5 } else { 12.5 };
        if show < 0.5 {
            fit(&p, Pos2::new(c.x, y), label, size, pal.soft().gamma_multiply(1.0 - 2.0 * show), w + 6.0, false);
        } else {
            fit(&p, Pos2::new(c.x, y), &self.text(d), size, pal.type_.gamma_multiply(2.0 * show - 1.0), w + 14.0, true);
        }
        resp
    }

    /// How far the matrix moves a knob, and a dot where it is now.
    fn rings(&mut self, p: &Painter, d: Dest, c: Pos2, r: f32, v: f32) {
        let red = self.pal.ink;
        let Some(slots) = self.s.mods.get(&d).cloned() else {
            // only the morph pad moves it
            if let Some(m) = self.moved(d) {
                p.circle_filled(c + Vec2::angled(START + SWEEP * m) * (r - 4.0), 2.6, red);
            }
            return;
        };
        for (n, k) in slots.iter().take(3).enumerate() {
            let a = self.val(spec::AMOUNT + k) / 100.0;
            let (lo, hi) = if self.patch.slots[*k].bipolar { (v - a.abs() * 0.5, v + a.abs() * 0.5) } else { (v.min(v + a), v.max(v + a)) };
            let (lo, hi) = (lo.clamp(0.0, 1.0), hi.clamp(0.0, 1.0));
            if hi - lo > 0.002 {
                arc(p, c, r + n as f32 * 3.0, START + SWEEP * lo, START + SWEEP * hi, 2.0, red);
            }
        }
        if let Some(m) = self.moved(d) {
            p.circle_filled(c + Vec2::angled(START + SWEEP * m) * (r - 4.0), 2.6, red);
        }
        // the amount of the last one, by a handle at the shoulder
        let k = *slots.last().unwrap();
        let hc = c + Vec2::new(r * 0.78, -r * 0.78);
        let hit = Rect::from_center_size(hc, Vec2::splat(13.0));
        let resp = self.ui.interact(hit, self.ui.id().with(("depth", d)), Sense::click_and_drag());
        let hot = resp.hovered() || resp.dragged();
        p.circle_filled(hc, if hot { 5.0 } else { 3.6 }, red);
        if hot {
            let text = format!("{} {:+.0}%", self.patch.slots[k].src.name(), self.val(spec::AMOUNT + k));
            self.s.tip = Some((hc + Vec2::new(8.0, -10.0), text));
        }
        self.handle(&resp, Dest::Param(spec::AMOUNT + k), 0.004);
    }

    /// A number in a box: a small word over the value.
    pub fn num(&mut self, d: Dest, label: &str, rect: Rect) -> Response {
        let Some(s) = self.spec(d) else { return self.ui.interact(Rect::NOTHING, self.ui.id().with(d), Sense::hover()) };
        let resp = self.ui.interact(rect, self.ui.id().with(("num", d)), Sense::click_and_drag());
        let speed = if s.step { (1.0 / (s.max - s.min) / 7.0).min(0.02) } else { 0.004 };
        self.handle(&resp, d, speed);
        let hot = self.glide(resp.id.with("hot"), resp.hovered() || resp.dragged(), 0.06);
        let pal = self.pal;
        let p = self.paint();
        p.rect_filled(rect, 6.0, mix(pal.paper, pal.type_, 0.16 + 0.08 * hot));
        // a line along the bottom shows where the knob is
        let n = self.norm(d);
        let y = rect.max.y - 1.5;
        let (x0, w) = (rect.min.x + 5.0, rect.width() - 10.0);
        let from = if s.min < 0.0 { s.norm(0.0) } else { 0.0 };
        p.line_segment([Pos2::new(x0 + w * from.min(n), y), Pos2::new(x0 + w * from.max(n) + 0.5, y)], stroke(2.0, pal.type_));
        if let Some(m) = self.moved(d) {
            p.circle_filled(Pos2::new(x0 + w * m, y), 2.8, pal.ink);
        }
        fit(&p, Pos2::new(rect.center().x, rect.min.y + 9.0), label, 10.5, pal.soft(), rect.width() - 4.0, false);
        fit(&p, Pos2::new(rect.center().x, rect.max.y - 11.0), &self.text(d), 13.0, pal.type_, rect.width() - 4.0, true);
        resp
    }

    /// A choice that opens a list; the wheel steps through.
    pub fn pick(&mut self, d: Dest, rect: Rect) -> Response {
        let resp = self.ui.interact(rect, self.ui.id().with(("pick", d)), Sense::click());
        let text = self.text(d);
        self.pick_face(&resp, rect, &text, false);
        if let Some(s) = self.spec(d) {
            if resp.hovered() && self.wheel && self.s.menu.is_none() {
                let scroll = self.ui.input(|i| i.raw_scroll_delta.y);
                if scroll != 0.0 {
                    self.choose(d, (self.value(d) - scroll.signum()).clamp(s.min, s.max));
                }
            }
            if resp.clicked() {
                let items = self.choices(d);
                self.open_menu(rect, items);
            }
            if resp.secondary_clicked() {
                self.control_menu(rect, d);
            }
            self.receive(rect, d);
        }
        resp
    }

    /// A list of what a control can be, for a menu.
    pub fn choices(&self, d: Dest) -> Vec<Item> {
        let Some(s) = self.spec(d) else { return Vec::new() };
        let Show::Choice(names) = s.show else { return Vec::new() };
        let now = self.value(d).round() as usize;
        // an oscillator offers the warps that do something to it
        let kind = match d {
            Dest::Param(i) if names == Warp::NAMES => Some(OscKind::at(self.val(i - (i - spec::OSC) % spec::o::LEN + spec::o::KIND))),
            _ => None,
        };
        let fits = |i: usize| i == now || kind.is_none_or(|k| Warp::ALL[i].suits(k));
        names.iter().enumerate().filter(|(i, _)| fits(*i)).map(|(i, n)| Item::new(*n, move |k| k.choose(d, i as f32)).group(super::menu::group_of(s, i)).on(i == now)).collect()
    }

    /// Picks from a list.
    fn choose(&self, d: Dest, v: f32) {
        if let (Dest::Param(i), Some(Show::Choice(names))) = (d, self.spec(d).map(|s| s.show)) {
            let (was, now) = (OscKind::at(self.value(d)), OscKind::at(v));
            if names == OscKind::NAMES && was != now {
                self.set_kind((i - spec::OSC) / spec::o::LEN, now);
                return;
            }
            // a low-pass begins open, everything else at rest
            if names == Warp::NAMES && Warp::at(v) == Warp::LowPass && Warp::at(self.value(d)) != Warp::LowPass {
                let k = (i - spec::OSC) % spec::o::LEN;
                self.put_param(i - k + if k == spec::o::WARP1 { spec::o::AMT1 } else { spec::o::AMT2 }, 1.0);
            }
        }
        self.put(d, v);
    }

    /// Has an oscillator play another kind of sound. A recording begins at
    /// its start, a wave anywhere.
    pub fn set_kind(&self, i: usize, kind: OscKind) {
        let at = |k: usize| spec::osc(i, k);
        let wave = |k: OscKind| k == OscKind::Wavetable;
        if wave(OscKind::at(self.val(at(spec::o::KIND)))) != wave(kind) {
            self.put_param(at(spec::o::RAND), if wave(kind) { 100.0 } else { 0.0 });
        }
        self.put_param(at(spec::o::KIND), kind.index() as f32);
    }

    /// The look of something that opens a list.
    pub fn pick_face(&mut self, resp: &Response, rect: Rect, text: &str, dark: bool) {
        let hot = self.glide(resp.id.with("hot"), resp.hovered(), 0.06);
        let pal = self.pal;
        let p = self.paint();
        let (back, front) = if dark { (mix(pal.type_, pal.paper, 0.12 + 0.14 * hot), pal.paper) } else { (mix(pal.paper, pal.type_, 0.17 + 0.1 * hot), pal.type_) };
        p.rect_filled(rect, rect.height() * 0.5, back);
        let a = Pos2::new(rect.max.x - 12.0, rect.center().y);
        p.add(Shape::convex_polygon(vec![a + Vec2::new(-3.5, -2.0), a + Vec2::new(3.5, -2.0), a + Vec2::new(0.0, 2.5)], front, egui::Stroke::NONE));
        fit_left(&p, Pos2::new(rect.min.x + 10.0, rect.center().y), text, 13.0, front, rect.width() - 28.0);
        if resp.hovered() {
            self.ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
    }

    /// A dot and a word.
    pub fn switch(&mut self, d: Dest, label: &str, left: Pos2) -> Response {
        let on = self.value(d) > 0.5;
        let r = self.dot(self.ui.id().with(("switch", d)), on, label, left);
        if r.clicked() {
            self.flip(d);
        }
        if r.secondary_clicked() {
            self.control_menu(r.rect, d);
        }
        r
    }

    pub fn dot(&mut self, id: egui::Id, on: bool, label: &str, left: Pos2) -> Response {
        let p = self.paint();
        let w = p.layout_no_wrap(label.into(), sans(13.0), Color32::WHITE).size().x;
        let rect = Rect::from_min_size(left - Vec2::new(0.0, 10.0), Vec2::new(w + 20.0, 20.0));
        let resp = self.ui.interact(rect, id, Sense::click());
        let k = self.glide(id.with("on"), on, 0.07);
        let pal = self.pal;
        let c = left + Vec2::new(6.0, 0.0);
        p.circle_stroke(c, 5.0, stroke(1.6, pal.type_));
        p.circle_filled(c, 5.0 * k, pal.type_);
        p.text(left + Vec2::new(16.0, 0.0), Align2::LEFT_CENTER, label, sans(13.0), mix(pal.soft(), pal.type_, k.max(resp.hovered() as u8 as f32)));
        if resp.hovered() {
            self.ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        resp
    }

    /// Words in a row, one of them chosen. Returns a newly clicked one.
    pub fn words(&mut self, id: &str, left: Pos2, names: &[&str], now: usize, size: f32) -> (Option<usize>, f32) {
        let pal = self.pal;
        let p = self.paint();
        let h = size * 1.75;
        let mut x = left.x;
        let mut hit = None;
        for (i, n) in names.iter().enumerate() {
            let g = p.layout_no_wrap(n.to_string(), bold(size), pal.type_);
            let r = at(x, left.y, g.size().x + size * 1.1, h);
            let resp = self.ui.interact(r, self.ui.id().with((id, i)), Sense::click());
            let on = self.glide(resp.id.with("on"), i == now, 0.05);
            if on > 0.01 {
                p.rect_filled(r, h * 0.5, pal.type_.gamma_multiply(on));
            }
            let base = if resp.hovered() { pal.type_ } else { pal.soft() };
            let col = mix(base, pal.paper, on);
            p.text(r.center(), Align2::CENTER_CENTER, n, bold(size), col);
            if resp.hovered() {
                self.ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() && i != now {
                hit = Some(i);
            }
            x = r.max.x + 2.0;
        }
        (hit, x)
    }

    /// The words of a choice.
    pub fn word_pick(&mut self, d: Dest, left: Pos2, names: &[&str], size: f32) -> f32 {
        let now = self.value(d).round() as usize;
        let (hit, x) = self.words(&format!("{d:?}"), left, names, now, size);
        if let Some(i) = hit {
            self.put(d, i as f32);
        }
        x
    }

    /// A button with a word on it.
    pub fn button(&mut self, id: impl std::hash::Hash, rect: Rect, label: &str, solid: bool) -> bool {
        let resp = self.ui.interact(rect, self.ui.id().with(("button", id)), Sense::click());
        let hot = self.glide(resp.id.with("hot"), resp.hovered(), 0.06);
        let pal = self.pal;
        let p = self.paint();
        let (back, front) = if solid { (mix(pal.type_, pal.paper, 0.18 * hot), pal.paper) } else { (mix(pal.paper, pal.type_, 0.18 + 0.1 * hot), pal.type_) };
        p.rect_filled(rect, rect.height() * 0.5, back);
        fit(&p, rect.center(), label, 13.0, front, rect.width() - 10.0, true);
        if resp.hovered() {
            self.ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        resp.clicked()
    }

    /// A modulation source: drag it onto any control.
    pub fn source(&mut self, src: Src, label: &str, rect: Rect, chosen: bool) -> Response {
        let resp = self.ui.interact(rect, self.ui.id().with(("source", src)), Sense::click_and_drag());
        let pal = self.pal;
        let hot = self.glide(resp.id.with("hot"), resp.hovered() || resp.dragged(), 0.06);
        let p = self.paint();
        let r = rect.height() * 0.5;
        if chosen {
            p.rect_filled(rect, r, pal.type_);
        } else {
            p.rect_filled(rect, r, mix(pal.paper, pal.type_, 0.1 + 0.1 * hot));
        }
        let used = self.s.used.contains(&src);
        let front = if chosen { pal.paper } else { pal.type_ };
        fit(&p, rect.center() + Vec2::new(if used { 4.0 } else { 0.0 }, 0.0), label, 12.5, front, rect.width() - 8.0, true);
        if used {
            let w = p.layout_no_wrap(label.into(), bold(12.5), front).size().x.min(rect.width() - 8.0);
            p.circle_filled(Pos2::new(rect.center().x - w * 0.5 - 3.5, rect.center().y), 2.8, pal.ink);
        }
        if resp.drag_started() {
            self.s.carry = Some(src);
            self.s.carry_from = rect.center();
        }
        if resp.hovered() {
            self.ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        resp
    }

    // ----------------------------------------------------------- surfaces

    /// A slightly darker area that holds a group.
    pub fn panel(&self, rect: Rect) {
        self.ui.painter().rect_filled(rect, 12.0, mix(self.pal.paper, self.pal.type_, 0.09));
    }

    /// A dark plate to draw on.
    pub fn plate(&self, rect: Rect) -> Painter {
        self.ui.painter().rect_filled(rect, 8.0, self.pal.type_);
        self.ui.painter().with_clip_rect(rect.intersect(self.ui.clip_rect()))
    }

    pub fn title(&self, pos: Pos2, text: &str) {
        self.ui.painter().text(pos, Align2::LEFT_CENTER, text, bold(16.0), self.pal.type_);
    }

    pub fn small(&self, pos: Pos2, text: &str) {
        self.ui.painter().text(pos, Align2::LEFT_CENTER, text, sans(12.5), self.pal.soft());
    }

    /// A title that switches its section on and off.
    pub fn heading(&mut self, d: Dest, text: &str, left: Pos2, big: bool) -> bool {
        let on = self.value(d) > 0.5;
        let font = if big { display(25.0) } else { bold(16.0) };
        let p = self.paint();
        let g = p.layout_no_wrap(text.into(), font.clone(), self.pal.type_);
        let rect = Rect::from_min_size(Pos2::new(left.x - 3.0, left.y - 14.0), Vec2::new(g.size().x + 22.0, 28.0));
        let resp = self.ui.interact(rect, self.ui.id().with(("heading", d)), Sense::click());
        let k = self.glide(resp.id.with("on"), on, 0.07);
        let pal = self.pal;
        let c = left + Vec2::new(6.0, 0.0);
        p.circle_stroke(c, 5.5, stroke(1.8, pal.type_));
        p.circle_filled(c, 5.5 * k, pal.type_);
        p.text(left + Vec2::new(18.0, 0.0), Align2::LEFT_CENTER, text, font, mix(pal.faint(), pal.type_, k.max(0.4 * resp.hovered() as u8 as f32)));
        if resp.hovered() {
            self.ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            self.flip(d);
        }
        on
    }

    /// A line of text at the foot of the window for a few seconds.
    pub fn say(&mut self, text: impl Into<String>) {
        self.s.note = Some((text.into(), self.now));
    }

    /// Lays out any controls by what they are: knobs, lists, switches.
    /// Returns the height it took.
    pub fn flow(&mut self, rect: Rect, list: &[(Dest, String)], cell: f32) -> f32 {
        let (mut x, mut y) = (rect.min.x, rect.min.y);
        let row = 72.0;
        for (d, label) in list {
            let Some(s) = self.spec(*d) else { continue };
            let w = match s.show {
                Show::Choice(_) => 128.0,
                Show::Toggle => self.ui.painter().layout_no_wrap(label.clone(), sans(13.0), Color32::WHITE).size().x + 30.0,
                _ => cell,
            };
            if x + w > rect.max.x + 1.0 {
                x = rect.min.x;
                y += row;
            }
            match s.show {
                Show::Choice(_) => {
                    self.small(Pos2::new(x + 10.0, y + 13.0), label);
                    self.pick(*d, at(x + 2.0, y + 23.0, w - 10.0, 24.0));
                }
                Show::Toggle => {
                    self.switch(*d, label, Pos2::new(x + 4.0, y + 35.0));
                }
                _ => {
                    self.knob(*d, label, Pos2::new(x + w * 0.5, y + 27.0), 40.0);
                }
            }
            x += w;
        }
        y + row - rect.min.y
    }
}

fn dest_index(d: Dest) -> usize {
    match d {
        Dest::Param(i) => i,
        _ => usize::MAX,
    }
}

/// Text centred at `c`, a little smaller if it wouldn't fit.
pub fn fit(p: &Painter, c: Pos2, text: &str, size: f32, col: Color32, w: f32, heavy: bool) {
    let font = |s: f32| if heavy { bold(s) } else { sans(s) };
    let g = p.layout_no_wrap(text.into(), font(size), col);
    let g = if g.size().x > w { p.layout_no_wrap(text.into(), font((size * w / g.size().x).max(size * 0.72)), col) } else { g };
    p.galley(c - g.size() * 0.5, g, col);
}

/// Text from the left, cut with an ellipsis if it is too long.
pub fn fit_left(p: &Painter, left: Pos2, text: &str, size: f32, col: Color32, w: f32) {
    let mut g = p.layout_no_wrap(text.into(), bold(size), col);
    if g.size().x > w {
        let mut t: Vec<char> = text.chars().collect();
        while t.len() > 1 && g.size().x > w {
            let cut = ((t.len() as f32 * w / g.size().x) as usize).clamp(1, t.len() - 1);
            t.truncate(cut);
            let s: String = t.iter().collect();
            g = p.layout_no_wrap(format!("{}…", s.trim_end()), bold(size), col);
        }
    }
    p.galley(Pos2::new(left.x, left.y - g.size().y * 0.5), g, col);
}

/// A filled area between a curve and a base line.
pub fn area(p: &Painter, pts: &[Pos2], base: f32, col: Color32) {
    let mut m = egui::epaint::Mesh::default();
    for q in pts {
        m.colored_vertex(*q, col);
        m.colored_vertex(Pos2::new(q.x, base), col);
    }
    for i in 0..pts.len().saturating_sub(1) as u32 {
        m.add_triangle(2 * i, 2 * i + 1, 2 * i + 2);
        m.add_triangle(2 * i + 1, 2 * i + 2, 2 * i + 3);
    }
    p.add(Shape::mesh(m));
}

pub fn line(p: &Painter, pts: Vec<Pos2>, w: f32, col: Color32) {
    p.add(Shape::line(pts, stroke(w, col)));
}
