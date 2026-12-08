//! Squeeze, the Compressor's mascot: an accordion that squeezes itself.
//!
//! Drawn flat in a 240×240 design space with the ground at y = 200: a
//! cream head panel with the face, pleated bellows, a base panel on two
//! little feet. `squeeze` (0..1, the gain reduction) folds the bellows up
//! and the head comes down; the hands press on its head, the eyes screw
//! shut and it grits its teeth. As it lets go (`puff`) air whooshes out of
//! the folds. Each character adds a detail: Opto a light bulb that glows
//! with the reduction, FET a lightning badge, Glue a drip.

use padisah_fx_art::{alpha, ellipse, lerp, lerp_rgba, rgb, Path, Prim, Rgba, P};

pub const GROUND: f32 = 200.0;
pub const CENTRE: f32 = 120.0;

const PANEL: Rgba = rgb(250, 236, 212);
const PANEL_SHADE: Rgba = rgb(224, 202, 170);
const BELLOWS: Rgba = rgb(236, 82, 112);
const BELLOWS_DARK: Rgba = rgb(170, 44, 80);
const BELLOWS_LIGHT: Rgba = rgb(255, 146, 166);
const GOLD: Rgba = rgb(255, 196, 72);
const INK: Rgba = rgb(29, 26, 31);
const WHITE: Rgba = rgb(255, 255, 255);
const CHEEK: Rgba = rgb(255, 150, 160);
const ANGRY: Rgba = rgb(236, 48, 60);
const SHADOW: Rgba = [0, 0, 0, 46];

#[derive(Clone, Copy, Debug, Default)]
pub struct Pose {
    pub t: f32,
    /// 0..1 how hard it is compressing.
    pub squeeze: f32,
    /// 0..1 letting go: air rushes out.
    pub puff: f32,
    /// All buttons in.
    pub smash: bool,
    /// 0..1 the saturation: rosier cheeks.
    pub colour: f32,
    /// 0 Clean, 1 Opto, 2 FET, 3 Glue.
    pub mode: u8,
    pub look: [f32; 2],
    pub blink: f32,
    pub happy: f32,
    pub squash: f32,
    pub hop: f32,
}

/// A rounded rectangle with corner radius `r`.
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

