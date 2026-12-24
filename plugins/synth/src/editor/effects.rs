//! The effects page: three racks, their order on the left, a card for every
//! effect on the right. The Padisah FX ones wear their own colours.

use super::kit::{area, at, fit, fit_left, line, Kit};
use super::menu::Item;
use super::{Drawn, Want};
use crate::engine::filter::FilterSet;
use crate::engine::shaper;
use crate::fx::spec::{comp, conv, delay, dist, eq, filt, reverb, FxKind, LEVEL, MIX};
use crate::fx::{dynamics, space, tone};
use crate::names::{DistMode, FilterKind, ReverbKind};
use crate::patch::{Dest, Module, Source};
use crate::{library, spec};
use padisah_fx_dsp::filter::{Svf, SvfMode};
use padisah_fx_ui::egui::{self, CursorIcon, Pos2, Rect, Sense, Vec2};
use padisah_fx_ui::{bold, family, mix, stroke, Palette};

const RACKS: [&str; 3] = ["Main", "Bus 1", "Bus 2"];

fn palette_of(k: FxKind) -> Option<Palette> {
    Some(match k {
        FxKind::PadisahSaturator => family::TOMATO,
        FxKind::PadisahReverb => family::SKY,
        FxKind::PadisahDelay => family::MINT,
        FxKind::PadisahCompressor => family::GRAPE,
        FxKind::PadisahEq => family::TEAL,
        FxKind::PadisahLimiter => family::NAVY,
        _ => return None,
    })
}

fn group_of(k: FxKind) -> &'static str {
    match k {
        _ if k.padisah().is_some() => "Padisah FX",
        _ if k.branches() > 0 => "Splitters",
        FxKind::Distortion | FxKind::Compressor | FxKind::Eq | FxKind::Filter | FxKind::Utility => "Tone and level",
        FxKind::Delay | FxKind::Reverb | FxKind::Convolve => "Space",
        _ => "Movement",
    }
}

/// How deep inside splitters every effect of a rack sits.
fn depths(list: &[Module], depth: usize, out: &mut Vec<usize>) {
    let mut i = 0;
    while i < list.len() {
        out.push(depth);
        let m = &list[i];
        i += 1;
        for b in &m.branches[..m.kind.branches()] {
            let end = (i + *b as usize).min(list.len());
            depths(&list[i..end], depth + 1, out);
            i = end;
        }
    }
}

