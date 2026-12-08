//! Poster widgets. Each drives a NIH-plug parameter through the
//! `ParamSetter`, so hosts see proper begin/end gestures.

use crate::{approach, bold, mix, sans, stroke, Palette};
use nih_plug::prelude::{BoolParam, Enum, EnumParam, Param, ParamSetter};
use nih_plug_egui::egui::{
    self, Align2, Color32, CursorIcon, FontId, Painter, Pos2, Rect, Response, Sense, Shape, Ui, Vec2,
};
use std::f32::consts::PI;

const START: f32 = 0.75 * PI;
const SWEEP: f32 = 1.5 * PI;

/// Make `resp` edit `param`: drag up/down (Shift for fine), double-click to
/// reset, scroll to nudge. `speed` is the change per point dragged.
pub fn param_drag<P: Param>(ui: &Ui, resp: &Response, setter: &ParamSetter, param: &P, speed: f32) {
    let id = resp.id.with("acc");
    let value = param.unmodulated_normalized_value();
    if resp.drag_started() {
        setter.begin_set_parameter(param);
        ui.data_mut(|m| m.insert_temp(id, value));
    }
    if resp.dragged() {
        let fine = ui.input(|i| i.modifiers.shift || i.modifiers.command);
        let s = if fine { speed * 0.15 } else { speed };
        let acc: f32 = ui.data(|m| m.get_temp(id)).unwrap_or(value);
        let acc = (acc - resp.drag_delta().y * s + resp.drag_delta().x * s * 0.3).clamp(0.0, 1.0);
        ui.data_mut(|m| m.insert_temp(id, acc));
        if acc != value {
            setter.set_parameter_normalized(param, acc);
        }
    }
    if resp.drag_stopped() {
        setter.end_set_parameter(param);
    }
    if resp.double_clicked() {
        setter.begin_set_parameter(param);
        setter.set_parameter_normalized(param, param.default_normalized_value());
        setter.end_set_parameter(param);
    }
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.0 {
            let delta = match param.step_count() {
                Some(n) if n > 0 => scroll.signum() / n as f32,
                _ => scroll * 0.0012,
            };
            setter.begin_set_parameter(param);
            setter.set_parameter_normalized(param, (value + delta).clamp(0.0, 1.0));
            setter.end_set_parameter(param);
        }
        ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
    }
}

/// A 0..1 value that eases towards `on`/`off`, for hover and press
/// transitions.
fn glide(ui: &Ui, id: egui::Id, on: bool, tau: f32) -> f32 {
    let dt = ui.input(|i| i.stable_dt).clamp(0.001, 0.1);
    let target = if on { 1.0 } else { 0.0 };
    let v: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(target);
    let v = v + (target - v) * approach(dt, tau);
    ui.data_mut(|d| d.insert_temp(id, v));
    if (v - target).abs() > 0.002 {
        ui.ctx().request_repaint();
    }
    v
}

/// A plain knob: an outlined circle with a tick and a thin value arc. The
/// label turns into the value while you touch it.
#[allow(clippy::too_many_arguments)]
pub fn knob<P: Param>(ui: &mut Ui, setter: &ParamSetter, param: &P, label: &str, pal: &Palette, d: f32, bipolar: bool) -> Response {
    let w = d.max(66.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, d + 30.0), Sense::click_and_drag());
    param_drag(ui, &resp, setter, param, 0.006);
    let hot = glide(ui, resp.id.with("hot"), resp.hovered() || resp.dragged(), 0.08);
    let show = glide(ui, resp.id.with("show"), resp.dragged() || resp.hovered(), 0.12);
    let p = ui.painter_at(rect.expand(8.0));
    let c = Pos2::new(rect.center().x, rect.min.y + d * 0.5 + 2.0);
    let r = d * 0.5 - 4.0;
    let v = param.modulated_normalized_value();

    p.circle_filled(c, r, pal.type_.gamma_multiply(0.16 * hot));
    p.circle_stroke(c, r, stroke(2.0, pal.type_));
    // value arc just outside
    let ra = r + 5.0;
    arc(&p, c, ra, START, START + SWEEP, 2.0, pal.faint());
    let from = if bipolar { START + SWEEP * 0.5 } else { START };
    let to = START + SWEEP * v;
    if (to - from).abs() > 0.01 {
        arc(&p, c, ra, from.min(to), from.max(to), 2.5 + hot, pal.type_);
    }
    let dir = Vec2::angled(to);
    p.line_segment([c + dir * r * 0.15, c + dir * (r - 3.0)], stroke(2.0 + hot, pal.type_));

    // label ⇄ value
    let ly = rect.min.y + d + 16.0;
    let name_col = pal.soft().gamma_multiply(1.0 - show);
    let val_col = pal.type_.gamma_multiply(show);
    p.text(Pos2::new(c.x, ly - 4.0 * show), Align2::CENTER_CENTER, label, sans(14.0), name_col);
    p.text(
        Pos2::new(c.x, ly + 4.0 * (1.0 - show)),
        Align2::CENTER_CENTER,
        param.normalized_value_to_string(v, true),
        bold(14.0),
        val_col,
    );
    resp
}

