//! Pep, the Saturator's mascot: a habanero.
//!
//! Drawn flat (no outlines, flat shade shapes) in a 240×240 design space
//! with the ground at y = 214. Every part has a calm and a hot form with the
//! same points, so `hot` (0..1) morphs between them: the colour warms, the
//! brows knit, the eyes narrow, the smile opens into a shout, the arms come
//! up as fists, the cheeks flush and steam rises.

use padisah_fx_art::{alpha, ellipse, lerp, lerp_p, lerp_pts, lerp_rgba, rgb, Path, Prim, Rgba, P};

pub const GROUND: f32 = 214.0;
pub const CENTRE: f32 = 120.0;

const BODY: (Rgba, Rgba) = (rgb(255, 176, 32), rgb(255, 138, 26));
const SHADE: (Rgba, Rgba) = (rgb(242, 138, 16), rgb(224, 96, 12));
const FEET: (Rgba, Rgba) = (rgb(217, 111, 12), rgb(197, 86, 10));
const LEAF: Rgba = rgb(51, 163, 90);
const STEM: Rgba = rgb(42, 138, 74);
const INK: Rgba = rgb(29, 26, 31);
const WHITE: Rgba = rgb(255, 255, 255);
const TONGUE: Rgba = rgb(255, 107, 107);
const CHEEK: Rgba = rgb(255, 74, 58);
const STEAM: Rgba = rgb(255, 246, 232);
const SHADOW: Rgba = [0, 0, 0, 46];

/// Everything that moves Pep.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pose {
    /// Seconds (for wiggles).
    pub t: f32,
    /// 0 calm .. 1 furious.
    pub hot: f32,
    /// Where the pupils look, -1..1 each way.
    pub look: [f32; 2],
    /// 0 open .. 1 shut.
    pub blink: f32,
    /// Hovered: happy eyes and a wave.
    pub happy: f32,
    /// Squash (-) and stretch (+).
    pub squash: f32,
    /// Height above the ground (negative is up), design units.
    pub hop: f32,
}

fn quad(a: P, c: P, b: P) -> Vec<P> {
    Path::with_steps(a, 10).quad(c, b).points()
}

fn rrect(x: f32, y: f32, w: f32, h: f32) -> Vec<P> {
    let r = h * 0.5;
    let mut v = Vec::new();
    for (cx, a0) in [(x + w - r, -90.0f32), (x + r, 90.0)] {
        for i in 0..=8 {
            let a = (a0 + i as f32 * 22.5).to_radians();
            v.push([cx + a.cos() * r, y + r + a.sin() * r]);
        }
    }
    v
}

/// A mouth outline of `n` points: the bottom half left to right, then the
/// top half right to left, so smile and shout morph point for point.
fn mouth_smile(n: usize) -> Vec<P> {
    let half = n / 2;
    let bottom = Path::with_steps([98.0, 142.0], half - 1).cubic([104.0, 172.0], [140.0, 172.0], [146.0, 142.0]).points();
    let top: Vec<P> = (0..half)
        .map(|i| {
            let u = i as f32 / (half - 1) as f32;
            [lerp(146.0, 98.0, u), 142.0 + (u * std::f32::consts::PI).sin() * 6.0]
        })
        .collect();
    bottom.into_iter().chain(top).collect()
}

fn mouth_shout(n: usize) -> Vec<P> {
    let half = n / 2;
    let (c, rx, ry) = ([122.0, 160.0], 19.0, 17.0);
    let arc = |from: f32, to: f32| -> Vec<P> {
        (0..half)
            .map(|i| {
                let a = from + (to - from) * i as f32 / (half - 1) as f32;
                [c[0] + a.cos() * rx, c[1] + a.sin() * ry]
            })
            .collect()
    };
    let pi = std::f32::consts::PI;
    arc(pi, 0.0).into_iter().chain(arc(0.0, -pi)).collect()
}

/// Rotate `p` around `o` by `a` radians.
fn rot(p: P, o: P, a: f32) -> P {
    let (s, c) = a.sin_cos();
    let d = [p[0] - o[0], p[1] - o[1]];
    [o[0] + d[0] * c - d[1] * s, o[1] + d[0] * s + d[1] * c]
}

