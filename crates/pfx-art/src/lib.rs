//! Flat vector drawing for the Padisah FX mascots.
//!
//! A character is built as a list of [`Prim`]s (filled shapes and round
//! strokes) in its own design space, the same space it was drawn in as an
//! SVG. The plugin paints them with egui; [`to_svg`] writes them out so a
//! pose can be checked without running the plugin.

pub type P = [f32; 2];

/// RGBA, not premultiplied.
pub type Rgba = [u8; 4];

pub const fn rgb(r: u8, g: u8, b: u8) -> Rgba {
    [r, g, b, 255]
}

#[derive(Clone, Debug)]
pub enum Prim {
    /// A closed shape (any simple polygon, concave is fine).
    Fill(Vec<P>, Rgba),
    /// A polyline with round ends and joins.
    Line(Vec<P>, f32, Rgba),
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn lerp_p(a: P, b: P, t: f32) -> P {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t)]
}

pub fn lerp_rgba(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2]), m(a[3], b[3])]
}

pub fn alpha(c: Rgba, a: f32) -> Rgba {
    [c[0], c[1], c[2], (c[3] as f32 * a.clamp(0.0, 1.0)).round() as u8]
}

/// Morph two point lists of the same length.
pub fn lerp_pts(a: &[P], b: &[P], t: f32) -> Vec<P> {
    a.iter().zip(b).map(|(x, y)| lerp_p(*x, *y, t)).collect()
}

fn cubic_at(p0: P, p1: P, p2: P, p3: P, t: f32) -> P {
    let u = 1.0 - t;
    let a = u * u * u;
    let b = 3.0 * u * u * t;
    let c = 3.0 * u * t * t;
    let d = t * t * t;
    [
        a * p0[0] + b * p1[0] + c * p2[0] + d * p3[0],
        a * p0[1] + b * p1[1] + c * p2[1] + d * p3[1],
    ]
}

/// A path made of cubic segments, sampled evenly per segment.
#[derive(Clone, Debug)]
pub struct Path {
    pts: Vec<P>,
    at: P,
    steps: usize,
}

impl Path {
    pub fn new(start: P) -> Self {
        Self::with_steps(start, 12)
    }

    pub fn with_steps(start: P, steps: usize) -> Self {
        Self {
            pts: vec![start],
            at: start,
            steps,
        }
    }

    pub fn cubic(mut self, c1: P, c2: P, to: P) -> Self {
        for i in 1..=self.steps {
            self.pts.push(cubic_at(self.at, c1, c2, to, i as f32 / self.steps as f32));
        }
        self.at = to;
        self
    }

    pub fn quad(self, c: P, to: P) -> Self {
        let a = self.at;
        let c1 = [a[0] + (c[0] - a[0]) * 2.0 / 3.0, a[1] + (c[1] - a[1]) * 2.0 / 3.0];
        let c2 = [to[0] + (c[0] - to[0]) * 2.0 / 3.0, to[1] + (c[1] - to[1]) * 2.0 / 3.0];
        self.cubic(c1, c2, to)
    }

    pub fn line(mut self, to: P) -> Self {
        self.pts.push(to);
        self.at = to;
        self
    }

    /// The points; for a closed shape the last equals the first and is
    /// dropped.
    pub fn points(mut self) -> Vec<P> {
        if self.pts.len() > 2 && self.pts.first() == self.pts.last() {
            self.pts.pop();
        }
        self.pts
    }
}

pub fn ellipse(c: P, rx: f32, ry: f32, n: usize) -> Vec<P> {
    (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            [c[0] + a.cos() * rx, c[1] + a.sin() * ry]
        })
        .collect()
}

/// Map every point.
pub fn map(prims: &mut [Prim], f: impl Fn(P) -> P) {
    for p in prims {
        match p {
            Prim::Fill(pts, _) | Prim::Line(pts, _, _) => {
                for q in pts.iter_mut() {
                    *q = f(*q);
                }
            }
        }
    }
}

