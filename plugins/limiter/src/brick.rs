//! Brick, the Limiter's mascot: a stout terracotta brick that holds back a
//! wave.
//!
//! Drawn flat in a 240×240 design space with the ground at y = 200. A wave
//! rolls in from the left; `push` (0..1, the gain reduction) makes it
//! bigger, and Brick leans into it, palm on the water, the other fist up,
//! eyes squinting, spray flying over its head. Each character adds a
//! detail: Punch boxing gloves, Loud a hard hat. With true peak on it
//! wears a star badge.

use padisah_fx_art::{alpha, ellipse, lerp, lerp_rgba, rgb, Path, Prim, Rgba, P};

pub const GROUND: f32 = 200.0;
pub const CENTRE: f32 = 128.0;

const BRICK: Rgba = rgb(214, 104, 70);
const BRICK_DARK: Rgba = rgb(160, 66, 44);
const BRICK_LIGHT: Rgba = rgb(240, 150, 112);
const MORTAR: Rgba = rgb(246, 226, 200);
const WAVE: Rgba = rgb(120, 176, 255);
const WAVE_DEEP: Rgba = rgb(72, 128, 226);
const FOAM: Rgba = rgb(244, 250, 255);
const GOLD: Rgba = rgb(255, 200, 64);
const GLOVE: Rgba = rgb(232, 52, 64);
const INK: Rgba = rgb(29, 26, 31);
const WHITE: Rgba = rgb(255, 255, 255);
const CHEEK: Rgba = rgb(255, 150, 130);
const SWEAT: Rgba = rgb(170, 220, 255);
const SHADOW: Rgba = [0, 0, 0, 46];

#[derive(Clone, Copy, Debug, Default)]
pub struct Pose {
    pub t: f32,
    /// 0..1 how hard the wave pushes (the gain reduction).
    pub push: f32,
    /// True peak: a star badge.
    pub badge: bool,
    /// 0 Clean, 1 Punch, 2 Loud.
    pub mode: u8,
    pub look: [f32; 2],
    pub blink: f32,
    pub happy: f32,
    pub squash: f32,
    pub hop: f32,
}

fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<P> {
    let r = r.min(w * 0.5).min(h * 0.5);
    let mut v = Vec::new();
    for (c, a0) in [
        ([x + w - r, y + h - r], 0.0f32),
        ([x + r, y + h - r], 90.0),
        ([x + r, y + r], 180.0),
        ([x + w - r, y + r], 270.0),
    ] {
        for i in 0..=6 {
            let a = (a0 + i as f32 * 15.0).to_radians();
            v.push([c[0] + a.cos() * r, c[1] + a.sin() * r]);
        }
    }
    v
}

fn star(c: P, r: f32) -> Vec<P> {
    (0..10)
        .map(|i| {
            let a = (i as f32 * 36.0 - 90.0).to_radians();
            let k = if i % 2 == 0 { r } else { r * 0.45 };
            [c[0] + a.cos() * k, c[1] + a.sin() * k]
        })
        .collect()
}

/// The brick's left edge, where the wave meets it.
const LEFT: f32 = 78.0;
const RIGHT: f32 = 178.0;
const TOP: f32 = 86.0;
const BOTTOM: f32 = 190.0;

