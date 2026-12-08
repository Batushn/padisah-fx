//! Brick on the poster: turns what the Limiter is doing into Brick's pose
//! (see [`crate::brick`] for the drawing). The wave grows with the gain
//! reduction and Brick braces against it; a hit makes it bounce, it
//! follows the pointer, and hops when clicked or when the character
//! changes.

use crate::brick::{self, Pose};
use crate::dsp::Mode;
use padisah_fx_ui::approach;
use padisah_fx_ui::egui::{Painter, Pos2, Rect, Vec2};
use padisah_fx_ui::mascot::{self as m, Hop, Spring};

pub struct Input {
    pub dt: f32,
    pub time: f64,
    /// Gain reduction, dB.
    pub reduction: f32,
    pub true_peak: bool,
    pub mode: Mode,
    pub pointer: Option<Pos2>,
    pub hovered: bool,
    pub clicked: bool,
}

pub struct Brick {
    squash: Spring,
    hop: Hop,
    look: Vec2,
    mode: Option<Mode>,
    last: f32,
    push: f32,
    happy: f32,
    centre: Pos2,
    bounds: Rect,
}

impl Default for Brick {
    fn default() -> Self {
        Self {
            squash: Spring::default(),
            hop: Hop { y: -260.0, vy: 0.0 },
            look: Vec2::ZERO,
            mode: None,
            last: 0.0,
            push: 0.0,
            happy: 0.0,
            centre: Pos2::ZERO,
            bounds: Rect::NOTHING,
        }
    }
}

impl Brick {
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    pub fn update(&mut self, i: &Input) {
        if self.mode.is_some_and(|m| m != i.mode) {
            self.hop.jump(380.0);
        }
        self.mode = Some(i.mode);
        if i.clicked {
            self.hop.jump(520.0);
        }
        // 9 dB of reduction is the biggest wave
        let target = (i.reduction / 9.0).clamp(0.0, 1.0);
        // a sudden slam: it takes the hit
        if target > self.last + 0.15 && self.hop.y > -1.0 {
            self.squash.kick(-(target - self.last) * 3.0);
        }
        self.last += (target - self.last) * approach(i.dt, 0.05);
        if let Some(v) = self.hop.step(i.dt) {
            self.squash.kick(-(v / 170.0).min(6.0));
        }
        if self.hop.vy < -60.0 {
            self.squash.x = self.squash.x.max(0.35);
        }
        self.squash.step(220.0, 10.0, i.dt);
        let k = if target > self.push { approach(i.dt, 0.03) } else { approach(i.dt, 0.12) };
        self.push += (target - self.push) * k;
        self.happy += ((i.hovered as u8 as f32) - self.happy) * approach(i.dt, 0.07);
        let aim = match i.pointer {
            Some(p) => (p - self.centre) / 180.0,
            None => Vec2::ZERO,
        };
        let aim = if aim.length() > 1.0 { aim.normalized() } else { aim };
        self.look += (aim - self.look) * approach(i.dt, 0.08);
    }

    pub fn draw(&mut self, p: &Painter, feet: Pos2, scale: f32, i: &Input) {
        let pose = Pose {
            t: i.time as f32,
            push: self.push,
            badge: i.true_peak,
            mode: Mode::ALL.iter().position(|m| *m == i.mode).unwrap_or(0) as u8,
            look: [self.look.x, self.look.y],
            blink: m::blink(i.time, 7),
            happy: self.happy,
            squash: self.squash.x,
            hop: self.hop.y / scale,
        };
        let prims = brick::draw(&pose);
        m::paint(p, &prims, [brick::CENTRE, brick::GROUND], feet, scale);
        self.centre = feet + Vec2::new(0.0, (138.0 - brick::GROUND) * scale + self.hop.y);
        self.bounds = Rect::from_center_size(self.centre, Vec2::new(120.0 * scale, 140.0 * scale));
    }
}
