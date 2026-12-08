//! Squeeze on the poster: turns what the Compressor is doing into
//! Squeeze's pose (see [`crate::squeeze`] for the drawing). It folds up
//! with the gain reduction, whooshes air as it lets go, blushes with
//! Colour, rages when smashed, follows the pointer, and hops when clicked
//! or when the character changes.

use crate::dsp::Mode;
use crate::squeeze::{self, Pose};
use padisah_fx_ui::approach;
use padisah_fx_ui::egui::{Painter, Pos2, Rect, Vec2};
use padisah_fx_ui::mascot::{self as m, Hop, Spring};

pub struct Input {
    pub dt: f32,
    pub time: f64,
    /// Input level (linear peak).
    pub level: f32,
    /// Gain reduction, dB.
    pub reduction: f32,
    pub smash: bool,
    pub colour: f32,
    pub mode: Mode,
    pub pointer: Option<Pos2>,
    pub hovered: bool,
    pub clicked: bool,
}

pub struct Squeeze {
    squash: Spring,
    hop: Hop,
    look: Vec2,
    mode: Option<Mode>,
    last_level: f32,
    squeeze: f32,
    puff: f32,
    happy: f32,
    centre: Pos2,
    bounds: Rect,
}

impl Default for Squeeze {
    fn default() -> Self {
        Self {
            squash: Spring::default(),
            hop: Hop { y: -260.0, vy: 0.0 },
            look: Vec2::ZERO,
            mode: None,
            last_level: 0.0,
            squeeze: 0.0,
            puff: 0.0,
            happy: 0.0,
            centre: Pos2::ZERO,
            bounds: Rect::NOTHING,
        }
    }
}

impl Squeeze {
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
        // a hit lands: a little bounce before the bellows close
        if i.level > self.last_level + 0.05 && i.level > 0.04 && self.hop.y > -1.0 {
            self.squash.kick(-(i.level.min(1.0) * 2.0 + 0.4));
        }
        self.last_level += (i.level - self.last_level) * approach(i.dt, 0.03);
        if let Some(v) = self.hop.step(i.dt) {
            self.squash.kick(-(v / 170.0).min(6.0));
        }
        if self.hop.vy < -60.0 {
            self.squash.x = self.squash.x.max(0.35);
        }
        self.squash.step(220.0, 10.0, i.dt);
        // 12 dB of reduction folds it all the way; quick in, a little
        // slower out so the eye can follow
        let target = (i.reduction / 12.0).clamp(0.0, 1.0);
        let k = if target > self.squeeze {
            approach(i.dt, 0.02)
        } else {
            approach(i.dt, 0.09)
        };
        let before = self.squeeze;
        self.squeeze += (target - self.squeeze) * k;
        // letting go fast: air rushes out
        let opening = ((before - self.squeeze) / i.dt.max(1e-3) * 0.25).clamp(0.0, 1.0);
        self.puff = self.puff.max(opening) * (1.0 - approach(i.dt, 0.35));
        self.happy += ((i.hovered as u8 as f32) - self.happy) * approach(i.dt, 0.07);
        let aim = match i.pointer {
            Some(p) => (p - self.centre) / 180.0,
            None => Vec2::ZERO,
        };
        let aim = if aim.length() > 1.0 {
            aim.normalized()
        } else {
            aim
        };
        self.look += (aim - self.look) * approach(i.dt, 0.08);
    }

    pub fn draw(&mut self, p: &Painter, feet: Pos2, scale: f32, i: &Input) {
        let pose = Pose {
            t: i.time as f32,
            squeeze: self.squeeze,
            puff: self.puff,
            smash: i.smash,
            colour: i.colour,
            mode: Mode::ALL.iter().position(|m| *m == i.mode).unwrap_or(0) as u8,
            look: [self.look.x, self.look.y],
            blink: m::blink(i.time, 5),
            happy: self.happy,
            squash: self.squash.x,
            hop: self.hop.y / scale,
        };
        let prims = squeeze::draw(&pose);
        m::paint(p, &prims, [squeeze::CENTRE, squeeze::GROUND], feet, scale);
        self.centre = feet + Vec2::new(0.0, (120.0 - squeeze::GROUND) * scale + self.hop.y);
        self.bounds = Rect::from_center_size(self.centre, Vec2::new(130.0 * scale, 170.0 * scale));
    }
}
