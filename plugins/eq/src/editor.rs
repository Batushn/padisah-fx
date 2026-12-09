//! Padisah EQ's editor. The curve is the instrument: it takes most of the
//! window, with the live spectrum behind it and a dot per band. Double-click
//! to add a band, drag it, scroll for Q, Shift-scroll for its dynamic
//! range, double-click a dot to bypass it, right-click for everything else.
//! The selected band's controls sit underneath; Trill the songbird stands on
//! its numerals in the corner and wears the curve.

use crate::dsp::{self, BandSettings, Mode, Place, Settings, Shape, MAX_BANDS, RANGE_DB};
use crate::plugin::{BandParams, EqParams, Meters, PlaceParam, SlopeParam, Taps, NONE};
use crate::spectrum::{self, Analyser};
use nih_plug::prelude::{BoolParam, Editor, Enum, EnumParam, FloatParam, ParamSetter};
use nih_plug_egui::create_egui_editor;
use padisah_fx_ui::egui::{self, Align2, Color32, Pos2, Rect, Sense, Shape as EShape, Vec2};
use padisah_fx_ui::family;
use padisah_fx_ui::{approach, bold, ease, intro, sans, stroke, Palette};
use std::sync::atomic::Ordering;
use std::sync::Arc;

pub const WIDTH: u32 = 1000;
pub const HEIGHT: u32 = 620;

/// The analyser's view: this many dB under full scale at the bottom.
const FLOOR_DB: f32 = -90.0;
const VIEWS: [f32; 3] = [6.0, 12.0, 24.0];

fn palette_of(m: Mode) -> Palette {
    match m {
        Mode::Clean => family::TEAL,
        Mode::Console => family::TEAL_DESK,
        Mode::Vintage => family::TEAL_VALVE,
    }
}

fn subtitle(m: Mode) -> &'static str {
    match m {
        Mode::Clean => "dynamic EQ, exactly as drawn",
        Mode::Console => "dynamic EQ through a mixing desk",
        Mode::Vintage => "dynamic EQ through valves and coils",
    }
}

fn hz_text(hz: f32) -> String {
    if hz >= 1000.0 {
        let k = hz / 1000.0;
        if k >= 10.0 {
            format!("{k:.1} kHz")
        } else {
            format!("{k:.2} kHz")
        }
    } else if hz >= 100.0 {
        format!("{hz:.0} Hz")
    } else {
        format!("{hz:.1} Hz")
    }
}

/// The nearest note to `hz`, with how far off it is ("A4", "+12¢").
fn note(hz: f32) -> String {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    let midi = 69.0 + 12.0 * (hz / 440.0).log2();
    let n = midi.round();
    let cents = ((midi - n) * 100.0).round() as i32;
    let i = n as i32;
    let name = format!("{}{}", NAMES[i.rem_euclid(12) as usize], i.div_euclid(12) - 1);
    if cents == 0 {
        name
    } else {
        format!("{name} {cents:+}¢")
    }
}

fn set_f(setter: &ParamSetter, p: &FloatParam, v: f32) {
    setter.begin_set_parameter(p);
    setter.set_parameter(p, v);
    setter.end_set_parameter(p);
}

fn set_b(setter: &ParamSetter, p: &BoolParam, v: bool) {
    setter.begin_set_parameter(p);
    setter.set_parameter(p, v);
    setter.end_set_parameter(p);
}

fn set_e<T: Enum + PartialEq + 'static>(setter: &ParamSetter, p: &EnumParam<T>, i: usize) {
    setter.begin_set_parameter(p);
    setter.set_parameter(p, T::from_index(i));
    setter.end_set_parameter(p);
}

/// A drag in progress on a band's dot: where it is in plain units, so the
/// motion can be slowed down (Shift) without jumping.
struct Drag {
    band: usize,
    hz: f32,
    y: f32,
}

struct View {
    text: String,
    old_text: String,
    changed: f64,
    level: f32,
    meter_in: f32,
    meter_out: f32,
    last_sub: Option<(&'static str, &'static str, f64)>,
    stage_x: Option<f32>,
    pre: Analyser,
    post: Analyser,
    rate: f32,
    view: usize,
    drag: Option<Drag>,
    offsets: [f32; MAX_BANDS],
    trill: crate::mascot::Trill,
    presets: padisah_fx_ui::presets::Presets,
}

impl Default for View {
    fn default() -> Self {
        Self {
            presets: padisah_fx_ui::presets::Presets::new("eq", crate::presets::PRESETS),
            text: String::new(),
            old_text: String::new(),
            changed: -10.0,
            level: 0.0,
            meter_in: 0.0,
            meter_out: 0.0,
            last_sub: None,
            stage_x: None,
            pre: Analyser::default(),
            post: Analyser::default(),
            rate: 48_000.0,
            view: 1,
            drag: None,
            offsets: [0.0; MAX_BANDS],
            trill: crate::mascot::Trill::default(),
        }
    }
}

