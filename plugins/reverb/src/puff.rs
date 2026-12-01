//! Puff, the Reverb's mascot: a little cloud that echoes.
//!
//! Drawn flat in a 240×240 design space with the ground at y = 200. `call`
//! (0..1) morphs Puff from a quiet smile to calling out: the eyes squeeze
//! shut, the mouth opens into a "huu!", sound arcs go out, and echo clouds
//! drift away behind, smaller and fainter, more and further with `echo`.
//! Frozen, the echoes hang still and frost over; `vintage` gives Puff an
//! old photograph's warmth.

use padisah_fx_art::{alpha, ellipse, lerp, lerp_p, lerp_rgba, rgb, Path, Prim, Rgba, P};

pub const GROUND: f32 = 200.0;
pub const CENTRE: f32 = 120.0;

const BODY: Rgba = rgb(246, 240, 230);
const SHADE: Rgba = rgb(220, 214, 203);
const SEPIA: Rgba = rgb(240, 220, 188);
const SEPIA_SHADE: Rgba = rgb(214, 190, 152);
const FROST: Rgba = rgb(226, 240, 255);
const INK: Rgba = rgb(29, 26, 31);
const WHITE: Rgba = rgb(255, 255, 255);
const CHEEK: Rgba = rgb(255, 157, 176);
const TONGUE: Rgba = rgb(255, 122, 138);
const SHADOW: Rgba = [0, 0, 0, 46];

#[derive(Clone, Copy, Debug, Default)]
pub struct Pose {
    pub t: f32,
    /// 0 quiet .. 1 calling out (how loud the reverb is).
    pub call: f32,
    /// 0..1 how long the tail is: how many echo clouds and how far.
    pub echo: f32,
    /// The tail is frozen.
    pub frozen: bool,
    /// 0 now .. 1 the 1970s.
    pub vintage: f32,
    pub look: [f32; 2],
    pub blink: f32,
    pub happy: f32,
    pub squash: f32,
    pub hop: f32,
}

fn rrect(x: f32, y: f32, w: f32, h: f32) -> Vec<P> {
    let r = h.min(w) * 0.5;
    let mut v = Vec::new();
    for (c, a0) in [([x + w - r, y + h - r], 0.0f32), ([x + r, y + h - r], 90.0), ([x + r, y + r], 180.0), ([x + w - r, y + r], 270.0)] {
        for i in 0..=6 {
            let a = (a0 + i as f32 * 15.0).to_radians();
            v.push([c[0] + a.cos() * r, c[1] + a.sin() * r]);
        }
    }
    v
}

/// A cloud: three bumps on a rounded base. `at` is the base's top-left,
/// `k` the scale (1 = Puff), `breath` swells the bumps.
fn cloud(out: &mut Vec<Prim>, at: P, k: f32, breath: f32, body: Rgba, shade: Rgba) {
    let p = |x: f32, y: f32| [at[0] + x * k, at[1] + y * k];
    let b = 1.0 + breath;
    out.push(Prim::Fill(ellipse(p(22.0, 8.0), 32.0 * k * b, 32.0 * k * b, 32), body));
    out.push(Prim::Fill(ellipse(p(56.0, -16.0), 40.0 * k * b, 40.0 * k * b, 40), body));
    out.push(Prim::Fill(ellipse(p(94.0, 4.0), 32.0 * k * b, 32.0 * k * b, 32), body));
    let base = rrect(at[0], at[1], 116.0 * k, 62.0 * k);
    out.push(Prim::Fill(base, body));
    // the shaded underside
    let under = Path::with_steps(p(116.0, 30.0), 10)
        .cubic(p(116.0, 48.0), p(102.0, 62.0), p(85.0, 62.0))
        .line(p(31.0, 62.0))
        .cubic(p(14.0, 62.0), p(0.0, 48.0), p(0.0, 30.0))
        .cubic(p(28.0, 44.0), p(88.0, 44.0), p(116.0, 30.0))
        .points();
    out.push(Prim::Fill(under, shade));
}

/// The outline of [`cloud`] as one shape (for see-through echoes, where
/// overlapping parts would show).
fn silhouette(at: P, k: f32) -> Vec<P> {
    let circles = [([22.0, 8.0], 32.0), ([56.0, -16.0], 40.0), ([94.0, 4.0], 32.0)];
    let inside = |x: f32, y: f32| {
        let cap = {
            let cx = x.clamp(31.0, 85.0);
            ((x - cx).powi(2) + (y - 31.0).powi(2)).sqrt() <= 31.0
        };
        cap || circles.iter().any(|(c, r)| (x - c[0]).powi(2) + (y - c[1]).powi(2) <= r * r)
    };
    let o = [58.0, 16.0];
    (0..72)
        .map(|i| {
            let a = i as f32 / 72.0 * std::f32::consts::TAU;
            let (s, c) = a.sin_cos();
            let mut r = 90.0;
            while r > 0.0 && !inside(o[0] + c * r, o[1] + s * r) {
                r -= 0.5;
            }
            [at[0] + (o[0] + c * r) * k, at[1] + (o[1] + s * r) * k]
        })
        .collect()
}

