//! Tweak beside the scope: turns what the synth is doing into its pose (see
//! [`crate::tweak`] for the drawing). Every arm holds the knob of one macro
//! and moves with it, by hand or by the matrix; it sings along with the
//! sound, follows the pointer, and hops when clicked or when another preset
//! comes in.

use crate::spec::MACROS;
use crate::tweak::{self, Pose, ARMS};
use padisah_fx_ui::approach;
use padisah_fx_ui::egui::{Painter, Pos2, Rect, Vec2};
use padisah_fx_ui::mascot::{self as m, Hop, Spring};

const _: () = assert!(ARMS == MACROS);

pub struct Input {
    pub dt: f32,
    pub time: f64,
    /// The macros as their knobs stand, 0..1.
    pub knobs: [f32; ARMS],
    /// The macros as the matrix leaves them.
    pub moved: [f32; ARMS],
    /// 0..1, how loud it is.
    pub loud: f32,
    pub voices: usize,
    pub pointer: Option<Pos2>,
    pub hovered: bool,
    pub clicked: bool,
}

pub struct Tweak {
    squash: Spring,
    hop: Hop,
    look: Vec2,
    knobs: Option<[f32; ARMS]>,
    voices: usize,
    pose: Pose,
    /// The arm being turned, and how fresh that is.
    busy: (usize, f32),
    centre: Pos2,
    bounds: Rect,
}

impl Default for Tweak {
    fn default() -> Self {
        Self {
            squash: Spring::default(),
            hop: Hop::default(),
            look: Vec2::ZERO,
            knobs: None,
            voices: 0,
            pose: Pose::default(),
            busy: (0, 0.0),
            centre: Pos2::ZERO,
            bounds: Rect::NOTHING,
        }
    }
}

impl Tweak {
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    pub fn update(&mut self, i: &Input) {
        if let Some(was) = self.knobs {
            let turned = |k: &usize| (i.knobs[*k] - was[*k]).abs() > 1e-4;
            match (0..ARMS).filter(turned).count() {
                0 => {}
                1 => self.busy = ((0..ARMS).find(turned).unwrap(), 1.0),
                // several at once: another preset
                _ => self.hop.jump(260.0),
            }
        }
        self.knobs = Some(i.knobs);
        self.busy.1 = (self.busy.1 - i.dt / 0.9).max(0.0);
        if i.clicked {
            self.hop.jump(380.0);
        }
        // every new note gives it a little push
        if i.voices > self.voices {
            self.squash.kick(-1.6);
        }
        self.voices = i.voices;
        if let Some(v) = self.hop.step(i.dt) {
            self.squash.kick(-(v / 170.0).min(5.0));
        }
        if self.hop.vy < -60.0 {
            self.squash.x = self.squash.x.max(0.3);
        }
        self.squash.step(220.0, 11.0, i.dt);

        let p = &mut self.pose;
        for (a, v) in p.arms.iter_mut().zip(i.moved) {
            *a += (v - *a) * approach(i.dt, 0.06);
        }
        p.sing += (i.loud - p.sing) * approach(i.dt, if i.loud > p.sing { 0.03 } else { 0.14 });
        let focus = if self.busy.1 > 0.0 { 1.0 } else { 0.0 };
        p.focus += (focus - p.focus) * approach(i.dt, 0.07);
        p.happy += (i.hovered as u8 as f32 - p.happy) * approach(i.dt, 0.07);

        let aim = if self.busy.1 > 0.0 {
            // its eyes are on the knob
            let h = tweak::hand(self.busy.0, p);
            Vec2::new(h[0] - tweak::CENTRE, h[1] - 98.0) / 70.0
        } else {
            i.pointer.map_or(Vec2::ZERO, |q| (q - self.centre) / 200.0)
        };
        let aim = if aim.length() > 1.0 { aim.normalized() } else { aim };
        self.look += (aim - self.look) * approach(i.dt, 0.08);
    }

    pub fn draw(&mut self, p: &Painter, feet: Pos2, scale: f32, i: &Input) {
        self.pose = Pose {
            t: (i.time % 3600.0) as f32,
            look: [self.look.x, self.look.y],
            blink: m::blink(i.time, 11),
            squash: self.squash.x,
            hop: self.hop.y / scale * 0.5,
            ..self.pose
        };
        m::paint(p, &tweak::draw(&self.pose), [tweak::CENTRE, tweak::GROUND], feet, scale);
        self.centre = feet + Vec2::new(0.0, (104.0 - tweak::GROUND + self.pose.hop) * scale);
        self.bounds = Rect::from_center_size(self.centre, Vec2::new(110.0 * scale, 150.0 * scale));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> Input {
        Input { dt: 1.0 / 60.0, time: 0.0, knobs: [0.0; ARMS], moved: [0.0; ARMS], loud: 0.0, voices: 0, pointer: None, hovered: false, clicked: false }
    }

    #[test]
    fn it_turns_the_knob_that_is_turned() {
        let mut t = Tweak::default();
        t.update(&input());
        let mut now = input();
        now.knobs[2] = 0.8;
        now.moved[2] = 0.8;
        for _ in 0..30 {
            t.update(&now);
        }
        assert!((t.pose.arms[2] - 0.8).abs() < 0.02 && t.pose.arms[3] == 0.0);
        assert!(t.pose.focus > 0.9 && t.look.x < -0.5 && t.hop.y == 0.0);
        for _ in 0..90 {
            t.update(&now);
        }
        assert!(t.pose.focus < 0.05);
        // a preset turns them all, and it jumps
        now.knobs = [0.5; ARMS];
        t.update(&now);
        t.update(&now);
        assert!(t.hop.y < 0.0);
    }
}
