//! Padisah Saturator's editor: a poster. The Drive value is set huge and is
//! itself the control; the transfer curve is a thick ink stroke over it.
//! Each model has its own colours and the poster glides between them; when
//! the shaper works hard, the print layers drift out of register.

use crate::dsp::{self, Model};
use crate::plugin::{Meters, SaturatorParams};
use nih_plug::prelude::{Editor, Param, ParamSetter};
use nih_plug_egui::create_egui_editor;
use padisah_fx_ui::egui::{self, Align2, Pos2, Rect, Sense, Shape, Vec2};
use padisah_fx_ui::family;
use padisah_fx_ui::{approach, bold, ease, intro, sans, stroke, Palette};
use std::sync::Arc;

pub const WIDTH: u32 = 860;
pub const HEIGHT: u32 = 540;

const CURVE_POINTS: usize = 240;
const R: f32 = 1.15;

fn palette_of(m: Model) -> Palette {
    match m {
        Model::Ember => family::TOMATO,
        Model::Tube => family::TOMATO_DEEP,
        Model::Tape => family::TOMATO_BRICK,
        Model::Blaze => family::TOMATO_HOT,
    }
}

fn subtitle(m: Model) -> &'static str {
    match m {
        Model::Ember => "dB of drive into warm embers",
        Model::Tube => "dB of drive into a tube",
        Model::Tape => "dB of drive onto tape",
        Model::Blaze => "dB of drive into the fire",
    }
}

struct View {
    /// Drive as shown: a spring that follows the parameter (it rolls up
    /// from zero when the editor opens).
    drive: f32,
    drive_vel: f32,
    /// The curve as drawn, easing towards the current shape.
    curve: Option<[f32; CURVE_POINTS]>,
    heat: f32,
    level: f32,
    dot: f32,
    meter_in: f32,
    meter_out: f32,
    /// The model before the last switch and when it switched, for the
    /// subtitle's hand-over.
    last_model: Option<(Model, Model, f64)>,
    /// Where the stage (and Pep) stands, following the numerals' centre.
    stage_x: Option<f32>,
    pep: crate::mascot::Pep,
    presets: padisah_fx_ui::presets::Presets,
}

impl Default for View {
    fn default() -> Self {
        Self {
            presets: padisah_fx_ui::presets::Presets::new("saturator", crate::presets::PRESETS),
            drive: 0.0,
            drive_vel: 0.0,
            curve: None,
            heat: 0.0,
            level: 0.0,
            dot: 0.0,
            meter_in: 0.0,
            meter_out: 0.0,
            last_model: None,
            stage_x: None,
            pep: crate::mascot::Pep::default(),
        }
    }
}

fn meter_k(level: f32) -> f32 {
    ((padisah_fx_ui::gain_db(level) + 48.0) / 51.0).clamp(0.0, 1.0)
}

pub fn create(params: Arc<SaturatorParams>, meters: Arc<Meters>) -> Option<Box<dyn Editor>> {
    create_egui_editor(
        params.editor_state.clone(),
        View::default(),
        |ctx, view| {
            padisah_fx_ui::install(ctx);
            *view = View::default();
        },
        move |ctx, setter, view| {
            let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.05);
            let m = meters.take();
            let p = &params;

            // springs and smoothing
            let target = p.drive.value();
            let (k, c) = (160.0, 25.0);
            view.drive_vel += (k * (target - view.drive) - c * view.drive_vel) * dt;
            view.drive += view.drive_vel * dt;
            view.heat += (m.heat.min(1.0) - view.heat) * approach(dt, 0.18);
            let kl = if m.input > view.level { approach(dt, 0.01) } else { approach(dt, 0.16) };
            view.level += (m.input - view.level) * kl;
            view.dot += (view.level - view.dot) * approach(dt, 0.05);
            for (v, lvl) in [(&mut view.meter_in, m.input), (&mut view.meter_out, m.output)] {
                let t = meter_k(lvl);
                *v = if t > *v { t } else { *v + (t - *v) * approach(dt, 0.25) };
            }
            ctx.request_repaint();

            let model: Model = p.model.value().into();
            let pal = padisah_fx_ui::palette(ctx, palette_of(model));
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(pal.paper))
                .show(ctx, |ui| poster(ui, setter, p, view, model, &pal, dt));
        },
    )
}