pub fn draw(pose: &Pose) -> Vec<Prim> {
    let t = pose.t;
    let call = pose.call.clamp(0.0, 1.0);
    let v = pose.vintage.clamp(0.0, 1.0);
    let mut body = lerp_rgba(BODY, SEPIA, v);
    let mut shade = lerp_rgba(SHADE, SEPIA_SHADE, v);
    if pose.frozen {
        body = lerp_rgba(body, FROST, 0.6);
        shade = lerp_rgba(shade, rgb(190, 212, 236), 0.6);
    }
    let mut out = Vec::new();

    // echo clouds drifting off up and to the right, smaller and fainter;
    // frozen, they hang where they are
    let n = 1 + (pose.echo.clamp(0.0, 1.0) * 3.0).round() as usize;
    let reach = 0.6 + pose.echo.clamp(0.0, 1.0) * 0.7;
    let clock = if pose.frozen { 0.37 } else { (t * 0.22) % 1.0 };
    for i in 0..n {
        let u = (clock + i as f32 / n as f32) % 1.0;
        let d = u * reach;
        let k = lerp(0.42, 0.14, u);
        let at = [150.0 + d * 62.0, 92.0 - d * 52.0 + (t * 1.3 + i as f32).sin() * 3.0];
        let fade = (u * 6.0).min(1.0) * (1.0 - u) * (0.4 + 0.5 * call.max(0.4));
        out.push(Prim::Fill(silhouette(at, k), alpha(body, fade)));
    }

    // feet
    out.push(Prim::Fill(rrect(92.0, 180.0, 20.0, 18.0), shade));
    out.push(Prim::Fill(rrect(128.0, 180.0, 20.0, 18.0), shade));

    // body, breathing
    let breath = (t * 2.2).sin() * 0.025 + call * 0.05;
    cloud(&mut out, [62.0, 120.0], 1.0, breath, body, shade);

    // face
    let lift = -3.0 * pose.happy;
    let eyes = [[104.0, 134.0 + lift], [136.0, 134.0 + lift]];
    let squeeze = call.max(pose.happy);
    if squeeze > 0.5 {
        for e in eyes {
            out.push(Prim::Line(vec![[e[0] - 10.0, e[1] + 4.0], [e[0], e[1] - 4.0], [e[0] + 10.0, e[1] + 4.0]], 6.0, INK));
        }
    } else {
        let shut = pose.blink.clamp(0.0, 1.0).max(squeeze * 1.4 - 0.2).clamp(0.0, 1.0);
        let ry = 14.0 * (1.0 - 0.9 * shut);
        for e in eyes {
            let c = [e[0] + pose.look[0] * 3.5, e[1] + pose.look[1] * 3.0];
            out.push(Prim::Fill(ellipse(c, 11.0, ry, 28), INK));
            if shut < 0.6 {
                out.push(Prim::Fill(ellipse([c[0] + 3.0, c[1] - 5.0 * (1.0 - shut)], 4.0, 4.0 * (1.0 - shut), 12), WHITE));
            }
        }
    }
    // mouth: a small smile, opening into a round "huu!"
    let open = call.max(((-pose.hop) / 40.0).clamp(0.0, 0.6));
    if open < 0.15 {
        out.push(Prim::Line(Path::with_steps([112.0, 156.0], 10).quad([120.0, 164.0], [128.0, 156.0]).points(), 6.0, INK));
    } else {
        let c = lerp_p([120.0, 158.0], [120.0, 160.0], open);
        let (rx, ry) = (lerp(6.0, 12.0, open), lerp(5.0, 12.0, open));
        out.push(Prim::Fill(ellipse(c, rx, ry, 28), INK));
        out.push(Prim::Fill(ellipse([c[0], c[1] + ry * 0.45], rx * 0.62, ry * 0.4, 16), TONGUE));
    }
    for c in [[88.0, 152.0], [152.0, 152.0]] {
        out.push(Prim::Fill(ellipse(c, 8.0, 5.0, 16), alpha(CHEEK, 0.75 + 0.25 * call)));
    }
    // sound arcs while calling
    if call > 0.2 {
        let a = ((call - 0.2) / 0.5).clamp(0.0, 1.0);
        let pulse = (t * 5.0) % 1.0;
        for (k, r) in [(0.0, 0.0), (1.0, 14.0)] {
            let r = 14.0 + r + pulse * 6.0;
            let x = 176.0;
            let arc = Path::with_steps([x + r * 0.2, 150.0 - r], 10).quad([x + r, 150.0], [x + r * 0.2, 150.0 + r]).points();
            out.push(Prim::Line(arc, 6.0, alpha(body, a * (1.0 - 0.45 * k) * (1.0 - pulse * 0.5))));
        }
    }

    // squash and stretch around the feet, hopping
    let sq = pose.squash;
    let (sx, sy) = (1.0 - 0.2 * sq, 1.0 + 0.2 * sq);
    let hop = pose.hop;
    padisah_fx_art::map(&mut out, |p| [CENTRE + (p[0] - CENTRE) * sx, GROUND + (p[1] - GROUND) * sy + hop]);
    let k = (1.0 + hop / 160.0).clamp(0.35, 1.0);
    out.insert(0, Prim::Fill(ellipse([120.0, GROUND + 4.0], 56.0 * k, 8.0 * k, 32), SHADOW));
    out
}

/// Puff for hosts: `energy` calls out, `amount` (Decay) stretches the
/// echoes, `flag` freezes, `tone` (Era) ages.
pub static MASCOT: padisah_fx_art::Mascot = padisah_fx_art::Mascot {
    name: "Puff",
    draw: |m| {
        draw(&Pose {
            t: m.t,
            call: (m.energy * 1.6).min(1.0),
            echo: m.amount,
            frozen: m.flag,
            vintage: m.tone,
            look: m.look,
            blink: m.blink,
            happy: m.happy,
            squash: m.squash,
            hop: m.hop,
        })
    },
    feet: [CENTRE, GROUND],
    centre: [CENTRE, 140.0],
    poster: [rgb(62, 140, 228), rgb(246, 240, 230), rgb(28, 20, 24)],
};
