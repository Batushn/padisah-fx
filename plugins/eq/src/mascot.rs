//! Trill on the poster: turns what the EQ is doing into Trill's pose (see
//! [`crate::trill`] for the drawing). It sings with the level, wears the
//! curve (belly, wings, crest), follows the pointer, and hops when clicked
//! or when the character changes.

use crate::dsp::Mode;
use crate::trill::{self, Pose};
use padisah_fx_ui::approach;
use padisah_fx_ui::egui::{Painter, Pos2, Rect, Vec2};
use padisah_fx_ui::mascot::{self as m, Hop, Spring};

pub struct Input {
    pub dt: f32,
    pub time: f64,
    /// Output level (linear peak).
    pub level: f32,
    /// The low shelf, the bells and the high shelf, dB.
    pub low_db: f32,
    pub mid_db: f32,
    pub high_db: f32,
    pub mode: Mode,
    pub pointer: Option<Pos2>,
    pub hovered: bool,
    pub clicked: bool,
}

pub struct Trill {
    squash: Spring,
    hop: Hop,
    look: Vec2,
    mode: Option<Mode>,
    last_level: f32,
    sing: f32,
    shape: [f32; 3],
    happy: f32,
    centre: Pos2,
    bounds: Rect,
}

impl Default for Trill {
    fn default() -> Self {
        Self {
            squash: Spring::default(),
            hop: Hop { y: -260.0, vy: 0.0 },
            look: Vec2::ZERO,
            mode: None,
            last_level: 0.0,
            sing: 0.0,
            shape: [0.0; 3],
            happy: 0.0,
            centre: Pos2::ZERO,
            bounds: Rect::NOTHING,
        }
    }
}

impl Trill {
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
        self.squash.step(200.0, 9.0, i.dt);
        let target = (i.level * 2.2).clamp(0.0, 1.0);
        let k = if target > self.sing { 0.04 } else { 0.25 };
        self.sing += (target - self.sing) * approach(i.dt, k);
        // 12 dB is all the way; a little lag so the body moves softly
        for (s, db) in self.shape.iter_mut().zip([i.low_db, i.mid_db, i.high_db]) {
            *s += ((db / 12.0).clamp(-1.0, 1.0) - *s) * approach(i.dt, 0.08);
        }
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
            sing: self.sing,
            low: self.shape[0],
            mid: self.shape[1],
            high: self.shape[2],
            mode: Mode::ALL.iter().position(|m| *m == i.mode).unwrap_or(0) as u8,
            look: [self.look.x, self.look.y],
            blink: m::blink(i.time, 17),
            happy: self.happy,
            squash: self.squash.x,
            hop: self.hop.y / scale,
        };
        let prims = trill::draw(&pose);
        m::paint(p, &prims, [trill::CENTRE, trill::GROUND], feet, scale);
        self.centre = feet + Vec2::new(0.0, (125.0 - trill::GROUND) * scale + self.hop.y);
        self.bounds = Rect::from_center_size(self.centre, Vec2::new(130.0 * scale, 150.0 * scale));
    }
}
