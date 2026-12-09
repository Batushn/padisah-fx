//! Padisah Compressor's editor: a poster. The Threshold is set huge and is
//! the control; Squeeze the accordion stands on it and folds up as the
//! compressor works. On the right: the transfer curve as a thick ink
//! stroke with a dot where the signal is, and the gain reduction of the
//! last few seconds hanging from the top like a curtain.

use crate::dsp::{Mode, Settings};
use crate::plugin::{CompressorParams, Meters};
use nih_plug::prelude::{Editor, ParamSetter};
use nih_plug_egui::create_egui_editor;
use padisah_fx_ui::egui::{self, Align2, Pos2, Rect, Sense, Shape, Vec2};
use padisah_fx_ui::family;
use padisah_fx_ui::{approach, bold, ease, intro, sans, stroke, Palette};
use std::sync::Arc;

pub const WIDTH: u32 = 860;
pub const HEIGHT: u32 = 540;

const HISTORY: usize = 150;
/// The curve's range, dB.
const FLOOR: f32 = -60.0;

fn palette_of(m: Mode) -> Palette {
    match m {
        Mode::Clean => family::GRAPE,
        Mode::Opto => family::GRAPE_SOFT,
        Mode::Fet => family::GRAPE_HOT,
        Mode::Glue => family::GRAPE_DEEP,
    }
}

fn subtitle(m: Mode, smash: bool) -> &'static str {
    if smash {
        return "dB threshold, every button in";
    }
    match m {
        Mode::Clean => "dB threshold, clean and exact",
        Mode::Opto => "dB threshold through a light cell",
        Mode::Fet => "dB threshold, fast and fierce",
        Mode::Glue => "dB threshold to glue the mix",
    }
}

struct View {
    text: String,
    old_text: String,
    changed: f64,
    level: f32,
    reduction: f32,
    /// (input dB, reduction dB) per frame, newest last.
    history: Vec<(f32, f32)>,
    meter_in: f32,
    meter_out: f32,
    last_sub: Option<(&'static str, &'static str, f64)>,
    stage_x: Option<f32>,
    curve: Option<[f32; 61]>,
    squeeze: crate::mascot::Squeeze,
    presets: padisah_fx_ui::presets::Presets,
}

impl Default for View {
    fn default() -> Self {
        Self {
            presets: padisah_fx_ui::presets::Presets::new("compressor", crate::presets::PRESETS),
            text: String::new(),
            old_text: String::new(),
            changed: -10.0,
            level: 0.0,
            reduction: 0.0,
            history: Vec::with_capacity(HISTORY),
            meter_in: 0.0,
            meter_out: 0.0,
            last_sub: None,
            stage_x: None,
            curve: None,
            squeeze: crate::mascot::Squeeze::default(),
        }
    }
}

fn meter_k(level: f32) -> f32 {
    ((padisah_fx_ui::gain_db(level) + 48.0) / 51.0).clamp(0.0, 1.0)
}