fn arc(p: &Painter, c: Pos2, r: f32, from: f32, to: f32, width: f32, col: Color32) {
    let n = (((to - from).abs() * r / 3.0).ceil() as usize).clamp(2, 120);
    let pts: Vec<Pos2> = (0..=n).map(|i| c + Vec2::angled(from + (to - from) * i as f32 / n as f32) * r).collect();
    p.add(Shape::line(pts, stroke(width, col)));
}

/// Words in a row; a pill slides to the chosen one.
pub fn choice<E: Enum + PartialEq + 'static>(
    ui: &mut Ui,
    setter: &ParamSetter,
    param: &EnumParam<E>,
    labels: Option<&[&str]>,
    pal: &Palette,
    size: f32,
) -> Response {
    let names = E::variants();
    let current = param.value().to_index();
    let pad = size * 0.55;
    let gap = size * 0.3;
    let galleys: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let text = labels.and_then(|l| l.get(i).copied()).unwrap_or(n).to_string();
            ui.painter().layout_no_wrap(text, bold(size), pal.type_)
        })
        .collect();
    let widths: Vec<f32> = galleys.iter().map(|g| g.size().x + pad * 2.0).collect();
    let total: f32 = widths.iter().sum::<f32>() + gap * (names.len() as f32 - 1.0);
    let h = size * 1.75;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(total, h), Sense::hover());
    let p = ui.painter_at(rect.expand(2.0));

    let mut x = rect.min.x;
    let mut cells = Vec::with_capacity(names.len());
    for w in &widths {
        cells.push(Rect::from_min_size(Pos2::new(x, rect.min.y), Vec2::new(*w, h)));
        x += w + gap;
    }
    // the pill eases to the chosen word
    let dt = ui.input(|i| i.stable_dt).clamp(0.001, 0.1);
    let target = cells[current];
    let id = resp.id.with("pill");
    let (mut px, mut pw): (f32, f32) = ui.data(|d| d.get_temp(id)).unwrap_or((target.min.x, target.width()));
    let k = approach(dt, 0.07);
    px += (target.min.x - px) * k;
    pw += (target.width() - pw) * k;
    ui.data_mut(|d| d.insert_temp(id, (px, pw)));
    if (px - target.min.x).abs() > 0.2 || (pw - target.width()).abs() > 0.2 {
        ui.ctx().request_repaint();
    }
    let pill = Rect::from_min_size(Pos2::new(px, rect.min.y), Vec2::new(pw, h));
    p.rect_filled(pill, h * 0.5, pal.type_);

    for (i, cell) in cells.iter().enumerate() {
        let r = ui.interact(*cell, resp.id.with(i), Sense::click());
        // text colour follows how much of the pill covers this word
        let cover = (pill.intersect(*cell).width().max(0.0) / cell.width()).clamp(0.0, 1.0);
        let hover = glide(ui, resp.id.with(("h", i)), r.hovered(), 0.08);
        let base = mix(pal.soft(), pal.type_, hover);
        let col = mix(base, pal.paper, cover);
        let g = ui.painter().layout_no_wrap(
            labels.and_then(|l| l.get(i).copied()).unwrap_or(names[i]).to_string(),
            bold(size),
            col,
        );
        p.galley(cell.center() - g.size() * 0.5, g, col);
        if r.clicked() && i != current {
            setter.begin_set_parameter(param);
            setter.set_parameter(param, E::from_index(i));
            setter.end_set_parameter(param);
        }
        if r.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
    }
    let _ = galleys;
    resp
}

/// A word with a small dot that fills when on.
pub fn toggle(ui: &mut Ui, setter: &ParamSetter, param: &BoolParam, label: &str, pal: &Palette, size: f32) -> Response {
    let g = ui.painter().layout_no_wrap(label.to_string(), sans(size), pal.type_);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + size * 1.4, size * 1.6), Sense::click());
    let on = glide(ui, resp.id.with("on"), param.value(), 0.1);
    let hover = glide(ui, resp.id.with("h"), resp.hovered(), 0.08);
    let p = ui.painter_at(rect.expand(2.0));
    let c = Pos2::new(rect.min.x + size * 0.4, rect.center().y);
    let r = size * 0.32;
    p.circle_stroke(c, r, stroke(1.6, pal.type_));
    p.circle_filled(c, r * on, pal.type_);
    let col = mix(pal.soft(), pal.type_, hover.max(on));
    p.text(Pos2::new(rect.min.x + size * 1.1, rect.center().y), Align2::LEFT_CENTER, label, sans(size), col);
    if resp.clicked() {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, !param.value());
        setter.end_set_parameter(param);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