fn area(pts: &[P]) -> f32 {
    let n = pts.len();
    (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f32>()
        * 0.5
}

fn inside_tri(p: P, a: P, b: P, c: P) -> bool {
    let d = |p: P, q: P, r: P| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    let (d1, d2, d3) = (d(a, b, p), d(b, c, p), d(c, a, p));
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

/// Ear-clipping triangulation of a simple polygon (either winding).
pub fn triangulate(pts: &[P]) -> Vec<[u32; 3]> {
    let n = pts.len();
    if n < 3 {
        return Vec::new();
    }
    let mut idx: Vec<usize> = (0..n).collect();
    if area(pts) < 0.0 {
        idx.reverse();
    }
    let mut out = Vec::with_capacity(n - 2);
    let mut guard = 0;
    while idx.len() > 3 && guard < n * n {
        guard += 1;
        let m = idx.len();
        let mut clipped = false;
        for i in 0..m {
            let (ia, ib, ic) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            let cross = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            if cross <= 1e-7 {
                continue; // reflex
            }
            let blocked = idx.iter().any(|&j| j != ia && j != ib && j != ic && inside_tri(pts[j], a, b, c));
            if blocked {
                continue;
            }
            out.push([ia as u32, ib as u32, ic as u32]);
            idx.remove(i);
            clipped = true;
            break;
        }
        if !clipped {
            // degenerate input: fan the rest rather than loop forever
            break;
        }
    }
    for i in 1..idx.len().saturating_sub(1) {
        out.push([idx[0] as u32, idx[i] as u32, idx[i + 1] as u32]);
    }
    out
}

/// The prims as an SVG document of the given view box.
pub fn to_svg(prims: &[Prim], w: f32, h: f32, bg: Option<Rgba>) -> String {
    let col = |c: Rgba| format!("rgba({},{},{},{:.3})", c[0], c[1], c[2], c[3] as f32 / 255.0);
    let pts = |v: &[P]| v.iter().map(|p| format!("{:.2},{:.2}", p[0], p[1])).collect::<Vec<_>>().join(" ");
    let mut s = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}">"#);
    if let Some(bg) = bg {
        s += &format!(r#"<rect width="{w}" height="{h}" fill="{}"/>"#, col(bg));
    }
    for p in prims {
        match p {
            Prim::Fill(v, c) => s += &format!(r#"<polygon points="{}" fill="{}"/>"#, pts(v), col(*c)),
            Prim::Line(v, wd, c) => {
                s += &format!(
                    r#"<polyline points="{}" fill="none" stroke="{}" stroke-width="{wd}" stroke-linecap="round" stroke-linejoin="round"/>"#,
                    pts(v),
                    col(*c)
                )
            }
        }
    }
    s + "</svg>"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triangulates_a_concave_shape() {
        // an L
        let l = vec![[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0], [1.0, 2.0], [0.0, 2.0]];
        let t = triangulate(&l);
        assert_eq!(t.len(), 4);
        let total: f32 = t
            .iter()
            .map(|[a, b, c]| area(&[l[*a as usize], l[*b as usize], l[*c as usize]]).abs())
            .sum();
        assert!((total - 3.0).abs() < 1e-4, "{total}");
    }
}

/// The family's typefaces (SIL Open Font License, see `assets/fonts`).
pub mod fonts {
    /// Anton: the giant poster numerals.
    pub static ANTON: &[u8] = include_bytes!("../assets/fonts/Anton-Regular.ttf");
    pub static BARLOW: &[u8] = include_bytes!("../assets/fonts/Barlow-Regular.ttf");
    pub static BARLOW_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Barlow-SemiBold.ttf");
}

/// What a host knows about an effect, for drawing its mascot without the
/// effect's own editor (Padisah's mixer).
#[derive(Clone, Copy, Debug, Default)]
pub struct Mood {
    /// Seconds.
    pub t: f32,
    /// 0..1 how hard the effect is working right now.
    pub energy: f32,
    /// 0..1 the main control.
    pub amount: f32,
    /// A switch the mascot shows (the Reverb's Freeze).
    pub flag: bool,
    /// 0..1 a character setting (the Reverb's Era).
    pub tone: f32,
    /// A variant the mascot shows (the Delay's Twist), 0 is plain.
    pub style: u8,
    pub look: [f32; 2],
    pub blink: f32,
    pub happy: f32,
    pub squash: f32,
    /// Height above the ground, design units (negative is up).
    pub hop: f32,
}

/// An effect's mascot, drawable by any host.
#[derive(Clone, Copy)]
pub struct Mascot {
    pub name: &'static str,
    pub draw: fn(&Mood) -> Vec<Prim>,
    /// The point between its feet, in design units.
    pub feet: P,
    /// Its body centre, in design units (for looking and clicking).
    pub centre: P,
    /// The poster colours: paper, type, ink.
    pub poster: [Rgba; 3],
}