pub fn create(params: Arc<CompressorParams>, meters: Arc<Meters>) -> Option<Box<dyn Editor>> {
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

            view.level = if m.input > view.level {
                m.input
            } else {
                view.level + (m.input - view.level) * approach(dt, 0.15)
            };
            view.reduction = if m.reduction > view.reduction {
                m.reduction
            } else {
                view.reduction + (m.reduction - view.reduction) * approach(dt, 0.06)
            };
            if view.history.len() == HISTORY {
                view.history.remove(0);
            }
            view.history
                .push((padisah_fx_ui::gain_db(m.input.max(1e-5)), m.reduction));
            for (v, lvl) in [
                (&mut view.meter_in, m.input),
                (&mut view.meter_out, m.output),
            ] {
                let t = meter_k(lvl);
                *v = if t > *v {
                    t
                } else {
                    *v + (t - *v) * approach(dt, 0.25)
                };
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
fn poster(
    ui: &mut egui::Ui,
    setter: &ParamSetter,
    p: &CompressorParams,
    view: &mut View,
    mode: Mode,
    pal: &Palette,
    dt: f32,
    now: f64,
) {
    let full = ui.max_rect();
    let o = full.min;
    let t = intro(ui.ctx());
    let appear = ease(t / 0.45);
    let painter = ui.painter().clone();
    let s = p.settings();

    // ------------------------------------------------------------- numerals
    let text = format!("{:.1}", s.threshold_db);
    if text != view.text {
        view.old_text = std::mem::replace(&mut view.text, text.clone());
        view.changed = now;
    }
    let mut size: f32 = 236.0;
    let w = painter
        .layout_no_wrap(text.clone(), padisah_fx_ui::display(size), pal.type_)
        .size()
        .x;
    if w > 372.0 {
        size *= 372.0 / w;
    }
    let font = padisah_fx_ui::display(size);
    let origin = o + Vec2::new(24.0, full.height() - 22.0 - 1.18 * size);
    let top = origin.y + size * 0.322;

    // ------------------------------------------------------------- stage
    let sx = *view.stage_x.get_or_insert(o.x + 200.0);
    padisah_fx_ui::stage(&painter, Pos2::new(sx, top - 96.0), 136.0 * appear, pal);

    let galley = painter.layout_no_wrap(text.clone(), font.clone(), pal.type_);
    let area = Rect::from_min_size(origin, galley.size());
    let clip = painter.with_clip_rect(Rect::from_min_max(
        Pos2::new(o.x, top - 6.0),
        Pos2::new(o.x + 440.0, full.max.y),
    ));
    // a value only moves a little, so it rolls rather than slides
    let k = ease(((now - view.changed) / 0.18) as f32);
    let rise = (1.0 - k) * size * 0.25;
    // the squeezed shadow: pressed down by the reduction
    let press = (view.reduction / 12.0).min(1.0) * 10.0;
    clip.galley_with_override_text_color(
        origin + Vec2::new(6.0, 4.0 + press + rise),
        galley.clone(),
        pal.ink.gamma_multiply(0.85),
    );
    if k < 1.0 {
        let old = painter.layout_no_wrap(view.old_text.clone(), font, pal.type_);
        clip.galley(
            origin - Vec2::new(0.0, k * size * 0.25),
            old,
            pal.type_.gamma_multiply(1.0 - k),
        );
    }
    clip.galley(origin + Vec2::new(0.0, rise), galley, pal.type_);
    painter.text(
        Pos2::new(area.max.x + 8.0, origin.y + size * 1.17),
        Align2::LEFT_BOTTOM,
        "dB",
        sans(20.0),
        pal.soft(),
    );
    let num = ui.interact(
        area.shrink2(Vec2::new(0.0, size * 0.18)),
        ui.id().with("thr-num"),
        Sense::click_and_drag(),
    );
    padisah_fx_ui::param_drag(ui, &num, setter, &p.threshold, 0.003);
    num.on_hover_text("Drag to set the threshold · double-click resets");
    let sx = sx + (area.center().x - sx) * approach(dt, 0.12);
    view.stage_x = Some(sx);

    // Squeeze stands in the middle of the numerals
    let feet = Pos2::new(sx, top);
    let hit = ui.interact(
        view.squeeze.bounds(),
        ui.id().with("squeeze"),
        Sense::click(),
    );
    let input = crate::mascot::Input {
        dt,
        time: now,
        level: view.level,
        reduction: view.reduction,
        smash: s.smash,
        colour: s.colour,
        mode,
        pointer: ui.input(|i| i.pointer.hover_pos()),
        hovered: hit.hovered(),
        clicked: hit.clicked(),
    };
    if hit.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    view.squeeze.update(&input);
    view.squeeze.draw(&painter, feet, 1.0, &input);

    // ------------------------------------------------------------- title
    painter.text(
        o + Vec2::new(34.0, 34.0),
        Align2::LEFT_CENTER,
        "Padisah FX Compressor",
        bold(23.0),
        pal.type_.gamma_multiply(appear),
    );
    let sub_now = subtitle(mode, s.smash);
    let (from, to, at) = match view.last_sub {
        Some((a, b, at)) if b == sub_now => (a, b, at),
        Some((_, b, _)) => (b, sub_now, now),
        None => (sub_now, sub_now, now - 10.0),
    };
    view.last_sub = Some((from, to, at));
    let k = ease(((now - at) / 0.4) as f32);
    let sub = o + Vec2::new(34.0, 60.0);
    if k < 1.0 {
        painter.text(
            sub - Vec2::new(0.0, 10.0 * k),
            Align2::LEFT_CENTER,
            from,
            sans(16.0),
            pal.soft().gamma_multiply((1.0 - k) * appear),
        );
    }
    painter.text(
        sub + Vec2::new(0.0, 10.0 * (1.0 - k)),
        Align2::LEFT_CENTER,
        to,
        sans(16.0),
        pal.soft().gamma_multiply(k * appear),
    );

    // ------------------------------------------------------------- mode
    let top_right = Rect::from_min_max(
        o + Vec2::new(430.0, 16.0),
        Pos2::new(full.max.x - 30.0, o.y + 56.0),
    );
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(top_right)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
        |ui| {
            padisah_fx_ui::choice(ui, setter, &p.mode, None, pal, 15.0);
        },
    );

    // ------------------------------------------------------------- knobs
    let row = |y: f32, n: f32| {
        Rect::from_min_max(
            Pos2::new(full.max.x - 30.0 - n * 68.0, o.y + y),
            Pos2::new(full.max.x - 30.0, o.y + y + 86.0),
        )
    };
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(row(74.0, 5.0))
            .layout(egui::Layout::left_to_right(egui::Align::Min)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            padisah_fx_ui::knob(ui, setter, &p.ratio, "Ratio", pal, 34.0, false);
            padisah_fx_ui::knob(ui, setter, &p.attack, "Attack", pal, 34.0, false);
            padisah_fx_ui::knob(ui, setter, &p.release, "Release", pal, 34.0, false);
            padisah_fx_ui::knob(ui, setter, &p.knee, "Knee", pal, 34.0, false);
            padisah_fx_ui::knob(ui, setter, &p.makeup, "Makeup", pal, 34.0, true);
        },
    );
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(row(404.0, 5.0))
            .layout(egui::Layout::left_to_right(egui::Align::Min)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            padisah_fx_ui::knob(ui, setter, &p.sc_hpf, "SC HPF", pal, 34.0, false);
            padisah_fx_ui::knob(ui, setter, &p.link, "Link", pal, 34.0, false);
            padisah_fx_ui::knob(ui, setter, &p.colour, "Colour", pal, 34.0, false);
            padisah_fx_ui::knob(ui, setter, &p.mix, "Mix", pal, 34.0, false);
            padisah_fx_ui::knob(ui, setter, &p.output, "Output", pal, 34.0, true);
        },
    );

    // ------------------------------------------------------------- curve
    let reveal = ease((t - 0.15) / 0.8);
    let box_ = Rect::from_min_size(
        Pos2::new(full.max.x - 384.0, o.y + 192.0),
        Vec2::splat(178.0),
    );
    curve(&painter, box_, &s, view, pal, dt, reveal);

    // ------------------------------------------------------------- history
    let hist = Rect::from_min_max(
        Pos2::new(box_.max.x + 18.0, box_.min.y),
        Pos2::new(full.max.x - 48.0, box_.max.y),
    );
    history(&painter, hist, view, pal, reveal);

    // ------------------------------------------------------------- meters
    let mx = full.max.x - 30.0;
    for (i, k) in [view.meter_in, view.meter_out].iter().enumerate() {
        let x = mx + i as f32 * 9.0 - 4.0;
        padisah_fx_ui::level_line(
            &painter,
            Rect::from_min_max(Pos2::new(x, hist.min.y), Pos2::new(x + 4.0, hist.max.y)),
            *k,
            pal,
        );
    }

    // ------------------------------------------------------------- footer
    let foot = Rect::from_min_max(
        Pos2::new(box_.min.x - 20.0, o.y + 494.0),
        Pos2::new(full.max.x - 30.0, o.y + 528.0),
    );
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(foot)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
        |ui| {
            padisah_fx_ui::toggle(ui, setter, &p.smash, "Smash", pal, 14.0);
            ui.add_space(14.0);
            padisah_fx_ui::toggle(ui, setter, &p.auto_release, "Auto release", pal, 14.0);
            ui.add_space(14.0);
            padisah_fx_ui::toggle(ui, setter, &p.auto_makeup, "Auto gain", pal, 14.0);
        },
    );

    // ------------------------------------------------------------- presets
    let bar = Rect::from_min_size(o + Vec2::new(290.0, 18.0), Vec2::new(230.0, 32.0));
    view.presets.ui(ui, bar, setter, p, &p.preset, pal);
}

