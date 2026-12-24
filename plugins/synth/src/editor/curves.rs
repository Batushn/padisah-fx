//! Drawing and bending curves by hand: LFO shapes, envelopes, wave shapers,
//! remaps.

use super::kit::{area, at, line, Kit};
use crate::patch::{bent, Curve, Dest, Point};
use crate::spec::{self, e};
use padisah_fx_ui::egui::{self, CursorIcon, Pos2, Rect, Sense, Vec2};
use padisah_fx_ui::{mix, stroke};

/// What the mouse holds of a curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip {
    Point(usize),
    Bend(usize),
}

impl Kit<'_> {
    /// A curve over 0..1 to edit in place. Double click adds or removes a
    /// point, dragging between two points bends the line, Alt leaves the
    /// grid. Returns the new curve while it changes.
    pub fn curve(&mut self, name: &str, rect: Rect, curve: &Curve, grid: (u32, u32), head: Option<f32>) -> Option<Curve> {
        let p = self.plate(rect);
        let inner = rect.shrink2(Vec2::new(8.0, 9.0));
        let pal = self.pal;
        let faint = mix(pal.type_, pal.paper, 0.17);
        for i in 0..=grid.0 {
            let x = inner.min.x + inner.width() * i as f32 / grid.0 as f32;
            p.line_segment([Pos2::new(x, inner.min.y), Pos2::new(x, inner.max.y)], stroke(1.0, faint));
        }
        for i in 0..=grid.1 {
            let y = inner.min.y + inner.height() * i as f32 / grid.1 as f32;
            p.line_segment([Pos2::new(inner.min.x, y), Pos2::new(inner.max.x, y)], stroke(1.0, faint));
        }
        let to = |x: f32, y: f32| Pos2::new(inner.min.x + inner.width() * x, inner.max.y - inner.height() * y);
        let from = |q: Pos2| ((q.x - inner.min.x) / inner.width(), (inner.max.y - q.y) / inner.height());

        let mut pts = Vec::new();
        for w in curve.points.windows(2) {
            let n = if w[0].bend == 0.0 { 1 } else { 18 };
            for i in 0..=n {
                let t = i as f32 / n as f32;
                pts.push(to(w[0].x + (w[1].x - w[0].x) * t, w[0].y + (w[1].y - w[0].y) * bent(t, w[0].bend)));
            }
        }
        area(&p, &pts, inner.max.y, pal.paper.gamma_multiply(0.2));
        line(&p, pts, 2.4, pal.paper);
        if let Some(h) = head {
            let q = to(h, curve.at(h));
            p.line_segment([Pos2::new(q.x, inner.min.y), Pos2::new(q.x, inner.max.y)], stroke(1.0, pal.paper.gamma_multiply(0.6)));
            p.circle_filled(q, 4.5, pal.ink);
        }

        let id = self.ui.id().with(("curve", name));
        let resp = self.ui.interact(rect, id, Sense::click_and_drag());
        let pointer = self.ui.input(|i| i.pointer.interact_pos());
        let middle = |i: usize| {
            let (a, b) = (curve.points[i], curve.points[i + 1]);
            to((a.x + b.x) * 0.5, a.y + (b.y - a.y) * bent(0.5, a.bend))
        };
        let near = |q: Pos2| {
            let c = curve.points.iter().enumerate().map(|(i, c)| (i, to(c.x, c.y).distance(q))).min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((i, d)) = c {
                if d < 10.0 {
                    return Some(Grip::Point(i));
                }
            }
            let x = from(q).0;
            let i = curve.points.windows(2).position(|w| x >= w[0].x && x < w[1].x)?;
            let flat = (curve.points[i].y - curve.points[i + 1].y).abs() < 0.01;
            (!flat && to(x, curve.at(x)).distance(q) < 14.0).then_some(Grip::Bend(i))
        };
        let held = self.s.grip.filter(|g| g.0 == id).map(|g| g.1);
        let shown = held.or_else(|| pointer.filter(|_| resp.hovered()).and_then(near));
        for (i, c) in curve.points.iter().enumerate() {
            let on = shown == Some(Grip::Point(i));
            p.circle_filled(to(c.x, c.y), if on { 5.5 } else { 3.6 }, pal.paper);
            p.circle_filled(to(c.x, c.y), if on { 3.0 } else { 1.8 }, pal.type_);
        }
        if let Some(Grip::Bend(i)) = shown {
            p.circle_stroke(middle(i), 5.0, stroke(2.0, pal.paper));
            self.ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        } else if shown.is_some() {
            self.ui.ctx().set_cursor_icon(CursorIcon::Move);
        } else if resp.hovered() {
            self.s.hint = "Double click adds a point. Drag a line to bend it, a point to move it (Alt leaves the grid).";
        }

        let q = pointer?;
        let (x, y) = from(q);
        let alt = self.ui.input(|i| i.modifiers.alt);
        let snap = |v: f32, n: u32| {
            let s = (v * n as f32).round() / n as f32;
            if !alt && (s - v).abs() < 0.03 {
                s
            } else {
                v
            }
        };
        let last = curve.points.len().saturating_sub(1);
        if resp.double_clicked() {
            let mut c = curve.clone();
            match near(q) {
                Some(Grip::Point(i)) if i > 0 && i < last => {
                    c.points.remove(i);
                }
                Some(Grip::Point(_)) => return None,
                _ => {
                    let (x, y) = (snap(x, grid.0).clamp(0.0, 1.0), snap(y, grid.1).clamp(0.0, 1.0));
                    let i = c.points.iter().position(|p| p.x > x).unwrap_or(c.points.len());
                    c.points.insert(i, Point { x, y, bend: 0.0 });
                }
            }
            return Some(c);
        }
        if resp.drag_started() {
            let start = self.ui.input(|i| i.pointer.press_origin()).unwrap_or(q);
            self.s.grip = near(start).map(|g| (id, g));
        }
        if resp.dragged() {
            match held {
                Some(Grip::Point(i)) if i <= last => {
                    let mut c = curve.clone();
                    let lo = if i == 0 { 0.0 } else { c.points[i - 1].x };
                    let hi = if i == last { 1.0 } else { c.points[i + 1].x };
                    c.points[i].x = if i == 0 { 0.0 } else if i == last { 1.0 } else { snap(x, grid.0).clamp(lo, hi) };
                    c.points[i].y = snap(y, grid.1).clamp(0.0, 1.0);
                    return (c != *curve).then_some(c);
                }
                Some(Grip::Bend(i)) if i < last => {
                    let mut c = curve.clone();
                    let up = (c.points[i + 1].y - c.points[i].y).signum();
                    c.points[i].bend = (c.points[i].bend - resp.drag_delta().y * 0.006 * up).clamp(-0.5, 0.5);
                    return (c != *curve).then_some(c);
                }
                _ => {}
            }
        }
        if resp.drag_stopped() {
            self.s.grip = None;
        }
        None
    }

    /// An envelope with handles: attack, hold, decay and sustain, release,
    /// and the bends between them.
    pub fn envelope(&mut self, n: usize, rect: Rect, level: Option<f32>) {
        let p = self.plate(rect);
        let pal = self.pal;
        let inner = rect.shrink2(Vec2::new(10.0, 12.0));
        let d = |f: usize| Dest::Param(spec::env(n, f));
        let norm = |k: &Self, f: usize| k.norm(d(f));
        // every stage as wide as its knob is far up
        let w = inner.width();
        let wide = [0.27, 0.15, 0.27, 0.08, 0.23];
        let a = w * (0.01 + (wide[0] - 0.01) * norm(self, e::ATTACK));
        let h = w * wide[1] * norm(self, e::HOLD);
        let dc = w * (0.01 + (wide[2] - 0.01) * norm(self, e::DECAY));
        let r = w * (0.01 + (wide[4] - 0.01) * norm(self, e::RELEASE));
        let sus = self.val(spec::env(n, e::SUSTAIN));
        let bend = |k: &Self, f: usize| k.val(spec::env(n, f)) / 100.0 - 0.5;
        let y = |v: f32| inner.max.y - inner.height() * v;
        let x0 = inner.min.x;
        let (x1, x2) = (x0 + a, x0 + a + h);
        let x3 = x2 + dc;
        let x4 = x3 + w * wide[3];
        let x5 = x4 + r;
        let (ba, bd, br) = (bend(self, e::CURVE_A), bend(self, e::CURVE_D), bend(self, e::CURVE_R));
        let mut pts = Vec::with_capacity(80);
        for i in 0..=24 {
            let t = i as f32 / 24.0;
            pts.push(Pos2::new(x0 + a * t, y(bent(t, ba))));
        }
        for i in 0..=24 {
            let t = i as f32 / 24.0;
            pts.push(Pos2::new(x2 + dc * t, y(1.0 + (sus - 1.0) * bent(t, bd))));
        }
        for i in 0..=24 {
            let t = i as f32 / 24.0;
            pts.push(Pos2::new(x4 + r * t, y(sus * (1.0 - bent(t, br)))));
        }
        let faint = mix(pal.type_, pal.paper, 0.17);
        for i in 0..=4 {
            let yy = y(i as f32 / 4.0);
            p.line_segment([Pos2::new(inner.min.x, yy), Pos2::new(inner.max.x, yy)], stroke(1.0, faint));
        }
        area(&p, &pts, inner.max.y, pal.paper.gamma_multiply(0.2));
        line(&p, pts, 2.4, pal.paper);
        if let Some(l) = level.filter(|l| *l > 0.001) {
            let yy = y(l.clamp(0.0, 1.0));
            p.line_segment([Pos2::new(inner.min.x, yy), Pos2::new(inner.max.x, yy)], stroke(1.6, pal.ink));
        }
        // (where, sideways, up and down)
        let grips = [
            (Pos2::new(x1, y(1.0)), Some((e::ATTACK, wide[0])), None),
            (Pos2::new(x2, y(1.0)), Some((e::HOLD, wide[1])), None),
            (Pos2::new(x3, y(sus)), Some((e::DECAY, wide[2])), Some(e::SUSTAIN)),
            (Pos2::new(x5, y(0.0)), Some((e::RELEASE, wide[4])), None),
            (Pos2::new(x0 + a * 0.5, y(bent(0.5, ba))), None, Some(e::CURVE_A)),
            (Pos2::new(x2 + dc * 0.5, y(1.0 + (sus - 1.0) * bent(0.5, bd))), None, Some(e::CURVE_D)),
            (Pos2::new(x4 + r * 0.5, y(sus * (1.0 - bent(0.5, br)))), None, Some(e::CURVE_R)),
        ];
        for (i, (c, across, up)) in grips.into_iter().enumerate() {
            let corner = i < 4;
            // attack and hold sit on each other when there is no hold
            let c2 = if i == 1 && h < 9.0 { c + Vec2::new(9.0 - h, 0.0) } else { c };
            let id = self.ui.id().with(("env", n, i));
            let resp = self.ui.interact(Rect::from_center_size(c2, Vec2::splat(if corner { 15.0 } else { 12.0 })), id, Sense::click_and_drag());
            let hot = resp.hovered() || resp.dragged();
            if corner {
                p.circle_filled(c2, if hot { 6.0 } else { 4.2 }, pal.paper);
                p.circle_filled(c2, if hot { 3.4 } else { 2.2 }, pal.type_);
            } else {
                p.circle_filled(c2, if hot { 4.5 } else { 2.6 }, pal.paper);
            }
            let list = [across.map(|a| (a.0, true)), up.map(|u| (u, false))];
            if resp.drag_started() {
                for (f, sideways) in list.into_iter().flatten() {
                    self.begin(d(f));
                    self.ui.data_mut(|m| m.insert_temp(id.with(sideways), norm(self, f)));
                }
            }
            if resp.dragged() {
                let m = resp.drag_delta();
                for (f, sideways) in list.into_iter().flatten() {
                    let was: f32 = self.ui.data(|m| m.get_temp(id.with(sideways))).unwrap_or(0.0);
                    let step = if sideways {
                        m.x / (w * across.unwrap().1)
                    } else if corner {
                        -m.y / inner.height()
                    } else {
                        // the decay and release fall: pulling down bends down
                        m.y * 0.006 * if i == 4 { -1.0 } else { 1.0 }
                    };
                    let v = (was + step).clamp(0.0, 1.0);
                    self.ui.data_mut(|m| m.insert_temp(id.with(sideways), v));
                    self.turn(d(f), v);
                }
            }
            if resp.drag_stopped() {
                for (f, _) in list.into_iter().flatten() {
                    self.end(d(f));
                }
            }
            if resp.double_clicked() {
                for (f, _) in list.into_iter().flatten() {
                    let v = spec::specs()[spec::env(n, f)].default;
                    self.put(d(f), v);
                }
            }
            if hot {
                self.ui.ctx().set_cursor_icon(if corner { CursorIcon::Move } else { CursorIcon::ResizeVertical });
                let text: Vec<String> = list.into_iter().flatten().map(|(f, _)| self.text(d(f))).collect();
                self.s.tip = Some((c2 + Vec2::new(10.0, -14.0), text.join(", ")));
            }
        }
        let _ = at;
    }
}