impl Kit<'_> {
    pub fn effects(&mut self) {
        self.rack_list(at(20.0, 56.0, 236.0, 548.0));
        self.cards(at(268.0, 56.0, 912.0, 552.0));
    }

    fn rack_list(&mut self, b: Rect) {
        self.panel(b);
        let pal = self.pal;
        let p = self.paint();
        let rack = self.s.rack;
        if let (Some(i), _) = self.words("racks", b.min + Vec2::new(10.0, 10.0), &RACKS, rack, 14.0) {
            self.s.rack = i;
        }
        let patch = self.patch.clone();
        for (i, l) in patch.racks.iter().enumerate() {
            // a dot over racks that have something in them
            if !l.is_empty() && i != rack {
                p.circle_filled(b.min + Vec2::new([50.0, 109.0, 171.0][i], 11.0), 2.6, pal.ink);
            }
        }
        let list = &patch.racks[rack];
        let mut deep = Vec::new();
        depths(list, 0, &mut deep);
        let row = (420.0 / list.len().max(1) as f32).min(34.0);
        let top = b.min.y + 48.0;
        let mut drop: Option<(u32, usize)> = None;
        for (i, m) in list.iter().enumerate() {
            let r = at(b.min.x + 10.0 + 14.0 * deep[i] as f32, top + row * i as f32, b.width() - 20.0 - 14.0 * deep[i] as f32, row - 3.0);
            let resp = self.ui.interact(r, self.ui.id().with(("row", m.uid)), Sense::click_and_drag());
            let own = palette_of(m.kind);
            let moving = self.s.moving == Some(m.uid);
            let (back, front) = match own {
                Some(o) => (o.paper, o.type_),
                None => (mix(pal.paper, pal.type_, 0.1), pal.type_),
            };
            p.rect_filled(r, 9.0, if resp.hovered() || moving { mix(back, front, 0.12) } else { back });
            let dot = Rect::from_center_size(Pos2::new(r.min.x + 14.0, r.center().y), Vec2::splat(20.0));
            let sw = self.ui.interact(dot, self.ui.id().with(("row-on", m.uid)), Sense::click());
            p.circle_stroke(dot.center(), 5.0, stroke(1.6, front));
            if m.on {
                p.circle_filled(dot.center(), 5.0, front);
            }
            let uid = m.uid;
            if sw.clicked() {
                self.edit(|p| {
                    if let Some(m) = p.module_mut(uid) {
                        m.on = !m.on;
                    }
                });
            }
            let x = Rect::from_center_size(Pos2::new(r.max.x - 13.0, r.center().y), Vec2::splat(20.0));
            let cross = self.ui.interact(x, self.ui.id().with(("row-x", m.uid)), Sense::click());
            fit_left(&p, Pos2::new(r.min.x + 27.0, r.center().y), m.kind.name(), 14.0, if m.on { front } else { front.gamma_multiply(0.55) }, r.width() - 52.0);
            if resp.hovered() || cross.hovered() {
                let c = x.center();
                let col = if cross.hovered() { front } else { front.gamma_multiply(0.6) };
                p.line_segment([c - Vec2::splat(3.5), c + Vec2::splat(3.5)], stroke(1.8, col));
                p.line_segment([c + Vec2::new(-3.5, 3.5), c + Vec2::new(3.5, -3.5)], stroke(1.8, col));
            }
            if cross.clicked() {
                self.edit(|p| p.remove_fx(uid));
            } else if resp.clicked() {
                self.s.show_fx = Some(uid);
            }
            if resp.drag_started() {
                self.s.moving = Some(uid);
            }
            if moving {
                self.ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                if let Some(q) = self.ui.input(|i| i.pointer.latest_pos()) {
                    let slot = (((q.y - top) / row).round().max(0.0) as usize).min(list.len());
                    let y = top + row * slot as f32 - 1.5;
                    p.line_segment([Pos2::new(b.min.x + 10.0, y), Pos2::new(b.max.x - 10.0, y)], stroke(3.0, pal.ink));
                    if resp.drag_stopped() {
                        drop = Some((uid, if slot > i { slot - 1 } else { slot }));
                    }
                }
            } else if resp.hovered() {
                self.ui.ctx().set_cursor_icon(CursorIcon::Grab);
                self.s.hint = "Click to see it, drag to change the order.";
            }
        }
        if let Some((uid, to)) = drop {
            self.edit(|p| p.move_fx(uid, to));
        }
        if self.s.moving.is_some() && !self.ui.input(|i| i.pointer.any_down()) {
            self.s.moving = None;
        }
        if list.is_empty() {
            let g = p.layout(["Nothing here yet. What the oscillators send to Main runs through these effects.", "Nothing here yet. Oscillators and filters reach this bus through their sends.", "Nothing here yet. Oscillators and filters reach this bus through their sends."][rack].into(), padisah_fx_ui::sans(13.5), pal.soft(), b.width() - 30.0);
            p.galley(Pos2::new(b.min.x + 15.0, top + 4.0), g, pal.soft());
        }
        let r = at(b.min.x + 10.0, b.max.y - 40.0, b.width() - 20.0, 30.0);
        if self.button("add-fx", r, "Add an effect", true) {
            let items = ["Padisah FX", "Tone and level", "Space", "Movement", "Splitters"]
                .into_iter()
                .flat_map(|g| FxKind::ALL.into_iter().filter(move |k| group_of(*k) == g))
                .map(|kind| {
                    Item::new(kind.name(), move |k: &mut Kit| {
                        let uid = k.edit(|p| p.add_fx(rack, kind));
                        k.s.show_fx = Some(uid);
                    })
                    .group(group_of(kind))
                })
                .collect();
            self.open_menu(r, items);
        }
    }

    fn cards(&mut self, b: Rect) {
        let patch = self.patch.clone();
        let rack = self.s.rack;
        let mut deep = Vec::new();
        depths(&patch.racks[rack], 0, &mut deep);
        let mut inner = self.ui.new_child(egui::UiBuilder::new().max_rect(b));
        inner.set_clip_rect(b);
        inner.spacing_mut().item_spacing = Vec2::new(0.0, 10.0);
        egui::ScrollArea::vertical().id_salt(("cards", rack)).auto_shrink([false, false]).show(&mut inner, |ui| {
            for (m, deep) in patch.racks[rack].iter().zip(deep) {
                let h = self.s.cards.get(&m.uid).copied().unwrap_or(160.0);
                let (r, _) = ui.allocate_exact_size(Vec2::new(b.width() - 14.0, h), Sense::hover());
                if self.s.show_fx == Some(m.uid) {
                    self.s.show_fx = None;
                    ui.scroll_to_rect(r, Some(egui::Align::Center));
                }
                let r = Rect::from_min_max(r.min + Vec2::new(18.0 * deep as f32, 0.0), r.max);
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let mut k = self.on(ui);
                let h = k.card(m, r);
                self.s.cards.insert(m.uid, h);
            }
        });
    }

    /// One effect. Returns how high it wants to be.
    fn card(&mut self, m: &Module, r: Rect) -> f32 {
        let uid = m.uid;
        let d = |param: usize| Dest::Fx { uid, param };
        match palette_of(m.kind) {
            Some(own) => {
                self.pal = own;
                self.paint().rect_filled(r, 12.0, own.paper);
            }
            None => self.panel(r),
        }
        let (x, y) = (r.min.x, r.min.y);
        let p = self.paint();
        let pal = self.pal;

        // name and switches
        let name = p.layout_no_wrap(m.kind.name().into(), bold(18.0), pal.type_);
        let head = at(x + 10.0, y + 9.0, name.size().x + 30.0, 26.0);
        let resp = self.ui.interact(head, self.ui.id().with(("card-on", uid)), Sense::click());
        let c = Pos2::new(x + 20.0, y + 22.0);
        p.circle_stroke(c, 5.5, stroke(1.8, pal.type_));
        if m.on {
            p.circle_filled(c, 5.5, pal.type_);
        }
        p.galley(Pos2::new(x + 33.0, y + 22.0 - name.size().y * 0.5), name, if m.on { pal.type_ } else { pal.faint() });
        if resp.hovered() {
            self.ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            self.edit(|p| {
                if let Some(m) = p.module_mut(uid) {
                    m.on = !m.on;
                }
            });
        }
        if self.button(("remove-fx", uid), at(r.max.x - 82.0, y + 10.0, 70.0, 23.0), "Remove", false) {
            self.edit(|p| p.remove_fx(uid));
        }
        if let Some(info) = m.kind.padisah().filter(|i| !i.presets.is_empty()) {
            let b = at(r.max.x - 164.0, y + 10.0, 76.0, 23.0);
            if self.button(("fx-presets", uid), b, "Presets", false) {
                let kind = m.kind;
                let items = info
                    .presets
                    .iter()
                    .map(|preset| {
                        Item::new(preset.name, move |k: &mut Kit| {
                            for (i, q) in info.params.iter().enumerate() {
                                if let Some(param) = kind.param(&format!("p_{}", q.id)) {
                                    let _ = i;
                                    k.put(Dest::Fx { uid, param }, preset.value(q.id).unwrap_or(q.default));
                                }
                            }
                        })
                        .group(preset.tag)
                    })
                    .collect();
                self.open_menu(b, items);
            }
        }

        // a picture where one helps
        let screen = at(x + 14.0, y + 44.0, 206.0, 104.0);
        let mut left = x + 14.0;
        let mode = DistMode::at(self.value(d(dist::MODE)));
        let drawn = m.kind == FxKind::Distortion && matches!(mode, DistMode::XShaper | DistMode::XShaperAsym);
        if drawn {
            for k in 0..2 {
                let s = screen.translate(Vec2::new(214.0 * k as f32, 0.0));
                self.draw(Drawn::Shaper(uid, k), s, (4, 4));
            }
            left += 432.0;
        } else if self.picture(m, screen) {
            left += 220.0;
        }

        // the controls: the effect's own, then how much of it
        let params = m.kind.params();
        let mut list: Vec<usize> = (2..params.len()).collect();
        // the Padisah ones bring their own mix knob
        if m.kind.branches() == 0 && m.kind.param("p_mix").is_none() {
            list.push(MIX);
        }
        list.push(LEVEL);
        let hide = |i: usize| match m.kind {
            FxKind::Distortion => (i == dist::STAGES && mode != DistMode::Overdrive) || ([dist::TYPE, dist::FREQ, dist::BW].contains(&i) && self.value(d(dist::FILTER)) < 0.5),
            FxKind::Compressor => i >= comp::BELOW && self.value(d(comp::MULTI)) < 0.5,
            _ => false,
        };
        let items: Vec<(Dest, String)> = list.into_iter().filter(|i| !hide(*i)).map(|i| (d(i), params[i].spec.name.clone())).collect();
        let h = self.flow(Rect::from_min_max(Pos2::new(left, y + 42.0), Pos2::new(r.max.x - 10.0, y + 400.0)), &items, 72.0);
        let mut bottom = (y + 42.0 + h).max(if left > x + 20.0 { screen.max.y } else { 0.0 });
        if m.kind.branches() > 0 {
            self.branches(m, Pos2::new(x + 160.0, y + 22.0));
        }
        if m.kind == FxKind::Convolve {
            bottom = bottom.max(screen.max.y);
        }
        bottom + 10.0 - y
    }

    /// How many of the effects after a splitter each of its parts holds.
    fn branches(&mut self, m: &Module, left: Pos2) {
        let names: &[&str] = match m.kind {
            FxKind::SplitLH => &["Low", "High"],
            FxKind::SplitLMH => &["Low", "Mid", "High"],
            _ => &["Mid", "Side"],
        };
        let uid = m.uid;
        let mut x = left.x + 30.0;
        for (i, n) in names.iter().enumerate() {
            let p = self.paint();
            let count = m.branches[i];
            let g = p.layout_no_wrap(format!("{n}: {count}"), bold(14.0), self.pal.type_);
            let w = g.size().x;
            p.galley(Pos2::new(x, left.y - g.size().y * 0.5), g, self.pal.type_);
            for (k, (label, by)) in [("-", -1i8), ("+", 1)].into_iter().enumerate() {
                if self.button(("branch", uid, i, k), at(x + w + 6.0 + 26.0 * k as f32, left.y - 11.0, 24.0, 22.0), label, false) {
                    self.edit(|p| {
                        if let Some(m) = p.module_mut(uid) {
                            m.branches[i] = m.branches[i].saturating_add_signed(by).min(32);
                        }
                    });
                }
            }
            x += w + 76.0;
        }
        self.s.hint = "The numbers say how many of the effects below a splitter go into each of its parts.";
    }

    /// What an effect does, drawn. False if there is nothing to draw.
    fn picture(&mut self, m: &Module, b: Rect) -> bool {
        let uid = m.uid;
        let v = |k: &Self, param: usize| k.value(Dest::Fx { uid, param });
        let pal = self.pal;
        let faint = mix(pal.type_, pal.paper, 0.17);
        let col = if m.on { pal.paper } else { mix(pal.type_, pal.paper, 0.4) };
        match m.kind {
            FxKind::Distortion => {
                let p = self.plate(b);
                let mode = DistMode::at(v(self, dist::MODE));
                let d = v(self, dist::DRIVE) / 100.0;
                let (g, k) = (shaper::drive(mode, d), shaper::makeup(mode, d));
                p.line_segment([b.left_center(), b.right_center()], stroke(1.0, faint));
                p.line_segment([b.center_top(), b.center_bottom()], stroke(1.0, faint));
                let steps = 2f32.powf(-7.0 * d) * 40.0;
                let f = |x: f32| if mode == DistMode::Downsample { (x * steps).round() / steps } else { shaper::shape(mode, x, g, d) * k };
                let n = 120;
                let ys: Vec<f32> = (0..=n).map(|i| f(i as f32 / n as f32 * 2.0 - 1.0)).collect();
                let top = ys.iter().fold(0.7f32, |m, y| m.max(y.abs()));
                let pts = ys.iter().enumerate().map(|(i, y)| Pos2::new(b.min.x + b.width() * i as f32 / n as f32, b.center().y - y / top * (b.height() * 0.5 - 8.0))).collect();
                line(&p, pts, 2.4, col);
            }
            FxKind::Filter => {
                let set = FilterSet { kind: FilterKind::at(v(self, filt::KIND)), hz: [spec::cutoff_hz(v(self, filt::CUTOFF)); 2], reso: v(self, filt::RESO) / 100.0, drive: 0.0, var: v(self, filt::VAR) / 100.0, mix: 1.0, level: 1.0 };
                self.response(("fx", uid as usize), b, &set, m.on);
            }
            FxKind::Eq => {
                let p = self.plate(b);
                let rate = 96000.0;
                let bands = [(eq::FREQ1, eq::Q1, eq::GAIN1, eq::TYPE1), (eq::FREQ2, eq::Q2, eq::GAIN2, eq::TYPE2)];
                let f: Vec<Svf> = bands
                    .iter()
                    .enumerate()
                    .map(|(i, (hz, q, gain, kind))| {
                        let kind = v(self, *kind).round() as usize;
                        let mode = [[SvfMode::LowShelf, SvfMode::Bell, SvfMode::Highpass], [SvfMode::HighShelf, SvfMode::Bell, SvfMode::Lowpass]][i][kind.min(2)];
                        let q = tone::eq_q(v(self, *q));
                        Svf::new(mode, v(self, *hz), if kind == 0 { q.min(1.6) } else { q }, v(self, *gain), rate)
                    })
                    .collect();
                let y = |db: f32| b.center().y - db.clamp(-27.0, 27.0) / 27.0 * (b.height() * 0.5);
                for db in [-12.0, 0.0, 12.0] {
                    p.line_segment([Pos2::new(b.min.x, y(db)), Pos2::new(b.max.x, y(db))], stroke(1.0, faint));
                }
                let pts: Vec<Pos2> = (0..=100)
                    .map(|i| {
                        let hz = 20.0 * 1000f32.powf(i as f32 / 100.0);
                        let g: f32 = f.iter().map(|f| f.magnitude(hz, rate)).product();
                        Pos2::new(b.min.x + b.width() * i as f32 / 100.0, y(20.0 * g.max(1e-4).log10()))
                    })
                    .collect();
                area(&p, &pts, y(0.0), col.gamma_multiply(0.2));
                line(&p, pts, 2.4, col);
            }
            FxKind::Compressor => {
                let p = self.plate(b);
                // what goes in against what comes out, 60 dB each way
                let t = dynamics::threshold_db(v(self, comp::THRESH));
                let r = v(self, comp::RATIO);
                let y = |db: f32| b.max.y - (db + 60.0).clamp(0.0, 60.0) / 60.0 * b.height();
                let x = |db: f32| b.min.x + (db + 60.0) / 60.0 * b.width();
                p.line_segment([b.left_bottom(), b.right_top()], stroke(1.0, faint));
                p.line_segment([Pos2::new(x(t), b.min.y), Pos2::new(x(t), b.max.y)], stroke(1.0, faint));
                let below = if v(self, comp::MULTI) > 0.5 { v(self, comp::BELOW) } else { 0.0 };
                let out = |i: f32| if i > t { t + (i - t) * (1.0 - r) } else { i + (t - i).min(24.0) * below * 0.5 };
                let pts = (0..=60).map(|i| Pos2::new(x(i as f32 - 60.0), y(out(i as f32 - 60.0)))).collect();
                line(&p, pts, 2.4, col);
            }
            FxKind::Delay => {
                let p = self.plate(b);
                let tempo = 120.0;
                let sync = v(self, delay::SYNC) > 0.5;
                let link = v(self, delay::LINK) > 0.5;
                let secs = |k: &Self, t: usize, off: usize| (if sync { crate::fx::time::echo_beats(v(k, t)) * 60.0 / tempo } else { v(k, t) }) * v(k, off);
                let l = secs(self, delay::LEFT, delay::OFF_L);
                let rr = if link { l } else { secs(self, delay::RIGHT, delay::OFF_R) };
                let feed = v(self, delay::FEED) / 100.0;
                let ping = v(self, delay::MODE).round() as usize == 1;
                p.line_segment([b.left_center(), b.right_center()], stroke(1.0, faint));
                let span = 2.0;
                for (side, t) in [(-1.0f32, l), (1.0, rr)] {
                    if t < 0.004 {
                        continue;
                    }
                    let (mut at, mut a, mut n) = (t, 1.0f32, 0);
                    while at < span && a > 0.02 && n < 200 {
                        let up = if ping && n % 2 == 1 { -side } else { side };
                        let x = b.min.x + 6.0 + (b.width() - 12.0) * at / span;
                        p.line_segment([Pos2::new(x, b.center().y), Pos2::new(x, b.center().y + up * a * (b.height() * 0.5 - 8.0))], stroke(2.6, col));
                        at += t;
                        a *= feed;
                        n += 1;
                    }
                }
            }
            FxKind::Reverb => {
                let p = self.plate(b);
                let t = space::rt60(ReverbKind::at(v(self, reverb::KIND)), v(self, reverb::SIZE), v(self, reverb::DECAY));
                let pre = v(self, reverb::PRE);
                let n = 66;
                for i in 0..n {
                    let at = i as f32 / n as f32 * 5.0 - pre;
                    if at < 0.0 {
                        continue;
                    }
                    // in dB, so long tails can be told apart
                    let db = -60.0 * at / t.max(0.05);
                    let h = ((db + 60.0) / 60.0).max(0.0) * (0.8 + 0.2 * ((i * 7919) % 13) as f32 / 13.0);
                    let x = b.min.x + 4.0 + 3.0 * i as f32;
                    p.line_segment([Pos2::new(x, b.max.y - 6.0), Pos2::new(x, b.max.y - 6.0 - h * (b.height() - 16.0))], stroke(1.8, col));
                }
                fit(&p, b.right_top() + Vec2::new(-34.0, 13.0), &if t > 60.0 { "forever".to_string() } else { format!("{t:.1} s") }, 12.5, col, 60.0, false);
            }
            FxKind::Convolve => {
                let name = if m.impulse.is_empty() { "Hall".to_string() } else { m.impulse.title() };
                let r = Rect::from_min_size(b.min, Vec2::new(b.width(), 26.0));
                let resp = self.ui.interact(r, self.ui.id().with(("impulse", uid)), Sense::click());
                self.pick_face(&resp, r, &name, true);
                if resp.clicked() {
                    let set = move |s: Source| {
                        move |k: &mut Kit| {
                            k.edit(|p| {
                                if let Some(m) = p.module_mut(uid) {
                                    m.impulse = s.clone();
                                }
                            })
                        }
                    };
                    let mut items = vec![Item::new("Hall", set(Source::default())).group("Padisah").on(m.impulse.is_empty())];
                    for (g, path) in library::shelf("Impulses") {
                        items.push(Item::new(Source::named(path.clone()).title(), set(Source::named(path))).group(g));
                    }
                    items.push(Item::new("Open a file", move |k| k.browse_for(Want::Impulse(uid))).group("From disk"));
                    self.open_menu(r, items);
                }
                let p = self.plate(Rect::from_min_max(b.min + Vec2::new(0.0, 32.0), b.max));
                let len = v(self, conv::SIZE) / 100.0;
                let fall = v(self, conv::DECAY).min(3.0 * len);
                for i in 0..66 {
                    let t = i as f32 / 66.0 * 4.0;
                    let h = (-3.0 * t / fall.max(0.02)).exp() * (0.55 + 0.45 * ((i * 7919) % 17) as f32 / 17.0);
                    let x = b.min.x + 4.0 + 3.0 * i as f32;
                    let mid = b.center().y + 16.0;
                    p.line_segment([Pos2::new(x, mid - h * 30.0), Pos2::new(x, mid + h * 30.0)], stroke(1.8, col));
                }
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_inside_splitters_are_indented() {
        let mut p = crate::patch::Patch::default();
        let a = p.add_fx(0, FxKind::SplitLMH);
        for k in [FxKind::Eq, FxKind::SplitMS, FxKind::Reverb, FxKind::Delay, FxKind::Chorus] {
            p.add_fx(0, k);
        }
        p.module_mut(a).unwrap().branches = [1, 2, 0];
        p.racks[0][2].branches = [1, 0, 0];
        let mut d = Vec::new();
        depths(&p.racks[0], 0, &mut d);
        assert_eq!(d, [0, 1, 1, 2, 0, 0]);
    }
}
