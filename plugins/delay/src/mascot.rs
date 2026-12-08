//! Loop on the poster: turns what the Delay is doing into Loop's pose (see
//! [`crate::snail`] for the drawing). Loop stands on the Time numerals; its
//! shell spins faster as the echoes get louder, ghost shells trail off with
//! Feedback and spread with Time, it tucks in when held, rusts with Grit,
//! follows the pointer with its eye stalks, and hops when clicked or when
//! the mode changes.

use crate::dsp::Mode;
use crate::snail::{self, Pose};
use padisah_fx_ui::approach;
use padisah_fx_ui::egui::{Painter, Pos2, Rect, Vec2};
use padisah_fx_ui::mascot::{self as m, Hop, Spring};

pub struct Input {
    pub dt: f32,
    pub time: f64,
    /// Input level (linear peak).
    pub level: f32,
    /// Echo level (linear peak).
    pub wet: f32,
    /// Feedback, 0..1.
    pub feedback: f32,
    /// Time, 0..1.
    pub spacing: f32,
    pub hold: bool,
    pub grit: f32,
    pub twist: u8,
    pub mode: Mode,
    pub pointer: Option<Pos2>,
    pub hovered: bool,
    pub clicked: bool,
}

pub struct Loop {
    squash: Spring,
    hop: Hop,
    look: Vec2,
    last_level: f32,
    mode: Option<Mode>,
    twist: Option<u8>,
    call: f32,
    spin: f32,
    happy: f32,
    centre: Pos2,
    bounds: Rect,
}

impl Default for Loop {
    fn default() -> Self {
        Self {
            squash: Spring::default(),
            hop: Hop { y: -260.0, vy: 0.0 },
            look: Vec2::ZERO,
            last_level: 0.0,
            mode: None,
            twist: None,
            call: 0.0,
            spin: 0.0,
            happy: 0.0,
            centre: Pos2::ZERO,
            bounds: Rect::NOTHING,
        }
    }
}

impl Loop {
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    pub fn update(&mut self, i: &Input) {
        if self.mode.is_some_and(|m| m != i.mode) || self.twist.is_some_and(|t| t != i.twist) {
            self.hop.jump(380.0);
        }
        self.mode = Some(i.mode);
        self.twist = Some(i.twist);
        if i.clicked {
            self.hop.jump(520.0);
        }
        if i.level > self.last_level + 0.05 && i.level > 0.04 && self.hop.y > -1.0 {
            self.squash.kick(-(i.level.min(1.0) * 2.4 + 0.5));
        }
        self.last_level += (i.level - self.last_level) * approach(i.dt, 0.03);
        if let Some(v) = self.hop.step(i.dt) {
            self.squash.kick(-(v / 170.0).min(6.0));
        }
        if self.hop.vy < -60.0 {
            self.squash.x = self.squash.x.max(0.35);
        }
        self.squash.step(200.0, 9.0, i.dt);
        let target = (i.wet * 2.4).clamp(0.0, 1.0);
        let speed = if target > self.call { 0.05 } else { 0.35 };
        self.call += (target - self.call) * approach(i.dt, speed);
        // the shell turns with the echoes; held, it spins on its own
        let rate = if i.hold { 2.2 } else { 0.5 + self.call * 4.0 };
        self.spin = (self.spin + rate * i.dt) % (std::f32::consts::TAU * 100.0);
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
            call: self.call,
            echo: i.feedback,
            spacing: i.spacing,
            hold: i.hold,
            grit: i.grit,
            twist: i.twist,
            spin: self.spin,
            look: [self.look.x, self.look.y],
            blink: m::blink(i.time, 11),
            happy: self.happy,
            squash: self.squash.x,
            hop: self.hop.y / scale,
        };
        let prims = snail::draw(&pose);
        m::paint(p, &prims, [snail::CENTRE, snail::GROUND], feet, scale);
        self.centre = feet + Vec2::new(0.0, (130.0 - snail::GROUND) * scale + self.hop.y);
        self.bounds = Rect::from_center_size(self.centre + Vec2::new(10.0 * scale, 0.0), Vec2::new(190.0 * scale, 150.0 * scale));
    }
}
