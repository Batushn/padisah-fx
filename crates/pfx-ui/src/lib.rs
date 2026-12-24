//! The shared look of the Padisah FX plugins: each one is a poster.
//!
//! Two flat colours per product (a paper colour and a type colour) plus an
//! ink for drawn lines, condensed display numerals as the main control,
//! plain words for choices, and nothing that glows. Colours glide between
//! states, numbers roll like an odometer, and when an effect works hard its
//! print layers drift out of register.

pub mod family;
pub mod mascot;
pub mod presets;
pub mod widgets;

pub use nih_plug_egui::egui;

use egui::{Color32, Context, FontData, FontDefinitions, FontFamily, Id};
use std::sync::Arc;

pub use widgets::{choice, knob, level_line, odometer, param_drag, stage, toggle};

/// The colours of one poster.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// The background.
    pub paper: Color32,
    /// Numerals and text.
    pub type_: Color32,
    /// Drawn lines (the curve) and the misregistered print layer.
    pub ink: Color32,
}

impl Palette {
    pub const fn new(paper: [u8; 3], type_: [u8; 3], ink: [u8; 3]) -> Self {
        Self {
            paper: Color32::from_rgb(paper[0], paper[1], paper[2]),
            type_: Color32::from_rgb(type_[0], type_[1], type_[2]),
            ink: Color32::from_rgb(ink[0], ink[1], ink[2]),
        }
    }

    /// Dark type on light paper. The eye forgives light type more.
    fn dark(&self) -> bool {
        self.type_.g() < self.paper.g()
    }

    /// Secondary text.
    pub fn soft(&self) -> Color32 {
        mix(self.paper, self.type_, if self.dark() { 0.89 } else { 0.72 })
    }

    /// Faint lines and tracks.
    pub fn faint(&self) -> Color32 {
        mix(self.paper, self.type_, if self.dark() { 0.5 } else { 0.32 })
    }

    fn lerp(&self, o: &Palette, t: f32) -> Palette {
        Palette {
            paper: mix(self.paper, o.paper, t),
            type_: mix(self.type_, o.type_, t),
            ink: mix(self.ink, o.ink, t),
        }
    }
}

/// Mix two colours (`t` = 0 is `a`), in a perceptually even-ish way.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let lin = |c: u8| (c as f32 / 255.0).powf(2.2);
    let back = |v: f32| (v.max(0.0).powf(1.0 / 2.2) * 255.0).round() as u8;
    let m = |x: u8, y: u8| back(lin(x) + (lin(y) - lin(x)) * t);
    Color32::from_rgba_unmultiplied(
        m(a.r(), b.r()),
        m(a.g(), b.g()),
        m(a.b(), b.b()),
        (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8,
    )
}

/// Ease in and out (smootherstep).
pub fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Exponential approach factor for a time constant, frame-rate independent.
pub fn approach(dt: f32, tau: f32) -> f32 {
    1.0 - (-dt / tau.max(1e-4)).exp()
}

/// The palette to draw with this frame: it glides towards `target` over
/// about half a second whenever the target changes.
pub fn palette(ctx: &Context, target: Palette) -> Palette {
    let id = Id::new("pfx-palette");
    let now = ctx.input(|i| i.time);
    #[derive(Clone, Copy)]
    struct Glide {
        from: Palette,
        to: Palette,
        start: f64,
    }
    let g = ctx.data_mut(|d| {
        let g = d.get_temp_mut_or_insert_with(id, || Glide {
            from: target,
            to: target,
            start: now - 10.0,
        });
        if g.to != target {
            let t = ease(((now - g.start) / 0.55) as f32);
            g.from = g.from.lerp(&g.to, t);
            g.to = target;
            g.start = now;
        }
        *g
    });
    let t = ease(((now - g.start) / 0.55) as f32);
    if t < 1.0 {
        ctx.request_repaint();
    }
    g.from.lerp(&g.to, t)
}

fn opened_id() -> Id {
    Id::new("pfx-opened")
}

/// Seconds since the editor opened (drives the opening moment).
pub fn intro(ctx: &Context) -> f32 {
    let now = ctx.input(|i| i.time);
    let start = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(opened_id(), || now));
    (now - start) as f32
}

pub const DISPLAY: &str = "pfx-display";
pub const SANS: &str = "pfx-sans";
pub const SANS_BOLD: &str = "pfx-sans-bold";

/// Anton: the poster numerals.
pub fn display(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Name(DISPLAY.into()))
}

/// Barlow: text.
pub fn sans(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Name(SANS.into()))
}

/// Barlow SemiBold: titles and the selected choice.
pub fn bold(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Name(SANS_BOLD.into()))
}

pub fn stroke(width: f32, color: Color32) -> egui::Stroke {
    egui::Stroke::new(width, color)
}

/// Linear gain to dB, floored at -90.
pub fn gain_db(g: f32) -> f32 {
    if g <= 3e-5 {
        -90.0
    } else {
        20.0 * g.log10()
    }
}

/// Install the fonts and restart the opening moment. Call from the editor's
/// build closure.
pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for (name, bytes) in [
        (DISPLAY, &padisah_fx_art::fonts::ANTON),
        (SANS, &padisah_fx_art::fonts::BARLOW),
        (SANS_BOLD, &padisah_fx_art::fonts::BARLOW_SEMIBOLD),
    ] {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
        let mut stack = vec![name.to_string()];
        stack.extend(fallback.iter().cloned());
        fonts.families.insert(FontFamily::Name(name.into()), stack);
    }
    let mut prop = vec![SANS.to_string()];
    prop.extend(fallback);
    fonts.families.insert(FontFamily::Proportional, prop);
    ctx.set_fonts(fonts);
    ctx.set_visuals(egui::Visuals::dark());
    ctx.data_mut(|d| d.remove::<f64>(opened_id()));
}
