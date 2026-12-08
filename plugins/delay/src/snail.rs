//! Loop, the Delay's mascot: a snail whose shell is a loop.
//!
//! Drawn flat in a 240×240 design space with the ground at y = 200, facing
//! right. The shell's spiral turns as the echoes go round; ghost shells
//! trail off behind, smaller and fainter, more of them with more Feedback
//! and further apart with longer times. `call` (0..1) is how loud the
//! echoes are: the eye stalks stretch up and the mouth opens. Holding, Loop
//! tucks in and lets the spiral spin. `grit` rusts the shell.

use padisah_fx_art::{alpha, ellipse, lerp, lerp_rgba, rgb, Path, Prim, Rgba, P};

pub const GROUND: f32 = 200.0;
pub const CENTRE: f32 = 120.0;

const BODY: Rgba = rgb(255, 224, 166);
const BODY_SHADE: Rgba = rgb(236, 194, 130);
const SHELL: Rgba = rgb(255, 132, 98);
const SHELL_SHADE: Rgba = rgb(226, 96, 76);
const SHELL_LINE: Rgba = rgb(168, 56, 58);
const RUST: Rgba = rgb(204, 100, 52);
const RUST_SHADE: Rgba = rgb(168, 72, 40);
const INK: Rgba = rgb(29, 26, 31);
const WHITE: Rgba = rgb(255, 255, 255);
const CHEEK: Rgba = rgb(255, 150, 160);
const TONGUE: Rgba = rgb(255, 122, 138);
const SHADOW: Rgba = [0, 0, 0, 46];
const SLIME: Rgba = [255, 255, 255, 56];

/// The shell's centre and radius.
const SHELL_C: P = [106.0, 128.0];
const SHELL_R: f32 = 52.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Pose {
    pub t: f32,
    /// 0 quiet .. 1 the echoes are loud.
    pub call: f32,
    /// 0..1 how many echoes (Feedback).
    pub echo: f32,
    /// 0..1 how far apart they are (Time).
    pub spacing: f32,
    /// The loop is held.
    pub hold: bool,
    /// 0..1 rust on the shell.
    pub grit: f32,
    /// 0 Normal, 1 Reverse, 2 Crystal, 3 Shimmer, 4 Scatter.
    pub twist: u8,
    /// The spiral's turn, radians.
    pub spin: f32,
    pub look: [f32; 2],
    pub blink: f32,
    pub happy: f32,
    pub squash: f32,
    pub hop: f32,
}

/// An Archimedean spiral from the middle out, `turns` round, as a line.
fn spiral(c: P, r: f32, spin: f32, turns: f32) -> Vec<P> {
    let end = turns * std::f32::consts::TAU;
    let n = (turns * 28.0) as usize;
    (0..=n)
        .map(|i| {
            let th = i as f32 / n as f32 * end;
            let rr = r * (0.07 + 0.93 * th / end);
            let a = th + spin;
            [c[0] + a.cos() * rr, c[1] + a.sin() * rr]
        })
        .collect()
}

fn shell(out: &mut Vec<Prim>, c: P, r: f32, spin: f32, colours: [Rgba; 3], fade: f32) {
    let [main, shade, line] = colours.map(|k| alpha(k, fade));
    out.push(Prim::Fill(ellipse(c, r, r, 48), shade));
    out.push(Prim::Fill(ellipse([c[0] - r * 0.08, c[1] - r * 0.08], r * 0.9, r * 0.9, 48), main));
    out.push(Prim::Line(spiral([c[0] - r * 0.04, c[1] - r * 0.04], r * 0.8, spin, 2.6), (r * 0.115).max(2.0), line));
}

/// A four-pointed sparkle.
fn sparkle(c: P, r: f32) -> Vec<P> {
    (0..8)
        .map(|i| {
            let a = i as f32 * std::f32::consts::FRAC_PI_4 - std::f32::consts::FRAC_PI_2;
            let rr = if i % 2 == 0 { r } else { r * 0.28 };
            [c[0] + a.cos() * rr, c[1] + a.sin() * rr]
        })
        .collect()
}

fn hash(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9);
    x ^= x >> 15;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 13;
    (x % 10_000) as f32 / 10_000.0
}

