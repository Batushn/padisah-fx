//! Padisah Reverb's editor: a poster. The Decay time is set huge and is the
//! control; on the right the tail is drawn as a thick ink stroke (early
//! reflections, then a straight slope down to silence), and every hit sends
//! a ripple out across it that fades as the reverb would.

use crate::dsp::{self, Mode};
use crate::plugin::{Meters, ReverbParams};
use nih_plug::prelude::{Editor, Param, ParamSetter};
use nih_plug_egui::create_egui_editor;
use padisah_fx_ui::egui::{self, Align2, Pos2, Rect, Sense, Shape, Vec2};
use padisah_fx_ui::family;
use padisah_fx_ui::{approach, bold, ease, intro, sans, stroke, Palette};
use std::sync::Arc;

pub const WIDTH: u32 = 860;
pub const HEIGHT: u32 = 540;

const TAIL_POINTS: usize = 120;
const RIPPLES: usize = 10;

fn palette_of(m: Mode) -> Palette {
    match m {
        Mode::Room => family::SKY_DEEP,
        Mode::Hall => family::SKY,
        Mode::Plate => family::SKY_STEEL,
        Mode::Cloud => family::SKY_LILAC,
    }
}

fn subtitle(m: Mode) -> &'static str {
    match m {
        Mode::Room => "seconds of a warm room",
        Mode::Hall => "seconds of a concert hall",
        Mode::Plate => "seconds of a steel plate",
        Mode::Cloud => "seconds of drifting cloud",
    }
}

struct View {
    decay: f32,
    decay_vel: f32,
    tail: Option<[f32; TAIL_POINTS]>,
    last_input: f32,
    /// (time born, strength)
    ripples: Vec<(f64, f32)>,
    meter_in: f32,
    meter_out: f32,
    last_model: Option<(Mode, Mode, f64)>,
    wet: f32,
    /// Where the stage (and Puff) stands, following the numerals' centre.
    stage_x: Option<f32>,
    puff: crate::mascot::Puff,
    presets: padisah_fx_ui::presets::Presets,
}

impl Default for View {
    fn default() -> Self {
        Self {
            presets: padisah_fx_ui::presets::Presets::new("reverb", crate::presets::PRESETS),
            decay: 0.0,
            decay_vel: 0.0,
            tail: None,
            last_input: 0.0,
            ripples: Vec::with_capacity(RIPPLES),
            meter_in: 0.0,
            meter_out: 0.0,
            last_model: None,
            wet: 0.0,
            stage_x: None,
            puff: crate::mascot::Puff::default(),
        }
    }
}

fn meter_k(level: f32) -> f32 {
    ((padisah_fx_ui::gain_db(level) + 48.0) / 51.0).clamp(0.0, 1.0)
}

