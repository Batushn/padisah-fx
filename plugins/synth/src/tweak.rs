//! Tweak, the Synth's mascot: a red octopus with a knob in every arm, one
//! for each macro.
//!
//! Drawn flat in a 240×240 design space with the ground at y = 200. An arm
//! whose macro is at zero lies on the ground with its knob; it rises as the
//! macro is turned up, and the pointer of its knob turns along. `sing`
//! (0..1, how loud the synth is) opens its mouth and makes it sway.

use padisah_fx_art::{alpha, ellipse, lerp, lerp_p, rgb, Path, Prim, Rgba, P};

pub const GROUND: f32 = 200.0;
pub const CENTRE: f32 = 120.0;
pub const ARMS: usize = 8;

const RED: Rgba = rgb(216, 67, 63);
const RED_DARK: Rgba = rgb(169, 44, 53);
const RED_LIGHT: Rgba = rgb(242, 118, 106);
const SUCKER: Rgba = rgb(255, 201, 176);
const CHEEK: Rgba = rgb(255, 179, 154);
const TONGUE: Rgba = rgb(255, 138, 138);
const KNOB: Rgba = rgb(255, 244, 214);
const INK: Rgba = rgb(29, 26, 31);
const WHITE: Rgba = rgb(255, 255, 255);
const SHADOW: Rgba = [0, 0, 0, 46];

#[derive(Clone, Copy, Debug, Default)]
pub struct Pose {
    pub t: f32,
    /// 0..1 where each arm's knob is, left to right.
    pub arms: [f32; ARMS],
    /// 0..1 how loud it sings.
    pub sing: f32,
    /// 0..1 it concentrates on a knob being turned.
    pub focus: f32,
    pub look: [f32; 2],
    pub blink: f32,
    pub happy: f32,
    pub squash: f32,
    pub hop: f32,
}

/// The left arms, outermost first: where they leave the body, and the rest
/// of the curve lying down and raised. The right ones mirror them.
const LEFT: [(P, [P; 3], [P; 3]); 4] = [
    ([92.0, 142.0], [[66.0, 150.0], [40.0, 170.0], [15.0, 187.0]], [[60.0, 176.0], [20.0, 184.0], [15.0, 142.0]]),
    ([98.0, 148.0], [[80.0, 172.0], [62.0, 190.0], [39.0, 189.0]], [[50.0, 164.0], [16.0, 146.0], [19.0, 98.0]]),
    ([106.0, 150.0], [[94.0, 178.0], [84.0, 194.0], [63.0, 190.0]], [[52.0, 146.0], [26.0, 108.0], [37.0, 57.0]]),
    ([112.0, 150.0], [[108.0, 176.0], [104.0, 194.0], [87.0, 190.0]], [[62.0, 140.0], [42.0, 74.0], [68.0, 22.0]]),
];