fn brick(pose: &Pose, push: f32) -> Vec<Prim> {
    let t = pose.t;
    let mut out = Vec::new();
    let mode = pose.mode;

    // feet
    for x in [100.0, 134.0] {
        out.push(Prim::Fill(rrect(x, BOTTOM - 4.0, 22.0, 14.0, 5.0), BRICK_DARK));
    }

    // arms behind the body: the left one pushes at the water, the right
    // one balls a fist
    let breathe = (t * 2.2).sin() * 2.0 * (1.0 - push);
    let shoulder_l = [LEFT + 6.0, 146.0];
    let shoulder_r = [RIGHT - 6.0, 146.0];
    let hand_l = [lerp(LEFT - 16.0, LEFT - 22.0, push), lerp(170.0 + breathe, 128.0, push)];
    let elbow_l = [lerp(LEFT - 12.0, LEFT - 18.0, push), lerp(158.0, 150.0, push)];
    let shake = (t * 30.0).sin() * 1.5 * push;
    let hand_r = [lerp(RIGHT + 16.0, RIGHT + 18.0, push), lerp(170.0 - breathe, 104.0 + shake, push)];
    let elbow_r = [lerp(RIGHT + 12.0, RIGHT + 24.0, push), lerp(158.0, 140.0, push)];
    for (s, e, h) in [(shoulder_l, elbow_l, hand_l), (shoulder_r, elbow_r, hand_r)] {
        out.push(Prim::Line(Path::with_steps(s, 8).quad(e, h).points(), 9.0, BRICK_DARK));
        let _ = h;
    }

    // the body: a stout brick with a lighter top edge and mortar crumbs
    out.push(Prim::Fill(rrect(LEFT, TOP, RIGHT - LEFT, BOTTOM - TOP, 12.0), BRICK));
    out.push(Prim::Fill(rrect(LEFT + 6.0, TOP + 5.0, RIGHT - LEFT - 12.0, 7.0, 3.5), BRICK_LIGHT));
    out.push(Prim::Fill(rrect(LEFT, BOTTOM - 16.0, RIGHT - LEFT, 16.0, 8.0), BRICK_DARK));
    out.push(Prim::Fill(rrect(LEFT, BOTTOM - 20.0, RIGHT - LEFT, 10.0, 0.0), BRICK));
    for (c, r) in [([96.0, 104.0], 2.2), ([160.0, 112.0], 2.6), ([152.0, 170.0], 2.0), ([94.0, 176.0], 2.4), ([168.0, 150.0], 1.8)] {
        out.push(Prim::Fill(ellipse(c, r, r * 0.8, 10), BRICK_DARK));
    }
    // a mortar smear on its corner
    out.push(Prim::Fill(
        Path::with_steps([RIGHT - 22.0, TOP], 8)
            .quad([RIGHT - 4.0, TOP - 2.0], [RIGHT, TOP + 18.0])
            .quad([RIGHT - 8.0, TOP + 10.0], [RIGHT - 22.0, TOP])
            .points(),
        MORTAR,
    ));

    // face
    let cx = 128.0 - 4.0 * push;
    let ey = 128.0 - 3.0 * pose.happy;
    let eyes = [[cx - 20.0, ey], [cx + 20.0, ey]];
    let strain = push > 0.55;
    if strain {
        // squinting hard: > <
        for (k, e) in eyes.iter().enumerate() {
            let d = if k == 0 { 1.0 } else { -1.0 };
            out.push(Prim::Line(
                vec![[e[0] - 8.0 * d, e[1] - 7.0], [e[0] + 6.0 * d, e[1]], [e[0] - 8.0 * d, e[1] + 7.0]],
                5.0,
                INK,
            ));
        }
    } else {
        let shut = pose.blink.clamp(0.0, 1.0).max(push * 0.9);
        let ry = 12.0 * (1.0 - 0.8 * shut.min(1.0));
        for e in eyes {
            // it keeps an eye on the wave
            let c = [e[0] + (pose.look[0] - push * 0.8).clamp(-1.0, 1.0) * 3.5, e[1] + pose.look[1] * 3.0];
            out.push(Prim::Fill(ellipse(c, 9.5, ry, 24), INK));
            if shut < 0.6 {
                out.push(Prim::Fill(ellipse([c[0] + 3.0, c[1] - 4.0 * (1.0 - shut)], 3.3, 3.3 * (1.0 - shut), 12), WHITE));
            }
        }
    }
    // thick brows: flat and calm, down and in as it braces
    let lean = lerp(-1.0, 7.0, push);
    for (k, e) in eyes.iter().enumerate() {
        let d = if k == 0 { 1.0 } else { -1.0 };
        out.push(Prim::Line(
            vec![[e[0] - 11.0 * d, e[1] - 18.0 - 2.0 * pose.happy], [e[0] + 8.0 * d, e[1] - 18.0 + lean]],
            6.0,
            INK,
        ));
    }
    let m = [cx, 158.0];
    if push > 0.3 {
        // gritted teeth
        let w = lerp(20.0, 34.0, push);
        out.push(Prim::Fill(rrect(m[0] - w * 0.5, m[1] - 7.0, w, 14.0, 5.0), INK));
        out.push(Prim::Fill(rrect(m[0] - w * 0.5 + 3.0, m[1] - 4.0, w - 6.0, 8.0, 2.0), WHITE));
        for k in [-1.0f32, 0.0, 1.0] {
            let x = m[0] + k * w * 0.22;
            out.push(Prim::Line(vec![[x, m[1] - 4.0], [x, m[1] + 4.0]], 1.5, INK));
        }
    } else {
        // a confident little smile
        out.push(Prim::Line(
            Path::with_steps([m[0] - 11.0, m[1] - 3.0], 10)
                .quad([m[0] + 2.0, m[1] + 6.0], [m[0] + 12.0, m[1] - 5.0])
                .points(),
            5.0,
            INK,
        ));
    }
    for c in [[cx - 34.0, 150.0], [cx + 34.0, 150.0]] {
        out.push(Prim::Fill(ellipse(c, 8.0 + 2.0 * push, 5.0 + push, 16), alpha(CHEEK, 0.55 + 0.4 * push)));
    }

    // sweat as it holds
    if push > 0.35 {
        let u = (t * 1.3) % 1.0;
        let a = ((push - 0.35) / 0.3).min(1.0) * (1.0 - u * 0.6);
        let d = [RIGHT - 16.0 + u * 6.0, TOP + 22.0 + u * 26.0];
        out.push(Prim::Fill(
            Path::with_steps([d[0], d[1] - 9.0], 8)
                .cubic([d[0] + 6.0, d[1] - 1.0], [d[0] + 5.0, d[1] + 5.0], [d[0], d[1] + 5.0])
                .cubic([d[0] - 5.0, d[1] + 5.0], [d[0] - 6.0, d[1] - 1.0], [d[0], d[1] - 9.0])
                .points(),
            alpha(SWEAT, a),
        ));
    }

    // hands: plain, or boxing gloves for Punch
    for (k, h) in [hand_l, hand_r].iter().enumerate() {
        if mode == 1 {
            out.push(Prim::Fill(ellipse(*h, 13.0, 12.0, 20), GLOVE));
            out.push(Prim::Fill(ellipse([h[0] + if k == 0 { -4.0 } else { 4.0 }, h[1] - 4.0], 5.0, 3.5, 12), alpha(WHITE, 0.45)));
            let cuff = if k == 0 { [h[0] + 10.0, h[1] + 6.0] } else { [h[0] - 10.0, h[1] + 6.0] };
            out.push(Prim::Fill(ellipse(cuff, 6.0, 6.0, 12), WHITE));
        } else {
            out.push(Prim::Fill(ellipse(*h, 9.0, 9.0, 16), BRICK_LIGHT));
        }
    }

    // Loud: a hard hat
    if mode == 2 {
        let mut dome = vec![[LEFT + 8.0, TOP + 2.0]];
        dome.extend(Path::with_steps([LEFT + 8.0, TOP + 2.0], 14).cubic([LEFT + 10.0, TOP - 40.0], [RIGHT - 10.0, TOP - 40.0], [RIGHT - 8.0, TOP + 2.0]).points());
        out.push(Prim::Fill(dome, GOLD));
        out.push(Prim::Fill(rrect(cx - 6.0, TOP - 30.0, 12.0, 30.0, 4.0), lerp_rgba(GOLD, WHITE, 0.35)));
        out.push(Prim::Fill(rrect(LEFT - 4.0, TOP - 2.0, RIGHT - LEFT + 8.0, 9.0, 4.5), lerp_rgba(GOLD, BRICK_DARK, 0.25)));
    }

    // true peak: a gold star badge
    if pose.badge {
        let c = [RIGHT - 18.0, BOTTOM - 34.0];
        out.push(Prim::Fill(ellipse(c, 11.0, 11.0, 20), WHITE));
        out.push(Prim::Fill(star(c, 9.0), GOLD));
    }
    out
}