pub fn create(params: Arc<ReverbParams>, meters: Arc<Meters>) -> Option<Box<dyn Editor>> {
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

            let target = p.decay.value();
            let (k, c) = (160.0, 25.0);
            view.decay_vel += (k * (target - view.decay) - c * view.decay_vel) * dt;
            view.decay += view.decay_vel * dt;
            // a hit sends a ripple
            if m.input > view.last_input * 1.6 + 0.03 && !p.freeze.value() {
                if view.ripples.len() == RIPPLES {
                    view.ripples.remove(0);
                }
                view.ripples.push((now, m.input.min(1.0)));
            }
            view.last_input += (m.input - view.last_input) * approach(dt, 0.05);
            view.wet = if m.wet > view.wet { m.wet } else { view.wet + (m.wet - view.wet) * approach(dt, 0.2) };
            for (v, lvl) in [(&mut view.meter_in, m.input), (&mut view.meter_out, m.output)] {
                let t = meter_k(lvl);
                *v = if t > *v { t } else { *v + (t - *v) * approach(dt, 0.25) };
            }
            ctx.request_repaint();

            let mode: Mode = p.mode.value().into();
            let pal = padisah_fx_ui::palette(ctx, palette_of(mode));
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(pal.paper))
                .show(ctx, |ui| poster(ui, setter, p, view, mode, &pal, dt, now));
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn poster(ui: &mut egui::Ui, setter: &ParamSetter, p: &ReverbParams, view: &mut View, mode: Mode, pal: &Palette, dt: f32, now: f64) {
    let full = ui.max_rect();
    let o = full.min;
    let t = intro(ui.ctx());
    let appear = ease(t / 0.45);
    let painter = ui.painter().clone();

    // ------------------------------------------------------------- stage
    // Puff is the star: a big sun behind it, Puff standing on top of the
    // Decay numerals, which hold it up like a plinth.
    let two = ease((view.decay - 9.4) / 0.6);
    let size = 250.0 - 46.0 * two;
    let origin = o + Vec2::new(28.0, full.height() - 22.0 - 1.18 * size);
    let top = origin.y + size * 0.322;
    let sx = *view.stage_x.get_or_insert(o.x + 200.0);
    padisah_fx_ui::stage(&painter, Pos2::new(sx, top - 84.0), 136.0 * appear, pal);

    // ---------------------------------------------------------------- numerals
    // the echo: a faint copy trailing behind, further with longer decays
    let echo = (view.decay / 20.0).sqrt() * 14.0 + 4.0;
    padisah_fx_ui::odometer(&painter, origin + Vec2::new(echo, -echo * 0.5), view.decay, size, pal.type_.gamma_multiply(0.18));
    let area = padisah_fx_ui::odometer(&painter, origin, view.decay, size, pal.type_);
    let num = ui.interact(area.shrink2(Vec2::new(0.0, size * 0.18)), ui.id().with("decay-num"), Sense::click_and_drag());
    padisah_fx_ui::param_drag(ui, &num, setter, &p.decay, 0.003);
    num.on_hover_text("Drag to set the decay · double-click resets");
    let sx = sx + (area.center().x - sx) * approach(dt, 0.12);
    view.stage_x = Some(sx);

    // Puff stands in the middle of the numerals
    let feet = Pos2::new(sx, top);
    let hit = ui.interact(view.puff.bounds(), ui.id().with("puff"), Sense::click());
    let input = crate::mascot::Input {
        dt,
        time: now,
        level: view.last_input,
        wet: view.wet,
        decay: p.decay.unmodulated_normalized_value(),
        frozen: p.freeze.value(),
        era: p.era.value().into(),
        mode,
        pointer: ui.input(|i| i.pointer.hover_pos()),
        hovered: hit.hovered(),
        clicked: hit.clicked(),
    };
    if hit.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    view.puff.update(&input);
    view.puff.draw(&painter, feet, 1.15, &input);

    // ------------------------------------------------------------- title
    painter.text(o + Vec2::new(34.0, 34.0), Align2::LEFT_CENTER, "Padisah FX Reverb", bold(23.0), pal.type_.gamma_multiply(appear));
    let (from, to, at) = match view.last_model {
        Some((a, b, at)) if b == mode => (a, b, at),
        Some((_, b, _)) => (b, mode, now),
        None => (mode, mode, now - 10.0),
    };
    view.last_model = Some((from, to, at));
    let k = ease(((now - at) / 0.4) as f32);
    let sub = o + Vec2::new(34.0, 60.0);
    if k < 1.0 {
        painter.text(sub - Vec2::new(0.0, 10.0 * k), Align2::LEFT_CENTER, subtitle(from), sans(16.0), pal.soft().gamma_multiply((1.0 - k) * appear));
    }
    painter.text(sub + Vec2::new(0.0, 10.0 * (1.0 - k)), Align2::LEFT_CENTER, subtitle(to), sans(16.0), pal.soft().gamma_multiply(k * appear));

    // ------------------------------------------------------------- mode
    let top_right = Rect::from_min_max(o + Vec2::new(430.0, 16.0), Pos2::new(full.max.x - 30.0, o.y + 56.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(top_right).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
        padisah_fx_ui::choice(ui, setter, &p.mode, None, pal, 15.0);
    });

    // ------------------------------------------------------------- knobs
    let row = |y: f32, n: f32| Rect::from_min_max(Pos2::new(full.max.x - 30.0 - n * 68.0, o.y + y), Pos2::new(full.max.x - 30.0, o.y + y + 86.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(row(74.0, 5.0)).layout(egui::Layout::left_to_right(egui::Align::Min)), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        padisah_fx_ui::knob(ui, setter, &p.size, "Size", pal, 34.0, false);
        padisah_fx_ui::knob(ui, setter, &p.predelay, "Pre-delay", pal, 34.0, false);
        padisah_fx_ui::knob(ui, setter, &p.damping, "Damping", pal, 34.0, false);
        padisah_fx_ui::knob(ui, setter, &p.modulation, "Drift", pal, 34.0, false);
        padisah_fx_ui::knob(ui, setter, &p.early, "Early", pal, 34.0, false);
    });
    ui.scope_builder(egui::UiBuilder::new().max_rect(row(404.0, 6.0)).layout(egui::Layout::left_to_right(egui::Align::Min)), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        padisah_fx_ui::knob(ui, setter, &p.low_cut, "Low cut", pal, 34.0, false);
        padisah_fx_ui::knob(ui, setter, &p.high_cut, "High cut", pal, 34.0, false);
        padisah_fx_ui::knob(ui, setter, &p.width, "Width", pal, 34.0, false);
        padisah_fx_ui::knob(ui, setter, &p.shimmer, "Shimmer", pal, 34.0, false);
        padisah_fx_ui::knob(ui, setter, &p.ducking, "Ducking", pal, 34.0, false);
        padisah_fx_ui::knob(ui, setter, &p.mix, "Mix", pal, 34.0, false);
    });

    // ------------------------------------------------------------- the tail
    let plot = Rect::from_min_max(Pos2::new(full.max.x - 380.0, o.y + 190.0), Pos2::new(full.max.x - 48.0, o.y + 368.0));
    let s = p.settings();
    let frozen = s.freeze;
    let span = (s.decay_s * 1.25 + s.predelay_ms * 0.001).clamp(0.5, 26.0);
    let x_of = |sec: f32| plot.min.x + (sec / span) * plot.width();
    // drawn as amplitude, not dB: the tail swoops down like a sound fading
    let y_of = |db: f32| plot.max.y - 10f32.powf(db.max(-66.0) / 20.0).powf(0.75) * plot.height();
    let target: [f32; TAIL_POINTS] = std::array::from_fn(|i| {
        let sec = i as f32 / (TAIL_POINTS - 1) as f32 * span;
        if frozen {
            if sec * 1000.0 < s.predelay_ms { -66.0 } else { -2.0 }
        } else {
            dsp::envelope_db(&s, sec).max(-66.0)
        }
    });
    let shown = view.tail.get_or_insert(target);
    let kk = approach(dt, 0.09);
    for (a, b) in shown.iter_mut().zip(target.iter()) {
        *a += (b - *a) * kk;
    }
    // ripples from where the sound enters
    let start = Pos2::new(x_of(s.predelay_ms * 0.001), plot.center().y);
    let life = if frozen { 1e9 } else { s.decay_s.clamp(0.6, 8.0) as f64 };
    let clip = painter.with_clip_rect(plot.expand2(Vec2::new(0.0, 6.0)));
    view.ripples.retain(|(born, _)| now - born < life);
    for (born, strength) in &view.ripples {
        let age = ((now - born) / life) as f32;
        let r = 10.0 + age.min(1.0) * plot.width() * 0.9;
        let a = if frozen { 0.5 } else { (1.0 - age).powf(1.5) } * strength;
        clip.circle_stroke(start, r, stroke(2.0 + 3.0 * (1.0 - age.min(1.0)), pal.type_.gamma_multiply(0.45 * a)));
    }
    // early reflections as ticks
    let reveal = ease((t - 0.15) / 0.8);
    for (ms, g) in dsp::early_taps(mode, s.size) {
        let sec = s.predelay_ms * 0.001 + ms * 0.001;
        let x = x_of(sec);
        let h = g * plot.height() * 0.5 * s.early * reveal;
        painter.line_segment([Pos2::new(x, plot.max.y), Pos2::new(x, plot.max.y - h)], stroke(4.0, pal.ink));
    }
    let n = ((TAIL_POINTS as f32 * reveal) as usize).min(TAIL_POINTS);
    if n >= 2 {
        let pts: Vec<Pos2> = shown[..n]
            .iter()
            .enumerate()
            .map(|(i, db)| Pos2::new(x_of(i as f32 / (TAIL_POINTS - 1) as f32 * span), y_of(*db)))
            .collect();
        painter.add(Shape::line(pts.clone(), stroke(12.0, pal.ink)));
        painter.circle_filled(pts[0], 6.0, pal.ink);
        painter.circle_filled(*pts.last().unwrap(), 6.0, pal.ink);
    }
    // a light axis: silence
    painter.extend(Shape::dashed_line(&[Pos2::new(plot.min.x, plot.max.y + 8.0), Pos2::new(plot.max.x, plot.max.y + 8.0)], stroke(1.6, pal.faint()), 5.0, 7.0));
    painter.text(
        Pos2::new(plot.min.x, plot.max.y + 22.0),
        Align2::LEFT_CENTER,
        if frozen { "frozen".to_string() } else { format!("{span:.1} s") },
        sans(13.0),
        pal.soft(),
    );

    // ------------------------------------------------------------- meters
    let mx = full.max.x - 30.0;
    for (i, k) in [view.meter_in, view.meter_out].iter().enumerate() {
        let x = mx + i as f32 * 9.0 - 4.0;
        padisah_fx_ui::level_line(&painter, Rect::from_min_max(Pos2::new(x, plot.min.y), Pos2::new(x + 4.0, plot.max.y)), *k, pal);
    }

    // ------------------------------------------------------------- footer
    let foot = Rect::from_min_max(Pos2::new(plot.min.x, o.y + 494.0), Pos2::new(full.max.x - 30.0, o.y + 528.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(foot).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
        padisah_fx_ui::toggle(ui, setter, &p.freeze, "Freeze", pal, 14.0);
        ui.add_space(18.0);
        padisah_fx_ui::choice(ui, setter, &p.era, None, pal, 14.0);
    });

    // ------------------------------------------------------------- presets
    let bar = Rect::from_min_size(o + Vec2::new(290.0, 18.0), Vec2::new(230.0, 32.0));
    view.presets.ui(ui, bar, setter, p, &p.preset, pal);
}
