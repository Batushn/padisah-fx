//! Padisah Limiter's editor: a poster. The Gain is set huge and is the
//! control; Brick stands on it and holds back a wave that grows with the
//! gain reduction. On the right: the last few seconds as a waveform, what
//! hits the wall faint and what comes out in ink, the ceiling dashed and
//! the gain reduction hanging below; under it the loudness, live.

use crate::dsp::{Mode, Settings};
use crate::plugin::{LimiterParams, Meters};
use nih_plug::prelude::{Editor, ParamSetter};
use nih_plug_egui::create_egui_editor;
use padisah_fx_ui::egui::{self, Align2, Pos2, Rect, Sense, Shape, Vec2};
use padisah_fx_ui::family;
use padisah_fx_ui::{approach, bold, ease, intro, sans, stroke, Palette};
use std::sync::atomic::Ordering;
use std::sync::Arc;

pub const WIDTH: u32 = 860;
pub const HEIGHT: u32 = 540;

const HISTORY: usize = 180;
/// Full scale sits this far up the waveform's half height, so overs show.
const FULL: f32 = 0.78;

fn palette_of(m: Mode) -> Palette {
    match m {
        Mode::Clean => family::NAVY,
        Mode::Punch => family::NAVY_PUNCH,
        Mode::Loud => family::NAVY_LOUD,
    }
}

fn subtitle(m: Mode) -> &'static str {
    match m {
        Mode::Clean => "dB into the wall, clean and clear",
        Mode::Punch => "dB into the wall, the hits first",
        Mode::Loud => "dB into the wall, as loud as it gets",
    }
}

struct Frame {
    /// What hits the wall (input after the gain), what comes out, linear.
    hits: f32,
    out: f32,
    gr: f32,
}

struct View {
    text: String,
    old_text: String,
    changed: f64,
    reduction: f32,
    history: Vec<Frame>,
    meter_in: f32,
    meter_out: f32,
    last_sub: Option<(&'static str, &'static str, f64)>,
    stage_x: Option<f32>,
    brick: crate::mascot::Brick,
    presets: padisah_fx_ui::presets::Presets,
}

impl Default for View {
    fn default() -> Self {
        Self {
            presets: padisah_fx_ui::presets::Presets::new("limiter", crate::presets::PRESETS),
            text: String::new(),
            old_text: String::new(),
            changed: -10.0,
            reduction: 0.0,
            history: Vec::with_capacity(HISTORY),
            meter_in: 0.0,
            meter_out: 0.0,
            last_sub: None,
            stage_x: None,
            brick: crate::mascot::Brick::default(),
        }
    }
}

fn meter_k(level: f32) -> f32 {
    ((padisah_fx_ui::gain_db(level) + 48.0) / 51.0).clamp(0.0, 1.0)
}