fn meter_k(level: f32) -> f32 {
    ((padisah_fx_ui::gain_db(level) + 48.0) / 51.0).clamp(0.0, 1.0)
}

pub fn create(params: Arc<EqParams>, meters: Arc<Meters>, taps: Arc<Taps>) -> Option<Box<dyn Editor>> {
    create_egui_editor(
        params.editor_state.clone(),
        View::default(),
        |ctx, view| {
            padisah_fx_ui::install(ctx);
            *view = View::default();
        },
        move |ctx, setter, view| {
            let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.05);
            let now = ctx.input(|i| i.time);
            let m = meters.take();
            let p = &params;

            view.level = if m.output > view.level { m.output } else { view.level + (m.output - view.level) * approach(dt, 0.15) };
            for (v, lvl) in [(&mut view.meter_in, m.input), (&mut view.meter_out, m.output)] {
                let t = meter_k(lvl);
                *v = if t > *v { t } else { *v + (t - *v) * approach(dt, 0.25) };
            }
            for (shown, live) in view.offsets.iter_mut().zip(meters.offsets()) {
                *shown += (live - *shown) * approach(dt, 0.03);
            }
            let analyser = p.analyser.load(Ordering::Relaxed);
            if analyser >= 1 {
                view.post.update(&taps.post, dt);
            }
            if analyser >= 2 {
                view.pre.update(&taps.pre, dt);
            }
            view.rate = taps.post.rate.load(Ordering::Relaxed).max(8_000.0);
            ctx.request_repaint();

            let mode = Mode::ALL[p.mode.value().to_index()];
            let pal = padisah_fx_ui::palette(ctx, palette_of(mode));
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(pal.paper))
                .show(ctx, |ui| poster(ui, setter, p, view, mode, &pal, dt, now));
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn poster(ui: &mut egui::Ui, setter: &ParamSetter, p: &EqParams, view: &mut View, mode: Mode, pal: &Palette, dt: f32, now: f64) {
    let full = ui.max_rect();
    let o = full.min;
    let t = intro(ui.ctx());
    let appear = ease(t / 0.45);
    let painter = ui.painter().clone();
    let s = p.settings();
    let rate = view.rate;
    let selected = p.selected();

    // ------------------------------------------------------------- title
    painter.text(o + Vec2::new(28.0, 32.0), Align2::LEFT_CENTER, "Padisah FX EQ", bold(21.0), pal.type_.gamma_multiply(appear));
    let sub_now = subtitle(mode);
    let (from, to, at) = match view.last_sub {
        Some((a, b, at)) if b == sub_now => (a, b, at),
        Some((_, b, _)) => (b, sub_now, now),
        None => (sub_now, sub_now, now - 10.0),
    };
    view.last_sub = Some((from, to, at));
    let k = ease(((now - at) / 0.4) as f32);
    let sub = o + Vec2::new(28.0, 56.0);
    if k < 1.0 {
        painter.text(sub - Vec2::new(0.0, 10.0 * k), Align2::LEFT_CENTER, from, sans(14.0), pal.soft().gamma_multiply((1.0 - k) * appear));
    }
    painter.text(sub + Vec2::new(0.0, 10.0 * (1.0 - k)), Align2::LEFT_CENTER, to, sans(14.0), pal.soft().gamma_multiply(k * appear));

    // ------------------------------------------------------------- mode
    let top_right = Rect::from_min_max(o + Vec2::new(500.0, 14.0), Pos2::new(full.max.x - 30.0, o.y + 54.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(top_right).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
        padisah_fx_ui::choice(ui, setter, &p.mode, None, pal, 15.0);
    });

    // ------------------------------------------------------------- globals
    let col = |y: f32, h: f32| Rect::from_min_max(Pos2::new(o.x + 22.0, o.y + y), Pos2::new(o.x + 250.0, o.y + y + h));
    ui.scope_builder(egui::UiBuilder::new().max_rect(col(80.0, 86.0)).layout(egui::Layout::left_to_right(egui::Align::Min)), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        padisah_fx_ui::knob(ui, setter, &p.output, "Output", pal, 32.0, true);
        padisah_fx_ui::knob(ui, setter, &p.scale, "Scale", pal, 32.0, false);
        ui.vertical(|ui| {
            ui.add_space(14.0);
            padisah_fx_ui::toggle(ui, setter, &p.auto_gain, "Auto gain", pal, 14.0);
            if s.auto_gain {
                let a = dsp::auto_gain_db(&s, rate);
                ui.label(egui::RichText::new(format!("     {a:+.1} dB")).font(sans(12.0)).color(pal.soft()));
            }
        });
    });
    painter.text(o + Vec2::new(26.0, 180.0), Align2::LEFT_CENTER, "dynamics", sans(12.0), pal.soft());
    ui.scope_builder(egui::UiBuilder::new().max_rect(col(190.0, 86.0)).layout(egui::Layout::left_to_right(egui::Align::Min)), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        padisah_fx_ui::knob(ui, setter, &p.attack, "Attack", pal, 32.0, false);
        padisah_fx_ui::knob(ui, setter, &p.release, "Release", pal, 32.0, false);
    });
    // analyser: off, output, input and output
    let an = p.analyser.load(Ordering::Relaxed);
    ui.scope_builder(egui::UiBuilder::new().max_rect(col(290.0, 28.0)).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        ui.label(egui::RichText::new("Analyser").font(sans(13.0)).color(pal.soft()));
        ui.add_space(4.0);
        if let Some(i) = pills(ui, &["Off", "Out", "In + out"], an as usize, pal, 13.0) {
            p.analyser.store(i as u8, Ordering::Relaxed);
        }
    });

    // ------------------------------------------------------------- numerals
    // the selected band's gain, or its frequency for shapes without one
    let (text, unit, caption) = match selected {
        Some(i) => {
            let b = s.bands[i];
            let cap = format!("Band {} · {} · {}", i + 1, b.shape.name(), hz_text(b.hz));
            if b.shape.has_gain() {
                (if b.db.abs() < 0.05 { "0.0".to_string() } else { format!("{:+.1}", b.db) }, "dB", cap)
            } else if b.hz >= 1000.0 {
                (format!("{:.1}", b.hz / 1000.0), "kHz", cap)
            } else {
                (format!("{:.0}", b.hz), "Hz", cap)
            }
        }
        None => ("0.0".to_string(), "dB", "double-click the curve to add a band".to_string()),
    };
    if text != view.text {
        view.old_text = std::mem::replace(&mut view.text, text.clone());
        view.changed = now;
    }
    let mut size: f32 = 104.0;
    let w = painter.layout_no_wrap(text.clone(), padisah_fx_ui::display(size), pal.type_).size().x;
    if w > 186.0 {
        size *= 186.0 / w;
    }
    let font = padisah_fx_ui::display(size);
    let origin = o + Vec2::new(22.0, full.height() - 20.0 - 1.18 * size);
    let top = origin.y + size * 0.322;
    let sx = *view.stage_x.get_or_insert(o.x + 110.0);
    padisah_fx_ui::stage(&painter, Pos2::new(sx, top - 52.0), 70.0 * appear, pal);
    let galley = painter.layout_no_wrap(text.clone(), font.clone(), pal.type_);
    let area = Rect::from_min_size(origin, galley.size());
    let clip = painter.with_clip_rect(Rect::from_min_max(Pos2::new(o.x, top - 4.0), Pos2::new(o.x + 262.0, full.max.y)));
    let k = ease(((now - view.changed) / 0.18) as f32);
    let rise = (1.0 - k) * size * 0.25;
    clip.galley_with_override_text_color(origin + Vec2::new(4.0, 3.0 + rise), galley.clone(), pal.ink.gamma_multiply(0.85));
    if k < 1.0 {
        let old = painter.layout_no_wrap(view.old_text.clone(), font, pal.type_);
        clip.galley(origin - Vec2::new(0.0, k * size * 0.25), old, pal.type_.gamma_multiply(1.0 - k));
    }
    clip.galley(origin + Vec2::new(0.0, rise), galley, pal.type_);
    painter.text(Pos2::new(area.max.x + 6.0, origin.y + size * 1.15), Align2::LEFT_BOTTOM, unit, sans(16.0), pal.soft());
    painter.text(Pos2::new(o.x + 24.0, top - 144.0), Align2::LEFT_CENTER, caption, sans(12.5), pal.soft());
    if let Some(i) = selected {
        let bp = &p.bands[i];
        let num = ui.interact(area.shrink2(Vec2::new(0.0, size * 0.18)), ui.id().with("num"), Sense::click_and_drag());
        if s.bands[i].shape.has_gain() {
            padisah_fx_ui::param_drag(ui, &num, setter, &bp.gain, 0.003);
        } else {
            padisah_fx_ui::param_drag(ui, &num, setter, &bp.freq, 0.002);
        }
    }
    let sx = sx + (area.center().x.max(o.x + 100.0) - sx) * approach(dt, 0.12);
    view.stage_x = Some(sx);

    // Trill stands on the numerals and wears the curve
    let feet = Pos2::new(sx, top);
    let hit = ui.interact(view.trill.bounds(), ui.id().with("trill"), Sense::click());
    let input = crate::mascot::Input {
        dt,
        time: now,
        level: view.level,
        low_db: dsp::curve(&s, 80.0, rate),
        mid_db: (dsp::curve(&s, 400.0, rate) + dsp::curve(&s, 2000.0, rate)) * 0.5,
        high_db: dsp::curve(&s, 10000.0, rate),
        mode,
        pointer: ui.input(|i| i.pointer.hover_pos()),
        hovered: hit.hovered(),
        clicked: hit.clicked(),
    };
    if hit.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    view.trill.update(&input);
    view.trill.draw(&painter, feet, 0.56, &input);

    // ------------------------------------------------------------- graph
    let reveal = ease((t - 0.15) / 0.8);
    let plot = Rect::from_min_max(Pos2::new(o.x + 300.0, o.y + 70.0), Pos2::new(full.max.x - 46.0, o.y + 410.0));
    graph(ui, setter, p, &s, plot, view, pal, reveal);

    // meters
    let mx = full.max.x - 30.0;
    for (i, k) in [view.meter_in, view.meter_out].iter().enumerate() {
        let x = mx + i as f32 * 9.0 - 4.0;
        padisah_fx_ui::level_line(&painter, Rect::from_min_max(Pos2::new(x, plot.min.y), Pos2::new(x + 4.0, plot.max.y)), *k, pal);
    }

    // ------------------------------------------------------------- band panel
    let panel = Rect::from_min_max(Pos2::new(plot.min.x - 24.0, o.y + 446.0), Pos2::new(full.max.x - 24.0, full.max.y - 12.0));
    band_panel(ui, setter, p, &s, selected, panel, pal);

    // ------------------------------------------------------------- presets
    let bar = Rect::from_min_size(o + Vec2::new(330.0, 18.0), Vec2::new(230.0, 32.0));
    view.presets.ui(ui, bar, setter, p, &p.preset, pal);
}