pub fn draw(pose: &Pose) -> Vec<Prim> {
    let t = pose.t;
    let call = pose.call.clamp(0.0, 1.0);
    let grit = pose.grit.clamp(0.0, 1.0);
    let mut colours = [lerp_rgba(SHELL, RUST, grit * 0.8), lerp_rgba(SHELL_SHADE, RUST_SHADE, grit * 0.8), SHELL_LINE];
    match pose.twist {
        // Crystal: an ice-glass shell; Shimmer: a golden one
        2 => colours = [rgb(176, 228, 255), rgb(118, 182, 236), rgb(64, 118, 196)],
        3 => colours = [rgb(255, 218, 112), rgb(232, 168, 58), rgb(168, 104, 36)],
        _ => {}
    }
    let scatter = pose.twist == 4;
    // turned round, the eyes still follow the pointer
    let look = if pose.twist == 1 || pose.twist == 2 { [-pose.look[0], pose.look[1]] } else { pose.look };
    // tucked into the shell while holding
    let out_k = if pose.hold { 0.0 } else { 1.0 };
    let mut out = Vec::new();

    // ghost shells: the echoes, drifting off behind, smaller and fainter;
    // held, they stay where they are
    let n = 1 + (pose.echo.clamp(0.0, 1.0) * 4.0).round() as usize;
    let reach = 0.55 + pose.spacing.clamp(0.0, 1.0) * 0.6;
    let clock = if pose.hold { 0.41 } else { (t * lerp(0.32, 0.14, pose.spacing.clamp(0.0, 1.0))) % 1.0 };
    for i in 0..n {
        let u = (clock + i as f32 / n as f32) % 1.0;
        let d = u * reach;
        let r = SHELL_R * lerp(0.62, 0.22, u);
        let mut c = [SHELL_C[0] - 34.0 - d * 120.0, SHELL_C[1] - d * 46.0 + (t * 1.1 + i as f32).sin() * 3.0];
        if scatter {
            // the echoes come from anywhere: jump about
            let tick = (t * 7.0) as u32;
            c[0] += (hash(tick * 31 + i as u32) - 0.5) * 50.0;
            c[1] += (hash(tick * 17 + i as u32 + 7) - 0.5) * 40.0;
        }
        let fade = (u * 6.0).min(1.0) * (1.0 - u) * (0.35 + 0.45 * call.max(0.35));
        shell(&mut out, c, r, pose.spin - u * 2.0, colours, fade);
    }

    // a glossy trail behind
    out.push(Prim::Line(vec![[4.0, GROUND - 1.0], [40.0, GROUND - 1.0]], 2.5, SLIME));

    // the body: a soft foot with the head rising at the front
    let body = Path::with_steps([34.0, 200.0], 10)
        .line([196.0, 200.0])
        .cubic([216.0, 200.0], [224.0, 176.0], [218.0, 150.0])
        .cubic([214.0, 120.0], [200.0, 100.0], [180.0, 102.0])
        .cubic([160.0, 104.0], [152.0, 124.0], [156.0, 148.0])
        .cubic([158.0, 166.0], [140.0, 172.0], [116.0, 174.0])
        .line([64.0, 176.0])
        .cubic([46.0, 177.0], [30.0, 186.0], [34.0, 200.0])
        .points();
    // tucking pulls the head back under the shell
    let tuck = |p: P| -> P {
        let k = lerp(0.62, 1.0, out_k);
        let x = SHELL_C[0] + (p[0] - SHELL_C[0]) * k;
        let y = GROUND - (GROUND - p[1]) * lerp(0.7, 1.0, out_k);
        // the foot ripples as it glides
        let ripple = if p[1] < 190.0 { (t * 2.4 + p[0] * 0.07).sin() * 1.2 } else { 0.0 };
        [x, y + ripple]
    };
    let body: Vec<P> = body.into_iter().map(tuck).collect();
    out.push(Prim::Fill(body, BODY));
    out.push(Prim::Line(vec![tuck([46.0, 197.0]), tuck([206.0, 197.0])], 5.0, BODY_SHADE));

    // eye stalks, reaching up further when the echoes are loud
    let sway = (t * 1.7).sin() * 3.0;
    let reach_up = 10.0 * call + 4.0 * pose.happy;
    let stalk_len = lerp(0.35, 1.0, out_k);
    let bases = [tuck([178.0, 110.0]), tuck([198.0, 108.0])];
    let tips0 = [[166.0 + sway, 58.0 - reach_up], [208.0 + sway * 0.8, 54.0 - reach_up]];
    let mut eyes = [[0.0; 2]; 2];
    for k in 0..2 {
        let b = bases[k];
        let tip = [b[0] + (tips0[k][0] - b[0]) * stalk_len, b[1] + (tips0[k][1] - b[1]) * stalk_len];
        let mid = [(b[0] + tip[0]) * 0.5 + (t * 2.1 + k as f32).sin() * 2.0, (b[1] + tip[1]) * 0.5];
        out.push(Prim::Line(Path::with_steps(b, 8).quad(mid, tip).points(), 7.0, BODY));
        eyes[k] = tip;
    }
    let squeeze = call.max(pose.happy);
    // held: eyes half closed, at peace
    let calm = if pose.hold { 0.55 } else { 0.0 };
    for e in eyes {
        if squeeze > 0.6 && !pose.hold {
            out.push(Prim::Fill(ellipse(e, 12.0, 12.0, 24), BODY));
            out.push(Prim::Line(vec![[e[0] - 7.0, e[1] + 3.0], [e[0], e[1] - 4.0], [e[0] + 7.0, e[1] + 3.0]], 4.5, INK));
            continue;
        }
        let shut = pose.blink.clamp(0.0, 1.0).max(calm);
        out.push(Prim::Fill(ellipse(e, 13.0, 14.0 * (1.0 - 0.85 * shut), 28), WHITE));
        let pc = [e[0] + look[0] * 4.0, e[1] + look[1] * 4.0 * (1.0 - shut)];
        out.push(Prim::Fill(ellipse(pc, 6.5, 6.5 * (1.0 - 0.85 * shut), 18), INK));
        if shut < 0.5 {
            out.push(Prim::Fill(ellipse([pc[0] + 2.0, pc[1] - 2.0], 1.8, 1.8, 8), WHITE));
        }
        if shut > 0.2 {
            // the lid
            out.push(Prim::Line(vec![[e[0] - 13.0, e[1] - 14.0 * (1.0 - 0.85 * shut) + 1.0], [e[0] + 13.0, e[1] - 14.0 * (1.0 - 0.85 * shut) + 1.0]], 3.0, BODY_SHADE));
        }
    }

    // mouth and cheek
    let mouth = tuck([205.0, 146.0]);
    let open = call.max(((-pose.hop) / 40.0).clamp(0.0, 0.6));
    if open < 0.15 || pose.hold {
        out.push(Prim::Line(Path::with_steps([mouth[0] - 7.0, mouth[1] - 2.0], 8).quad([mouth[0], mouth[1] + 5.0], [mouth[0] + 7.0, mouth[1] - 2.0]).points(), 4.5, INK));
    } else {
        let (rx, ry) = (lerp(4.0, 8.0, open), lerp(4.0, 10.0, open));
        out.push(Prim::Fill(ellipse(mouth, rx, ry, 24), INK));
        out.push(Prim::Fill(ellipse([mouth[0], mouth[1] + ry * 0.45], rx * 0.62, ry * 0.4, 14), TONGUE));
    }
    out.push(Prim::Fill(ellipse(tuck([186.0, 146.0]), 7.0, 4.5, 16), alpha(CHEEK, 0.7 + 0.3 * call)));

    // the shell on top, breathing a little
    let bob = (t * 2.2).sin() * 1.0 - call * 2.0;
    shell(&mut out, [SHELL_C[0], SHELL_C[1] + bob], SHELL_R, pose.spin, colours, 1.0);
    out.push(Prim::Fill(ellipse([SHELL_C[0] - 22.0, SHELL_C[1] - 28.0 + bob], 10.0, 5.0, 16), alpha(WHITE, 0.4)));

    // Crystal and Shimmer glitter: sparkles rise off the shell and twinkle
    if pose.twist == 2 || pose.twist == 3 {
        for i in 0..5u32 {
            let u = (t * 0.35 + i as f32 * 0.2) % 1.0;
            let x = SHELL_C[0] - 50.0 + hash(i * 13 + 3) * 100.0;
            let y = SHELL_C[1] - 30.0 - u * 70.0;
            let tw = ((t * 5.0 + i as f32 * 1.7).sin() * 0.5 + 0.5) * (1.0 - u);
            out.push(Prim::Fill(sparkle([x, y], 5.0 + 7.0 * tw + 4.0 * call), alpha(WHITE, 0.25 + 0.7 * tw)));
        }
    }

    // Reverse and Crystal play backwards: Loop turns round
    if pose.twist == 1 || pose.twist == 2 {
        padisah_fx_art::map(&mut out, |p| [2.0 * CENTRE - p[0], p[1]]);
    }

    // squash and stretch around the feet, hopping
    let sq = pose.squash;
    let (sx, sy) = (1.0 - 0.16 * sq, 1.0 + 0.2 * sq);
    let hop = pose.hop;
    padisah_fx_art::map(&mut out, |p| [CENTRE + (p[0] - CENTRE) * sx, GROUND + (p[1] - GROUND) * sy + hop]);
    let k = (1.0 + hop / 160.0).clamp(0.35, 1.0);
    out.insert(0, Prim::Fill(ellipse([CENTRE + 6.0, GROUND + 3.0], 92.0 * k, 8.0 * k, 32), SHADOW));
    out
}

/// Loop for hosts: `energy` makes it call, `amount` (Time) spaces the
/// ghost shells, `flag` holds, `tone` (Feedback) adds ghosts.
pub static MASCOT: padisah_fx_art::Mascot = padisah_fx_art::Mascot {
    name: "Loop",
    draw: |m| {
        draw(&Pose {
            t: m.t,
            call: (m.energy * 1.6).min(1.0),
            echo: m.tone,
            spacing: m.amount,
            hold: m.flag,
            grit: 0.0,
            twist: m.style,
            spin: m.t * (0.8 + m.energy * 3.0),
            look: m.look,
            blink: m.blink,
            happy: m.happy,
            squash: m.squash,
            hop: m.hop,
        })
    },
    feet: [CENTRE, GROUND],
    centre: [CENTRE, 130.0],
    poster: [rgb(40, 160, 118), rgb(246, 240, 230), rgb(28, 20, 24)],
};