pub fn draw(pose: &Pose) -> Vec<Prim> {
    let h = pose.hot.clamp(0.0, 1.0);
    let t = pose.t;
    let body_c = lerp_rgba(BODY.0, BODY.1, h);
    let shade_c = lerp_rgba(SHADE.0, SHADE.1, h);
    let feet_c = lerp_rgba(FEET.0, FEET.1, h);
    let mut out = Vec::new();

    // steam, rising and wiggling
    let steam = ((h - 0.3) / 0.5).clamp(0.0, 1.0);
    if steam > 0.0 {
        for (x0, ph) in [(80.0, 0.0), (164.0, 1.7)] {
            let rise = (t * 26.0 + ph * 10.0) % 14.0;
            let pts: Vec<P> = (0..12)
                .map(|i| {
                    let u = i as f32 / 11.0;
                    let y = 50.0 - u * 28.0 - rise;
                    [x0 + (u * 9.0 + t * 6.0 + ph).sin() * 5.0, y]
                })
                .collect();
            out.push(Prim::Line(pts, 7.0, alpha(STEAM, steam)));
        }
    }

    // feet (under the body)
    out.push(Prim::Fill(rrect(82.0, 199.0, 28.0, 14.0), feet_c));
    out.push(Prim::Fill(rrect(116.0, 202.0, 28.0, 14.0), feet_c));

    // arms (behind the body); the left one waves when happy
    let wave = (t * 11.0).sin() * 0.35 * pose.happy;
    let l_sh = lerp_p([64.0, 142.0], [62.0, 136.0], h);
    let l_mid = lerp_p([46.0, 138.0], [44.0, 120.0], h);
    let l_hand = lerp_p([38.0, 118.0], [48.0, 96.0], h);
    let (l_mid, l_hand) = (rot(l_mid, l_sh, wave), rot(l_hand, l_sh, wave));
    out.push(Prim::Line(quad(l_sh, l_mid, l_hand), 13.0, body_c));
    let r_sh = lerp_p([180.0, 150.0], [182.0, 136.0], h);
    let r_mid = lerp_p([196.0, 160.0], [200.0, 120.0], h);
    let r_hand = lerp_p([204.0, 180.0], [194.0, 96.0], h);
    out.push(Prim::Line(quad(r_sh, r_mid, r_hand), 13.0, shade_c));
    if h > 0.05 {
        // fists
        out.push(Prim::Fill(ellipse(l_hand, 9.0 * h, 9.0 * h, 16), body_c));
        out.push(Prim::Fill(ellipse(r_hand, 9.0 * h, 9.0 * h, 16), shade_c));
    }

    // body: wide shoulders, a belly, and a tail that curls to the right
    let tail = [178.0 + (t * 2.6).sin() * 2.5, 208.0 - (t * 2.6).cos() * 1.5];
    let body = Path::new([78.0, 78.0])
        .cubic([52.0, 92.0], [46.0, 140.0], [62.0, 170.0])
        .cubic([76.0, 196.0], [104.0, 206.0], [134.0, 204.0])
        .cubic([152.0, 203.0], [166.0, 205.0], tail)
        .cubic([172.0, 196.0], [178.0, 182.0], [182.0, 164.0])
        .cubic([192.0, 128.0], [184.0, 84.0], [154.0, 72.0])
        .cubic([136.0, 64.0], [100.0, 64.0], [78.0, 78.0])
        .points();
    out.push(Prim::Fill(body, body_c));
    // the shaded right side, sharing the body's right edge
    let shade = Path::new([154.0, 72.0])
        .cubic([184.0, 84.0], [192.0, 128.0], [182.0, 164.0])
        .cubic([178.0, 182.0], [172.0, 196.0], tail)
        .cubic([160.0, 206.0], [150.0, 202.0], [140.0, 200.0])
        .cubic([164.0, 184.0], [172.0, 150.0], [168.0, 120.0])
        .cubic([166.0, 98.0], [162.0, 84.0], [154.0, 72.0])
        .points();
    out.push(Prim::Fill(shade, shade_c));
    // a lobe crease
    out.push(Prim::Line(quad([132.0, 80.0], [142.0, 98.0], [140.0, 124.0]), 5.0, alpha(shade_c, 0.8)));

    // stem and cap
    let sway = (t * 1.8).sin() * 3.0;
    out.push(Prim::Line(
        Path::with_steps([120.0, 64.0], 10).quad([114.0, 44.0], [134.0 + sway, 32.0]).quad([142.0 + sway, 28.0], [146.0 + sway, 34.0]).points(),
        9.0,
        STEM,
    ));
    let cap = Path::with_steps([76.0, 80.0], 6)
        .cubic([80.0, 62.0], [96.0, 56.0], [108.0, 62.0])
        .cubic([112.0, 52.0], [128.0, 50.0], [136.0, 60.0])
        .cubic([146.0, 54.0], [162.0, 60.0], [162.0, 78.0])
        .cubic([150.0, 72.0], [140.0, 74.0], [132.0, 78.0])
        .cubic([124.0, 72.0], [110.0, 72.0], [102.0, 78.0])
        .cubic([94.0, 74.0], [84.0, 74.0], [76.0, 80.0])
        .points();
    out.push(Prim::Fill(cap, LEAF));

    // eyes
    let lift = -4.0 * pose.happy;
    let eyes = [lerp_p([102.0, 112.0], [102.0, 117.0], h), lerp_p([140.0, 112.0], [140.0, 117.0], h)];
    let (rx, ry) = (16.0, lerp(20.0, 14.0, h));
    if pose.happy > 0.5 {
        for e in eyes {
            let pts = vec![[e[0] - 12.0, e[1] + 4.0], [e[0], e[1] - 8.0], [e[0] + 12.0, e[1] + 4.0]];
            out.push(Prim::Line(pts, 7.0, INK));
        }
    } else {
        let shut = pose.blink.clamp(0.0, 1.0);
        let ry_open = ry * (1.0 - 0.92 * shut);
        for (k, e) in eyes.iter().enumerate() {
            out.push(Prim::Fill(ellipse(*e, rx, ry_open, 32), WHITE));
            if shut < 0.75 {
                // angry pupils lean inwards
                let inward = if k == 0 { 3.0 } else { -3.0 } * h;
                let pc = [e[0] + pose.look[0] * rx * 0.4 + inward, e[1] + pose.look[1] * ry_open * 0.35 + 2.0];
                let pr = lerp(8.5, 7.5, h);
                out.push(Prim::Fill(ellipse(pc, pr, pr * (1.0 - shut), 20), INK));
            }
        }
    }

    // brows: arched and sure of itself, then knitted
    let lb = [
        lerp_p([86.0, 90.0], [84.0, 96.0], h),
        lerp_p([100.0, 82.0], [100.0, 100.0], h),
        lerp_p([116.0, 88.0], [117.0, 108.0], h),
    ];
    let rb = [
        lerp_p([126.0, 88.0], [125.0, 108.0], h),
        lerp_p([142.0, 82.0], [142.0, 100.0], h),
        lerp_p([156.0, 90.0], [158.0, 96.0], h),
    ];
    for b in [lb, rb] {
        let b = b.map(|p| [p[0], p[1] + lift]);
        out.push(Prim::Line(quad(b[0], b[1], b[2]), 7.0, INK));
    }

    // mouth: smile ⇄ shout (and an "oh" while airborne)
    let open = h.max(((-pose.hop) / 40.0).clamp(0.0, 0.7)).max(0.0);
    let open = if pose.happy > 0.5 { 0.0 } else { open };
    let n = 32;
    let mouth = lerp_pts(&mouth_smile(n), &mouth_shout(n), open);
    out.push(Prim::Fill(mouth, INK));
    let tongue_c = lerp_p([122.0, 161.0], [122.0, 168.0], open);
    out.push(Prim::Fill(ellipse(tongue_c, lerp(11.0, 12.0, open), lerp(4.5, 7.0, open), 20), TONGUE));

    // cheeks flush
    if h > 0.02 {
        for c in [[80.0, 140.0], [164.0, 140.0]] {
            out.push(Prim::Fill(ellipse(c, 10.0, 6.0, 20), alpha(CHEEK, h)));
        }
    }

    // squash and stretch around the feet, breathing, hopping
    let sq = pose.squash + (t * 2.4).sin() * 0.018;
    let (sx, sy) = (1.0 - 0.2 * sq, 1.0 + 0.2 * sq);
    let hop = pose.hop;
    padisah_fx_art::map(&mut out, |p| [CENTRE + (p[0] - CENTRE) * sx, GROUND + (p[1] - GROUND) * sy + hop]);

    // the shadow stays on the ground
    let k = (1.0 + hop / 160.0).clamp(0.35, 1.0);
    out.insert(0, Prim::Fill(ellipse([122.0, GROUND], 52.0 * k, 8.0 * k, 32), SHADOW));
    out
}

/// Pep for hosts: hotter with `energy` (how hard the shaper works) and a
/// little with `amount` (Drive).
pub static MASCOT: padisah_fx_art::Mascot = padisah_fx_art::Mascot {
    name: "Pep",
    draw: |m| {
        draw(&Pose {
            t: m.t,
            hot: (m.energy * 1.25 + m.amount * 0.35).clamp(0.0, 1.0),
            look: m.look,
            blink: m.blink,
            happy: m.happy,
            squash: m.squash,
            hop: m.hop,
        })
    },
    feet: [CENTRE, GROUND],
    centre: [CENTRE, 130.0],
    poster: [rgb(232, 72, 47), rgb(246, 240, 230), rgb(28, 20, 24)],
};