/// Pills in a row; returns the one clicked.
fn pills(ui: &mut egui::Ui, labels: &[&str], current: usize, pal: &Palette, size: f32) -> Option<usize> {
    let mut out = None;
    for (i, l) in labels.iter().enumerate() {
        let on = i == current;
        let g = ui.painter().layout_no_wrap(l.to_string(), sans(size), pal.type_);
        let (r, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + size * 1.1, size * 1.75), Sense::click());
        if on {
            ui.painter().rect_filled(r, r.height() * 0.5, pal.type_);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, r.height() * 0.5, pal.type_.gamma_multiply(0.15));
        }
        let col = if on { pal.paper } else if resp.hovered() { pal.type_ } else { pal.soft() };
        ui.painter().text(r.center(), Align2::CENTER_CENTER, *l, sans(size), col);
        if resp.clicked() {
            out = Some(i);
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }
    out
}

/// A little drawing of a shape's curve.
fn shape_icon(p: &egui::Painter, r: Rect, shape: Shape, col: Color32) {
    let hz = match shape {
        Shape::LowShelf | Shape::LowCut => 250.0,
        Shape::HighShelf | Shape::HighCut => 4000.0,
        _ => 1000.0,
    };
    let b = BandSettings { used: true, shape, hz, db: if shape.has_gain() { 10.0 } else { 0.0 }, q: if matches!(shape, Shape::Notch | Shape::BandPass) { 2.0 } else { 0.9 }, slope: 2, ..BandSettings::default() };
    let st = dsp::design(&b, Mode::Clean, b.db, 48_000.0);
    let pts: Vec<Pos2> = (0..28)
        .map(|i| {
            let u = i as f32 / 27.0;
            let f = 20.0 * 1000f32.powf(u);
            let db = padisah_fx_ui::gain_db(st.magnitude(f, 48_000.0)).clamp(-14.0, 14.0);
            Pos2::new(r.min.x + u * r.width(), r.center().y - db / 14.0 * r.height() * 0.5)
        })
        .collect();
    p.add(EShape::line(pts, stroke(2.0, col)));
}