/// The transfer curve: input dB across, output dB up, the unity line
/// dashed, the signal a dot riding the curve.
fn curve(
    painter: &egui::Painter,
    r: Rect,
    s: &Settings,
    view: &mut View,
    pal: &Palette,
    dt: f32,
    reveal: f32,
) {
    let to = |x_db: f32, y_db: f32| {
        Pos2::new(
            r.min.x + (x_db - FLOOR) / -FLOOR * r.width(),
            r.max.y - ((y_db - FLOOR) / -FLOOR).clamp(-0.05, 1.05) * r.height(),
        )
    };
    painter.extend(Shape::dashed_line(
        &[to(FLOOR, FLOOR), to(0.0, 0.0)],
        stroke(1.6, pal.faint()),
        5.0,
        7.0,
    ));
    // the threshold, marked on both edges
    let tx = to(s.threshold_db, FLOOR).x;
    painter.line_segment(
        [Pos2::new(tx, r.max.y + 4.0), Pos2::new(tx, r.max.y + 12.0)],
        stroke(2.0, pal.soft()),
    );
    let target: [f32; 61] = std::array::from_fn(|i| {
        let x = FLOOR + i as f32;
        x - s.reduction(x)
    });
    let shown = view.curve.get_or_insert(target);
    let kk = approach(dt, 0.08);
    for (a, b) in shown.iter_mut().zip(target) {
        *a += (b - *a) * kk;
    }
    let n = ((61.0 * reveal) as usize).min(61);
    if n >= 2 {
        let pts: Vec<Pos2> = shown[..n]
            .iter()
            .enumerate()
            .map(|(i, y)| to(FLOOR + i as f32, *y))
            .collect();
        painter.add(Shape::line(pts.clone(), stroke(10.0, pal.ink)));
        painter.circle_filled(pts[0], 5.0, pal.ink);
        painter.circle_filled(*pts.last().unwrap(), 5.0, pal.ink);
    }
    let lvl = padisah_fx_ui::gain_db(view.level.max(1e-5)).max(FLOOR);
    if lvl > FLOOR + 1.0 && reveal >= 1.0 {
        let at = to(lvl, lvl - view.reduction);
        painter.circle_filled(at, 7.5, pal.type_);
        painter.circle_stroke(at, 12.0, stroke(1.5, pal.type_.gamma_multiply(0.5)));
    }
    painter.text(
        Pos2::new(r.min.x, r.max.y + 22.0),
        Align2::LEFT_CENTER,
        {
            let (_, ratio, knee) = s.curve();
            if s.smash {
                "smashed · 20:1, no knee".to_string()
            } else {
                format!("{ratio:.1}:1 · knee {knee:.0} dB")
            }
        },
        sans(13.0),
        pal.soft(),
    );
}

