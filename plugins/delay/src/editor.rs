//! Padisah Delay's editor: a poster. The echo time is set huge (a note
//! value when synced, milliseconds when free) and is the control; Loop the
//! snail stands on it. On the right the echoes a hit makes are drawn as
//! thick ink strokes along a timeline (left side up, right side down), and
//! every hit sends a light down them as they would sound.

use crate::dsp::{self, Mode, Twist, DIVISIONS};
use crate::plugin::{DelayParams, Meters};
use nih_plug::prelude::{Editor, ParamSetter};
use nih_plug_egui::create_egui_editor;
use padisah_fx_ui::egui::{self, Align2, Pos2, Rect, Sense, Shape, Vec2};
use padisah_fx_ui::family;
use padisah_fx_ui::{approach, bold, ease, intro, sans, stroke, Palette};
use std::sync::Arc;

pub const WIDTH: u32 = 860;
pub const HEIGHT: u32 = 540;

const ECHOES: usize = 24;
const HITS: usize = 6;

fn palette_of(m: Mode) -> Palette {
    match m {
        Mode::Clean => family::MINT,
        Mode::Tape => family::MINT_TAPE,
        Mode::Analog => family::MINT_DEEP,
        Mode::Dub => family::MINT_DUB,
    }
}

fn phrase(m: Mode) -> &'static str {
    match m {
        Mode::Clean => "clean, exact echoes",
        Mode::Tape => "echoes off a warm tape loop",
        Mode::Analog => "echoes through a bucket brigade",
        Mode::Dub => "deep, rolling dub echoes",
    }
}

struct View {
    /// The numerals as shown, the ones before, and when they changed.
    text: String,
    old_text: String,
    changed: f64,
    last_input: f32,
    /// When each recent hit came in.
    hits: Vec<f64>,
    wet: f32,
    meter_in: f32,
    meter_out: f32,
    last_mode: Option<(Mode, Mode, f64)>,
    stage_x: Option<f32>,
    /// Echo levels as drawn, easing to the current ones.
    bars: [f32; ECHOES * 2],
    snail: crate::mascot::Loop,
    presets: padisah_fx_ui::presets::Presets,
}

impl Default for View {
    fn default() -> Self {
        Self {
            presets: padisah_fx_ui::presets::Presets::new("delay", crate::presets::PRESETS),
            text: String::new(),
            old_text: String::new(),
            changed: -10.0,
            last_input: 0.0,
            hits: Vec::with_capacity(HITS),
            wet: 0.0,
            meter_in: 0.0,
            meter_out: 0.0,
            last_mode: None,
            stage_x: None,
            bars: [0.0; ECHOES * 2],
            snail: crate::mascot::Loop::default(),
        }
    }
}

fn meter_k(level: f32) -> f32 {
    ((padisah_fx_ui::gain_db(level) + 48.0) / 51.0).clamp(0.0, 1.0)
}