/// The analyser hill, the curves and the band dots.
#[allow(clippy::too_many_arguments)]
fn graph(ui: &mut egui::Ui, setter: &ParamSetter, p: &EqParams, s: &Settings, r: Rect, view: &mut View, pal: &Palette, reveal: f32) {
    let painter = ui.painter().with_clip_rect(r.expand(14.0));
    let rate = view.rate;
    let vdb = VIEWS[view.view] * 1.1;
    let span = (spectrum::HI / spectrum::LO).ln();
    let x_of = |hz: f32| r.min.x + (hz / spectrum::LO).max(1e-3).ln() / span * r.width();
    let hz_of = |x: f32| spectrum::LO * ((x - r.min.x) / r.width() * span).exp();
    let y_of = |db: f32| r.center().y - (db / vdb).clamp(-1.04, 1.04) * r.height() * 0.5;
    let db_of = |y: f32| (r.center().y - y) / (r.height() * 0.5) * vdb;

    // background: add bands, read out where the pointer is
    let bg = ui.interact(r, ui.id().with("graph"), Sense::click_and_drag());

    // grid
    painter.rect_filled(r, 10.0, pal.ink.gamma_multiply(0.06));
    for (hz, label) in [(50.0, "50"), (100.0, "100"), (200.0, "200"), (500.0, "500"), (1000.0, "1k"), (2000.0, "2k"), (5000.0, "5k"), (10000.0, "10k")] {
        let x = x_of(hz);
        let strong = label == "100" || label == "1k" || label == "10k";
        painter.line_segment([Pos2::new(x, r.min.y), Pos2::new(x, r.max.y)], stroke(1.0, pal.faint().gamma_multiply(if strong { 0.5 } else { 0.25 })));
        ui.painter().text(Pos2::new(x, r.max.y + 12.0), Align2::CENTER_CENTER, label, sans(11.5), pal.soft());
    }
    let step = VIEWS[view.view] / 2.0;
    for k in [-2.0f32, -1.0, 1.0, 2.0] {
        let db = k * step;
        let y = y_of(db);
        painter.line_segment([Pos2::new(r.min.x, y), Pos2::new(r.max.x, y)], stroke(1.0, pal.faint().gamma_multiply(0.3)));
        ui.painter().text(Pos2::new(r.min.x - 6.0, y), Align2::RIGHT_CENTER, format!("{db:+.0}"), sans(11.0), pal.soft().gamma_multiply(0.8));
    }
    painter.extend(EShape::dashed_line(&[Pos2::new(r.min.x, r.center().y), Pos2::new(r.max.x, r.center().y)], stroke(1.4, pal.faint()), 5.0, 7.0));

    // the view range: click to change
    let vr = Rect::from_min_size(Pos2::new(r.min.x, r.min.y - 22.0), Vec2::new(54.0, 18.0));
    let vresp = ui.interact(vr, ui.id().with("view"), Sense::click());
    ui.painter().text(vr.left_center(), Align2::LEFT_CENTER, format!("±{:.0} dB", VIEWS[view.view]), sans(11.5), if vresp.hovered() { pal.type_ } else { pal.soft() });
    if vresp.clicked() {
        view.view = (view.view + 1) % VIEWS.len();
    }
    vresp.on_hover_text("Graph range");

    // the spectrum: input as a thin line, output as a soft hill
    let an = p.analyser.load(Ordering::Relaxed);
    let spec = |a: &Analyser| -> Vec<Pos2> {
        a.db.iter()
            .enumerate()
            .map(|(i, db)| {
                let k = ((db - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0);
                Pos2::new(x_of(spectrum::point_hz(i)), r.max.y - k * r.height())
            })
            .collect()
    };
    if an >= 2 {
        painter.add(EShape::line(spec(&view.pre), stroke(1.2, pal.type_.gamma_multiply(0.3 * reveal))));
    }
    if an >= 1 {
        let pts = spec(&view.post);
        fill(&painter, &pts, r.max.y, pal.type_.gamma_multiply(0.12 * reveal));
        painter.add(EShape::line(pts, stroke(1.4, pal.type_.gamma_multiply(0.4 * reveal))));
    }

    let n = 220;
    let xs: Vec<f32> = (0..n).map(|i| r.min.x + r.width() * i as f32 / (n - 1) as f32).collect();
    let selected = p.selected();
    let hovered_band = view.drag.as_ref().map(|d| d.band);

    // the selected band's own curve, shaded
    if let Some(i) = selected.or(hovered_band) {
        if s.bands[i].used {
            let pts: Vec<Pos2> = xs.iter().map(|x| Pos2::new(*x, y_of(dsp::band_response(s, i, 0.0, hz_of(*x), rate)))).collect();
            fill(&painter, &pts, r.center().y, pal.type_.gamma_multiply(if s.bands[i].bypass { 0.06 } else { 0.16 } * reveal));
        }
    }

    // the curve as it moves with the dynamics
    let any_dynamic = (0..MAX_BANDS).any(|i| s.bands[i].active() && s.bands[i].dynamic());
    if any_dynamic && reveal >= 1.0 {
        let live: Vec<Pos2> = xs
            .iter()
            .map(|x| {
                let hz = hz_of(*x);
                let db: f32 = (0..MAX_BANDS).filter(|i| s.bands[*i].active()).map(|i| dsp::band_response(s, i, if s.bands[i].dynamic() { view.offsets[i] } else { 0.0 }, hz, rate)).sum();
                Pos2::new(*x, y_of(db))
            })
            .collect();
        painter.add(EShape::line(live, stroke(2.5, pal.type_.gamma_multiply(0.85))));
    }

    // the curve
    let shown = ((n as f32 * reveal) as usize).min(n);
    let pts: Vec<Pos2> = xs[..shown].iter().map(|x| Pos2::new(*x, y_of(dsp::curve(s, hz_of(*x), rate)))).collect();
    if pts.len() >= 2 {
        painter.add(EShape::line(pts, stroke(6.5, pal.ink)));
    }
    if reveal < 1.0 {
        return;
    }

    // pointer readout
    if let Some(pos) = bg.hover_pos().filter(|_| view.drag.is_none()) {
        let hz = hz_of(pos.x);
        painter.line_segment([Pos2::new(pos.x, r.min.y), Pos2::new(pos.x, r.max.y)], stroke(1.0, pal.type_.gamma_multiply(0.25)));
        let label = format!("{} · {} · {:+.1} dB", hz_text(hz), note(hz), db_of(pos.y));
        let right = pos.x > r.max.x - 170.0;
        ui.painter().text(Pos2::new(pos.x + if right { -8.0 } else { 8.0 }, r.min.y + 12.0), if right { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER }, label, sans(12.0), pal.type_);
    }
    if bg.double_clicked() {
        if let (Some(pos), Some(i)) = (bg.interact_pointer_pos(), (0..MAX_BANDS).find(|i| !s.bands[*i].used)) {
            add_band(setter, &p.bands[i], hz_of(pos.x), db_of(pos.y));
            p.band.store(i as u8, Ordering::Relaxed);
        }
    }
    if bg.hovered() && s.bands.iter().all(|b| !b.used) {
        ui.painter().text(r.center() + Vec2::new(0.0, -26.0), Align2::CENTER_CENTER, "Double-click to add a band", sans(15.0), pal.type_.gamma_multiply(0.7));
    }

    // the dots, the selected one last (on top)
    let mut order: Vec<usize> = (0..MAX_BANDS).filter(|i| s.bands[*i].used).collect();
    order.sort_by_key(|i| Some(*i) == selected);
    for i in order {
        let b = s.bands[i];
        let bp = &p.bands[i];
        let sd = dsp::static_db(s, &b);
        let at = Pos2::new(x_of(b.hz), if b.shape.has_gain() { y_of(sd) } else { y_of(0.0) });
        let resp = ui.interact(Rect::from_center_size(at, Vec2::splat(28.0)), ui.id().with(("band", i)), Sense::click_and_drag());

        if resp.drag_started() {
            setter.begin_set_parameter(&bp.freq);
            setter.begin_set_parameter(if b.shape.has_gain() { &bp.gain } else { &bp.q });
            view.drag = Some(Drag { band: i, hz: b.hz, y: at.y });
            p.band.store(i as u8, Ordering::Relaxed);
        }
        if resp.dragged() {
            if let Some(d) = view.drag.as_mut().filter(|d| d.band == i) {
                let fine = ui.input(|i| i.modifiers.shift);
                let k = if fine { 0.15 } else { 1.0 };
                let delta = resp.drag_delta() * k;
                d.hz = hz_of((x_of(d.hz) + delta.x).clamp(r.min.x, r.max.x)).clamp(10.0, 22000.0);
                d.y += delta.y;
                setter.set_parameter(&bp.freq, d.hz);
                if b.shape.has_gain() {
                    // the dot shows the scaled gain; the parameter is unscaled
                    let shown = db_of(d.y);
                    let db = if s.scale.abs() > 0.05 { shown / s.scale } else { b.db };
                    setter.set_parameter(&bp.gain, ((db * 10.0).round() / 10.0).clamp(-RANGE_DB, RANGE_DB));
                } else {
                    // up and down is the resonance for cuts and notches
                    let q = (b.q * (-delta.y * 0.01).exp()).clamp(0.1, 18.0);
                    setter.set_parameter(&bp.q, q);
                }
            }
        }
        if resp.drag_stopped() {
            setter.end_set_parameter(&bp.freq);
            setter.end_set_parameter(if b.shape.has_gain() { &bp.gain } else { &bp.q });
            view.drag = None;
        }
        if resp.clicked() {
            p.band.store(i as u8, Ordering::Relaxed);
            if ui.input(|i| i.modifiers.alt) {
                set_b(setter, &bp.used, false);
            }
        }
        if resp.middle_clicked() {
            set_b(setter, &bp.used, false);
        }
        if resp.double_clicked() {
            set_b(setter, &bp.bypass, !b.bypass);
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            let (shift, scroll) = ui.input(|i| (i.modifiers.shift, i.smooth_scroll_delta));
            let amount = scroll.y + scroll.x;
            if amount.abs() > 0.0 {
                if shift && b.shape.has_gain() {
                    set_f(setter, &bp.range, (b.range_db + amount * 0.03).clamp(-RANGE_DB, RANGE_DB));
                } else {
                    set_f(setter, &bp.q, (b.q * (amount * 0.004).exp()).clamp(0.1, 18.0));
                }
            }
        }
        resp.context_menu(|ui| band_menu(ui, setter, p, i));

        // draw
        let on = Some(i) == selected;
        let hot = resp.hovered() || view.drag.as_ref().is_some_and(|d| d.band == i);
        let rad = if hot { 12.5 } else { 11.0 };
        let faded = if b.bypass { 0.4 } else { 1.0 };
        if b.dynamic() && b.shape.has_gain() {
            // the range: where the dynamics can take the gain
            let to = y_of(sd + b.range_db);
            painter.line_segment([at, Pos2::new(at.x, to)], stroke(3.0, pal.type_.gamma_multiply(0.5 * faded)));
            painter.line_segment([Pos2::new(at.x - 6.0, to), Pos2::new(at.x + 6.0, to)], stroke(2.0, pal.type_.gamma_multiply(0.6 * faded)));
            let live = Pos2::new(at.x, y_of(sd + view.offsets[i]));
            painter.circle_filled(live, 4.5, pal.type_.gamma_multiply(faded));
            painter.circle_stroke(at, rad + 4.5, stroke(1.5, pal.type_.gamma_multiply(0.6 * faded)));
        }
        painter.circle_filled(at + Vec2::new(2.0, 2.0), rad, pal.ink.gamma_multiply(0.5 * faded));
        painter.circle_filled(at, rad, if on { pal.type_.gamma_multiply(faded) } else { pal.paper });
        painter.circle_stroke(at, rad, stroke(2.4, pal.type_.gamma_multiply(faded)));
        painter.text(at, Align2::CENTER_CENTER, format!("{}", i + 1), bold(12.0), if on { pal.paper } else { pal.type_.gamma_multiply(faded) });
        if b.place != Place::Stereo {
            let tag = match b.place {
                Place::Left => "L",
                Place::Right => "R",
                Place::Mid => "M",
                _ => "S",
            };
            painter.text(at + Vec2::new(rad + 3.0, rad), Align2::LEFT_TOP, tag, bold(10.0), pal.type_.gamma_multiply(faded));
        }
        if p.solo.load(Ordering::Relaxed) as usize == i {
            painter.text(at + Vec2::new(-rad - 3.0, rad), Align2::RIGHT_TOP, "solo", bold(10.0), pal.type_);
        }
        if hot {
            let mut label = format!("{} · {}", hz_text(b.hz), note(b.hz));
            if b.shape.has_gain() {
                label += &format!(" · {sd:+.1} dB");
            }
            label += &format!(" · Q {:.2}", b.q);
            let above = if at.y > r.min.y + 40.0 { -26.0 } else { 26.0 };
            let align = if at.x > r.max.x - 120.0 { Align2::RIGHT_CENTER } else if at.x < r.min.x + 120.0 { Align2::LEFT_CENTER } else { Align2::CENTER_CENTER };
            ui.painter().text(at + Vec2::new(0.0, above), align, label, sans(12.5), pal.type_);
        }
    }

    // keys: delete the selected band, Escape deselects
    if bg.hovered() || ui.rect_contains_pointer(r) {
        let (del, esc) = ui.input(|i| (i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace), i.key_pressed(egui::Key::Escape)));
        if let (true, Some(i)) = (del, selected) {
            set_b(setter, &p.bands[i].used, false);
        }
        if esc {
            p.band.store(NONE, Ordering::Relaxed);
        }
    }
}

