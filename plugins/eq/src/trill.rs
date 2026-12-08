//! Trill, the EQ's mascot: a round little songbird whose tail is a tuning
//! fork.
//!
//! Drawn flat in a 240×240 design space with the ground at y = 200. The
//! bird wears the EQ curve: `low` (the low shelf, -1..1) fills out its
//! belly or slims it, `mid` (the bells) raises or folds its wings, `high`
//! (the high shelf) stands its crest up or lets it droop. `sing` (the
//! level) opens its beak, sends notes up and sets the tuning fork
//! ringing. Console gives it headphones, Vintage a bow tie.

use padisah_fx_art::{alpha, ellipse, lerp, lerp_rgba, rgb, Path, Prim, Rgba, P};

pub const GROUND: f32 = 200.0;
pub const CENTRE: f32 = 120.0;

const BODY: Rgba = rgb(255, 204, 64);
const BODY_SHADE: Rgba = rgb(240, 168, 40);
const BELLY: Rgba = rgb(255, 238, 196);
const BEAK: Rgba = rgb(255, 124, 52);
const BEAK_DARK: Rgba = rgb(214, 84, 36);
const CREST: Rgba = rgb(255, 136, 64);
const STEEL: Rgba = rgb(214, 222, 230);
const STEEL_DARK: Rgba = rgb(150, 162, 176);
const INK: Rgba = rgb(29, 26, 31);
const WHITE: Rgba = rgb(255, 255, 255);
const NOTE: Rgba = rgb(255, 250, 236);
const CHEEK: Rgba = rgb(255, 140, 140);
const BOW: Rgba = rgb(214, 46, 72);
const PHONES: Rgba = rgb(44, 48, 58);
const SHADOW: Rgba = [0, 0, 0, 46];

#[derive(Clone, Copy, Debug, Default)]
pub struct Pose {
    pub t: f32,
    /// 0..1 how loud: it sings.
    pub sing: f32,
    /// -1..1 the low shelf: belly.
    pub low: f32,
    /// -1..1 the bells: wings.
    pub mid: f32,
    /// -1..1 the high shelf: crest.
    pub high: f32,
    /// 0 Clean, 1 Console, 2 Vintage.
    pub mode: u8,
    pub look: [f32; 2],
    pub blink: f32,
    pub happy: f32,
    pub squash: f32,
    pub hop: f32,
}

/// An ellipse turned by `a` radians.
fn oval(c: P, rx: f32, ry: f32, a: f32, n: usize) -> Vec<P> {
    let (s, k) = a.sin_cos();
    ellipse([0.0, 0.0], rx, ry, n).into_iter().map(|p| [c[0] + p[0] * k - p[1] * s, c[1] + p[0] * s + p[1] * k]).collect()
}

fn rot(p: P, about: P, a: f32) -> P {
    let (s, k) = a.sin_cos();
    let (x, y) = (p[0] - about[0], p[1] - about[1]);
    [about[0] + x * k - y * s, about[1] + x * s + y * k]
}