pub fn create(params: Arc<LimiterParams>, meters: Arc<Meters>) -> Option<Box<dyn Editor>> {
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
            let s = p.settings();

            view.reduction = if m.reduction > view.reduction {
                m.reduction
            } else {
                view.reduction + (m.reduction - view.reduction) * approach(dt, 0.08)
            };
            if view.history.len() == HISTORY {
                view.history.remove(0);
            }
            let drive = padisah_fx_dsp::db_to_gain(s.gain_db);
            let back = if s.unity { drive } else { 1.0 };
            view.history.push(Frame { hits: m.input * drive, out: m.output * back, gr: m.reduction });
            for (v, lvl) in [(&mut view.meter_in, m.input), (&mut view.meter_out, m.output)] {
                let t = meter_k(lvl);
                *v = if t > *v { t } else { *v + (t - *v) * approach(dt, 0.25) };
            }
            ctx.request_repaint();

            let mode: Mode = p.mode.value().into();
            let pal = padisah_fx_ui::palette(ctx, palette_of(mode));
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(pal.paper))
                .show(ctx, |ui| poster(ui, setter, p, &meters, view, mode, &pal, dt, now));
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn poster(ui: &mut egui::Ui, setter: &ParamSetter, p: &LimiterParams, meters: &Meters, view: &mut View, mode: Mode, pal: &Palette, dt: f32, now: f64) {
    let full = ui.max_rect();
    let o = full.min;
    let t = intro(ui.ctx());
    let appear = ease(t / 0.45);
    let painter = ui.painter().clone();
    let s = p.settings();

    // ------------------------------------------------------------- numerals
    let text = format!("{:.1}", s.gain_db);
    if text != view.text {
        view.old_text = std::mem::replace(&mut view.text, text.clone());
        view.changed = now;
    }
    let mut size: f32 = 236.0;
    let w = painter.layout_no_wrap(text.clone(), padisah_fx_ui::display(size), pal.type_).size().x;
    if w > 340.0 {
        size *= 340.0 / w;
    }
    let font = padisah_fx_ui::display(size);
    let origin = o + Vec2::new(24.0, full.height() - 22.0 - 1.18 * size);
    let top = origin.y + size * 0.322;

    // ------------------------------------------------------------- stage
    let sx = *view.stage_x.get_or_insert(o.x + 190.0);
    padisah_fx_ui::stage(&painter, Pos2::new(sx, top - 96.0), 136.0 * appear, pal);

    let galley = painter.layout_no_wrap(text.clone(), font.clone(), pal.type_);
    let area = Rect::from_min_size(origin, galley.size());
    let clip = painter.with_clip_rect(Rect::from_min_max(Pos2::new(o.x, top - 6.0), Pos2::new(o.x + 420.0, full.max.y)));
    let k = ease(((now - view.changed) / 0.18) as f32);
    let rise = (1.0 - k) * size * 0.25;
    // the shadow shoves against the wall with the reduction
    let shove = (view.reduction / 9.0).min(1.0) * 8.0;
    clip.galley_with_override_text_color(origin + Vec2::new(6.0 + shove, 4.0 + rise), galley.clone(), pal.ink.gamma_multiply(0.85));
    if k < 1.0 {
        let old = painter.layout_no_wrap(view.old_text.clone(), font, pal.type_);
        clip.galley(origin - Vec2::new(0.0, k * size * 0.25), old, pal.type_.gamma_multiply(1.0 - k));
    }
    clip.galley(origin + Vec2::new(0.0, rise), galley, pal.type_);
    painter.text(Pos2::new(area.max.x + 8.0, origin.y + size * 1.17), Align2::LEFT_BOTTOM, "dB", sans(20.0), pal.soft());
    let num = ui.interact(area.shrink2(Vec2::new(0.0, size * 0.18)), ui.id().with("gain-num"), Sense::click_and_drag());
    padisah_fx_ui::param_drag(ui, &num, setter, &p.gain, 0.003);
    num.on_hover_text("Drag to set the gain · double-click resets");
    let sx = sx + (area.center().x - sx) * approach(dt, 0.12);
    view.stage_x = Some(sx);

    let feet = Pos2::new(sx, top);
    let hit = ui.interact(view.brick.bounds(), ui.id().with("brick"), Sense::click());
    let input = crate::mascot::Input {
        dt,
        time: now,
        reduction: view.reduction,
        true_peak: s.true_peak,
        mode,
        pointer: ui.input(|i| i.pointer.hover_pos()),
        hovered: hit.hovered(),
        clicked: hit.clicked(),
    };
    if hit.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    view.brick.update(&input);
    view.brick.draw(&painter, feet, 1.0, &input);

    // ------------------------------------------------------------- title
    painter.text(o + Vec2::new(34.0, 34.0), Align2::LEFT_CENTER, "Padisah FX Limiter", bold(23.0), pal.type_.gamma_multiply(appear));
    let sub_now = subtitle(mode);
    let (from, to, at) = match view.last_sub {
        Some((a, b, at)) if b == sub_now => (a, b, at),
        Some((_, b, _)) => (b, sub_now, now),
        None => (sub_now, sub_now, now - 10.0),
    };
    view.last_sub = Some((from, to, at));
    let k = ease(((now - at) / 0.4) as f32);
    let sub = o + Vec2::new(34.0, 60.0);
    if k < 1.0 {
        painter.text(sub - Vec2::new(0.0, 10.0 * k), Align2::LEFT_CENTER, from, sans(16.0), pal.soft().gamma_multiply((1.0 - k) * appear));
    }
    painter.text(sub + Vec2::new(0.0, 10.0 * (1.0 - k)), Align2::LEFT_CENTER, to, sans(16.0), pal.soft().gamma_multiply(k * appear));

    // ------------------------------------------------------------- mode
    let top_right = Rect::from_min_max(o + Vec2::new(430.0, 16.0), Pos2::new(full.max.x - 30.0, o.y + 56.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(top_right).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
        padisah_fx_ui::choice(ui, setter, &p.mode, None, pal, 15.0);
    });

    // ------------------------------------------------------------- waveform
    let reveal = ease((t - 0.15) / 0.8);
    let wave_r = Rect::from_min_max(Pos2::new(full.max.x - 420.0, o.y + 84.0), Pos2::new(full.max.x - 48.0, o.y + 254.0));
    let gr_r = Rect::from_min_max(Pos2::new(wave_r.min.x, wave_r.max.y + 10.0), Pos2::new(wave_r.max.x, wave_r.max.y + 44.0));
    waveform(&painter, wave_r, gr_r, &s, view, pal, reveal);

    // ------------------------------------------------------------- meters
    let mx = full.max.x - 30.0;
    for (i, k) in [view.meter_in, view.meter_out].iter().enumerate() {
        let x = mx + i as f32 * 9.0 - 4.0;
        padisah_fx_ui::level_line(&painter, Rect::from_min_max(Pos2::new(x, wave_r.min.y), Pos2::new(x + 4.0, gr_r.max.y)), *k, pal);
    }

    // ------------------------------------------------------------- loudness
    let lr = Rect::from_min_max(Pos2::new(wave_r.min.x, gr_r.max.y + 32.0), Pos2::new(full.max.x - 30.0, gr_r.max.y + 82.0));
    loudness(ui, &painter, lr, meters, pal, appear);

    // ------------------------------------------------------------- knobs
    let row = Rect::from_min_max(Pos2::new(full.max.x - 30.0 - 4.0 * 68.0, o.y + 404.0), Pos2::new(full.max.x - 30.0, o.y + 490.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Min)), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        padisah_fx_ui::knob(ui, setter, &p.ceiling, "Ceiling", pal, 34.0, false);
        padisah_fx_ui::knob(ui, setter, &p.release, "Release", pal, 34.0, false);
        padisah_fx_ui::knob(ui, setter, &p.lookahead, "Look-ahead", pal, 34.0, false);
        padisah_fx_ui::knob(ui, setter, &p.link, "Link", pal, 34.0, false);
    });

    // ------------------------------------------------------------- footer
    let foot = Rect::from_min_max(Pos2::new(wave_r.min.x - 20.0, o.y + 494.0), Pos2::new(full.max.x - 30.0, o.y + 528.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(foot).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
        padisah_fx_ui::toggle(ui, setter, &p.unity, "Unity gain", pal, 14.0);
        ui.add_space(14.0);
        padisah_fx_ui::toggle(ui, setter, &p.true_peak, "True peak", pal, 14.0);
    });

    // ------------------------------------------------------------- presets
    let bar = Rect::from_min_size(o + Vec2::new(290.0, 18.0), Vec2::new(230.0, 32.0));
    view.presets.ui(ui, bar, setter, p, &p.preset, pal);
}