/// Ready-made LFO shapes.
pub fn shapes() -> Vec<(&'static str, Curve)> {
    let steps = |n: usize, f: &dyn Fn(usize) -> f32| {
        let mut p = Vec::new();
        for i in 0..n {
            let y = f(i);
            p.push((i as f32 / n as f32, y));
            p.push(((i + 1) as f32 / n as f32, y));
        }
        Curve::new(&p)
    };
    let curved = |list: &[(f32, f32, f32)]| Curve { points: list.iter().map(|(x, y, bend)| Point { x: *x, y: *y, bend: *bend }).collect() };
    vec![
        ("Triangle", Curve::triangle()),
        ("Sine", {
            // a quarter at a time, eased
            let n = 16;
            Curve::new(&(0..=n).map(|i| (i as f32 / n as f32, 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos())).collect::<Vec<_>>())
        }),
        ("Saw up", Curve::line()),
        ("Saw down", Curve::new(&[(0.0, 1.0), (1.0, 0.0)])),
        ("Square", Curve::new(&[(0.0, 1.0), (0.5, 1.0), (0.5, 0.0), (1.0, 0.0)])),
        ("Pluck", curved(&[(0.0, 1.0, 0.28), (1.0, 0.0, 0.0)])),
        ("Swell", curved(&[(0.0, 0.0, -0.28), (1.0, 1.0, 0.0)])),
        ("Sidechain", curved(&[(0.0, 0.0, 0.05), (0.12, 0.05, 0.12), (0.8, 1.0, 0.0), (1.0, 1.0, 0.0)])),
        ("Gate", Curve::new(&[(0.0, 1.0), (0.25, 1.0), (0.25, 0.0), (0.5, 0.0), (0.5, 1.0), (0.625, 1.0), (0.625, 0.0), (0.75, 0.0), (0.75, 1.0), (0.875, 1.0), (0.875, 0.0), (1.0, 0.0)])),
        ("Stairs", steps(8, &|i| i as f32 / 7.0)),
        ("Steps", steps(8, &|i| [0.9, 0.3, 0.65, 0.1, 1.0, 0.45, 0.75, 0.2][i])),
        ("Wobble", curved(&[(0.0, 0.0, 0.1), (0.17, 1.0, -0.1), (0.34, 0.0, 0.1), (0.5, 1.0, -0.1), (0.75, 0.0, 0.1), (1.0, 1.0, 0.0)])),
        ("Talk", curved(&[(0.0, 0.1, 0.2), (0.15, 0.85, 0.05), (0.4, 0.35, -0.1), (0.62, 1.0, 0.1), (1.0, 0.1, 0.0)])),
    ]
}

/// The look of a wave in a small box, for lists and headers.
pub fn wave(p: &egui::Painter, rect: Rect, pts: &[f32], w: f32, col: egui::Color32) {
    let n = pts.len().max(2) - 1;
    line(p, pts.iter().enumerate().map(|(i, v)| Pos2::new(rect.min.x + rect.width() * i as f32 / n as f32, rect.center().y - rect.height() * 0.5 * v.clamp(-1.1, 1.1))).collect(), w, col);
}