pub fn draw(pose: &Pose) -> Vec<Prim> {
    let t = pose.t;
    let sq = pose.squeeze.clamp(0.0, 1.0);
    let sq = if pose.smash { sq.max(0.35) } else { sq };
    let mut out = Vec::new();

    // the bellows: folds that close up as it squeezes
    let breath = (t * 2.0).sin() * (1.0 - sq);
    let base_top = 172.0;
    let h = 60.0 * (1.0 - 0.62 * sq) + breath * 2.5;
    let top = base_top - h;
    let bulge = sq * 10.0;
    let folds = 6;
    let edge = |i: usize, right: bool| -> P {
        let y = base_top - h * i as f32 / (2 * folds) as f32;
        let out_k = if i % 2 == 1 { 7.0 + sq * 4.0 } else { 0.0 };
        let x = 78.0 - bulge - out_k;
        if right {
            [2.0 * CENTRE - x, y]
        } else {
            [x, y]
        }
    };
    let mut bellows: Vec<P> = (0..=2 * folds).map(|i| edge(i, false)).collect();
    bellows.extend((0..=2 * folds).rev().map(|i| edge(i, true)));
    out.push(Prim::Fill(bellows, BELLOWS));
    for i in 1..2 * folds {
        let (l, r) = (edge(i, false), edge(i, true));
        let (w, c) = if i % 2 == 1 {
            (3.0, BELLOWS_DARK)
        } else {
            (2.0, BELLOWS_LIGHT)
        };
        out.push(Prim::Line(
            vec![[l[0] + 3.0, l[1]], [r[0] - 3.0, r[1]]],
            w,
            c,
        ));
    }
    // a drip of glue
    if pose.mode == 3 {
        let y = top + h * 0.5;
        let drop = ((t * 0.6) % 1.0) * 10.0;
        out.push(Prim::Fill(
            Path::with_steps([150.0 + bulge, y], 8)
                .cubic(
                    [158.0 + bulge, y + 8.0],
                    [156.0 + bulge, y + 18.0 + drop],
                    [150.0 + bulge, y + 18.0 + drop],
                )
                .cubic(
                    [144.0 + bulge, y + 18.0 + drop],
                    [142.0 + bulge, y + 8.0],
                    [150.0 + bulge, y],
                )
                .points(),
            alpha(WHITE, 0.85),
        ));
    }

    // air rushing out of the folds as it lets go
    if pose.puff > 0.02 {
        for i in 0..3 {
            let u = (t * 2.2 + i as f32 * 0.33) % 1.0;
            let y = top + h * (0.3 + 0.2 * i as f32);
            let r = 7.0 * (1.0 - u) + 2.0;
            let a = pose.puff * (1.0 - u) * 0.8;
            for side in [-1.0f32, 1.0] {
                let x = CENTRE + side * (52.0 + bulge + u * 40.0);
                out.push(Prim::Fill(
                    ellipse([x, y - u * 8.0], r, r, 16),
                    alpha(WHITE, a),
                ));
            }
        }
    }

    // base and feet
    out.push(Prim::Fill(rrect(94.0, 190.0, 20.0, 10.0, 4.0), PANEL_SHADE));
    out.push(Prim::Fill(
        rrect(126.0, 190.0, 20.0, 10.0, 4.0),
        PANEL_SHADE,
    ));
    out.push(Prim::Fill(rrect(70.0, base_top, 100.0, 22.0, 8.0), PANEL));
    out.push(Prim::Line(
        vec![[78.0, base_top + 16.0], [162.0, base_top + 16.0]],
        3.0,
        PANEL_SHADE,
    ));

    // the head panel
    let head_h = 74.0;
    let hy = top - head_h;
    let mut face = PANEL;
    if pose.smash {
        face = lerp_rgba(PANEL, rgb(255, 190, 180), 0.6 + 0.4 * (t * 9.0).sin().abs());
    }
    out.push(Prim::Fill(rrect(62.0, hy, 116.0, head_h, 18.0), face));
    out.push(Prim::Line(
        vec![[70.0, top - 5.0], [170.0, top - 5.0]],
        3.0,
        PANEL_SHADE,
    ));

    // on top: buttons, or the character's own detail
    for (k, x) in [96.0f32, 120.0, 144.0].iter().enumerate() {
        if pose.mode == 1 && k == 1 {
            // Opto: a light bulb that glows with the reduction
            let glow = sq;
            out.push(Prim::Fill(
                ellipse([*x, hy - 13.0], 14.0 + 7.0 * glow, 14.0 + 7.0 * glow, 24),
                alpha(GOLD, 0.3 * glow),
            ));
            out.push(Prim::Fill(
                ellipse([*x, hy - 12.0], 10.0, 11.0, 20),
                lerp_rgba(rgb(255, 246, 214), GOLD, glow),
            ));
            out.push(Prim::Fill(
                rrect(x - 6.0, hy - 4.0, 12.0, 6.0, 2.0),
                PANEL_SHADE,
            ));
        } else {
            out.push(Prim::Fill(
                ellipse([*x, hy - 2.0], 7.0, 6.0, 14),
                if k == 1 { GOLD } else { BELLOWS },
            ));
        }
    }
    if pose.mode == 2 {
        // FET: a lightning badge
        let b = [160.0, hy + 14.0];
        out.push(Prim::Fill(
            vec![
                [b[0] + 2.0, b[1] - 10.0],
                [b[0] - 6.0, b[1] + 2.0],
                [b[0] - 1.0, b[1] + 2.0],
                [b[0] - 3.0, b[1] + 11.0],
                [b[0] + 6.0, b[1] - 2.0],
                [b[0] + 1.0, b[1] - 2.0],
            ],
            GOLD,
        ));
    }

    // face
    let ey = hy + 32.0 - 3.0 * pose.happy;
    let eyes = [[100.0, ey], [140.0, ey]];
    let strain = sq > 0.45 || pose.smash;
    if strain {
        // screwed shut: > <
        for (k, e) in eyes.iter().enumerate() {
            let d = if k == 0 { 1.0 } else { -1.0 };
            out.push(Prim::Line(
                vec![
                    [e[0] - 8.0 * d, e[1] - 7.0],
                    [e[0] + 6.0 * d, e[1]],
                    [e[0] - 8.0 * d, e[1] + 7.0],
                ],
                5.0,
                INK,
            ));
        }
    } else {
        let shut = pose.blink.clamp(0.0, 1.0).max(sq * 1.2);
        let ry = 12.0 * (1.0 - 0.88 * shut.min(1.0));
        for e in eyes {
            let c = [e[0] + pose.look[0] * 3.5, e[1] + pose.look[1] * 3.0];
            out.push(Prim::Fill(ellipse(c, 10.0, ry, 24), INK));
            if shut < 0.6 {
                out.push(Prim::Fill(
                    ellipse(
                        [c[0] + 3.0, c[1] - 4.0 * (1.0 - shut)],
                        3.5,
                        3.5 * (1.0 - shut),
                        12,
                    ),
                    WHITE,
                ));
            }
        }
    }
    // brows lean in as it works
    let lean = lerp(0.0, 7.0, sq);
    for (k, e) in eyes.iter().enumerate() {
        let d = if k == 0 { 1.0 } else { -1.0 };
        out.push(Prim::Line(
            vec![
                [e[0] - 10.0 * d, e[1] - 18.0 - 2.0 * pose.happy],
                [e[0] + 8.0 * d, e[1] - 18.0 + lean],
            ],
            4.5,
            INK,
        ));
    }
    // mouth: a smile, gritted teeth, or a shout when smashed
    let m = [120.0, hy + 56.0];
    if pose.smash {
        let open = 0.7 + 0.3 * (t * 9.0).sin().abs();
        out.push(Prim::Fill(ellipse(m, 11.0, 9.0 * open, 24), INK));
        out.push(Prim::Fill(
            ellipse([m[0], m[1] + 4.0 * open], 7.0, 3.5 * open, 14),
            rgb(255, 122, 138),
        ));
    } else if sq > 0.3 {
        let w = lerp(18.0, 30.0, sq);
        out.push(Prim::Fill(
            rrect(m[0] - w * 0.5, m[1] - 6.0, w, 12.0, 4.0),
            INK,
        ));
        out.push(Prim::Fill(
            rrect(m[0] - w * 0.5 + 3.0, m[1] - 3.5, w - 6.0, 7.0, 2.0),
            WHITE,
        ));
        out.push(Prim::Line(
            vec![[m[0], m[1] - 3.5], [m[0], m[1] + 3.5]],
            1.5,
            INK,
        ));
    } else {
        out.push(Prim::Line(
            Path::with_steps([m[0] - 10.0, m[1] - 3.0], 10)
                .quad([m[0], m[1] + 6.0], [m[0] + 10.0, m[1] - 3.0])
                .points(),
            5.0,
            INK,
        ));
    }
    let blush = 0.6 + 0.4 * sq.max(pose.colour);
    let cheek = lerp_rgba(CHEEK, ANGRY, pose.colour * 0.5);
    for c in [[82.0, hy + 50.0], [158.0, hy + 50.0]] {
        out.push(Prim::Fill(
            ellipse(c, 8.0 + 3.0 * sq, 5.0 + 2.0 * sq, 16),
            alpha(cheek, blush),
        ));
    }
    if pose.smash {
        // a popping vein
        let v = [74.0, hy + 14.0];
        for (a, b) in [
            ([-6.0, -2.0], [-1.0, -2.0]),
            ([1.0, -2.0], [6.0, -2.0]),
            ([-6.0, 3.0], [-1.0, 3.0]),
            ([1.0, 3.0], [6.0, 3.0]),
        ] {
            let bend = if a[0] < 0.0 { -2.0 } else { 2.0 };
            out.push(Prim::Line(
                vec![
                    [v[0] + a[0], v[1] + a[1] + bend],
                    [v[0] + b[0], v[1] + b[1]],
                ],
                2.5,
                ANGRY,
            ));
        }
    }

    // arms: out to the sides, pressing down on the head as it squeezes
    let mid = top + h * 0.5;
    let wave = (t * 2.4).sin() * 3.0 * (1.0 - sq);
    for side in [-1.0f32, 1.0] {
        let shoulder = [CENTRE + side * (46.0 + bulge), mid];
        let rest = [CENTRE + side * 74.0, mid - 8.0 + wave];
        let press = [CENTRE + side * 50.0, hy - 2.0];
        let hand = [lerp(rest[0], press[0], sq), lerp(rest[1], press[1], sq)];
        let elbow = [CENTRE + side * (70.0 + bulge), lerp(mid, hy + 10.0, sq)];
        out.push(Prim::Line(
            Path::with_steps(shoulder, 8).quad(elbow, hand).points(),
            7.0,
            PANEL_SHADE,
        ));
        out.push(Prim::Fill(ellipse(hand, 8.0, 8.0, 16), PANEL));
    }

    // squash and stretch around the feet, hopping
    let s = pose.squash;
    let (sx, sy) = (1.0 - 0.18 * s, 1.0 + 0.2 * s);
    let hop = pose.hop;
    padisah_fx_art::map(&mut out, |p| {
        [
            CENTRE + (p[0] - CENTRE) * sx,
            GROUND + (p[1] - GROUND) * sy + hop,
        ]
    });
    let k = (1.0 + hop / 160.0).clamp(0.35, 1.0);
    out.insert(
        0,
        Prim::Fill(
            ellipse([CENTRE, GROUND + 2.0], (60.0 + bulge) * k, 8.0 * k, 32),
            SHADOW,
        ),
    );
    out
}

/// Squeeze for hosts: `energy` (gain reduction) squeezes, `flag` smashes,
/// `tone` (Colour) blushes, `style` is the character.
pub static MASCOT: padisah_fx_art::Mascot = padisah_fx_art::Mascot {
    name: "Squeeze",
    draw: |m| {
        draw(&Pose {
            t: m.t,
            squeeze: m.energy,
            puff: 0.0,
            smash: m.flag,
            colour: m.tone,
            mode: m.style,
            look: m.look,
            blink: m.blink,
            happy: m.happy,
            squash: m.squash,
            hop: m.hop,
        })
    },
    feet: [CENTRE, GROUND],
    centre: [CENTRE, 120.0],
    poster: [rgb(110, 62, 184), rgb(246, 240, 230), rgb(28, 20, 24)],
};