/// A new band where the double-click was.
fn add_band(setter: &ParamSetter, bp: &BandParams, hz: f32, db: f32) {
    let shape = Shape::for_hz(hz);
    set_e(setter, &bp.shape, shape as usize);
    set_f(setter, &bp.freq, hz.clamp(10.0, 22000.0));
    set_f(setter, &bp.gain, if shape.has_gain() { ((db * 10.0).round() / 10.0).clamp(-RANGE_DB, RANGE_DB) } else { 0.0 });
    set_f(setter, &bp.q, if shape == Shape::Bell { 1.0 } else { 0.707 });
    set_e(setter, &bp.slope, 1);
    set_e(setter, &bp.place, 0);
    set_f(setter, &bp.range, 0.0);
    set_b(setter, &bp.bypass, false);
    set_b(setter, &bp.used, true);
}

/// The right-click menu on a band's dot.
fn band_menu(ui: &mut egui::Ui, setter: &ParamSetter, p: &EqParams, i: usize) {
    let bp = &p.bands[i];
    ui.label(egui::RichText::new(format!("Band {}", i + 1)).strong());
    ui.menu_button("Shape", |ui| {
        for (k, sh) in Shape::ALL.iter().enumerate() {
            if ui.selectable_label(bp.shape.value().to_index() == k, sh.name()).clicked() {
                set_e(setter, &bp.shape, k);
                ui.close_menu();
            }
        }
    });
    ui.menu_button("Placement", |ui| {
        for (k, pl) in Place::ALL.iter().enumerate() {
            if ui.selectable_label(bp.place.value().to_index() == k, pl.name()).clicked() {
                set_e(setter, &bp.place, k);
                ui.close_menu();
            }
        }
    });
    let soloed = p.solo.load(Ordering::Relaxed) as usize == i;
    if ui.selectable_label(soloed, "Solo").clicked() {
        p.solo.store(if soloed { NONE } else { i as u8 }, Ordering::Relaxed);
        ui.close_menu();
    }
    if ui.selectable_label(bp.bypass.value(), "Bypass").clicked() {
        set_b(setter, &bp.bypass, !bp.bypass.value());
        ui.close_menu();
    }
    if ui.button("Make dynamic").clicked() {
        set_f(setter, &bp.range, -6.0);
        ui.close_menu();
    }
    if ui.button("Reset gain").clicked() {
        set_f(setter, &bp.gain, 0.0);
        ui.close_menu();
    }
    ui.separator();
    if ui.button("Delete").clicked() {
        set_b(setter, &bp.used, false);
        ui.close_menu();
    }
}

