//! Padisah Synth's editor: one marigold poster with six pages. The macros,
//! the keyboard and the sources stay in sight on all of them, so anything
//! can be dragged onto any knob from anywhere. Drop a file on the window (or
//! paste its path) to open it: a Serum 2 preset, a table, a sample.

mod browse;
mod curves;
mod effects;
mod kit;
mod mascot;
mod matrix;
mod menu;
mod morph;
mod play;
mod sound;

pub use browse::Want;

use crate::engine::Glimpse;
use crate::link::{take, Live};
use crate::patch::{Curve, Dest, Patch, Src};
use crate::plugin::SynthParams;
use crate::program::Morph;
use crate::spec::{self, g, x, EXTRA, MACRO, MACROS};
use kit::{at, fit, line, Kit};
use nih_plug::prelude::{Editor, ParamSetter};
use nih_plug_egui::create_egui_editor;
use padisah_fx_ui::egui::{self, Align2, Color32, CursorIcon, Key, Pos2, Rect, Response, Sense, Vec2};
use padisah_fx_ui::family::{BONE, INK, MARIGOLD};
use padisah_fx_ui::{approach, bold, mix, sans, stroke};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;

pub const WIDTH: u32 = 1200;
pub const HEIGHT: u32 = 780;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Sound,
    Effects,
    Matrix,
    Play,
    Morph,
    Browse,
}

impl Tab {
    const ALL: [Tab; 6] = [Tab::Sound, Tab::Effects, Tab::Matrix, Tab::Play, Tab::Morph, Tab::Browse];
}

/// A curve of the patch that can be drawn by hand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drawn {
    /// An oscillator's remap warp: which one, and its first or second warp.
    Remap(usize, usize),
    /// The spectral filter of an oscillator.
    Mask(usize),
    /// The X-shaper of an effect, start and end.
    Shaper(u32, usize),
    Velocity,
    Keys,
    /// How a matrix line answers its source, or its second source.
    Shape(usize),
    AuxShape(usize),
}

/// What became of a line being typed.
enum Entry {
    Open,
    Done,
    Dropped,
}

/// The card with everything a panel has no room for.
pub struct Sheet {
    pub title: String,
    pub items: Vec<(Dest, String)>,
    pub curves: Vec<(Drawn, String)>,
    /// How high it turned out, for placing it.
    tall: f32,
    /// Opened in this very frame: the click that did it doesn't close it.
    fresh: bool,
}

impl Sheet {
    pub fn new(title: impl Into<String>, items: Vec<(Dest, String)>) -> Self {
        Self { title: title.into(), items, curves: Vec::new(), tall: 0.0, fresh: true }
    }
    pub fn with(mut self, curves: Vec<(Drawn, String)>) -> Self {
        self.curves = curves;
        self
    }
}

/// How an effect's picture was last drawn: what it shows, and the curve.
type Picture = ((usize, [i64; 4]), Vec<f32>);

/// Everything the editor remembers between frames.
#[derive(Default)]
pub struct View {
    pub tab: Tab,
    patch: Arc<Patch>,
    live: Arc<Live>,
    seen: Option<(u64, u64)>,

    /// The source being dragged, and where from.
    pub carry: Option<Src>,
    pub carry_from: Pos2,
    pub menu: Option<menu::Menu>,
    pub sheet: Option<Sheet>,
    /// Matrix lines by what they move, and the sources in use.
    pub mods: HashMap<Dest, Vec<usize>>,
    pub used: HashSet<Src>,

    pub note: Option<(String, f64)>,
    pub tip: Option<(Pos2, String)>,
    pub hint: &'static str,
    pub grip: Option<(egui::Id, curves::Grip)>,
    pub osc_rects: Option<[Rect; 3]>,
    pub outlines: [(usize, Vec<Vec<f32>>); 3],
    pub responses: HashMap<(&'static str, usize), Picture>,
    pub glimpse: Glimpse,
    pub env: usize,
    pub lfo: usize,
    pub rack: usize,
    /// Heights of the effect cards, by effect.
    pub cards: HashMap<u32, f32>,
    /// The effect to scroll to.
    pub show_fx: Option<u32>,
    /// The routing panel shows who plays instead of where it goes.
    pub keys: bool,
    /// The effect being moved to another place in its rack.
    pub moving: Option<u32>,
    pub browser: browse::Browser,
    pub morph: morph::Morph,
    /// The corners of the morph pad, ready to mix, and where the knobs
    /// are with them.
    corners: Option<Morph>,
    pub mixed: Option<(Vec<f32>, [f32; 5])>,
    tweak: mascot::Tweak,

    /// A name being typed: which macro, and the text so far.
    naming: Option<(usize, String)>,
    /// A value being typed: of what, where, and the text so far.
    pub asking: Option<(Dest, Rect, String)>,
    peak: [f32; 2],
    scope: Vec<f32>,
    /// The key the mouse holds down.
    key: Option<usize>,
    #[cfg(feature = "standalone")]
    typed: [Option<usize>; 17],
    #[cfg(feature = "standalone")]
    octave: i32,

    undo: Vec<Arc<Patch>>,
    redo: Vec<Arc<Patch>>,
    /// The patch after the last finished change.
    snap: Option<Arc<Patch>>,
    touched: AtomicBool,
    touched_at: f64,
}

impl View {
    /// Notes that something was changed here, for the undo list.
    pub fn touch(&self) {
        self.touched.store(true, Relaxed);
    }