/// The last few seconds, mirrored around the middle: what hits the wall
/// faint, what comes out in ink, the ceiling dashed; the gain reduction a
/// curtain in its own strip below.
fn waveform(painter: &egui::Painter, r: Rect, gr_r: Rect, s: &Settings, view: &View, pal: &Palette, reveal: f32) {
    let mid = r.center().y;
    let half = r.height() * 0.5;
    let amp = |v: f32| (v * FULL).min(1.0) * half;
    let ceiling = padisah_fx_dsp::db_to_gain(s.ceiling_db);
    let x_of = |i: usize, n: usize| r.max.x - (n - 1 - i) as f32 / (HISTORY - 1) as f32 * r.width();
    let n = view.history.len();
    if n >= 2 && reveal >= 1.0 {
        let mut mesh_in = egui::Mesh::default();
        let mut mesh_out = egui::Mesh::default();
        let faint = pal.type_.gamma_multiply(0.22);
        for (i, f) in view.history.iter().enumerate() {
            let x = x_of(i, n);
            for (mesh, v, c) in [(&mut mesh_in, f.hits, faint), (&mut mesh_out, f.out, pal.ink)] {
                let a = amp(v).max(0.6);
                mesh.colored_vertex(Pos2::new(x, mid - a), c);
                mesh.colored_vertex(Pos2::new(x, mid + a), c);
                if i > 0 {
                    let b = 2 * i as u32;
                    mesh.add_triangle(b - 2, b - 1, b);
                    mesh.add_triangle(b - 1, b + 1, b);
                }
            }
        }
        painter.add(Shape::mesh(mesh_in));
        painter.add(Shape::mesh(mesh_out));
        // the reduction: 12 dB reaches the bottom of its strip
        let curtain: Vec<Pos2> = view.history.iter().enumerate().map(|(i, f)| Pos2::new(x_of(i, n), gr_r.min.y + (f.gr / 12.0).clamp(0.0, 1.0) * gr_r.height())).collect();
        band(painter, &curtain, gr_r.min.y, pal.ink.gamma_multiply(0.35));
        painter.add(Shape::line(curtain, stroke(3.0, pal.ink)));
    }
    // the ceiling, top and bottom
    for sign in [-1.0f32, 1.0] {
        let y = mid + sign * amp(ceiling);
        painter.extend(Shape::dashed_line(&[Pos2::new(r.min.x, y), Pos2::new(r.max.x, y)], stroke(1.6, pal.type_.gamma_multiply(0.75 * reveal)), 6.0, 6.0));
    }
    painter.text(Pos2::new(r.min.x, mid - amp(ceiling) - 10.0), Align2::LEFT_CENTER, format!("ceiling {:.1} dB{}", s.ceiling_db, if s.true_peak { "TP" } else { "" }), sans(13.0), pal.soft().gamma_multiply(reveal));
    painter.line_segment([gr_r.left_top(), gr_r.right_top()], stroke(1.6, pal.faint()));
    painter.text(Pos2::new(gr_r.max.x, gr_r.max.y + 12.0), Align2::RIGHT_CENTER, format!("−{:.1} dB", view.reduction), sans(13.0), pal.soft());
    painter.text(Pos2::new(gr_r.min.x, gr_r.max.y + 12.0), Align2::LEFT_CENTER, "gain reduction", sans(13.0), pal.soft());
}