/// The last few seconds: the input as a faint hill from the bottom, the
/// gain reduction as an ink curtain from the top.
fn history(painter: &egui::Painter, r: Rect, view: &View, pal: &Palette, reveal: f32) {
    painter.line_segment([r.left_top(), r.right_top()], stroke(1.6, pal.faint()));
    let n = view.history.len();
    if n < 2 || reveal < 1.0 {
        return;
    }
    let x_of = |i: usize| r.max.x - (n - 1 - i) as f32 / (HISTORY - 1) as f32 * r.width();
    let hill: Vec<Pos2> = view
        .history
        .iter()
        .enumerate()
        .map(|(i, (db, _))| {
            Pos2::new(
                x_of(i),
                r.max.y - ((db - FLOOR) / -FLOOR).clamp(0.0, 1.0) * r.height(),
            )
        })
        .collect();
    band(painter, &hill, r.max.y, pal.type_.gamma_multiply(0.14));
    // 24 dB of reduction reaches the bottom
    let curtain: Vec<Pos2> = view
        .history
        .iter()
        .enumerate()
        .map(|(i, (_, gr))| Pos2::new(x_of(i), r.min.y + (gr / 24.0).clamp(0.0, 1.0) * r.height()))
        .collect();
    band(painter, &curtain, r.min.y, pal.ink.gamma_multiply(0.35));
    painter.add(Shape::line(curtain, stroke(4.0, pal.ink)));
    let gr = view.reduction;
    painter.text(
        Pos2::new(r.max.x, r.max.y + 22.0),
        Align2::RIGHT_CENTER,
        format!("−{gr:.1} dB"),
        sans(13.0),
        pal.soft(),
    );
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