    fn refresh(&mut self, p: &SynthParams, dt: f32) {
        let now = (p.link.revision(), p.link.live_revision.load(Relaxed));
        if self.seen != Some(now) {
            self.seen = Some(now);
            self.live = p.link.live();
            self.patch = Arc::new(p.link.patch());
            self.corners = Morph::new(&self.patch);
            self.mods.clear();
            self.used.clear();
            for (i, s) in self.patch.slots.iter().enumerate().filter(|(_, s)| s.used()) {
                self.mods.entry(s.dest).or_default().push(i);
                self.used.insert(s.src);
                self.used.insert(s.aux);
            }
        }
        self.glimpse = p.link.seen.glimpse();
        for (v, now) in self.peak.iter_mut().zip(self.glimpse.peak) {
            // -48 dB at the left end
            let t = ((20.0 * now.max(1e-5).log10() + 48.0) / 48.0).clamp(0.0, 1.05);
            *v = if t > *v { t } else { *v + (t - *v) * approach(dt, 0.25) };
        }
    }
}

pub fn create(params: Arc<SynthParams>) -> Option<Box<dyn Editor>> {
    create_egui_editor(
        params.editor_state.clone(),
        View::default(),
        |ctx, view| {
            padisah_fx_ui::install(ctx);
            // the page and the undo list survive closing the window
            view.menu = None;
            view.carry = None;
            view.key = None;
            view.naming = None;
            view.asking = None;
            view.seen = None;
        },
        move |ctx, set, view| {
            let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.05);
            view.refresh(&params, dt);
            ctx.request_repaint();
            let pal = padisah_fx_ui::palette(ctx, MARIGOLD);
            egui::CentralPanel::default().frame(egui::Frame::NONE.fill(pal.paper)).show(ctx, |ui| poster(ui, set, &params, view, pal, dt));
        },
    )
}

fn poster(ui: &mut egui::Ui, set: &ParamSetter, p: &SynthParams, s: &mut View, pal: padisah_fx_ui::Palette, dt: f32) {
    // the scroll bars, which are egui's
    let v = ui.visuals_mut();
    v.extreme_bg_color = mix(pal.paper, pal.type_, 0.25);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
        w.fg_stroke.color = pal.type_;
        w.bg_fill = pal.type_;
    }
    let now = ui.input(|i| i.time);
    let (patch, live) = (s.patch.clone(), s.live.clone());
    s.hint = "";
    s.tip = None;
    if s.snap.is_none() {
        s.snap = Some(Arc::new(p.patch()));
        s.env = 0;
    }
    #[cfg(feature = "standalone")]
    if let Ok(t) = std::env::var("PFX_DEMO_PAGE") {
        // screenshots start on a page of their choice
        if now < 0.5 {
            s.tab = Tab::ALL.into_iter().find(|x| format!("{x:?}").eq_ignore_ascii_case(&t)).unwrap_or_default();
        }
    }
    let mut k = Kit { ui, set, p, s, pal, patch, live, dt, now, wheel: true };
    #[cfg(feature = "standalone")]
    if now < 0.5 && k.s.undo.is_empty() {
        if let Ok(f) = std::env::var("PFX_DEMO_PRESET") {
            // a file, or the name of one that ships with the synth
            match crate::presets::list().iter().find(|x| x.name == f) {
                Some(x) => k.load(x.patch()),
                None => k.open_file(std::path::Path::new(&f), None),
            }
        }
    }
    k.mix_corners();
    k.files();
    k.top();
    k.s.osc_rects = None;
    match k.s.tab {
        Tab::Sound => k.sound(),
        Tab::Effects => k.effects(),
        Tab::Matrix => k.matrix(),
        Tab::Play => k.play(),
        Tab::Morph => k.morph(),
        Tab::Browse => k.browse(),
    }
    k.macros();
    k.sources();
    k.wheels();
    k.keyboard();
    k.scope();
    k.mascot();
    k.foot();
    k.show_sheet();
    k.ask();
    k.show_menu();
    k.cable();
    k.show_tip();
    k.history();
}