/// The wave, from the left edge to the brick; `h` its height.
fn wave(t: f32, push: f32, contact: f32) -> (Vec<Prim>, Vec<Prim>) {
    let mut out = Vec::new();
    let mut spray = Vec::new();
    let swell = (t * 2.6).sin() * 3.0;
    let h = 14.0 + 92.0 * push + swell * (0.4 + push);
    let crest = [contact - 26.0 - 6.0 * push, GROUND - h];
    // a small wave just laps; a big one curls over at the brick
    let curl = (push * 2.5).min(1.0);
    let lip = [contact - 8.0 + 12.0 * curl, (GROUND - h + 4.0 + 10.0 * curl).min(GROUND - 4.0)];
    let body = Path::with_steps([2.0, GROUND], 14)
        .cubic([14.0, GROUND - h * 0.2], [crest[0] - 34.0, crest[1] + h * 0.15], crest)
        .quad([lip[0] - 4.0, crest[1] - 6.0], lip)
        .quad([contact - 10.0, (lip[1] + 8.0).min(GROUND - 2.0)], [contact, (lip[1] + 14.0 * curl).min(GROUND - 2.0)])
        .line([contact + 2.0, GROUND])
        .points();
    out.push(Prim::Fill(body, WAVE));
    // the deeper water low down
    let deep = Path::with_steps([2.0, GROUND], 12)
        .cubic([20.0, GROUND - h * 0.1], [contact - 30.0, GROUND - h * 0.45], [contact + 2.0, GROUND - h * 0.38])
        .line([contact + 2.0, GROUND])
        .points();
    out.push(Prim::Fill(deep, WAVE_DEEP));
    // foam on the crest
    out.push(Prim::Line(
        Path::with_steps([crest[0] - 24.0, crest[1] + 14.0], 12)
            .quad([crest[0] - 6.0, crest[1] - 4.0], crest)
            .quad([lip[0] - 4.0, crest[1] - 6.0], lip)
            .points(),
        6.0,
        FOAM,
    ));
    for i in 0..3 {
        let u = (t * 0.9 + i as f32 / 3.0) % 1.0;
        let x = 12.0 + u * (contact - 30.0);
        let y = GROUND - h * 0.25 - (x / contact) * h * 0.2;
        out.push(Prim::Line(vec![[x, y], [x + 10.0, y - 2.0]], 3.0, alpha(FOAM, 0.6 * (1.0 - u))));
    }
    // spray over the brick
    if push > 0.12 {
        for i in 0..7 {
            let u = (t * 1.5 + i as f32 / 7.0) % 1.0;
            let spread = 0.5 + (i % 3) as f32 * 0.35;
            let x = contact + u * 80.0 * spread;
            let y = GROUND - h + 6.0 - (u * (1.0 - u)) * 4.0 * (30.0 + 60.0 * push) * spread.sqrt();
            let r = 5.0 * (1.0 - u * 0.5) * (0.6 + push * 0.6);
            spray.push(Prim::Fill(ellipse([x, y], r, r, 12), alpha(FOAM, (push - 0.12).min(0.6) * 1.5 * (1.0 - u))));
        }
    }
    (out, spray)
}