pub fn draw(pose: &Pose) -> Vec<Prim> {
    let t = pose.t;
    let sing = pose.sing.clamp(0.0, 1.0);
    let (low, mid, high) = (pose.low.clamp(-1.0, 1.0), pose.mid.clamp(-1.0, 1.0), pose.high.clamp(-1.0, 1.0));
    let mut out = Vec::new();
    let body_c = [CENTRE, 130.0 - 2.0 * low];
    let (brx, bry) = (50.0 * (1.0 + 0.12 * low), 48.0 * (1.0 + 0.05 * low));

    // the tuning fork tail, behind: rings with the level
    let root = [CENTRE - 34.0, 150.0];
    let ang = -2.75f32;
    let ring = sing * 2.2 * (t * 70.0).sin();
    let along = |d: f32, side: f32| -> P {
        // d along the fork from the root, side across it
        let (s, k) = ang.sin_cos();
        [root[0] + k * d - s * side, root[1] + s * d + k * side]
    };
    let gap = 9.0;
    let (base, end) = (34.0, 70.0);
    let bend: Vec<P> = (0..=10).map(|i| {
        let a = std::f32::consts::PI * i as f32 / 10.0;
        along(base - gap * a.sin(), gap * a.cos())
    }).collect();
    let tines: Vec<Vec<P>> = [-1.0f32, 1.0].iter().map(|side| vec![along(base, side * gap), along(end, side * (gap + side * ring))]).collect();
    // a dark edge under the steel so it reads on any paper
    for (w, c) in [(10.0, STEEL_DARK), (6.0, STEEL)] {
        out.push(Prim::Line(vec![along(0.0, 0.0), along(base - gap, 0.0)], w, c));
        out.push(Prim::Line(bend.clone(), w, c));
        for tine in &tines {
            out.push(Prim::Line(tine.clone(), w, c));
        }
    }
    out.push(Prim::Fill(ellipse(along(base - gap - 2.0, 0.0), 6.5, 6.5, 16), STEEL_DARK));
    if sing > 0.15 {
        // the hum: little arcs off the tips
        for k in 0..2 {
            let r = 9.0 + 7.0 * k as f32 + 3.0 * ((t * 3.0) % 1.0);
            let tip = along(end + 2.0, 0.0);
            let arc: Vec<P> = (0..=8).map(|i| {
                let a = ang - 0.7 + 1.4 * i as f32 / 8.0;
                [tip[0] + a.cos() * r, tip[1] + a.sin() * r]
            }).collect();
            out.push(Prim::Line(arc, 2.5, alpha(WHITE, sing * (0.7 - 0.3 * k as f32))));
        }
    }

    // feet
    for x in [CENTRE - 14.0, CENTRE + 14.0] {
        out.push(Prim::Line(vec![[x, 170.0], [x, GROUND - 4.0]], 5.0, BEAK));
        out.push(Prim::Line(vec![[x - 8.0, GROUND - 2.0], [x, GROUND - 5.0], [x + 8.0, GROUND - 2.0]], 4.5, BEAK));
    }

    // wings behind the body, raised by the mids
    for side in [-1.0f32, 1.0] {
        let shoulder = [CENTRE + side * (brx - 12.0), 122.0];
        let lift = mid * 0.75 + if sing > 0.3 { 0.12 * (t * 9.0).sin() * sing } else { 0.0 };
        let a = side * (0.5 + lift);
        let c = rot([shoulder[0] + side * 14.0, shoulder[1] + 18.0], shoulder, -a);
        out.push(Prim::Fill(oval(c, 15.0, 27.0, -a * 0.9, 28), BODY_SHADE));
    }

    // body and belly
    out.push(Prim::Fill(ellipse(body_c, brx, bry, 48), BODY));
    let belly_c = [CENTRE, 148.0 - 4.0 * low];
    out.push(Prim::Fill(ellipse(belly_c, 30.0 * (1.0 + 0.4 * low), 25.0 * (1.0 + 0.25 * low), 36), BELLY));

    // crest: three feathers, up with the highs, drooping when cut
    let top = [CENTRE, body_c[1] - bry + 6.0];
    for (k, spread) in [-0.45f32, 0.0, 0.45].iter().enumerate() {
        let len = 20.0 * (1.0 + 0.55 * high) + if k == 1 { 6.0 } else { 0.0 };
        let droop = (-high).max(0.0) * 0.9 * spread.signum();
        let sway = 0.08 * (t * 2.0 + k as f32).sin() + sing * 0.08 * (t * 13.0 + k as f32).sin();
        let a = -std::f32::consts::FRAC_PI_2 + spread * (1.0 + 0.4 * (-high).max(0.0)) + droop + sway;
        let tip = [top[0] + a.cos() * len, top[1] + a.sin() * len];
        let mid_pt = [top[0] + (a - spread * 0.3).cos() * len * 0.55, top[1] + (a - spread * 0.3).sin() * len * 0.55];
        out.push(Prim::Line(Path::with_steps(top, 8).quad(mid_pt, tip).points(), 8.0, CREST));
    }

    // headphones (Console)
    if pose.mode == 1 {
        let band: Vec<P> = (0..=16).map(|i| {
            let a = std::f32::consts::PI * (1.0 + i as f32 / 16.0);
            [CENTRE + a.cos() * (brx - 2.0), body_c[1] - 6.0 + a.sin() * (bry - 4.0)]
        }).collect();
        out.push(Prim::Line(band, 6.0, PHONES));
    }

    // face
    let ey = 116.0 - 3.0 * pose.happy;
    let eyes = [[CENTRE - 19.0, ey], [CENTRE + 19.0, ey]];
    let shut = pose.blink.clamp(0.0, 1.0);
    for e in eyes {
        if pose.happy > 0.6 {
            out.push(Prim::Line(Path::with_steps([e[0] - 8.0, e[1] + 3.0], 8).quad([e[0], e[1] - 7.0], [e[0] + 8.0, e[1] + 3.0]).points(), 4.5, INK));
            continue;
        }
        let c = [e[0] + pose.look[0] * 3.5, e[1] + pose.look[1] * 3.0];
        let ry = 9.5 * (1.0 - 0.88 * shut);
        out.push(Prim::Fill(ellipse(c, 8.5, ry, 24), INK));
        if shut < 0.6 {
            out.push(Prim::Fill(ellipse([c[0] + 2.5, c[1] - 3.5 * (1.0 - shut)], 3.0, 3.0 * (1.0 - shut), 12), WHITE));
        }
    }
    for c in [[CENTRE - 34.0, 130.0], [CENTRE + 34.0, 130.0]] {
        out.push(Prim::Fill(ellipse(c, 7.5, 4.5, 16), alpha(CHEEK, 0.75)));
    }
    // beak: opens as it sings
    let open = sing * 13.0 * (0.75 + 0.25 * (t * 11.0).sin().abs());
    let b = [CENTRE, 128.0];
    out.push(Prim::Fill(vec![[b[0] - 9.0, b[1] + 1.0 + open * 0.3], [b[0] + 9.0, b[1] + 1.0 + open * 0.3], [b[0], b[1] + 10.0 + open]], BEAK_DARK));
    out.push(Prim::Fill(vec![[b[0] - 10.0, b[1] - 1.0], [b[0] + 10.0, b[1] - 1.0], [b[0], b[1] + 11.0 - open * 0.2]], BEAK));
    if open > 3.0 {
        out.push(Prim::Fill(ellipse([b[0], b[1] + 6.0 + open * 0.5], 3.0, 1.5 + open * 0.15, 12), rgb(255, 110, 120)));
    }

    // ear cups over the face's sides
    if pose.mode == 1 {
        for side in [-1.0f32, 1.0] {
            let c = [CENTRE + side * (brx - 4.0), 118.0];
            out.push(Prim::Fill(oval(c, 9.0, 15.0, 0.0, 20), PHONES));
            out.push(Prim::Fill(oval([c[0] - side * 2.0, c[1]], 4.0, 9.0, 0.0, 16), rgb(64, 200, 190)));
        }
    }
    // bow tie (Vintage)
    if pose.mode == 2 {
        let k = [CENTRE, 152.0 - 4.0 * low];
        out.push(Prim::Fill(vec![[k[0], k[1]], [k[0] - 16.0, k[1] - 9.0], [k[0] - 16.0, k[1] + 9.0]], BOW));
        out.push(Prim::Fill(vec![[k[0], k[1]], [k[0] + 16.0, k[1] - 9.0], [k[0] + 16.0, k[1] + 9.0]], BOW));
        out.push(Prim::Fill(ellipse(k, 4.5, 5.0, 12), lerp_rgba(BOW, INK, 0.3)));
    }

    // notes floating up
    if sing > 0.05 {
        for i in 0..3 {
            let u = (t * 0.55 + i as f32 / 3.0) % 1.0;
            let side = if i % 2 == 0 { 1.0 } else { -1.0 };
            let x = CENTRE + side * (40.0 + u * 34.0) + 6.0 * (t * 2.0 + i as f32).sin();
            let y = 96.0 - u * 74.0;
            let a = sing.sqrt() * (1.0 - u * u) * (u * 6.0).min(1.0);
            let c = alpha(NOTE, a);
            let s = lerp(0.8, 1.15, u);
            out.push(Prim::Fill(oval([x, y], 5.5 * s, 4.0 * s, -0.4, 16), c));
            out.push(Prim::Line(vec![[x + 4.5 * s, y - 1.0], [x + 4.5 * s, y - 18.0 * s]], 2.5, c));
            if i == 1 {
                out.push(Prim::Line(vec![[x + 4.5 * s, y - 18.0 * s], [x + 11.0 * s, y - 12.0 * s]], 2.5, c));
            }
        }
    }

    // squash and stretch around the feet, hopping
    let s = pose.squash;
    let (sx, sy) = (1.0 - 0.18 * s, 1.0 + 0.2 * s);
    let hop = pose.hop;
    padisah_fx_art::map(&mut out, |p| [CENTRE + (p[0] - CENTRE) * sx, GROUND + (p[1] - GROUND) * sy + hop]);
    let k = (1.0 + hop / 160.0).clamp(0.35, 1.0);
    out.insert(0, Prim::Fill(ellipse([CENTRE, GROUND + 2.0], (52.0 + 6.0 * low) * k, 8.0 * k, 32), SHADOW));
    out
}

/// Trill for hosts: `energy` (the level) sings, `amount` (the low mid, the
/// main control, 0.5 is flat) raises the wings, `tone` (the low shelf, 0.5
/// is flat) is the belly, `flag` (the high shelf boosted) stands the crest
/// up, `style` is the character.
pub static MASCOT: padisah_fx_art::Mascot = padisah_fx_art::Mascot {
    name: "Trill",
    draw: |m| {
        draw(&Pose {
            t: m.t,
            sing: m.energy,
            low: m.tone * 2.0 - 1.0,
            mid: m.amount * 2.0 - 1.0,
            high: if m.flag { 0.8 } else { 0.0 },
            mode: m.style,
            look: m.look,
            blink: m.blink,
            happy: m.happy,
            squash: m.squash,
            hop: m.hop,
        })
    },
    feet: [CENTRE, GROUND],
    centre: [CENTRE, 125.0],
    poster: [rgb(18, 140, 138), rgb(246, 240, 230), rgb(28, 20, 24)],
};
