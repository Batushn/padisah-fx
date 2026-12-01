//! Building blocks for the family's mascots: springs for squash and
//! stretch, hops, blinking, and a painter for characters drawn as flat
//! vector shapes (see `padisah-fx-art`).

use crate::stroke;
use nih_plug_egui::egui::{epaint::Mesh, Color32, Painter, Pos2, Shape, Vec2};
use padisah_fx_art::{triangulate, Prim};

/// A damped spring around zero (squash and stretch, wobbles).
#[derive(Clone, Copy, Debug, Default)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
}

impl Spring {
    /// Advance towards 0. `k` stiffness, `c` damping: low damping bounces.
    pub fn step(&mut self, k: f32, c: f32, dt: f32) -> f32 {
        // two half steps keep it stable at low frame rates
        for _ in 0..2 {
            let h = dt * 0.5;
            self.v += (-k * self.x - c * self.v) * h;
            self.x += self.v * h;
        }
        self.x = self.x.clamp(-1.2, 1.2);
        self.x
    }

    pub fn kick(&mut self, dv: f32) {
        self.v += dv;
    }
}

/// A hop: height above the ground (negative is up) under gravity.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hop {
    pub y: f32,
    pub vy: f32,
}

impl Hop {
    pub fn jump(&mut self, speed: f32) {
        if self.y > -2.0 {
            self.vy = -speed;
        }
    }

    /// Returns the landing speed when it touches down this frame.
    pub fn step(&mut self, dt: f32) -> Option<f32> {
        if self.y >= 0.0 && self.vy >= 0.0 {
            self.y = 0.0;
            self.vy = 0.0;
            return None;
        }
        self.vy += 1500.0 * dt;
        self.y += self.vy * dt;
        if self.y >= 0.0 {
            let v = self.vy;
            self.y = 0.0;
            self.vy = 0.0;
            return Some(v);
        }
        None
    }
}

fn hash(n: u64) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 29;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 32;
    (x % 10_000) as f32 / 10_000.0
}

/// How closed the eyes are (0 open, 1 shut): a quick blink every few
/// seconds, sometimes a double one.
pub fn blink(time: f64, seed: u64) -> f32 {
    let slot = 3.2;
    let i = (time / slot).floor() as u64;
    let at = hash(i ^ seed) * (slot - 0.5) as f32;
    let local = (time - i as f64 * slot) as f32 - at;
    let one = |t: f32| if (0.0..0.16).contains(&t) { (t / 0.16 * std::f32::consts::PI).sin() } else { 0.0 };
    let double = if hash(i.wrapping_add(77) ^ seed) > 0.7 { one(local - 0.22) } else { 0.0 };
    one(local).max(double)
}

/// Paint a mascot drawn in its design space. `origin` is where the design
/// point `anchor` lands on screen; `scale` is points per design unit.
pub fn paint(p: &Painter, prims: &[Prim], anchor: [f32; 2], origin: Pos2, scale: f32) {
    let to = |q: [f32; 2]| origin + Vec2::new((q[0] - anchor[0]) * scale, (q[1] - anchor[1]) * scale);
    let col = |c: [u8; 4]| Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
    for prim in prims {
        match prim {
            Prim::Fill(pts, c) => {
                let mut m = Mesh::default();
                let c = col(*c);
                for q in pts {
                    m.colored_vertex(to(*q), c);
                }
                for [a, b, d] in triangulate(pts) {
                    m.add_triangle(a, b, d);
                }
                p.add(Shape::mesh(m));
            }
            Prim::Line(pts, w, c) => {
                let c = col(*c);
                let w = w * scale;
                let screen: Vec<Pos2> = pts.iter().map(|q| to(*q)).collect();
                // round joins and caps
                for q in &screen {
                    p.circle_filled(*q, w * 0.5, c);
                }
                p.add(Shape::line(screen, stroke(w, c)));
            }
        }
    }
}
