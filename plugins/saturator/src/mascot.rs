//! Pep on the poster: turns what the Saturator is doing into Pep's pose
//! (see [`crate::pep`] for the drawing). Pep stands on the Drive numerals,
//! gets hotter with Drive and with how hard the shaper works, bounces to
//! the beat, follows the pointer with its eyes, waves when hovered, jumps
//! when clicked or when the model changes, and drops in when the editor
//! opens.

use crate::dsp::Model;
use crate::pep::{self, Pose};
use padisah_fx_ui::approach;
use padisah_fx_ui::egui::{Painter, Pos2, Rect, Vec2};
use padisah_fx_ui::mascot::{self as m, Hop, Spring};

/// What Pep reacts to this frame.
pub struct Input {
    pub dt: f32,
    pub time: f64,
    /// Input level (linear peak).
    pub level: f32,
    /// How hard the shaper works, 0..1.
    pub heat: f32,
    /// Drive, 0..1.
    pub drive: f32,
    /// How fast the shown Drive value is rolling.
    pub drive_vel: f32,
    pub model: Model,
    pub pointer: Option<Pos2>,
    pub hovered: bool,
    pub clicked: bool,
}

pub struct Pep {
    squash: Spring,
    hop: Hop,
    look: Vec2,
    last_level: f32,
    model: Option<Model>,
    hot: f32,
    happy: f32,
    centre: Pos2,
    bounds: Rect,
}

impl Default for Pep {
    fn default() -> Self {
        Self {
            squash: Spring::default(),
            // drops in from above when the editor opens
            hop: Hop { y: -260.0, vy: 0.0 },
            look: Vec2::ZERO,
            last_level: 0.0,
            model: None,
            hot: 0.0,
            happy: 0.0,
            centre: Pos2::ZERO,
            bounds: Rect::NOTHING,
        }
    }
}

impl Pep {
    /// Where it was drawn last frame (for hover and clicks).
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    pub fn update(&mut self, i: &Input) {
        if self.model.is_some_and(|m| m != i.model) {
            self.hop.jump(420.0);
        }
        self.model = Some(i.model);
        if i.clicked {
            self.hop.jump(520.0);
        }
        // a beat: the level jumps
        if i.level > self.last_level + 0.05 && i.level > 0.04 && self.hop.y > -1.0 {
            self.squash.kick(-(i.level.min(1.0) * 4.0 + 0.8));
        }
        self.last_level += (i.level - self.last_level) * approach(i.dt, 0.03);
        // the numerals roll under its feet
        self.squash.kick(-(i.drive_vel.abs() * 0.003).min(0.5));
        if let Some(v) = self.hop.step(i.dt) {
            self.squash.kick(-(v / 170.0).min(6.0));
        }
        if self.hop.vy < -60.0 {
            self.squash.x = self.squash.x.max(0.35);
        }
        self.squash.step(250.0, 10.0, i.dt);
        // hot: mostly how hard it works, a little from Drive itself
        let target = (i.heat * 1.25 + i.drive * 0.35).clamp(0.0, 1.0);
        self.hot += (target - self.hot) * approach(i.dt, 0.22);
        self.happy += ((i.hovered as u8 as f32) - self.happy) * approach(i.dt, 0.07);
        let aim = match i.pointer {
            Some(p) => (p - self.centre) / 180.0,
            None => Vec2::ZERO,
        };
        let aim = if aim.length() > 1.0 { aim.normalized() } else { aim };
        self.look += (aim - self.look) * approach(i.dt, 0.08);
    }

    /// Draw with its feet at `feet`; `scale` is points per design unit.
    pub fn draw(&mut self, p: &Painter, feet: Pos2, scale: f32, i: &Input) {
        let pose = Pose {
            t: i.time as f32,
            hot: self.hot,
            look: [self.look.x, self.look.y],
            blink: m::blink(i.time, 11),
            happy: self.happy,
            squash: self.squash.x,
            hop: self.hop.y / scale,
        };
        let prims = pep::draw(&pose);
        m::paint(p, &prims, [pep::CENTRE, pep::GROUND], feet, scale);
        // body centre and extent, in screen space
        self.centre = feet + Vec2::new(0.0, (130.0 - pep::GROUND) * scale + self.hop.y);
        self.bounds = Rect::from_center_size(self.centre, Vec2::new(150.0 * scale, 160.0 * scale));
    }
}