pub fn create(params: Arc<DelayParams>, meters: Arc<Meters>) -> Option<Box<dyn Editor>> {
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

            // a hit sends a light down the echoes
            if m.input > view.last_input * 1.6 + 0.03 && !p.hold.value() {
                if view.hits.len() == HITS {
                    view.hits.remove(0);
                }
                view.hits.push(now);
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
fn poster(ui: &mut egui::Ui, setter: &ParamSetter, p: &DelayParams, view: &mut View, mode: Mode, pal: &Palette, dt: f32, now: f64) {
    let full = ui.max_rect();
    let o = full.min;
    let t = intro(ui.ctx());
    let appear = ease(t / 0.45);
    let painter = ui.painter().clone();
    let s = p.settings();
    let sync = s.sync;

    // ------------------------------------------------------------- numerals
    // a note value when synced, milliseconds when free; a new value slides
    // up in as the old one lifts away
    let text = if sync { DIVISIONS[s.division.min(DIVISIONS.len() - 1)].0.to_string() } else { format!("{:.0}", s.time_ms) };
    if text != view.text {
        view.old_text = std::mem::replace(&mut view.text, text.clone());
        view.changed = now;
    }
    let roomy = 372.0;
    let mut size: f32 = 250.0;
    let w = painter.layout_no_wrap(text.clone(), padisah_fx_ui::display(size), pal.type_).size().x;
    if w > roomy {
        size *= roomy / w;
    }
    let font = padisah_fx_ui::display(size);
    let origin = o + Vec2::new(28.0, full.height() - 22.0 - 1.18 * size);
    let top = origin.y + size * 0.322;

    // ------------------------------------------------------------- stage
    let sx = *view.stage_x.get_or_insert(o.x + 200.0);
    padisah_fx_ui::stage(&painter, Pos2::new(sx, top - 86.0), 136.0 * appear, pal);

    let galley = painter.layout_no_wrap(text.clone(), font.clone(), pal.type_);
    let area = Rect::from_min_size(origin, galley.size());
    let clip = painter.with_clip_rect(Rect::from_min_max(Pos2::new(o.x, top - 6.0), Pos2::new(o.x + 440.0, full.max.y)));
    let k = ease(((now - view.changed) / 0.32) as f32);
    let rise = (1.0 - k) * size * 0.9;
    // the shadow layer: the repeats, offset behind
    let echo = 6.0 + s.feedback.min(1.0) * 10.0;
    clip.galley_with_override_text_color(origin + Vec2::new(echo, -echo * 0.5 + rise), galley.clone(), pal.type_.gamma_multiply(0.18));
    if k < 1.0 {
        let old = painter.layout_no_wrap(view.old_text.clone(), font, pal.type_);
        clip.galley(origin - Vec2::new(0.0, k * size * 0.9), old, pal.type_.gamma_multiply(1.0 - k));
    }
    clip.galley(origin + Vec2::new(0.0, rise), galley, pal.type_);
    let unit = if sync { "note" } else { "ms" };
    painter.text(Pos2::new(area.max.x + 8.0, origin.y + size * 1.17), Align2::LEFT_BOTTOM, unit, sans(20.0), pal.soft());
    let num = ui.interact(area.shrink2(Vec2::new(0.0, size * 0.18)), ui.id().with("time-num"), Sense::click_and_drag());
    if sync {
        padisah_fx_ui::param_drag(ui, &num, setter, &p.division, 0.006);
        num.on_hover_text("Drag to change the note · double-click resets");
    } else {
        padisah_fx_ui::param_drag(ui, &num, setter, &p.time, 0.002);
        num.on_hover_text("Drag to set the time · double-click resets");
    }
    let sx = sx + (area.center().x - sx) * approach(dt, 0.12);
    view.stage_x = Some(sx);

    // Loop stands in the middle of the numerals
    let feet = Pos2::new(sx, top);
    let hit = ui.interact(view.snail.bounds(), ui.id().with("loop"), Sense::click());
    let input = crate::mascot::Input {
        dt,
        time: now,
        level: view.last_input,
        wet: view.wet,
        feedback: (s.feedback / 1.1).clamp(0.0, 1.0),
        spacing: (s.base_ms() / 1500.0).sqrt().clamp(0.0, 1.0),
        hold: s.hold,
        grit: s.grit,
        twist: Twist::ALL.iter().position(|t| *t == s.twist).unwrap_or(0) as u8,
        mode,
        pointer: ui.input(|i| i.pointer.hover_pos()),
        hovered: hit.hovered(),
        clicked: hit.clicked(),
    };
    if hit.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    view.snail.update(&input);
    view.snail.draw(&painter, feet, 1.0, &input);

    // ------------------------------------------------------------- title
    painter.text(o + Vec2::new(34.0, 34.0), Align2::LEFT_CENTER, "Padisah FX Delay", bold(23.0), pal.type_.gamma_multiply(appear));
    let (from, to, at) = match view.last_mode {
        Some((a, b, at)) if b == mode => (a, b, at),
        Some((_, b, _)) => (b, mode, now),
        None => (mode, mode, now - 10.0),
    };
    view.last_mode = Some((from, to, at));
    let k = ease(((now - at) / 0.4) as f32);
    let sub = o + Vec2::new(34.0, 60.0);
    let line = |m: Mode| phrase(m).to_string();
    if k < 1.0 {
        painter.text(sub - Vec2::new(0.0, 10.0 * k), Align2::LEFT_CENTER, line(from), sans(16.0), pal.soft().gamma_multiply((1.0 - k) * appear));
    }
    painter.text(sub + Vec2::new(0.0, 10.0 * (1.0 - k)), Align2::LEFT_CENTER, line(to), sans(16.0), pal.soft().gamma_multiply(k * appear));

    // ------------------------------------------------------------- mode
    let top_right = Rect::from_min_max(o + Vec2::new(430.0, 16.0), Pos2::new(full.max.x - 30.0, o.y + 56.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(top_right).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
        padisah_fx_ui::choice(ui, setter, &p.mode, None, pal, 15.0);
    });

    // ------------------------------------------------------------- knobs
    let row = |y: f32, n: f32| Rect::from_min_max(Pos2::new(full.max.x - 30.0 - n * 68.0, o.y + y), Pos2::new(full.max.x - 30.0, o.y + y + 86.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(row(74.0, 5.0)).layout(egui::Layout::left_to_right(egui::Align::Min)), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        padisah_fx_ui::knob(ui, setter, &p.feedback, "Feedback", pal, 34.0, false);
        padisah_fx_ui::knob(ui, setter, &p.wobble, "Wobble", pal, 34.0, false);
        padisah_fx_ui::knob(ui, setter, &p.grit, "Grit", pal, 34.0, false);
        padisah_fx_ui::knob(ui, setter, &p.low_cut, "Low cut", pal, 34.0, false);
        padisah_fx_ui::knob(ui, setter, &p.high_cut, "High cut", pal, 34.0, false);
    });
    // the twist: how the line is read
    let twist_row = Rect::from_min_max(Pos2::new(o.x + 430.0, o.y + 160.0), Pos2::new(full.max.x - 30.0, o.y + 190.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(twist_row).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
        padisah_fx_ui::choice(ui, setter, &p.twist, None, pal, 13.0);
    });
    ui.scope_builder(egui::UiBuilder::new().max_rect(row(404.0, 5.0)).layout(egui::Layout::left_to_right(egui::Align::Min)), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        padisah_fx_ui::knob(ui, setter, &p.pitch, "Pitch", pal, 34.0, true);
        padisah_fx_ui::knob(ui, setter, &p.splice, "Splice", pal, 34.0, false);
        padisah_fx_ui::knob(ui, setter, &p.ducking, "Ducking", pal, 34.0, false);
        padisah_fx_ui::knob(ui, setter, &p.mix, "Mix", pal, 34.0, false);
        padisah_fx_ui::knob(ui, setter, &p.output, "Output", pal, 34.0, true);
    });

    // ------------------------------------------------------------- echoes
    let plot = Rect::from_min_max(Pos2::new(full.max.x - 380.0, o.y + 214.0), Pos2::new(full.max.x - 48.0, o.y + 374.0));
    let echoes = dsp::echoes(&s, ECHOES);
    let [tl, tr] = s.times_ms().map(|t| t * 0.001);
    let span = (tl.max(tr) * 6.0).clamp(0.3, 12.0);
    let x_of = |sec: f32| plot.min.x + 14.0 + (sec / span) * (plot.width() - 14.0);
    let mid = plot.center().y;
    let half = plot.height() * 0.5 - 8.0;
    let reveal = ease((t - 0.15) / 0.8);
    // the silence line
    painter.extend(Shape::dashed_line(&[Pos2::new(plot.min.x, mid), Pos2::new(plot.max.x, mid)], stroke(1.6, pal.faint()), 5.0, 7.0));
    // the dry hit
    painter.circle_filled(Pos2::new(plot.min.x + 4.0, mid), 7.0, pal.type_);
    // bars ease to their new heights
    let mut target = [0.0f32; ECHOES * 2];
    for (i, e) in echoes.iter().enumerate().take(ECHOES * 2) {
        target[i] = e.level;
    }
    let kk = approach(dt, 0.08);
    for (b, t) in view.bars.iter_mut().zip(target) {
        *b += (t - *b) * kk;
    }
    let hits: Vec<f64> = view.hits.iter().copied().filter(|h| now - h < span as f64 + 0.5).collect();
    view.hits = hits;
    let clip = painter.with_clip_rect(plot.expand2(Vec2::new(8.0, 12.0)));
    for (i, e) in echoes.iter().enumerate().take(ECHOES * 2) {
        if e.at > span {
            continue;
        }
        let mut x = x_of(e.at);
        if s.twist == Twist::Scatter {
            // scattered echoes land anywhere nearby
            let j = ((i as f32 * 12.9898).sin() * 43758.547).fract().abs();
            x += (j - 0.5) * (x_of(tl) - x_of(0.0)) * 0.6;
        }
        if (x - plot.min.x) / plot.width() > reveal {
            continue;
        }
        let h = view.bars[i].max(0.0).powf(0.6) * half;
        if h < 1.0 {
            continue;
        }
        // lit when a hit's echo sounds
        let lit = view.hits.iter().map(|h| (now - h) as f32 - e.at).filter(|d| *d >= 0.0 && *d < 0.3).map(|d| 1.0 - d / 0.3).fold(0.0f32, f32::max);
        let col = padisah_fx_ui::mix(pal.ink, pal.type_, lit);
        let w = 9.0;
        let (up, down) = match e.side {
            0 => (h, 0.0),
            1 => (0.0, h),
            _ => (h, h),
        };
        if matches!(s.twist, Twist::Reverse | Twist::Crystal) {
            // a reversed echo swells up to its peak
            let ramp = (x_of(tl) - x_of(0.0)) * 0.7;
            for dy in [-up, down] {
                if dy != 0.0 {
                    clip.add(Shape::convex_polygon(vec![Pos2::new(x - ramp, mid), Pos2::new(x, mid + dy), Pos2::new(x, mid)], col.gamma_multiply(0.3), egui::Stroke::NONE));
                }
            }
        }
        clip.line_segment([Pos2::new(x, mid - up), Pos2::new(x, mid + down)], stroke(w, col));
        for y in [mid - up, mid + down] {
            clip.circle_filled(Pos2::new(x, y), w * 0.5, col);
        }
    }
    // a light running along the timeline for each hit
    for h in &view.hits {
        let age = (now - h) as f32;
        if age < span {
            let a = 1.0 - age / span;
            clip.circle_filled(Pos2::new(x_of(age), mid), 4.0 + 3.0 * a, pal.type_.gamma_multiply(0.35 + 0.5 * a));
        }
    }
    let label = if s.hold {
        "held".to_string()
    } else if sync {
        format!("{} at {:.0} BPM · {:.0} ms", DIVISIONS[s.division.min(DIVISIONS.len() - 1)].0, s.tempo, tl * 1000.0)
    } else {
        format!("{:.0} ms", tl * 1000.0)
    };
    painter.text(Pos2::new(plot.min.x, plot.max.y + 16.0), Align2::LEFT_CENTER, label, sans(13.0), pal.soft());
    painter.text(Pos2::new(plot.max.x, plot.min.y - 4.0), Align2::RIGHT_CENTER, "L", sans(12.0), pal.faint());
    painter.text(Pos2::new(plot.max.x, plot.max.y + 4.0), Align2::RIGHT_CENTER, "R", sans(12.0), pal.faint());

    // ------------------------------------------------------------- meters
    let mx = full.max.x - 30.0;
    for (i, k) in [view.meter_in, view.meter_out].iter().enumerate() {
        let x = mx + i as f32 * 9.0 - 4.0;
        padisah_fx_ui::level_line(&painter, Rect::from_min_max(Pos2::new(x, plot.min.y), Pos2::new(x + 4.0, plot.max.y)), *k, pal);
    }

    // ------------------------------------------------------------- footer
    let foot = Rect::from_min_max(Pos2::new(plot.min.x - 20.0, o.y + 494.0), Pos2::new(full.max.x - 30.0, o.y + 528.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(foot).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
        padisah_fx_ui::toggle(ui, setter, &p.hold, "Hold", pal, 14.0);
        ui.add_space(12.0);
        padisah_fx_ui::toggle(ui, setter, &p.sync, "Sync", pal, 14.0);
        ui.add_space(16.0);
        padisah_fx_ui::choice(ui, setter, &p.routing, None, pal, 14.0);
    });

    // ------------------------------------------------------------- presets
    let bar = Rect::from_min_size(o + Vec2::new(290.0, 18.0), Vec2::new(230.0, 32.0));
    view.presets.ui(ui, bar, setter, p, &p.preset, pal);
}
