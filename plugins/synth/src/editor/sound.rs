//! The first page: oscillators, filters, envelopes, LFOs.

use super::curves;
use super::kit::{area, at, fit, fit_left, line, Kit};
use super::menu::Item;
use super::Want;
use crate::engine::filter::{response, FilterSet};
use crate::names::*;
use crate::patch::{Curve, Dest, Multi, Source, Src};
use crate::spec::{self, e, f, l, n, o, r, s, LFOS, NOISE, OSCS, SUB};
use crate::{instruments, library, wave};
use padisah_fx_ui::egui::{CursorIcon, Pos2, Rect, Sense, Vec2};
use padisah_fx_ui::{mix, stroke};

const P: fn(usize) -> Dest = Dest::Param;

impl Kit<'_> {
    pub fn sound(&mut self) {
        for i in 0..OSCS {
            self.oscillator(i, at(20.0 + i as f32 * 304.0, 56.0, 292.0, 288.0));
        }
        self.noise(at(932.0, 56.0, 248.0, 139.0));
        self.sub(at(932.0, 205.0, 248.0, 139.0));
        self.filter(0, at(20.0, 354.0, 230.0, 254.0));
        self.filter(1, at(262.0, 354.0, 230.0, 254.0));
        self.envelopes(at(504.0, 354.0, 332.0, 254.0));
        self.lfos(at(848.0, 354.0, 332.0, 254.0));
    }

    // ------------------------------------------------------- oscillators

    fn oscillator(&mut self, i: usize, b: Rect) {
        let (x, y, w) = (b.min.x, b.min.y, b.width());
        self.panel(b);
        let d = |k: usize| P(spec::osc(i, k));
        let kind = OscKind::at(self.val(spec::osc(i, o::KIND)));
        self.heading(d(o::ON), ["A", "B", "C"][i], Pos2::new(x + 12.0, y + 21.0), true);
        self.pick(d(o::KIND), at(x + 52.0, y + 9.0, 112.0, 24.0));
        if self.button(("more", i), at(x + 168.0, y + 9.0, 46.0, 24.0), "More", false) {
            self.more_osc(i, kind);
        }
        self.pick(P(spec::route(i, r::TO)), at(x + w - 79.0, y + 9.0, 69.0, 24.0));
        let screen = at(x + 12.0, y + 40.0, w - 24.0, 92.0);
        match kind {
            OscKind::Wavetable => self.table_screen(i, screen),
            _ => self.sample_screen(i, screen, kind),
        }
        self.osc_name(i, kind, at(screen.min.x + 4.0, screen.min.y + 4.0, screen.width() - 8.0, 20.0));

        let knob = |k: usize| Pos2::new(x + 12.0 + 26.8 + 53.6 * k as f32, y + 160.0);
        let dia = 42.0;
        match kind {
            OscKind::Wavetable => {
                self.knob(d(o::POS), "Position", knob(0), dia);
                self.warp(i, o::WARP1, o::AMT1, "Warp 1", knob(1), dia);
                self.warp(i, o::WARP2, o::AMT2, "Warp 2", knob(2), dia);
                self.knob(d(o::DETUNE), "Detune", knob(3), dia);
            }
            OscKind::Sample | OscKind::Multisample => {
                if kind == OscKind::Sample {
                    self.knob(d(o::START), "Start", knob(0), dia);
                } else {
                    self.knob(d(o::RAND), "Random", knob(0), dia);
                }
                self.warp(i, o::WARP1, o::AMT1, "Warp 1", knob(1), dia);
                self.warp(i, o::WARP2, o::AMT2, "Warp 2", knob(2), dia);
                self.knob(d(o::DETUNE), "Detune", knob(3), dia);
            }
            OscKind::Granular => {
                self.knob(d(o::SCAN_POS), "Position", knob(0), dia);
                self.knob(d(o::DENSITY), "Density", knob(1), dia);
                self.knob(d(o::GRAIN), "Length", knob(2), dia);
                self.knob(d(o::SCAN), "Scan", knob(3), dia);
            }
            OscKind::Spectral => {
                self.knob(d(o::SCAN_POS), "Position", knob(0), dia);
                self.knob(d(o::SCAN), "Scan", knob(1), dia);
                self.warp(i, o::WARP1, o::AMT1, "Warp 1", knob(2), dia);
                self.warp(i, o::WARP2, o::AMT2, "Warp 2", knob(3), dia);
            }
        }
        self.knob(d(o::LEVEL), "Level", knob(4), dia);

        let a = |k: usize| at(x + 12.0 + 68.0 * k as f32, y + 207.0, 64.0, 34.0);
        self.num(d(o::OCT), "Octave", a(0));
        self.num(d(o::SEMI), "Semi", a(1));
        self.num(d(o::FINE), "Fine", a(2));
        self.num(d(o::PAN), "Pan", a(3));
        let c = |k: usize| at(x + 12.0 + 54.2 * k as f32, y + 245.0, 51.2, 34.0);
        self.num(d(o::UNISON), "Unison", c(0));
        if kind == OscKind::Spectral {
            self.num(d(o::DETUNE), "Detune", c(1));
        } else {
            self.num(d(o::BLEND), "Blend", c(1));
        }
        self.num(d(o::WIDTH), "Width", c(2));
        match kind {
            OscKind::Wavetable => {
                self.num(d(o::PHASE), "Phase", c(3));
                self.num(d(o::RAND), "Random", c(4));
            }
            OscKind::Granular => {
                self.num(d(o::R_OFFSET), "Scatter", c(3));
                self.num(d(o::DETUNE), "Detune", c(4));
            }
            OscKind::Spectral => {
                self.num(d(o::FREQ_LO), "Low cut", c(3));
                self.num(d(o::FREQ_HI), "High cut", c(4));
            }
            OscKind::Sample => {
                self.num(d(o::LOOP_START), "Loop in", c(3));
                self.num(d(o::LOOP_END), "Loop out", c(4));
            }
            OscKind::Multisample => {
                self.num(d(o::COARSE), "Coarse", c(3));
                self.num(d(o::RANGE), "Range", c(4));
            }
        }
    }

    /// An amount knob whose name is the kind of warp; click the name to
    /// change it.
    fn warp(&mut self, i: usize, kind: usize, amount: usize, none: &str, c: Pos2, dia: f32) {
        let k = P(spec::osc(i, kind));
        let w = Warp::at(self.value(k));
        let label = if w == Warp::Off { none } else { w.show() };
        self.knob(P(spec::osc(i, amount)), label, c, dia);
        let r = Rect::from_center_size(Pos2::new(c.x, c.y + dia * 0.5 + 12.0), Vec2::new(52.0, 15.0));
        let resp = self.ui.interact(r, self.ui.id().with(("warp", i, kind)), Sense::click());
        if resp.hovered() {
            self.ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            self.paint().line_segment([r.left_bottom() + Vec2::new(4.0, 0.0), r.right_bottom() - Vec2::new(4.0, 0.0)], stroke(1.4, self.pal.type_));
            self.s.tip = Some((r.left_top() - Vec2::new(0.0, dia + 26.0), format!("{none}: {}", w.show())));
        }
        if resp.clicked() {
            let items = self.choices(k);
            self.open_menu(r, items);
        }
    }

    /// The name of what an oscillator plays, over its screen.
    fn osc_name(&mut self, i: usize, kind: OscKind, b: Rect) {
        let name = match kind {
            OscKind::Wavetable => self.patch.waves[i].title(),
            OscKind::Multisample => Source::named(self.patch.multis[i].path.clone()).title(),
            _ => self.patch.samples[i].title(),
        };
        let gone = match kind {
            OscKind::Wavetable => self.live.missing.contains(&self.patch.waves[i].path),
            OscKind::Multisample => self.live.missing.contains(&self.patch.multis[i].path),
            _ => self.live.missing.contains(&self.patch.samples[i].path),
        };
        let name = if name.is_empty() { "Choose a sound".to_string() } else { name };
        let resp = self.ui.interact(b, self.ui.id().with(("osc-name", i)), Sense::click());
        let p = self.paint();
        let col = if resp.hovered() { self.pal.paper } else { mix(self.pal.type_, self.pal.paper, 0.8) };
        fit_left(&p, Pos2::new(b.min.x + 5.0, b.center().y), &name, 13.0, col, b.width() - if gone { 80.0 } else { 12.0 });
        if gone {
            fit(&p, Pos2::new(b.max.x - 34.0, b.center().y), "stand-in", 11.5, mix(self.pal.type_, self.pal.paper, 0.6), 60.0, false);
        }
        if resp.hovered() {
            self.ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            if gone {
                self.s.hint = "The file isn't on this computer. Something close plays instead; Browse can point the synth at your Serum folder.";
            }
        }
        if resp.clicked() {
            let items = self.osc_sources(i, kind);
            self.open_menu(b, items);
        }
    }

    fn osc_sources(&self, i: usize, kind: OscKind) -> Vec<Item> {
        let mut v = Vec::new();
        match kind {
            OscKind::Wavetable => {
                let now = self.patch.waves[i].path.clone();
                for n in wave::own_names() {
                    let path = format!("own:{n}");
                    v.push(Item::new(n, move |k| k.edit(|p| p.waves[i] = Source::named(path.clone()))).group("Padisah").on(now == format!("own:{n}")));
                }
                for (g, path) in library::shelf("Tables") {
                    let on = now == path;
                    v.push(Item::new(Source::named(path.clone()).title(), move |k| k.edit(|p| p.waves[i] = Source::named(path.clone()))).group(g).on(on));
                }
                v.push(Item::new("Open a file", move |k| k.browse_for(Want::Table(i))).group("From disk"));
            }
            OscKind::Multisample => {
                let now = self.patch.multis[i].path.clone();
                for n in instruments::SETS {
                    let path = format!("own:{n}");
                    let on = now == path;
                    v.push(Item::new(*n, move |k| k.edit(|p| p.multis[i] = Multi { path: path.clone(), ..Multi::default() })).group("Padisah").on(on));
                }
                for (g, path) in library::shelf("Multisamples") {
                    let on = now == path;
                    v.push(Item::new(Source::named(path.clone()).title(), move |k| k.edit(|p| p.multis[i] = Multi { path: path.clone(), ..Multi::default() })).group(g).on(on));
                }
                v.push(Item::new("Open an SFZ file", move |k| k.browse_for(Want::Set(i))).group("From disk"));
            }
            _ => {
                let now = self.patch.samples[i].path.clone();
                for n in instruments::SETS.iter().chain(instruments::NOISES) {
                    let path = format!("own:{n}");
                    let on = now == path;
                    v.push(Item::new(*n, move |k| k.edit(|p| p.samples[i] = Source::named(path.clone()))).group("Padisah").on(on));
                }
                v.push(Item::new("Open a file", move |k| k.browse_for(Want::Sample(i))).group("From disk"));
            }
        }
        v
    }

    /// The frames of a table, one behind the other, the playing one in front.
    fn table_screen(&mut self, i: usize, b: Rect) {
        let p = self.plate(b);
        let pal = self.pal;
        let Some(t) = self.live.tables[i].clone() else { return };
        let on = self.val(spec::osc(i, o::ON)) > 0.5;
        let key = std::sync::Arc::as_ptr(&t) as usize;
        if self.s.outlines[i].0 != key {
            let n = t.frames.min(26);
            let list = (0..n).map(|k| t.outline(if n > 1 { k * (t.frames - 1) / (n - 1) } else { 0 }, 90)).collect();
            self.s.outlines[i] = (key, list);
        }
        let d = P(spec::osc(i, o::POS));
        let pos = self.live.targets.iter().position(|x| P(*x) == d).map_or(self.norm(d), |k| crate::link::take(&self.p.link.seen.moved[k])) * 256.0;
        let list = &self.s.outlines[i].1;
        let n = list.len();
        let depth = if n > 1 { Vec2::new(46.0, -22.0) } else { Vec2::ZERO };
        let base = Rect::from_min_size(Pos2::new(b.min.x + 12.0, b.min.y + 49.0), Vec2::new(b.width() - 24.0 - depth.x, 32.0));
        let front = if on { pal.paper } else { mix(pal.type_, pal.paper, 0.45) };
        for (k, f) in list.iter().enumerate().rev() {
            let z = if n > 1 { k as f32 / (n - 1) as f32 } else { 0.0 };
            curves::wave(&p, base.translate(depth * z), f, 1.0, mix(pal.type_, front, 0.42 - 0.2 * z));
        }
        // table positions run 1..=256 over the whole table
        let z = if t.frames > 1 { ((pos - 1.0) / 255.0).clamp(0.0, 1.0) } else { 0.0 };
        let now = t.outline((z * (t.frames - 1) as f32).round() as usize, 160);
        let r = base.translate(depth * z);
        let pts: Vec<Pos2> = now.iter().enumerate().map(|(i, v)| Pos2::new(r.min.x + r.width() * i as f32 / 159.0, r.center().y - r.height() * 0.5 * v.clamp(-1.1, 1.1))).collect();
        area(&p, &pts, r.center().y, front.gamma_multiply(0.25));
        line(&p, pts, 2.2, front);
        let resp = self.ui.interact(Rect::from_min_max(b.min + Vec2::new(0.0, 24.0), b.max), self.ui.id().with(("table", i)), Sense::click_and_drag());
        self.handle(&resp, d, 0.006);
        self.s.osc_rects.get_or_insert([Rect::NOTHING; 3])[i] = b;
    }

    fn sample_screen(&mut self, i: usize, b: Rect, kind: OscKind) {
        let p = self.plate(b);
        let pal = self.pal;
        self.s.osc_rects.get_or_insert([Rect::NOTHING; 3])[i] = b;
        let inner = Rect::from_min_max(b.min + Vec2::new(8.0, 26.0), b.max - Vec2::new(8.0, 6.0));
        if kind == OscKind::Multisample {
            let Some(set) = self.live.sets[i].clone() else { return };
            // the regions over the keyboard
            for r in &set.regions {
                let x = |k: f32| inner.min.x + inner.width() * (k / 128.0);
                let y = |v: f32| inner.max.y - inner.height() * (v / 128.0);
                let cell = Rect::from_min_max(Pos2::new(x(r.keys.0), y(r.velocities.1 + 1.0)), Pos2::new(x(r.keys.1 + 1.0), y(r.velocities.0))).shrink(0.7);
                p.rect_filled(cell, 2.0, pal.paper.gamma_multiply(0.45));
            }
            return;
        }
        let Some(smp) = self.live.samples[i].clone() else {
            fit(&p, b.center(), "Click the name or drop a file here", 13.0, mix(pal.type_, pal.paper, 0.6), b.width(), false);
            return;
        };
        let key = std::sync::Arc::as_ptr(&smp) as usize;
        if self.s.outlines[i].0 != key {
            let mut o = smp.outline(inner.width() as usize / 2);
            let top = o.iter().fold(1e-4f32, |m, v| m.max(*v));
            o.iter_mut().for_each(|v| *v /= top);
            self.s.outlines[i] = (key, vec![o]);
        }
        let v = |k: usize| self.val(spec::osc(i, k)) / 100.0;
        let (start, end) = (v(o::START), v(o::END));
        let list = &self.s.outlines[i].1[0];
        for (k, a) in list.iter().enumerate() {
            let t = k as f32 / list.len() as f32;
            let x = inner.min.x + 2.0 * k as f32 + 0.5;
            let h = (inner.height() * 0.5 * a).max(0.6);
            let col = if t >= start && t <= end { pal.paper } else { pal.paper.gamma_multiply(0.3) };
            p.line_segment([Pos2::new(x, inner.center().y - h), Pos2::new(x, inner.center().y + h)], stroke(1.3, col));
        }
        let x = |t: f32| inner.min.x + inner.width() * t;
        if kind == OscKind::Sample && self.val(spec::osc(i, o::LOOP)) > 0.5 {
            for t in [v(o::LOOP_START), v(o::LOOP_END)] {
                p.line_segment([Pos2::new(x(t), inner.min.y), Pos2::new(x(t), inner.max.y)], stroke(1.6, pal.ink));
            }
        }
        let head = self.s.glimpse.osc[i];
        if (0.0..=1.0).contains(&head) && self.s.glimpse.voices > 0 {
            p.line_segment([Pos2::new(x(head), inner.min.y), Pos2::new(x(head), inner.max.y)], stroke(2.0, pal.ink));
        }
        let d = P(spec::osc(i, if kind == OscKind::Sample { o::START } else { o::SCAN_POS }));
        if kind != OscKind::Sample {
            let t = self.norm(d);
            p.line_segment([Pos2::new(x(t), inner.min.y), Pos2::new(x(t), inner.max.y)], stroke(2.0, pal.paper));
        }
        let resp = self.ui.interact(inner, self.ui.id().with(("sample", i)), Sense::click_and_drag());
        if resp.drag_started() {
            self.begin(d);
        }
        if resp.dragged() || resp.clicked() {
            if let Some(q) = resp.interact_pointer_pos() {
                let t = ((q.x - inner.min.x) / inner.width()).clamp(0.0, 1.0);
                if resp.clicked() {
                    self.begin(d);
                }
                self.turn(d, t);
                if resp.clicked() {
                    self.end(d);
                }
            }
        }
        if resp.drag_stopped() {
            self.end(d);
        }
    }

    /// Everything the panel has no room for.
    fn more_osc(&mut self, i: usize, kind: OscKind) {
        let mut list = vec![o::MODE, o::STACK, o::RANGE, o::COARSE, o::HZ, o::TRACK, o::VAR1, o::VAR2, o::SPREAD1, o::SPREAD2, o::UNI_START];
        match kind {
            OscKind::Wavetable => list.extend([o::SPAN, o::SMOOTH]),
            OscKind::Sample => list.extend([o::START, o::END, o::REVERSE, o::LOOP, o::LOOP_START, o::LOOP_END, o::LOOP_FADE, o::RAND, o::SPAN]),
            OscKind::Multisample => list.extend([o::START]),
            OscKind::Granular => list.extend([o::WARP1, o::AMT1, o::WARP2, o::AMT2, o::START, o::END, o::SCAN_KEY, o::WINDOW, o::WINDOW_AMT, o::WINDOW_SKEW, o::R_DIR, o::R_PITCH, o::R_LENGTH, o::R_PAN, o::R_GAIN, o::SPAN]),
            OscKind::Spectral => list.extend([o::BLEND, o::SPAN, o::START, o::END, o::REVERSE, o::LOOP, o::LOOP_START, o::LOOP_END, o::LOOP_FADE, o::SCAN_KEY, o::BAND_SOFT, o::BAND_LATE, o::SFLT_SHIFT, o::SFLT_MIX]),
        }
        let mut items: Vec<(Dest, String)> = list.into_iter().map(|k| (P(spec::osc(i, k)), short(spec::osc(i, k)))).collect();
        items.extend([r::BALANCE, r::BUS1, r::BUS2].map(|k| (P(spec::route(i, k)), short(spec::route(i, k)))));
        // the drawn warps bring their curves
        let mut curves: Vec<_> = [o::WARP1, o::WARP2]
            .into_iter()
            .enumerate()
            .filter(|(_, w)| kind == OscKind::Wavetable && (Warp::Remap1..=Warp::Remap4).contains(&Warp::at(self.val(spec::osc(i, *w)))))
            .map(|(k, _)| (super::Drawn::Remap(i, k), format!("Remap curve of warp {}", k + 1)))
            .collect();
        if kind == OscKind::Spectral {
            curves.push((super::Drawn::Mask(i), "Filter, 20 Hz to 20 kHz".into()));
        }
        self.s.sheet = Some(super::Sheet::new(format!("Oscillator {}", ["A", "B", "C"][i]), items).with(curves));
    }

    // ------------------------------------------------------ noise and sub

    fn noise(&mut self, b: Rect) {
        let (x, y, w) = (b.min.x, b.min.y, b.width());
        self.panel(b);
        let d = |k: usize| P(NOISE + k);
        self.heading(d(n::ON), "Noise", Pos2::new(x + 12.0, y + 21.0), false);
        let kind = NoiseKind::at(self.val(NOISE + n::KIND));
        let name = if kind == NoiseKind::Sample { self.patch.noise.title() } else { kind.show().to_string() };
        let r0 = at(x + 86.0, y + 9.0, w - 96.0, 24.0);
        let resp = self.ui.interact(r0, self.ui.id().with("noise-name"), Sense::click());
        self.pick_face(&resp, r0, &name, false);
        if resp.clicked() {
            let mut v = Vec::new();
            for k in NoiseKind::ALL.iter().filter(|k| **k != NoiseKind::Sample) {
                v.push(Item::new(k.show(), move |q| q.put(P(NOISE + n::KIND), k.index() as f32)).group("Made here").on(*k == kind));
            }
            let set = |path: String| {
                move |k: &mut Kit| {
                    k.edit(|p| p.noise = Source::named(path.clone()));
                    k.put(P(NOISE + n::KIND), NoiseKind::Sample.index() as f32);
                }
            };
            let now = self.patch.noise.path.clone();
            for name in instruments::NOISES {
                let path = format!("own:{name}");
                let on = kind == NoiseKind::Sample && now == path;
                v.push(Item::new(*name, set(path)).group("Recorded").on(on));
            }
            for (g, path) in library::shelf("Noises") {
                let on = kind == NoiseKind::Sample && now == path;
                v.push(Item::new(Source::named(path.clone()).title(), set(path)).group(g).on(on));
            }
            v.push(Item::new("Open a file", |k| k.browse_for(Want::Noise)).group("From disk"));
            self.open_menu(r0, v);
        }
        for (k, (f, label)) in [(n::LEVEL, "Level"), (n::COLOR, "Colour"), (n::PAN, "Pan"), (n::FINE, "Pitch")].into_iter().enumerate() {
            self.knob(d(f), label, Pos2::new(x + 34.0 + 60.0 * k as f32, y + 64.0), 38.0);
        }
        self.switch(d(n::TRACK), "Follow keys", Pos2::new(x + 12.0, y + 119.0));
        self.switch(d(n::ONE_SHOT), "Once", Pos2::new(x + 106.0, y + 119.0));
        self.pick(P(spec::route(3, r::TO)), at(x + w - 79.0, y + 107.0, 69.0, 24.0));
    }

    fn sub(&mut self, b: Rect) {
        let (x, y, w) = (b.min.x, b.min.y, b.width());
        self.panel(b);
        let d = |k: usize| P(SUB + k);
        self.heading(d(s::ON), "Sub", Pos2::new(x + 12.0, y + 21.0), false);
        self.pick(d(s::SHAPE), at(x + 86.0, y + 9.0, w - 96.0, 24.0));
        for (k, (f, label)) in [(s::LEVEL, "Level"), (s::OCT, "Octave"), (s::PAN, "Pan"), (s::COARSE, "Coarse")].into_iter().enumerate() {
            self.knob(d(f), label, Pos2::new(x + 34.0 + 60.0 * k as f32, y + 64.0), 38.0);
        }
        self.switch(d(s::TRACK), "Follow keys", Pos2::new(x + 12.0, y + 119.0));
        self.pick(P(spec::route(4, r::TO)), at(x + w - 79.0, y + 107.0, 69.0, 24.0));
    }

    // ------------------------------------------------------------ filters

    /// Where the matrix has a parameter right now.
    fn live_value(&self, i: usize) -> f32 {
        match self.live.targets.iter().position(|t| *t == i) {
            Some(k) => spec::specs()[i].value(crate::link::take(&self.p.link.seen.moved[k])),
            None => self.val(i),
        }
    }

    fn filter(&mut self, i: usize, b: Rect) {
        let (x, y, w) = (b.min.x, b.min.y, b.width());
        self.panel(b);
        let d = |k: usize| P(spec::filter(i, k));
        let on = self.heading(d(f::ON), ["Filter 1", "Filter 2"][i], Pos2::new(x + 12.0, y + 21.0), false);
        self.pick(d(f::KIND), at(x + 98.0, y + 9.0, w - 108.0, 24.0));
        let screen = at(x + 12.0, y + 40.0, w - 24.0, 100.0);
        let kind = FilterKind::at(self.val(spec::filter(i, f::KIND)));
        let live = |k: usize| self.live_value(spec::filter(i, k));
        let set = FilterSet { kind, hz: [spec::cutoff_hz(live(f::CUTOFF)); 2], reso: live(f::RESO) / 100.0, drive: 0.0, var: live(f::VAR) / 100.0, mix: 1.0, level: 1.0 };
        let cut = live(f::CUTOFF);
        self.response(("filter", i), screen, &set, on);
        // drag the picture: cutoff sideways, resonance up and down
        let resp = self.ui.interact(screen, self.ui.id().with(("filter-screen", i)), Sense::click_and_drag());
        let (c, q) = (d(f::CUTOFF), d(f::RESO));
        if resp.drag_started() {
            self.begin(c);
            self.begin(q);
        }
        if resp.dragged() {
            let m = resp.drag_delta();
            // the picture spans ten octaves of the knob's eleven and a bit
            self.turn(c, self.norm(c) + m.x / screen.width() * 0.875);
            self.turn(q, self.norm(q) - m.y / 120.0);
        }
        if resp.drag_stopped() {
            self.end(c);
            self.end(q);
        }
        if resp.hovered() || resp.dragged() {
            self.ui.ctx().set_cursor_icon(CursorIcon::Move);
            self.s.tip = Some((Pos2::new(screen.min.x + 8.0, screen.min.y + 6.0), spec::specs()[spec::filter(i, f::CUTOFF)].format(cut)));
        }
        let c = |k: usize| Pos2::new(x + 12.0 + 20.6 + 41.2 * k as f32, y + 167.0);
        for (k, (field, label)) in [(f::CUTOFF, "Cutoff"), (f::RESO, "Reso"), (f::DRIVE, "Drive"), (f::VAR, kind.var_name()), (f::MIX, "Mix")].into_iter().enumerate() {
            self.knob(d(field), label, c(k), 35.0);
        }
        self.num(d(f::LEVEL), "Level", at(x + 12.0, y + 210.0, 48.0, 34.0));
        self.num(d(f::PAN), "Spread", at(x + 63.0, y + 210.0, 42.0, 34.0));
        self.switch(d(f::TRACK), "Keys", Pos2::new(x + 110.0, y + 227.0));
        self.pick(P(spec::route(5 + i, r::TO)), at(x + w - 77.0, y + 215.0, 67.0, 24.0));
    }

    /// The gain of a filter over frequency.
    pub fn response(&mut self, id: (&'static str, usize), b: Rect, set: &FilterSet, on: bool) {
        let p = self.plate(b);
        let pal = self.pal;
        let key = (set.kind.index(), [set.hz[0], set.reso, set.var, set.mix].map(|v| (v * 2000.0) as i64));
        let slot = self.s.responses.entry(id).or_insert_with(|| ((usize::MAX, [0; 4]), Vec::new()));
        if slot.0 != key {
            slot.1.resize(110, 0.0);
            response(set, &mut slot.1);
            slot.0 = key;
        }
        let y = |db: f32| b.min.y + b.height() * (18.0 - db.clamp(-48.0, 24.0)) / 60.0;
        let faint = mix(pal.type_, pal.paper, 0.17);
        for hz in [100.0f32, 1000.0, 10000.0] {
            let x = b.min.x + b.width() * (hz / 20.0).log10() / 3.0;
            p.line_segment([Pos2::new(x, b.min.y), Pos2::new(x, b.max.y)], stroke(1.0, faint));
        }
        p.line_segment([Pos2::new(b.min.x, y(0.0)), Pos2::new(b.max.x, y(0.0))], stroke(1.0, faint));
        let col = if on { pal.paper } else { mix(pal.type_, pal.paper, 0.4) };
        let pts: Vec<Pos2> = slot.1.iter().enumerate().map(|(i, v)| Pos2::new(b.min.x + b.width() * i as f32 / 109.0, y(*v))).collect();
        area(&p, &pts, b.max.y, col.gamma_multiply(0.2));
        line(&p, pts, 2.4, col);
    }

    // ------------------------------------------------- envelopes and LFOs

    fn envelopes(&mut self, b: Rect) {
        let (x, y) = (b.min.x, b.min.y);
        self.panel(b);
        for i in 0..4 {
            let r = self.source(Src::env(i), &format!("Env {}", i + 1), at(x + 12.0 + 78.0 * i as f32, y + 10.0, 74.0, 22.0), self.s.env == i);
            if r.clicked() {
                self.s.env = i;
            }
            if r.hovered() {
                self.s.hint = "Click to edit, drag onto any knob to move it. Envelope 1 is the volume.";
            }
        }
        let i = self.s.env;
        let level = (i == 0 && self.s.glimpse.voices > 0).then_some(self.s.glimpse.amp);
        self.envelope(i, at(x + 12.0, y + 40.0, 308.0, 150.0), level);
        for (k, (f, label)) in [(e::ATTACK, "Attack"), (e::HOLD, "Hold"), (e::DECAY, "Decay"), (e::SUSTAIN, "Sustain"), (e::RELEASE, "Release")].into_iter().enumerate() {
            self.num(P(spec::env(i, f)), label, at(x + 12.0 + 62.0 * k as f32, y + 203.0, 60.0, 38.0));
        }
    }

    fn lfos(&mut self, b: Rect) {
        let (x, y) = (b.min.x, b.min.y);
        self.panel(b);
        self.title(Pos2::new(x + 12.0, y + 21.0), "LFO");
        for i in 0..LFOS {
            let r = self.source(Src::lfo(i), &format!("{}", i + 1), at(x + 48.0 + 27.4 * i as f32, y + 10.0, 25.6, 22.0), self.s.lfo == i);
            if r.clicked() {
                self.s.lfo = i;
            }
            if r.hovered() {
                self.s.hint = "Click to edit, drag onto any knob to move it.";
            }
        }
        let i = self.s.lfo;
        let d = |k: usize| P(spec::lfo(i, k));
        let kind = LfoKind::at(self.val(spec::lfo(i, l::KIND)));
        let screen = at(x + 12.0, y + 40.0, 308.0, 116.0);
        let head = self.s.glimpse.lfo[i];
        let head = (self.s.glimpse.voices > 0 && (0.0..=1.0).contains(&head)).then_some(head);
        match kind {
            LfoKind::Normal => {
                let c: Curve = self.patch.lfos[i].curve.clone();
                if let Some(c) = self.curve(&format!("lfo{i}"), screen, &c, (8, 4), head) {
                    self.edit(|p| p.lfos[i].curve = c);
                }
            }
            _ => self.lfo_picture(i, kind, screen, head),
        }
        self.pick(d(l::KIND), at(x + 12.0, y + 164.0, 100.0, 24.0));
        self.word_pick(d(l::MODE), Pos2::new(x + 118.0, y + 165.0), &["Free", "Retrig", "Once"], 12.5);
        if kind == LfoKind::Normal && self.button("shapes", at(x + 262.0, y + 164.0, 58.0, 24.0), "Shapes", false) {
            let items = crate::patch::shapes().into_iter().map(|(n, c)| Item::new(n, move |k| k.edit(|p| p.lfos[i].curve = c.clone()))).collect();
            self.open_menu(at(x + 262.0, y + 164.0, 58.0, 24.0), items);
        }
        for (k, (f, label)) in [(l::RATE, "Rate"), (l::PHASE, "Phase"), (l::DELAY, "Delay"), (l::RISE, "Rise"), (l::SMOOTH, "Smooth")].into_iter().enumerate() {
            self.num(d(f), label, at(x + 12.0 + 62.0 * k as f32, y + 194.0, 60.0, 34.0));
        }
        let mut sx = x + 12.0;
        for (f, label) in [(l::SYNC, "Sync"), (l::DOTTED, "Dotted"), (l::TRIPLET, "Triplet"), (l::X10, "x10"), (l::MONO, "Mono")] {
            sx = self.switch(d(f), label, Pos2::new(sx, y + 241.0)).rect.max.x + 6.0;
        }
    }

    /// The kinds of LFO that draw themselves.
    fn lfo_picture(&mut self, i: usize, kind: LfoKind, b: Rect, head: Option<f32>) {
        let p = self.plate(b);
        let pal = self.pal;
        let c = b.center();
        let size = b.height() * 0.42;
        let mut pts = Vec::new();
        match kind {
            LfoKind::Path => {
                let path = &self.patch.lfos[i].path;
                if path.len() > 1 {
                    pts.extend(path.iter().map(|q| c + Vec2::new((q[0] - 0.5) * 2.0 * size, (0.5 - q[1]) * 2.0 * size)));
                } else {
                    pts.extend((0..=60).map(|k| c + Vec2::angled((k as f32 / 60.0 - 0.25) * std::f32::consts::TAU) * size));
                }
                if let Some(h) = head {
                    let k = (h * (pts.len() - 1) as f32) as usize;
                    p.circle_filled(pts[k], 5.0, pal.ink);
                }
            }
            LfoKind::RandomSh => {
                let mut s = 7u32;
                for k in 0..12 {
                    s = s.wrapping_mul(1664525).wrapping_add(1013904223);
                    let y = c.y + (s as f32 / u32::MAX as f32 - 0.5) * 2.0 * size;
                    let w = b.width() / 12.0;
                    pts.push(Pos2::new(b.min.x + k as f32 * w, y));
                    pts.push(Pos2::new(b.min.x + (k + 1) as f32 * w, y));
                }
            }
            _ => {
                // the attractors themselves
                let (mut x, mut y, mut z) = (1.0f32, 1.0f32, 1.0f32);
                for k in 0..1500 {
                    let (dx, dy, dz, dt) = if kind == LfoKind::Lorenz { (10.0 * (y - x), x * (28.0 - z) - y, x * y - 2.667 * z, 0.008) } else { (-y - z, x + 0.2 * y, 0.2 + z * (x - 5.7), 0.04) };
                    x += dx * dt;
                    y += dy * dt;
                    z += dz * dt;
                    if k > 200 {
                        let q = if kind == LfoKind::Lorenz { Vec2::new(x / 20.0, (25.0 - z) / 25.0) } else { Vec2::new(x / 11.0, -y / 11.0) };
                        pts.push(c + Vec2::new(q.x * size * 1.6, q.y * size));
                    }
                }
            }
        }
        line(&p, pts, if matches!(kind, LfoKind::Lorenz | LfoKind::Rossler) { 1.0 } else { 2.2 }, pal.paper);
    }
}

/// A parameter's name without the section it is in.
pub fn short(i: usize) -> String {
    let n = &spec::specs()[i].name;
    let cut = ["A ", "B ", "C ", "Arp ", "Noise ", "Sub ", "Filter 1 ", "Filter 2 "].iter().find_map(|p| n.strip_prefix(p)).unwrap_or(n);
    let mut c = cut.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