pub fn draw(pose: &Pose) -> Vec<Prim> {
    let push = pose.push.clamp(0.0, 1.0);
    let mut out = Vec::new();

    // Brick leans into the wave, pivoting on its front foot
    let mut b = brick(pose, push);
    let a = -0.13 * push + (pose.t * 30.0).sin() * 0.006 * push;
    let pivot = [LEFT + 20.0, GROUND];
    let (s, c) = a.sin_cos();
    padisah_fx_art::map(&mut b, |p| {
        let (dx, dy) = (p[0] - pivot[0], p[1] - pivot[1]);
        [pivot[0] + dx * c - dy * s, pivot[1] + dx * s + dy * c]
    });
    out.extend(b);

    // squash and stretch around the feet, hopping
    let k = pose.squash;
    let (sx, sy) = (1.0 - 0.18 * k, 1.0 + 0.2 * k);
    let hop = pose.hop;
    padisah_fx_art::map(&mut out, |p| [CENTRE + (p[0] - CENTRE) * sx, GROUND + (p[1] - GROUND) * sy + hop]);
    // the water stays on the ground, behind its hand; the spray flies over
    let (water, spray) = wave(pose.t, push, LEFT - 2.0 + (1.0 - sx) * (CENTRE - LEFT));
    out.splice(0..0, water);
    out.extend(spray);
    let kk = (1.0 + hop / 160.0).clamp(0.35, 1.0);
    out.insert(0, Prim::Fill(ellipse([CENTRE + 4.0, GROUND + 2.0], 62.0 * kk, 8.0 * kk, 32), SHADOW));
    out
}

/// Brick for hosts: `energy` (gain reduction) is the wave, `flag` (true
/// peak) the badge, `style` the character.
pub static MASCOT: padisah_fx_art::Mascot = padisah_fx_art::Mascot {
    name: "Brick",
    draw: |m| {
        draw(&Pose {
            t: m.t,
            push: m.energy,
            badge: m.flag,
            mode: m.style,
            look: m.look,
            blink: m.blink,
            happy: m.happy,
            squash: m.squash,
            hop: m.hop,
        })
    },
    feet: [CENTRE, GROUND],
    centre: [CENTRE, 138.0],
    poster: [rgb(30, 46, 110), rgb(246, 240, 230), rgb(29, 26, 31)],
};