/// The selected band's controls.
fn band_panel(ui: &mut egui::Ui, setter: &ParamSetter, p: &EqParams, s: &Settings, selected: Option<usize>, r: Rect, pal: &Palette) {
    let painter = ui.painter().clone();
    painter.line_segment([r.left_top(), r.right_top()], stroke(1.2, pal.faint().gamma_multiply(0.6)));
    let Some(i) = selected else {
        painter.text(r.center() - Vec2::new(0.0, 12.0), Align2::CENTER_CENTER, "Double-click the curve to add a band", sans(16.0), pal.type_);
        painter.text(r.center() + Vec2::new(0.0, 14.0), Align2::CENTER_CENTER, "drag to move · scroll for Q · Shift-scroll for dynamics · double-click to bypass · right-click for more", sans(12.5), pal.soft());
        return;
    };
    let b = s.bands[i];
    let bp = &p.bands[i];

    // row 1: band, shape icons, placement, solo / bypass / delete
    let row1 = Rect::from_min_max(r.min + Vec2::new(0.0, 10.0), Pos2::new(r.max.x, r.min.y + 40.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(row1).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        ui.label(egui::RichText::new(format!("Band {}", i + 1)).font(bold(15.0)).color(pal.type_));
        ui.add_space(10.0);
        for sh in Shape::ALL {
            let on = sh == b.shape;
            let (cell, resp) = ui.allocate_exact_size(Vec2::new(34.0, 26.0), Sense::click());
            if on {
                ui.painter().rect_filled(cell, 7.0, pal.type_);
            } else if resp.hovered() {
                ui.painter().rect_filled(cell, 7.0, pal.type_.gamma_multiply(0.15));
            }
            shape_icon(ui.painter(), cell.shrink2(Vec2::new(5.0, 6.0)), sh, if on { pal.paper } else { pal.type_ });
            if resp.clicked() {
                set_e(setter, &bp.shape, sh as usize);
            }
            resp.on_hover_text(sh.name());
        }
        ui.add_space(14.0);
        let labels: Vec<&str> = PlaceParam::variants().to_vec();
        if let Some(k) = pills(ui, &labels, bp.place.value().to_index(), pal, 12.5) {
            set_e(setter, &bp.place, k);
        }
    });
    let corner = Rect::from_min_max(Pos2::new(r.max.x - 230.0, r.min.y + 62.0), Pos2::new(r.max.x, r.min.y + 92.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(corner).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
        if pills(ui, &["Delete"], usize::MAX, pal, 13.0).is_some() {
            set_b(setter, &bp.used, false);
        }
        if pills(ui, &["Bypass"], if b.bypass { 0 } else { usize::MAX }, pal, 13.0).is_some() {
            set_b(setter, &bp.bypass, !b.bypass);
        }
        let soloed = p.solo.load(Ordering::Relaxed) as usize == i;
        if pills(ui, &["Solo"], if soloed { 0 } else { usize::MAX }, pal, 13.0).is_some() {
            p.solo.store(if soloed { NONE } else { i as u8 }, Ordering::Relaxed);
        }
    });

    // row 2: the knobs that matter for this shape
    let row2 = Rect::from_min_max(Pos2::new(r.min.x, r.min.y + 50.0), Pos2::new(r.max.x, r.max.y));
    ui.scope_builder(egui::UiBuilder::new().max_rect(row2).layout(egui::Layout::left_to_right(egui::Align::Min)), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        padisah_fx_ui::knob(ui, setter, &bp.freq, "Freq", pal, 34.0, false);
        if b.shape.has_gain() {
            padisah_fx_ui::knob(ui, setter, &bp.gain, "Gain", pal, 34.0, true);
        }
        padisah_fx_ui::knob(ui, setter, &bp.q, "Q", pal, 34.0, false);
        if b.shape.is_cut() {
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let labels: Vec<&str> = SlopeParam::variants().to_vec();
                    if let Some(k) = pills(ui, &labels, bp.slope.value().to_index(), pal, 13.0) {
                        set_e(setter, &bp.slope, k);
                    }
                });
                ui.label(egui::RichText::new("slope per octave").font(sans(12.0)).color(pal.soft()));
            });
        }
        if b.shape.has_gain() {
            ui.add_space(18.0);
            padisah_fx_ui::knob(ui, setter, &bp.range, "Range", pal, 34.0, true);
            padisah_fx_ui::knob(ui, setter, &bp.threshold, "Threshold", pal, 34.0, false);
            let hint = if b.dynamic() {
                if b.range_db < 0.0 {
                    "cuts when it gets loud"
                } else {
                    "lifts when it gets loud"
                }
            } else {
                "turn Range to make it dynamic"
            };
            ui.vertical(|ui| {
                ui.add_space(26.0);
                ui.label(egui::RichText::new(hint).font(sans(12.5)).color(pal.soft()));
            });
        }
    });
}

/// Fills between a line and a flat edge as one mesh, so no seams show.
fn fill(painter: &egui::Painter, line: &[Pos2], edge: f32, colour: Color32) {
    let mut mesh = egui::Mesh::default();
    for (i, q) in line.iter().enumerate() {
        mesh.colored_vertex(*q, colour);
        mesh.colored_vertex(Pos2::new(q.x, edge), colour);
        if i > 0 {
            let b = 2 * i as u32;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b + 1, b);
        }
    }
    painter.add(EShape::mesh(mesh));
}