/// A thin vertical level line; `k` is 0..1.
pub fn level_line(p: &Painter, rect: Rect, k: f32, pal: &Palette) {
    p.rect_filled(rect, rect.width() * 0.5, pal.faint().gamma_multiply(0.6));
    let top = rect.max.y - rect.height() * k.clamp(0.0, 1.0);
    p.rect_filled(Rect::from_min_max(Pos2::new(rect.min.x, top), rect.max), rect.width() * 0.5, pal.type_);
}

/// Width of the widest digit, the height of a digit row.
fn digit_metrics(p: &Painter, font: &FontId) -> (f32, f32, f32) {
    let mut w: f32 = 0.0;
    let mut h: f32 = 0.0;
    for d in 0..10 {
        let g = p.layout_no_wrap(d.to_string(), font.clone(), Color32::WHITE);
        w = w.max(g.size().x);
        h = h.max(g.size().y);
    }
    let dot = p.layout_no_wrap(".".into(), font.clone(), Color32::WHITE).size().x;
    (w, h, dot)
}

/// A number with one decimal that rolls like an odometer as `value`
/// moves continuously (feed it a smoothed value). Drawn from `origin`
/// (top-left); returns the area it covers.
pub fn odometer(p: &Painter, origin: Pos2, value: f32, size: f32, col: Color32) -> Rect {
    let font = crate::display(size);
    let (dw, dh, dot_w) = digit_metrics(p, &font);
    let x = (value.max(0.0) * 10.0) as f64;
    // digit and roll (0..1) of place k (0 = tenths)
    let place = |k: u32| -> (u32, f32) {
        let unit = 10f64.powi(k as i32);
        let q = x / unit;
        let digit = (q.floor() as u64 % 10) as u32;
        let frac = if k == 0 {
            (q - q.floor()) as f32
        } else {
            let r = x % unit;
            ((r - (unit - 1.0)).max(0.0)) as f32
        };
        (digit, frac.clamp(0.0, 1.0))
    };
    let (tens, tens_roll) = place(2);
    // the tens column opens as it rolls in from 0 to 1
    let tens_vis = if tens == 0 { tens_roll } else { 1.0 };
    let tens_vis = crate::ease(tens_vis);
    let mut cx = origin.x;
    let draw_digit = |cx: f32, digit: u32, roll: f32, hide_zero: bool| {
        let slot = Rect::from_min_size(Pos2::new(cx, origin.y), Vec2::new(dw, dh));
        let clip = p.with_clip_rect(slot.expand2(Vec2::new(4.0, 0.0)));
        let roll = crate::ease(roll);
        for (d, dy) in [(digit, -roll * dh), ((digit + 1) % 10, (1.0 - roll) * dh)] {
            if hide_zero && d == 0 {
                continue;
            }
            let g = clip.layout_no_wrap(d.to_string(), font.clone(), col);
            let gx = cx + (dw - g.size().x) * 0.5;
            clip.galley(Pos2::new(gx, origin.y + dy), g, col);
        }
    };
    if tens_vis > 0.0 {
        draw_digit(cx - dw * (1.0 - tens_vis) * 0.0, tens, tens_roll, true);
        cx += dw * tens_vis;
    }
    let (ones, ones_roll) = place(1);
    draw_digit(cx, ones, ones_roll, false);
    cx += dw;
    let g = p.layout_no_wrap(".".into(), font.clone(), col);
    p.galley(Pos2::new(cx, origin.y), g, col);
    cx += dot_w;
    let (tenths, tenths_roll) = place(0);
    draw_digit(cx, tenths, tenths_roll, false);
    cx += dw;
    Rect::from_min_max(origin, Pos2::new(cx, origin.y + dh))
}

/// The mascot's stage: a big flat sun behind it, in a tone just off the
/// paper, with a thin ring around it like a print mark.
pub fn stage(p: &Painter, centre: Pos2, r: f32, pal: &Palette) {
    if r < 1.0 {
        return;
    }
    p.circle_filled(centre, r, crate::mix(pal.paper, pal.type_, 0.075));
    p.circle_stroke(centre, r + 10.0, crate::stroke(1.6, crate::mix(pal.paper, pal.type_, 0.12)));
}