/// Momentary, short-term and integrated loudness and the true peak; a
/// click on the integrated starts it over.
fn loudness(ui: &mut egui::Ui, painter: &egui::Painter, r: Rect, meters: &Meters, pal: &Palette, appear: f32) {
    let read = |a: &nih_plug::prelude::AtomicF32| a.load(Ordering::Relaxed);
    let fmt = |v: f32| if v < -70.0 { "–".to_string() } else { format!("{v:.1}").replace('-', "−") };
    let tp = padisah_fx_ui::gain_db(read(&meters.true_peak).max(1e-7));
    let cols = [
        ("momentary", fmt(read(&meters.momentary)), "LUFS"),
        ("short term", fmt(read(&meters.short_term)), "LUFS"),
        ("integrated", fmt(read(&meters.integrated)), "LUFS"),
        ("true peak", fmt(tp), "dBTP"),
    ];
    let w = r.width() / 4.0;
    for (i, (label, value, unit)) in cols.iter().enumerate() {
        let x = r.min.x + i as f32 * w;
        painter.text(Pos2::new(x, r.min.y), Align2::LEFT_TOP, *label, sans(13.0), pal.soft().gamma_multiply(appear));
        let g = painter.layout_no_wrap(value.clone(), bold(24.0), pal.type_.gamma_multiply(appear));
        let vw = g.size().x;
        painter.galley(Pos2::new(x, r.min.y + 18.0), g, pal.type_);
        painter.text(Pos2::new(x + vw + 4.0, r.min.y + 42.0), Align2::LEFT_BOTTOM, *unit, sans(12.0), pal.soft().gamma_multiply(appear));
        if i == 2 {
            let hit = ui.interact(Rect::from_min_size(Pos2::new(x, r.min.y), Vec2::new(w - 8.0, 48.0)), ui.id().with("lufs-reset"), Sense::click());
            if hit.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if hit.clicked() {
                meters.reset.store(true, Ordering::Relaxed);
            }
            hit.on_hover_text("Click to start the integrated loudness and true peak over");
        }
    }
}

/// Fills between a line and a flat edge as one mesh, so no seams show.
fn band(painter: &egui::Painter, line: &[Pos2], edge: f32, colour: egui::Color32) {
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
    painter.add(Shape::mesh(mesh));
}