/// A stroke that gets thinner along the way.
fn taper(p: &[P], w0: f32, w1: f32, c: Rgba, out: &mut Vec<Prim>) {
    let n = p.len();
    let (mut l, mut r) = (Vec::with_capacity(2 * n), Vec::with_capacity(n));
    for i in 0..n {
        let (a, b) = (p[i.saturating_sub(1)], p[(i + 1).min(n - 1)]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let k = lerp(w0, w1, i as f32 / (n - 1) as f32) * 0.5 / dx.hypot(dy).max(1e-3);
        l.push([p[i][0] - dy * k, p[i][1] + dx * k]);
        r.push([p[i][0] + dy * k, p[i][1] - dx * k]);
    }
    l.extend(r.into_iter().rev());
    out.push(Prim::Fill(l, c));
    out.push(Prim::Fill(ellipse(p[0], w0 * 0.5, w0 * 0.5, 16), c));
    out.push(Prim::Fill(ellipse(p[n - 1], w1 * 0.5, w1 * 0.5, 12), c));
}

/// How far an arm is off the ground. Most of the way comes early, so a
/// little turn already shows.
fn lift(v: f32) -> f32 {
    v.clamp(0.0, 1.0).powf(0.8)
}

/// It stands on the arms that are down; without two of them it sits.
fn sink(pose: &Pose) -> f32 {
    let mut up = pose.arms.map(lift);
    up.sort_by(f32::total_cmp);
    27.0 * up[1]
}

/// The end of an arm: where its knob goes.
pub fn hand(i: usize, pose: &Pose) -> P {
    curve(i, pose)[3]
}

fn curve(i: usize, pose: &Pose) -> [P; 4] {
    let (k, right) = if i < 4 { (i, false) } else { (7 - i, true) };
    let up = lift(pose.arms[i]);
    let (from, down, high) = LEFT[k];
    let mut c: [P; 4] = [from, lerp_p(down[0], high[0], up), lerp_p(down[1], high[1], up), lerp_p(down[2], high[2], up)];
    // raised arms sway, more as it sings
    let sway = (pose.t * 2.1 + i as f32 * 0.9).sin() * up * (1.5 + 6.0 * pose.sing);
    c[2][0] += sway * 0.6;
    c[3][0] += sway;
    c[3][1] += (pose.t * 2.7 + i as f32 * 1.3).cos() * up * (1.0 + 3.0 * pose.sing);
    let sink = sink(pose);
    for (k, p) in c.iter_mut().enumerate() {
        // what lies on the ground stays there
        let low = if k == 0 { 190.0 } else { 194.0 };
        p[1] = (p[1] + sink * if k == 0 { 1.0 } else { up }).min(low);
        if right {
            p[0] = 2.0 * CENTRE - p[0];
        }
    }
    c
}

/// One arm, with the knob in it going to `knobs`.
fn arm(i: usize, pose: &Pose, out: &mut Vec<Prim>, knobs: &mut Vec<Prim>) {
    let c = curve(i, pose);
    let pts = Path::with_steps(c[0], 18).cubic(c[1], c[2], c[3]).points();
    let front = !(2..6).contains(&i);
    taper(&pts, 19.0, 9.0, if front { RED } else { RED_DARK }, out);
    for j in [8, 10, 12, 14] {
        let r = lerp(3.2, 2.0, (j - 8) as f32 / 6.0);
        out.push(Prim::Fill(ellipse(pts[j], r, r, 10), if front { SUCKER } else { RED_LIGHT }));
    }
    let tip = c[3];
    let a = (pose.arms[i].clamp(0.0, 1.0) - 0.5) * 270f32.to_radians();
    let point = |s: f32| [tip[0] + a.sin() * s, tip[1] - a.cos() * s];
    knobs.push(Prim::Fill(ellipse(tip, 12.5, 12.5, 24), INK));
    knobs.push(Prim::Fill(ellipse(tip, 10.5, 10.5, 24), KNOB));
    knobs.push(Prim::Line(vec![point(1.5), point(7.0)], 3.6, INK));
}

pub fn draw(pose: &Pose) -> Vec<Prim> {
    let sing = pose.sing.clamp(0.0, 1.0);
    let t = pose.t;
    let mut out = Vec::new();
    let mut knobs = Vec::new();
    for i in [3, 4, 2, 5, 1, 6, 0, 7] {
        arm(i, pose, &mut out, &mut knobs);
    }
    out.extend(knobs);

    // the head breathes, and swells a little as it sings
    let mut head = Vec::new();
    head.push(Prim::Fill(
        Path::with_steps([70.0, 98.0], 14)
            .cubic([70.0, 52.0], [94.0, 30.0], [120.0, 30.0])
            .cubic([146.0, 30.0], [170.0, 52.0], [170.0, 98.0])
            .cubic([170.0, 126.0], [156.0, 160.0], [120.0, 160.0])
            .cubic([84.0, 160.0], [70.0, 126.0], [70.0, 98.0])
            .points(),
        RED,
    ));
    head.push(Prim::Fill(
        Path::with_steps([146.0, 40.0], 12)
            .cubic([162.0, 54.0], [170.0, 74.0], [170.0, 98.0])
            .cubic([170.0, 126.0], [156.0, 160.0], [120.0, 160.0])
            .cubic([146.0, 150.0], [158.0, 122.0], [158.0, 94.0])
            .cubic([158.0, 72.0], [154.0, 54.0], [146.0, 40.0])
            .points(),
        RED_DARK,
    ));
    let (s, c) = (-35f32).to_radians().sin_cos();
    let shine = ellipse([0.0, 0.0], 9.0, 6.0, 18).into_iter().map(|p| [96.0 + p[0] * c - p[1] * s, 50.0 + p[0] * s + p[1] * c]).collect();
    head.push(Prim::Fill(shine, RED_LIGHT));
    head.push(Prim::Fill(ellipse([84.0, 66.0], 4.0, 3.4, 12), RED_LIGHT));

    // eyes
    let shut = pose.blink.clamp(0.0, 1.0).max(pose.focus * 0.25);
    for x in [100.0, 140.0] {
        let ry = 18.0 * (1.0 - 0.92 * shut);
        head.push(Prim::Fill(ellipse([x, 98.0], 18.0, ry, 32), WHITE));
        let q = [x + pose.look[0].clamp(-1.0, 1.0) * 7.0, 98.0 + pose.look[1].clamp(-1.0, 1.0) * 6.5 * (1.0 - shut)];
        let r = 9.4;
        head.push(Prim::Fill(ellipse(q, r, r.min(ry), 24), INK));
        if shut < 0.6 {
            head.push(Prim::Fill(ellipse([q[0] + 3.2, q[1] - 3.6], 2.9, 2.9 * (1.0 - shut), 12), WHITE));
        }
    }
    // brows: up when happy or singing, down over a knob it is turning
    let brow = (pose.focus - 0.3 * sing).max(sing * 0.8).max(pose.happy * 0.6);
    if brow > 0.05 {
        let inner = 4.0 * pose.focus - (5.0 * pose.happy).max(4.0 * sing) * (1.0 - pose.focus);
        for (x, d) in [(100.0, 1.0), (140.0, -1.0)] {
            let y = 73.0 - 3.0 * sing - 2.0 * pose.happy;
            head.push(Prim::Line(vec![[x - 11.0 * d, y], [x + 9.0 * d, y + inner]], 5.0, alpha(INK, brow * 2.0)));
        }
    }

    // mouth
    let open = ((sing - 0.12) / 0.5).clamp(0.0, 1.0);
    if open > 0.0 {
        let wide = 15.0 + 2.0 * open;
        let low = 129.0 + 21.0 * open + (t * 17.0).sin() * 1.2 * open;
        head.push(Prim::Fill(
            Path::with_steps([120.0 - wide, 127.0], 10)
                .quad([120.0, 122.0], [120.0 + wide, 127.0])
                .cubic([120.0 + wide, low - 2.0], [128.0, low], [120.0, low])
                .cubic([112.0, low], [120.0 - wide, low - 2.0], [120.0 - wide, 127.0])
                .points(),
            INK,
        ));
        if open > 0.45 {
            head.push(Prim::Fill(ellipse([120.0, low - 5.5], 8.5 * open, 4.5 * open, 16), TONGUE));
        }
    } else if pose.focus > 0.5 {
        // the tip of its tongue out
        head.push(Prim::Fill(ellipse([128.0, 134.5], 5.0, 5.5, 14), TONGUE));
        head.push(Prim::Line(vec![[109.0, 131.0], [132.0, 131.0]], 5.0, INK));
    } else {
        let d = 10.0 + 4.0 * pose.happy;
        head.push(Prim::Line(Path::with_steps([107.0, 128.0], 12).quad([120.0, 128.0 + d], [133.0, 128.0]).points(), 5.0, INK));
    }
    for x in [80.0, 160.0] {
        head.push(Prim::Fill(ellipse([x, 121.0], 8.0 + 1.5 * pose.happy, 5.0 + pose.happy, 16), alpha(CHEEK, 0.85)));
    }
    let breath = (t * 2.0).sin() * 0.012 + sing * 0.035;
    let sink = sink(pose);
    let lean = (t * 4.2).sin() * 0.05 * sing;
    padisah_fx_art::map(&mut head, |p| {
        let up = 160.0 - p[1];
        [CENTRE + (p[0] - CENTRE) * (1.0 - breath * 0.4) + up * lean, 160.0 + sink - up * (1.0 + breath)]
    });
    out.extend(head);

    // squash and stretch around the ground, hopping
    let k = pose.squash;
    let (sx, sy) = (1.0 - 0.18 * k, 1.0 + 0.2 * k);
    let hop = pose.hop;
    padisah_fx_art::map(&mut out, |p| [CENTRE + (p[0] - CENTRE) * sx, GROUND + (p[1] - GROUND) * sy + hop]);
    let kk = (1.0 + hop / 160.0).clamp(0.35, 1.0);
    out.insert(0, Prim::Fill(ellipse([CENTRE, GROUND + 2.0], 74.0 * kk, 7.0 * kk, 32), SHADOW));
    out
}

/// Tweak for hosts: `energy` is how loud it sings, `amount` how far its
/// arms are up.
pub static MASCOT: padisah_fx_art::Mascot = padisah_fx_art::Mascot {
    name: "Tweak",
    draw: |m| {
        draw(&Pose {
            t: m.t,
            arms: std::array::from_fn(|i| (m.amount * (0.75 + 0.25 * (i as f32 * 2.4).sin())).clamp(0.0, 1.0)),
            sing: m.energy,
            focus: 0.0,
            look: m.look,
            blink: m.blink,
            happy: m.happy,
            squash: m.squash,
            hop: m.hop,
        })
    },
    feet: [CENTRE, GROUND],
    centre: [CENTRE, 104.0],
    poster: [rgb(244, 182, 50), rgb(28, 20, 24), rgb(216, 67, 63)],
};

#[cfg(test)]
mod tests {
    use super::*;

    /// No arm folds over itself or leaves the picture, wherever the knobs
    /// are and however loud it is.
    #[test]
    fn arms_stay_whole() {
        for step in 0..=40 {
            for (t, sing) in [(0.0, 0.0), (1.3, 1.0), (2.9, 1.0)] {
                let pose = Pose { t, sing, arms: [step as f32 / 40.0; ARMS], ..Pose::default() };
                for i in 0..ARMS {
                    let mut out = Vec::new();
                    let mut knobs = Vec::new();
                    arm(i, &pose, &mut out, &mut knobs);
                    let Prim::Fill(p, _) = &out[0] else { panic!() };
                    assert_eq!(padisah_fx_art::triangulate(p).len(), p.len() - 2, "arm {i} at {step}");
                    for prim in out.iter().chain(&knobs) {
                        let (Prim::Fill(p, _) | Prim::Line(p, _, _)) = prim;
                        assert!(p.iter().all(|q| q[0] > -10.0 && q[0] < 250.0 && q[1] > 0.0 && q[1] < 210.0), "arm {i} at {step}");
                    }
                }
            }
        }
    }
}
