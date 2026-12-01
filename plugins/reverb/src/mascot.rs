//! Puff on the poster: turns what the Reverb is doing into Puff's pose (see
//! [`crate::puff`] for the drawing). Puff sits on the Decay numerals, calls
//! out as the tail swells, sends more echo clouds further with longer
//! decays, frosts over when frozen, goes sepia in older eras, follows the
//! pointer, and hops when clicked or when the mode changes.

use crate::dsp::{Era, Mode};
use crate::puff::{self, Pose};
use padisah_fx_ui::approach;
use padisah_fx_ui::egui::{Painter, Pos2, Rect, Vec2};
use padisah_fx_ui::mascot::{self as m, Hop, Spring};

pub struct Input {
    pub dt: f32,
    pub time: f64,
    /// Input level (linear peak).
    pub level: f32,
    /// Wet level (linear peak).
    pub wet: f32,
    /// Decay, 0..1.
    pub decay: f32,
    pub frozen: bool,
    pub era: Era,
    pub mode: Mode,
    pub pointer: Option<Pos2>,
    pub hovered: bool,
    pub clicked: bool,
}

pub struct Puff {
    squash: Spring,
    hop: Hop,
    look: Vec2,
    last_level: f32,
    mode: Option<Mode>,
    era: Option<Era>,
    call: f32,
    vintage: f32,
    happy: f32,
    centre: Pos2,
    bounds: Rect,
}

impl Default for Puff {
    fn default() -> Self {
        Self {
            squash: Spring::default(),
            hop: Hop { y: -260.0, vy: 0.0 },
            look: Vec2::ZERO,
            last_level: 0.0,
            mode: None,
            era: None,
            call: 0.0,
            vintage: 0.0,
            happy: 0.0,
            centre: Pos2::ZERO,
            bounds: Rect::NOTHING,
        }
    }
}

impl Puff {
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    pub fn update(&mut self, i: &Input) {
        if self.mode.is_some_and(|m| m != i.mode) || self.era.is_some_and(|e| e != i.era) {
            self.hop.jump(380.0);
        }
        self.mode = Some(i.mode);
        self.era = Some(i.era);
        if i.clicked {
            self.hop.jump(520.0);
        }
        if i.level > self.last_level + 0.05 && i.level > 0.04 && self.hop.y > -1.0 {
            self.squash.kick(-(i.level.min(1.0) * 3.0 + 0.6));
        }
        self.last_level += (i.level - self.last_level) * approach(i.dt, 0.03);
        if let Some(v) = self.hop.step(i.dt) {
            self.squash.kick(-(v / 170.0).min(6.0));
        }
        if self.hop.vy < -60.0 {
            self.squash.x = self.squash.x.max(0.35);
        }
        // a cloud is softer than a pepper: lower stiffness, more wobble
        self.squash.step(160.0, 6.0, i.dt);
        let target = (i.wet * 2.2).clamp(0.0, 1.0);
        let speed = if target > self.call { 0.06 } else { 0.5 };
        self.call += (target - self.call) * approach(i.dt, speed);
        let v = Era::ALL.iter().position(|e| *e == i.era).unwrap_or(0) as f32 / 3.0;
        self.vintage += (v - self.vintage) * approach(i.dt, 0.3);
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
            echo: i.decay,
            frozen: i.frozen,
            vintage: self.vintage,
            look: [self.look.x, self.look.y],
            blink: m::blink(i.time, 7),
            happy: self.happy,
            squash: self.squash.x,
            hop: self.hop.y / scale,
        };
        let prims = puff::draw(&pose);
        m::paint(p, &prims, [puff::CENTRE, puff::GROUND], feet, scale);
        self.centre = feet + Vec2::new(0.0, (140.0 - puff::GROUND) * scale + self.hop.y);
        self.bounds = Rect::from_center_size(self.centre, Vec2::new(140.0 * scale, 120.0 * scale));
    }
}