fn poster(ui: &mut egui::Ui, setter: &ParamSetter, p: &SaturatorParams, view: &mut View, model: Model, pal: &Palette, dt: f32) {
    let full = ui.max_rect();
    let o = full.min;
    let t = intro(ui.ctx());
    let appear = ease(t / 0.45);
    let painter = ui.painter().clone();

    // ------------------------------------------------------------- stage
    // Pep is the star: a big sun behind it, Pep standing on top of the
    // Drive numerals, which hold it up like a plinth.
    let two = ease((view.drive - 9.4) / 0.6);
    let size = 250.0 - 46.0 * two;
    let origin = o + Vec2::new(28.0, full.height() - 22.0 - 1.18 * size);
    let top = origin.y + size * 0.322;
    let sx = *view.stage_x.get_or_insert(o.x + 200.0);
    padisah_fx_ui::stage(&painter, Pos2::new(sx, top - 92.0), 136.0 * appear, pal);

    // ---------------------------------------------------------------- numerals
    // the value is the control: drag it
    let shift = view.heat * 11.0;
    // misregistered layer first, then the type on top
    if shift > 0.4 {
        padisah_fx_ui::odometer(&painter, origin + Vec2::new(shift, -shift * 0.55), view.drive, size, pal.ink.gamma_multiply(0.92));
    }
    let area = padisah_fx_ui::odometer(&painter, origin, view.drive, size, pal.type_);
    let num = ui.interact(area.shrink2(Vec2::new(0.0, size * 0.18)), ui.id().with("drive-num"), Sense::click_and_drag());
    padisah_fx_ui::param_drag(ui, &num, setter, &p.drive, 0.003);
    num.on_hover_text("Drag to drive · double-click resets");
    let sx = sx + (area.center().x - sx) * approach(dt, 0.12);
    view.stage_x = Some(sx);

    // Pep stands in the middle of the numerals
    let feet = Pos2::new(sx, top);
    let hit = ui.interact(view.pep.bounds(), ui.id().with("pep"), Sense::click());
    let input = crate::mascot::Input {
        dt,
        time: ui.input(|i| i.time),
        level: view.level,
        heat: view.heat,
        drive: p.drive.unmodulated_normalized_value(),
        drive_vel: view.drive_vel,
        model,
        pointer: ui.input(|i| i.pointer.hover_pos()),
        hovered: hit.hovered(),
        clicked: hit.clicked(),
    };
    if hit.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    view.pep.update(&input);
    view.pep.draw(&painter, feet, 0.98, &input);

    // ------------------------------------------------------------- title
    let title_col = pal.type_.gamma_multiply(appear);
    painter.text(o + Vec2::new(34.0, 34.0), Align2::LEFT_CENTER, "Padisah FX Saturator", bold(23.0), title_col);
    // the subtitle hands over when the model changes: the old line lifts
    // away as the new one rises in
    let now = ui.input(|i| i.time);
    let (from, to, at) = match view.last_model {
        Some((a, b, at)) if b == model => (a, b, at),
        Some((_, b, _)) => (b, model, now),
        None => (model, model, now - 10.0),
    };
    view.last_model = Some((from, to, at));
    let k = ease(((now - at) / 0.4) as f32);
    let sub = o + Vec2::new(34.0, 60.0);
    if k < 1.0 {
        painter.text(sub - Vec2::new(0.0, 10.0 * k), Align2::LEFT_CENTER, subtitle(from), sans(16.0), pal.soft().gamma_multiply((1.0 - k) * appear));
    }
    painter.text(sub + Vec2::new(0.0, 10.0 * (1.0 - k)), Align2::LEFT_CENTER, subtitle(to), sans(16.0), pal.soft().gamma_multiply(k * appear));

    // ------------------------------------------------------------- model
    let top_right = Rect::from_min_max(o + Vec2::new(430.0, 16.0), Pos2::new(full.max.x - 30.0, o.y + 56.0));
    ui.scope_builder(
        egui::UiBuilder::new().max_rect(top_right).layout(egui::Layout::right_to_left(egui::Align::Center)),
        |ui| {
            padisah_fx_ui::choice(ui, setter, &p.model, None, pal, 15.0);
        },
    );

    // ------------------------------------------------------------- knobs
    let knobs = Rect::from_min_max(Pos2::new(full.max.x - 30.0 - 5.0 * 68.0, o.y + 74.0), Pos2::new(full.max.x - 30.0, o.y + 160.0));
    ui.scope_builder(
        egui::UiBuilder::new().max_rect(knobs).layout(egui::Layout::left_to_right(egui::Align::Min)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            padisah_fx_ui::knob(ui, setter, &p.character, "Character", pal, 34.0, false);
            padisah_fx_ui::knob(ui, setter, &p.focus, "Focus", pal, 34.0, true);
            padisah_fx_ui::knob(ui, setter, &p.tone, "Tone", pal, 34.0, true);
            padisah_fx_ui::knob(ui, setter, &p.mix, "Mix", pal, 34.0, false);
            padisah_fx_ui::knob(ui, setter, &p.output, "Output", pal, 34.0, true);
        },
    );

    // ------------------------------------------------------------- curve
    let plot = Rect::from_min_max(Pos2::new(full.max.x - 380.0, o.y + 196.0), Pos2::new(full.max.x - 48.0, o.y + 470.0));
    let to_screen = |x: f32, y: f32| {
        Pos2::new(
            plot.min.x + (x + 1.0) * 0.5 * plot.width(),
            plot.center().y - y / R * plot.height() * 0.5,
        )
    };
    let (character, drive, auto) = (p.character.value(), p.drive.value(), p.auto_gain.value());
    let f = |x: f32| dsp::curve(model, character, drive, auto, x).clamp(-R, R);
    let target: [f32; CURVE_POINTS] = std::array::from_fn(|i| f(-1.0 + 2.0 * i as f32 / (CURVE_POINTS - 1) as f32));
    let shown = view.curve.get_or_insert(target);
    let kk = approach(dt, 0.09);
    for (s, t) in shown.iter_mut().zip(target.iter()) {
        *s += (t - *s) * kk;
    }
    // unity line, dashed
    painter.extend(Shape::dashed_line(&[to_screen(-1.0, -1.0), to_screen(1.0, 1.0)], stroke(1.6, pal.faint()), 5.0, 7.0));
    // the stroke draws itself in on open
    let reveal = ease((t - 0.15) / 0.8);
    let n = ((CURVE_POINTS as f32 * reveal) as usize).min(CURVE_POINTS);
    if n >= 2 {
        let pts: Vec<Pos2> = shown[..n]
            .iter()
            .enumerate()
            .map(|(i, y)| to_screen(-1.0 + 2.0 * i as f32 / (CURVE_POINTS - 1) as f32, *y))
            .collect();
        let w = 12.0 + view.heat * 4.0;
        painter.add(Shape::line(pts.clone(), stroke(w, pal.ink)));
        painter.circle_filled(pts[0], w * 0.5, pal.ink);
        painter.circle_filled(*pts.last().unwrap(), w * 0.5, pal.ink);
    }
    // where the signal is
    let lv = view.dot.min(1.0);
    if lv > 0.003 && reveal >= 1.0 {
        let at = to_screen(lv, f(lv));
        painter.circle_filled(at, 7.5, pal.type_);
        painter.circle_stroke(at, 12.0 + view.heat * 6.0, stroke(1.5, pal.type_.gamma_multiply(0.5)));
    }

    // ------------------------------------------------------------- meters
    let mx = full.max.x - 30.0;
    for (i, k) in [view.meter_in, view.meter_out].iter().enumerate() {
        let x = mx + i as f32 * 9.0 - 4.0;
        padisah_fx_ui::level_line(&painter, Rect::from_min_max(Pos2::new(x, plot.min.y), Pos2::new(x + 4.0, plot.max.y)), *k, pal);
    }

    // ------------------------------------------------------------- footer
    let foot = Rect::from_min_max(Pos2::new(plot.min.x, o.y + 490.0), Pos2::new(full.max.x - 30.0, o.y + 526.0));
    ui.scope_builder(
        egui::UiBuilder::new().max_rect(foot).layout(egui::Layout::right_to_left(egui::Align::Center)),
        |ui| {
            padisah_fx_ui::choice(ui, setter, &p.oversampling, None, pal, 12.0);
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Oversampling").font(sans(14.0)).color(pal.soft()));
            ui.add_space(16.0);
            padisah_fx_ui::toggle(ui, setter, &p.auto_gain, "Auto gain", pal, 14.0);
        },
    );

    // ------------------------------------------------------------- presets
    let bar = Rect::from_min_size(o + Vec2::new(290.0, 18.0), Vec2::new(230.0, 32.0));
    view.presets.ui(ui, bar, setter, p, &p.preset, pal);
}