impl Kit<'_> {
    /// Where the morph pad has the knobs.
    fn mix_corners(&mut self) {
        self.s.mixed = None;
        let Some(m) = &self.s.corners else { return };
        let at = |i: usize| self.moved(Dest::Param(EXTRA + i)).unwrap_or_else(|| self.norm(Dest::Param(EXTRA + i)));
        let w = m.weights(at(x::MORPH_X), at(x::MORPH_Y));
        if w[4] < 1.0 {
            let norm: Vec<f32> = self.p.list.iter().map(|p| p.value()).collect();
            let (mut to, mut values) = (norm.clone(), vec![0.0; norm.len()]);
            m.blend(&w, &norm, &mut to, &mut values);
            self.s.mixed = Some((to, w));
        }
    }

    // ---------------------------------------------------------------- top

    fn top(&mut self) {
        let pal = self.pal;
        let p = self.paint();
        p.text(Pos2::new(20.0, 27.0), Align2::LEFT_CENTER, "Padisah FX Synth", bold(21.0), pal.type_);
        let names = Tab::ALL.map(|t| format!("{t:?}"));
        let names: Vec<&str> = names.iter().map(|n| n.as_str()).collect();
        let now = Tab::ALL.iter().position(|t| *t == self.s.tab).unwrap_or(0);
        if let (Some(i), _) = self.words("tabs", Pos2::new(196.0, 14.0), &names, now, 15.0) {
            self.s.browser.leave();
            self.s.tab = Tab::ALL[i];
        }

        // the preset
        let b = at(574.0, 12.0, 270.0, 30.0);
        p.rect_filled(b, 15.0, pal.type_);
        for (r, d, name) in [(at(b.min.x, b.min.y, 30.0, 30.0), -1i32, "before"), (at(b.max.x - 30.0, b.min.y, 30.0, 30.0), 1, "after")] {
            let resp = self.ui.interact(r, self.ui.id().with(("step", name)), Sense::click());
            let c = r.center();
            let x = d as f32 * 3.5;
            let col = if resp.hovered() { pal.paper } else { mix(pal.type_, pal.paper, 0.7) };
            p.add(egui::Shape::line(vec![c + Vec2::new(-x, -6.0), c + Vec2::new(x, 0.0), c + Vec2::new(-x, 6.0)], stroke(2.4, col)));
            if resp.hovered() {
                self.ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                self.step_preset(d);
            }
        }
        let r = b.shrink2(Vec2::new(32.0, 0.0));
        let resp = self.ui.interact(r, self.ui.id().with("preset-name"), Sense::click());
        fit(&p, r.center(), &self.patch.name, 15.0, if resp.hovered() { Color32::WHITE } else { pal.paper }, r.width() - 8.0, true);
        if resp.hovered() {
            self.ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            self.s.browser.leave();
            self.s.tab = if self.s.tab == Tab::Browse { Tab::Sound } else { Tab::Browse };
        }

        for (x, label, back) in [(854.0, "Undo", true), (904.0, "Redo", false)] {
            let any = if back { !self.s.undo.is_empty() } else { !self.s.redo.is_empty() };
            let r = at(x, 15.0, 46.0, 24.0);
            if any {
                if self.button(label, r, label, false) {
                    self.travel(back);
                }
            } else {
                fit(&p, r.center(), label, 13.0, pal.faint(), 40.0, false);
            }
        }

        self.knob(Dest::Param(g::VOLUME), "Volume", Pos2::new(986.0, 20.0), 30.0);

        // the meter
        for (i, v) in self.s.peak.into_iter().enumerate() {
            let r = at(1024.0, 15.0 + 9.0 * i as f32, 156.0, 6.0);
            p.rect_filled(r, 3.0, mix(pal.paper, pal.type_, 0.14));
            let hot = v > 1.0;
            p.rect_filled(Rect::from_min_size(r.min, Vec2::new(r.width() * v.min(1.0), r.height())), 3.0, if hot { pal.ink } else { pal.type_ });
        }
        let fine = self.p.link.fine.load(Relaxed);
        let r = self.dot(self.ui.id().with("fine"), fine, "Fine", Pos2::new(1024.0, 42.0));
        if r.clicked() {
            self.p.link.fine.store(!fine, Relaxed);
        }
        if r.hovered() {
            self.s.hint = "The cleanest sound, at four times the sample rate. Switch it off to spare the processor; bounces always use it.";
        }
        let n = self.s.glimpse.voices;
        let text = if n == 1 { "1 voice".to_string() } else { format!("{n} voices") };
        p.text(Pos2::new(1180.0, 42.0), Align2::RIGHT_CENTER, text, sans(12.0), pal.soft());
    }

    // ------------------------------------------------------------- bottom

    fn macros(&mut self) {
        let p = self.paint();
        p.line_segment([Pos2::new(20.0, 611.0), Pos2::new(1180.0, 611.0)], stroke(1.4, self.pal.type_));
        for i in 0..MACROS {
            let x = 20.0 + 84.0 * i as f32;
            let chip = at(x, 619.0, 78.0, 21.0);
            if self.s.naming.as_ref().is_some_and(|n| n.0 == i) {
                let (_, mut text) = self.s.naming.take().unwrap();
                match self.entry("macro-name", chip, &mut text) {
                    Entry::Done => {
                        let text = text.trim().to_string();
                        self.s.touch();
                        self.p.link.note(|p| p.macros[i] = text);
                    }
                    Entry::Dropped => {}
                    Entry::Open => self.s.naming = Some((i, text)),
                }
            } else {
                let name = &self.patch.macros[i];
                let name = if name.is_empty() { format!("Macro {}", i + 1) } else { name.clone() };
                let r = self.source(Src::makro(i), &name, chip, false);
                if r.hovered() {
                    self.s.hint = "Drag it onto any knob. Double click to rename.";
                }
                if r.double_clicked() {
                    self.s.naming = Some((i, name));
                }
            }
            let d = Dest::Param(MACRO + i);
            let value = self.text(d);
            self.knob(d, &value, Pos2::new(x + 39.0, 664.0), 38.0);
        }
    }

    fn sources(&mut self) {
        let list: [(Src, &str, &'static str); 10] = [
            (Src::VELOCITY, "Velocity", "How hard the key was struck."),
            (Src::NOTE, "Note", "Which key it is, low to high."),
            (Src::WHEEL, "Wheel", "The mod wheel."),
            (Src::BEND, "Bend", "The pitch wheel."),
            (Src::AFTERTOUCH, "Pressure", "Aftertouch: pressing on a held key."),
            (Src::RAND1, "Random 1", "A new random number for every note."),
            (Src::RAND2, "Random 2", "Another random number for every note."),
            (Src::ALT1, "Alternate", "Off for one note, on for the next."),
            (Src::NOISE, "Noise", "The noise oscillator itself, as a very fast wobble."),
            (Src::FIXED, "Fixed", "Always fully on: a constant offset."),
        ];
        for (i, (src, label, about)) in list.into_iter().enumerate() {
            let r = at(704.0 + 74.0 * (i % 5) as f32, 619.0 + 25.0 * (i / 5) as f32, 70.0, 21.0);
            if self.source(src, label, r, false).hovered() {
                self.s.hint = about;
            }
        }
    }

    fn wheels(&mut self) {
        let link = &self.p.link;
        for (i, (v, name)) in [((link.bend() + 1.0) * 0.5, "Bend"), (link.wheel(), "Mod")].into_iter().enumerate() {
            let r = at(20.0 + 34.0 * i as f32, 706.0, 28.0, 62.0);
            let resp = self.ui.interact(r, self.ui.id().with(("wheel", i)), Sense::click_and_drag());
            let p = self.plate(r);
            let y = r.max.y - 7.0 - (r.height() - 14.0) * v;
            for n in 0..6 {
                let yy = r.min.y + 8.0 + n as f32 * (r.height() - 16.0) / 5.0;
                p.line_segment([Pos2::new(r.min.x + 9.0, yy), Pos2::new(r.max.x - 9.0, yy)], stroke(1.0, mix(self.pal.type_, self.pal.paper, 0.25)));
            }
            p.rect_filled(Rect::from_center_size(Pos2::new(r.center().x, y), Vec2::new(22.0, 9.0)), 3.0, self.pal.paper);
            if resp.hovered() || resp.dragged() {
                self.ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
                self.s.tip = Some((r.left_top() - Vec2::new(0.0, 18.0), name.into()));
            }
            if resp.is_pointer_button_down_on() {
                if let Some(q) = resp.interact_pointer_pos() {
                    let t = ((r.max.y - 7.0 - q.y) / (r.height() - 14.0)).clamp(0.0, 1.0);
                    if i == 0 {
                        link.set_bend(t * 2.0 - 1.0);
                    } else {
                        link.set_wheel(t);
                    }
                }
            } else if i == 0 && resp.drag_stopped() || i == 0 && resp.clicked() {
                link.set_bend(0.0);
            }
        }
    }

    fn keyboard(&mut self) {
        const LOW: usize = 24;
        const HIGH: usize = 96;
        let black = |k: usize| matches!(k % 12, 1 | 3 | 6 | 8 | 10);
        let b = at(92.0, 706.0, 774.0, 62.0);
        let whites = (LOW..=HIGH).filter(|k| !black(*k)).count();
        let w = b.width() / whites as f32;
        let mut keys: Vec<(usize, Rect)> = Vec::with_capacity(HIGH - LOW + 1);
        let mut n = 0;
        for k in LOW..=HIGH {
            if !black(k) {
                keys.push((k, at(b.min.x + w * n as f32, b.min.y, w, b.height())));
                n += 1;
            }
        }
        n = 0;
        for k in LOW..=HIGH {
            if black(k) {
                keys.push((k, at(b.min.x + w * n as f32 - w * 0.32, b.min.y, w * 0.64, b.height() * 0.6)));
            } else {
                n += 1;
            }
        }
        // the black ones lie on top
        let hit = |q: Pos2| keys.iter().rev().find(|(_, r)| r.contains(q)).map(|(k, r)| (*k, (q.y - r.min.y) / r.height()));
        let resp = self.ui.interact(b, self.ui.id().with("keyboard"), Sense::click_and_drag());
        let held = resp.is_pointer_button_down_on().then(|| self.ui.input(|i| i.pointer.interact_pos())).flatten().and_then(hit);
        let link = &self.p.link;
        let was = self.s.key;
        if held.map(|h| h.0) != was {
            if let Some(k) = was {
                link.keys[k].store(0, Relaxed);
            }
            if let Some((k, y)) = held {
                link.keys[k].store((40.0 + 87.0 * y) as u8, Relaxed);
            }
            self.s.key = held.map(|h| h.0);
        }
        #[cfg(feature = "standalone")]
        self.typing();

        let c = |v: [u8; 3]| Color32::from_rgb(v[0], v[1], v[2]);
        let (bone, ink) = (c(BONE), c(INK));
        let p = self.ui.painter().with_clip_rect(b);
        p.rect_filled(b, 6.0, ink);
        for (k, r) in &keys {
            let on = link.keys[*k].load(Relaxed) > 0 || link.seen.held[*k].load(Relaxed) > 0;
            if black(*k) {
                p.rect_filled(r.translate(Vec2::new(0.0, -4.0)), 3.0, if on { self.pal.ink } else { ink });
                if !on {
                    p.line_segment([Pos2::new(r.min.x + 2.5, r.max.y - 7.0), Pos2::new(r.max.x - 2.5, r.max.y - 7.0)], stroke(1.2, mix(ink, bone, 0.25)));
                }
            } else {
                let r = Rect::from_min_max(r.min + Vec2::new(0.6, -4.0), r.max - Vec2::new(0.6, 0.0));
                p.rect_filled(r, 3.5, if on { self.pal.ink } else { bone });
                if k % 12 == 0 {
                    p.text(Pos2::new(r.center().x, r.max.y - 8.0), Align2::CENTER_CENTER, format!("C{}", k / 12 - 1), sans(9.5), if on { bone } else { mix(bone, ink, 0.55) });
                }
            }
        }
    }

    /// The computer's keyboard plays too, in the standalone.
    #[cfg(feature = "standalone")]
    fn typing(&mut self) {
        const KEYS: [Key; 17] = [Key::A, Key::W, Key::S, Key::E, Key::D, Key::F, Key::T, Key::G, Key::Y, Key::H, Key::U, Key::J, Key::K, Key::O, Key::L, Key::P, Key::Semicolon];
        let busy = self.ui.ctx().wants_keyboard_input();
        let ctx = self.ui.ctx().clone();
        ctx.input(|i| {
            if !busy && i.key_pressed(Key::Z) && !i.modifiers.command {
                self.s.octave = (self.s.octave - 1).max(-3);
            }
            if !busy && i.key_pressed(Key::X) && !i.modifiers.command {
                self.s.octave = (self.s.octave + 1).min(3);
            }
            for (n, k) in KEYS.into_iter().enumerate() {
                let down = i.key_down(k) && !busy && !i.modifiers.command;
                match self.s.typed[n] {
                    None if down => {
                        let key = (60 + 12 * self.s.octave) as usize + n;
                        self.p.link.keys[key].store(96, Relaxed);
                        self.s.typed[n] = Some(key);
                    }
                    Some(key) if !down => {
                        self.p.link.keys[key].store(0, Relaxed);
                        self.s.typed[n] = None;
                    }
                    _ => {}
                }
            }
        });
    }

    fn scope(&mut self) {
        let b = at(874.0, 706.0, 176.0, 62.0);
        let p = self.plate(b);
        let mut buf = std::mem::take(&mut self.s.scope);
        self.p.link.seen.scope(&mut buf);
        // a few periods of the newest note, from a rising zero crossing
        let hz = take(&self.p.link.seen.pitch);
        let rate = 48000.0;
        let len = if hz > 0.0 { (rate / hz * 3.0).clamp(128.0, 2400.0) as usize } else { 1200 };
        let room = buf.len() - len;
        let from = (1..room).rev().take(1600).find(|i| buf[i - 1] <= 0.0 && buf[*i] > 0.0).unwrap_or(room);
        let win = &buf[from..from + len];
        let top = win.iter().fold(0.08f32, |m, v| m.max(v.abs()));
        let n = 180;
        let pts = (0..=n)
            .map(|i| {
                let v = win[(i * (len - 1)) / n] / top;
                Pos2::new(b.min.x + b.width() * i as f32 / n as f32, b.center().y - v * (b.height() * 0.5 - 7.0))
            })
            .collect();
        line(&p, pts, 1.8, self.pal.paper);
        self.s.scope = buf;
    }

    fn mascot(&mut self) {
        let resp = self.ui.interact(self.s.tweak.bounds(), self.ui.id().with("tweak"), Sense::click());
        if resp.hovered() {
            self.ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            self.s.hint = "Tweak. It holds the eight macros, one in each arm.";
        }
        let macros = std::array::from_fn(|i| Dest::Param(MACRO + i));
        let input = mascot::Input {
            dt: self.dt,
            time: self.now,
            knobs: macros.map(|d| self.norm(d)),
            moved: macros.map(|d| self.moved(d).unwrap_or_else(|| self.norm(d))),
            // singing from -30 dB up
            loud: ((self.s.peak[0].max(self.s.peak[1]) - 0.375) / 0.6).clamp(0.0, 1.0),
            voices: self.s.glimpse.voices,
            pointer: self.ui.input(|i| i.pointer.latest_pos()),
            hovered: resp.hovered(),
            clicked: resp.clicked(),
        };
        let p = self.paint();
        self.s.tweak.update(&input);
        self.s.tweak.draw(&p, Pos2::new(1126.0, 762.0), 0.57, &input);
    }

    /// One line of help, or what just happened.
    fn foot(&mut self) {
        let p = self.paint();
        let left = Pos2::new(706.0, 684.0);
        let said = self.s.note.as_ref().filter(|n| self.now - n.1 < 5.0).map(|n| n.0.clone());
        let files = self.live.missing.len();
        let (text, col) = match said {
            Some(t) => (t, self.pal.type_),
            None if !self.s.hint.is_empty() => (self.s.hint.to_string(), self.pal.soft()),
            None if files > 0 => (format!("{files} of this preset's files {} missing here. See Browse.", if files == 1 { "is" } else { "are" }), self.pal.soft()),
            None => return,
        };
        let g = p.layout(text, sans(12.5), col, 368.0);
        p.galley(Pos2::new(left.x, left.y - g.size().y.min(30.0) * 0.5), g, col);
    }

    // --------------------------------------------------------- over it all

    fn show_sheet(&mut self) {
        let Some(mut sheet) = self.s.sheet.take() else { return };
        let w = 690.0;
        let card = Rect::from_center_size(Pos2::new(600.0, 330.0), Vec2::new(w, sheet.tall.max(140.0)));
        let ctx = self.ui.ctx().clone();
        let mut close = false;
        egui::Area::new(egui::Id::new("synth-sheet")).order(egui::Order::Middle).fixed_pos(card.min).show(&ctx, |ui| {
            let _ = ui.allocate_rect(card, Sense::click());
            let mut k = self.on(ui);
            k.wheel = true;
            let p = k.paint();
            p.rect_filled(card.translate(Vec2::new(5.0, 6.0)), 14.0, k.pal.type_.gamma_multiply(0.35));
            p.rect_filled(card, 14.0, mix(k.pal.paper, Color32::WHITE, 0.18));
            p.rect_stroke(card, 14.0, stroke(2.0, k.pal.type_), egui::StrokeKind::Inside);
            k.title(card.min + Vec2::new(18.0, 24.0), &sheet.title);
            close = k.button("close-sheet", at(card.max.x - 74.0, card.min.y + 12.0, 60.0, 24.0), "Done", true);
            let body = Rect::from_min_max(card.min + Vec2::new(16.0, 48.0), card.max - Vec2::new(16.0, 12.0));
            let mut y = body.min.y + k.flow(body, &sheet.items, 74.0);
            for pair in sheet.curves.chunks(2) {
                for (i, (which, label)) in pair.iter().enumerate() {
                    let x = body.min.x + i as f32 * 334.0;
                    k.small(Pos2::new(x + 4.0, y + 8.0), label);
                    k.draw(*which, at(x, y + 20.0, 324.0, 150.0), (8, 4));
                }
                y += 180.0;
            }
            sheet.tall = y + 8.0 - card.min.y;
        });
        let (pressed, pos, escape) = self.ui.input(|i| (i.pointer.any_pressed(), i.pointer.interact_pos(), i.key_pressed(Key::Escape)));
        let busy = self.s.menu.is_some() || self.s.asking.is_some();
        let away = pressed && !sheet.fresh && !busy && pos.is_some_and(|q| !card.contains(q) && q.y < 606.0);
        sheet.fresh = false;
        // another one may have been opened meanwhile
        if !close && !away && !(escape && !busy) && self.s.sheet.is_none() {
            self.s.sheet = Some(sheet);
        }
    }

    /// The cord from a source being dragged to the mouse.
    fn cable(&mut self) {
        let Some(src) = self.s.carry else { return };
        let (pos, down) = self.ui.input(|i| (i.pointer.latest_pos(), i.pointer.any_down()));
        let Some(q) = pos.filter(|_| down) else {
            self.s.carry = None;
            return;
        };
        let p = self.ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("cable")));
        let a = self.s.carry_from;
        let sag = Vec2::new(0.0, 30.0 + a.distance(q) * 0.18);
        let curve = egui::epaint::CubicBezierShape::from_points_stroke([a, a + sag, q + sag, q], false, Color32::TRANSPARENT, stroke(3.5, self.pal.ink));
        p.add(curve);
        p.circle_filled(a, 5.0, self.pal.ink);
        p.circle_filled(q, 6.5, self.pal.ink);
        fit(&p, q + Vec2::new(0.0, -18.0), &src.name(), 13.0, self.pal.type_, 120.0, true);
        self.ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    }

    fn show_tip(&mut self) {
        let Some((pos, text)) = self.s.tip.take() else { return };
        if text.is_empty() {
            return;
        }
        let p = self.ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("tip")));
        let g = p.layout_no_wrap(text, bold(12.5), self.pal.paper);
        let size = g.size() + Vec2::new(14.0, 5.0);
        let x = pos.x.min(WIDTH as f32 - size.x - 6.0).max(4.0);
        let r = Rect::from_min_size(Pos2::new(x, pos.y.max(2.0)), size);
        p.rect_filled(r, size.y * 0.5, self.pal.type_);
        p.rect_stroke(r, size.y * 0.5, stroke(1.0, self.pal.paper), egui::StrokeKind::Outside);
        p.galley(r.min + Vec2::new(7.0, 2.5), g, self.pal.paper);
    }

    // ----------------------------------------------------------- entering

    /// A line to type in.
    pub fn field(&mut self, id: &str, rect: Rect, text: &mut String, empty: &str) -> Response {
        let pal = self.pal;
        let id = self.ui.id().with(("field", id));
        self.ui.painter().rect_filled(rect, rect.height() * 0.5, mix(pal.paper, Color32::WHITE, 0.45));
        self.ui.painter().rect_stroke(rect, rect.height() * 0.5, stroke(1.6, pal.type_), egui::StrokeKind::Inside);
        let size = (rect.height() * 0.56).min(15.0);
        self.ui.visuals_mut().selection = egui::style::Selection { bg_fill: mix(pal.paper, Color32::WHITE, 0.05), stroke: stroke(1.5, pal.type_) };
        let edit = egui::TextEdit::singleline(text)
            .id(id)
            .frame(false)
            .font(sans(size))
            .text_color(pal.type_)
            .hint_text(egui::RichText::new(empty).font(sans(size)).color(pal.soft()))
            .margin(egui::Margin::symmetric(10, 0))
            .vertical_align(egui::Align::Center)
            .desired_width(rect.width());
        self.ui.put(rect, edit)
    }

    /// A line that takes the keyboard right away, with everything selected,
    /// until Enter, Escape or a click elsewhere.
    fn entry(&mut self, id: &str, rect: Rect, text: &mut String) -> Entry {
        let fresh = self.ui.id().with(("entry", id));
        let r = self.field(id, rect, text, "");
        if !self.ui.data(|m| m.get_temp(fresh).unwrap_or(false)) {
            self.ui.data_mut(|m| m.insert_temp(fresh, true));
            r.request_focus();
            let mut state = egui::text_edit::TextEditState::load(self.ui.ctx(), r.id).unwrap_or_default();
            let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
            state.cursor.set_char_range(Some(all));
            state.store(self.ui.ctx(), r.id);
            return Entry::Open;
        }
        let end = if self.ui.input(|i| i.key_pressed(Key::Escape)) {
            Entry::Dropped
        } else if r.lost_focus() || self.ui.input(|i| i.key_pressed(Key::Enter)) {
            Entry::Done
        } else {
            return Entry::Open;
        };
        self.ui.data_mut(|m| m.remove::<bool>(fresh));
        r.surrender_focus();
        end
    }

    /// The box a value is typed into.
    fn ask(&mut self) {
        let Some((d, rect, mut text)) = self.s.asking.take() else { return };
        let Some(s) = self.spec(d) else { return };
        let b = Rect::from_center_size(rect.center_bottom() - Vec2::new(0.0, 10.0), Vec2::new(92.0, 26.0));
        let b = b.translate(Vec2::new((24.0 - b.min.x).max(0.0) - (b.max.x - 1176.0).max(0.0), 0.0));
        let ctx = self.ui.ctx().clone();
        let area = egui::Area::new(egui::Id::new("synth-ask")).order(egui::Order::Foreground).fixed_pos(b.min);
        match area.show(&ctx, |ui| self.on(ui).entry("value", b, &mut text)).inner {
            Entry::Done => {
                if let Some(v) = s.parse(&text) {
                    self.put(d, v);
                } else if !text.trim().is_empty() {
                    self.say(format!("\"{}\" is not a value here.", text.trim()));
                }
            }
            Entry::Dropped => {}
            Entry::Open => self.s.asking = Some((d, rect, text)),
        }
    }

    /// Draws one of the patch's own curves and lets it be edited.
    pub fn draw(&mut self, which: Drawn, rect: Rect, grid: (u32, u32)) {
        let get = |p: &Patch| match which {
            Drawn::Remap(i, k) => p.remaps[i][k].clone(),
            Drawn::Mask(i) => p.masks[i].clone(),
            Drawn::Shaper(uid, k) => p.module(uid).map(|m| m.shapers[k].clone()).unwrap_or_default(),
            Drawn::Velocity => p.velocity.clone(),
            Drawn::Keys => p.keys.clone(),
            Drawn::Shape(i) => p.slots[i].shape.clone().unwrap_or_default(),
            Drawn::AuxShape(i) => p.slots[i].aux_shape.clone().unwrap_or_default(),
        };
        let now: Curve = get(&self.patch);
        let Some(c) = self.curve(&format!("{which:?}"), rect, &now, grid, None) else { return };
        self.edit(|p| match which {
            Drawn::Remap(i, k) => p.remaps[i][k] = c,
            Drawn::Mask(i) => p.masks[i] = c,
            Drawn::Shaper(uid, k) => {
                if let Some(m) = p.module_mut(uid) {
                    m.shapers[k] = c;
                }
            }
            Drawn::Velocity => p.velocity = c,
            Drawn::Keys => p.keys = c,
            Drawn::Shape(i) => p.slots[i].shape = Some(c),
            Drawn::AuxShape(i) => p.slots[i].aux_shape = Some(c),
        });
    }

    // ------------------------------------------------------------ history

    /// Another patch in place of this one, sound and knobs.
    pub fn become_patch(&mut self, new: &Patch) {
        // only knobs differ: the notes that sound go on
        let mut same = (*self.patch).clone();
        same.values.clone_from(&new.values);
        same.wheel = new.wheel;
        if same != *new {
            self.p.link.load(new.clone());
        }
        for (i, s) in spec::specs().iter().enumerate() {
            let to = s.norm(new.values[i]);
            if (self.p.list[i].value() - to).abs() > 1e-6 {
                let p = &self.p.list[i];
                self.set.begin_set_parameter(p);
                self.set.set_parameter_normalized(p, to);
                self.set.end_set_parameter(p);
            }
        }
    }

    /// Loads a preset; what was there goes to the undo list.
    pub fn load(&mut self, new: Patch) {
        let was = Arc::new(self.p.patch());
        self.s.undo.push(was);
        self.s.redo.clear();
        self.become_patch(&new);
        self.p.link.set_wheel(new.wheel);
        // a new preset cuts what still sounds even if only knobs differ
        self.p.link.panic.store(true, Relaxed);
        self.s.snap = Some(Arc::new(new));
        self.s.touched.store(false, Relaxed);
        self.s.sheet = None;
        self.s.menu = None;
        self.s.show_fx = None;
    }

    fn travel(&mut self, back: bool) {
        let from = if back { &mut self.s.undo } else { &mut self.s.redo };
        let Some(to) = from.pop() else { return };
        let now = Arc::new(self.p.patch());
        if back { &mut self.s.redo } else { &mut self.s.undo }.push(now);
        self.become_patch(&to);
        self.s.snap = Some(to);
        self.s.touched.store(false, Relaxed);
    }

    /// Takes a snapshot once a change is finished, and listens for the keys.
    fn history(&mut self) {
        let (busy, z, shift, y) = self.ui.input(|i| (i.pointer.any_down(), i.modifiers.command && i.key_pressed(Key::Z), i.modifiers.shift, i.modifiers.command && i.key_pressed(Key::Y)));
        let typing = self.ui.ctx().wants_keyboard_input();
        if (z || y) && !typing {
            self.travel(z && !shift);
            return;
        }
        if self.s.touched.swap(false, Relaxed) || busy && self.s.touched_at > 0.0 {
            self.s.touched_at = self.now;
        }
        // the host needs a moment to hand the knobs back
        if self.s.touched_at > 0.0 && self.now - self.s.touched_at > 0.2 && !self.p.link.loading.load(Relaxed) {
            self.s.touched_at = 0.0;
            let new = Arc::new(self.p.patch());
            if self.s.snap.as_ref().is_none_or(|s| **s != *new) {
                if let Some(old) = self.s.snap.replace(new) {
                    self.s.undo.push(old);
                    self.s.redo.clear();
                    if self.s.undo.len() > 100 {
                        self.s.undo.remove(0);
                    }
                }
            }
        }
    }

    // -------------------------------------------------------------- files

    /// Files dropped on the window or pasted into it.
    fn files(&mut self) {
        let typing = self.ui.ctx().wants_keyboard_input();
        let (dropped, pasted, over, pos) = self.ui.input(|i| {
            let dropped: Vec<_> = i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect();
            let pasted: Vec<String> = i.events.iter().filter_map(|e| if let egui::Event::Paste(t) = e { Some(t.clone()) } else { None }).collect();
            (dropped, pasted, !i.raw.hovered_files.is_empty(), i.pointer.latest_pos())
        });
        if over {
            let p = self.ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("dropping")));
            p.rect_stroke(self.ui.max_rect().shrink(5.0), 14.0, stroke(5.0, self.pal.ink), egui::StrokeKind::Inside);
            self.s.hint = "Let go to open it.";
        }
        for path in dropped {
            self.open_file(&path, pos);
        }
        if !typing {
            for path in pasted.iter().flat_map(|t| crate::files::named_in(t)) {
                self.open_file(&path, None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// nih-plug hands the state to another thread and shares it there.
    #[test]
    fn the_view_can_travel() {
        fn ok<T: Send + Sync + Default>() {}
        ok::<View>();
    }
}
