//! Lists that open from a control.

use super::kit::Kit;
use crate::spec::{Show, Spec};
use padisah_fx_ui::egui::{self, Align2, CursorIcon, Pos2, Rect, Sense, Vec2};
use padisah_fx_ui::family::{BONE, INK};
use padisah_fx_ui::{bold, mix, sans};
use std::sync::Arc;

type Act = Arc<dyn for<'x, 'y> Fn(&'y mut Kit<'x>) + Send + Sync>;

#[derive(Clone)]
pub struct Item {
    label: String,
    group: String,
    on: bool,
    act: Act,
}

impl Item {
    pub fn new(label: impl Into<String>, act: impl for<'x, 'y> Fn(&'y mut Kit<'x>) + Send + Sync + 'static) -> Self {
        Self { label: label.into(), group: String::new(), on: false, act: Arc::new(act) }
    }
    pub fn group(mut self, g: impl Into<String>) -> Self {
        self.group = g.into();
        self
    }
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
}

pub struct Menu {
    at: Rect,
    items: Vec<Item>,
    groups: Vec<String>,
    group: usize,
    /// Opened in this very frame: the click that did it doesn't close it.
    fresh: bool,
}

/// Which heading a choice belongs under, for the long lists.
pub fn group_of(s: &Spec, i: usize) -> &'static str {
    use crate::names::{FilterKind, Warp};
    let Show::Choice(names) = s.show else { return "" };
    if names == FilterKind::NAMES {
        let k = FilterKind::ALL[i];
        return match k {
            _ if k <= FilterKind::L24 => "Low",
            _ if k <= FilterKind::H24 => "High",
            _ if k <= FilterKind::N24 => "Band, peak, notch",
            _ if k <= FilterKind::NN12 => "Two at once",
            _ if k <= FilterKind::BPN24 => "Morph",
            _ if k <= FilterKind::CombHLN => "Comb",
            _ if k <= FilterKind::FlangePhase => "Flange",
            _ if k <= FilterKind::Phase48HLN => "Phase",
            _ if k <= FilterKind::HighEq12 => "EQ",
            _ if k >= FilterKind::Ladder => "Ladders and more",
            _ => "Character",
        };
    }
    if names == Warp::NAMES {
        let w = Warp::ALL[i];
        return match w {
            _ if w <= Warp::Dlm => "Phase",
            _ if w <= Warp::HighPass => "Filter",
            _ if w <= Warp::SoftSat => "Distortion",
            _ if w <= Warp::PdFilter2 && w >= Warp::PdA => "Phase distortion",
            _ if w <= Warp::PdFilter2 => "FM",
            _ if w <= Warp::RmFilter2 => "AM and ring",
            _ if w >= Warp::VocodeA => "Vocode and mask",
            _ => "Spectral",
        };
    }
    ""
}

const ROW: f32 = 23.0;

impl Kit<'_> {
    pub fn open_menu(&mut self, at: Rect, items: Vec<Item>) {
        let mut groups: Vec<String> = Vec::new();
        for i in &items {
            if !groups.contains(&i.group) {
                groups.push(i.group.clone());
            }
        }
        let group = items.iter().find(|i| i.on).and_then(|i| groups.iter().position(|g| *g == i.group)).unwrap_or(0);
        self.s.menu = Some(Menu { at, items, groups, group, fresh: true });
    }

    /// Draws the open list, if there is one, and does what is picked.
    pub fn show_menu(&mut self) {
        let Some(mut m) = self.s.menu.take() else { return };
        let bone = egui::Color32::from_rgb(BONE[0], BONE[1], BONE[2]);
        let ink = egui::Color32::from_rgb(INK[0], INK[1], INK[2]);
        let soft = mix(bone, ink, 0.55);
        let paper = self.pal.paper;
        let side = m.groups.len() > 1 && m.items.len() > 18;
        let p = self.paint();
        let width = |t: &str| p.layout_no_wrap(t.to_string(), sans(14.0), ink).size().x;
        let shown: Vec<usize> = (0..m.items.len()).filter(|i| !side || m.items[*i].group == m.groups[m.group]).collect();
        let cell = m.items.iter().map(|i| width(&i.label)).fold(90.0f32, f32::max).min(260.0) + 26.0;
        let side_w = if side { m.groups.iter().map(|g| width(g)).fold(60.0f32, f32::max) + 26.0 } else { 0.0 };
        // inline headings take rows too
        let mut rows: Vec<Result<usize, String>> = Vec::new();
        let mut last = String::new();
        for i in &shown {
            if !side && m.items[*i].group != last {
                last = m.items[*i].group.clone();
                rows.push(Err(last.clone()));
            }
            rows.push(Ok(*i));
        }
        let screen = self.ui.ctx().screen_rect();
        let tall = 16usize;
        let cols = rows.len().div_ceil(tall).clamp(1, ((screen.width() - side_w - 40.0) / cell) as usize).min(4);
        let per = rows.len().div_ceil(cols);
        let seen = per.min(tall);
        let h = (seen as f32 * ROW).max(if side { m.groups.len() as f32 * ROW } else { 0.0 }) + 16.0;
        let w = side_w + cols as f32 * cell + 16.0;
        let below = m.at.max.y + 5.0;
        let y = if below + h < screen.max.y - 6.0 { below } else { (m.at.min.y - h - 5.0).max(6.0) };
        let x = m.at.min.x.min(screen.max.x - w - 8.0).max(8.0);
        let card = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h));
        let mut act: Option<Act> = None;
        egui::Area::new(egui::Id::new("synth-menu")).order(egui::Order::Foreground).fixed_pos(card.min).show(self.ui.ctx(), |ui| {
            ui.set_min_size(card.size());
            let _ = ui.interact(card, ui.id().with("card"), Sense::click());
            let p = ui.painter().clone();
            p.rect_filled(card.translate(Vec2::new(4.0, 5.0)), 12.0, ink.gamma_multiply(0.35));
            p.rect_filled(card, 12.0, bone);
            if side {
                for (i, g) in m.groups.iter().enumerate() {
                    let r = Rect::from_min_size(card.min + Vec2::new(8.0, 8.0 + i as f32 * ROW), Vec2::new(side_w - 8.0, ROW));
                    let resp = ui.interact(r, ui.id().with(("group", i)), Sense::click());
                    if i == m.group {
                        p.rect_filled(r, ROW * 0.5, mix(bone, ink, 0.14));
                    }
                    p.text(Pos2::new(r.min.x + 10.0, r.center().y), Align2::LEFT_CENTER, if g.is_empty() { "General" } else { g }, bold(13.5), if i == m.group || resp.hovered() { ink } else { soft });
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        m.group = i;
                    }
                }
            }
            let body = Rect::from_min_max(card.min + Vec2::new(side_w + 8.0, 8.0), card.max - Vec2::new(8.0, 8.0));
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(body));
            inner.set_clip_rect(body);
            egui::ScrollArea::vertical().id_salt(("menu", m.group)).auto_shrink([false, false]).show(&mut inner, |ui| {
                let (whole, _) = ui.allocate_exact_size(Vec2::new(cols as f32 * cell, per as f32 * ROW), Sense::hover());
                let p = ui.painter().clone();
                for (n, row) in rows.iter().enumerate() {
                    let r = Rect::from_min_size(whole.min + Vec2::new((n / per) as f32 * cell, (n % per) as f32 * ROW), Vec2::new(cell - 4.0, ROW));
                    match row {
                        Err(g) => {
                            p.text(Pos2::new(r.min.x + 10.0, r.center().y + 2.0), Align2::LEFT_CENTER, g, sans(12.0), soft);
                        }
                        Ok(i) => {
                            let item = &m.items[*i];
                            let resp = ui.interact(r, ui.id().with(("item", *i)), Sense::click());
                            if item.on {
                                p.rect_filled(r, ROW * 0.5, paper);
                            } else if resp.hovered() {
                                p.rect_filled(r, ROW * 0.5, mix(bone, ink, 0.1));
                            }
                            super::kit::fit(&p, r.center(), &item.label, 14.0, ink, r.width() - 14.0, false);
                            if resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            }
                            if resp.clicked() {
                                act = Some(item.act.clone());
                            }
                        }
                    }
                }
            });
        });
        let (pressed, pos, escape) = self.ui.input(|i| (i.pointer.any_pressed(), i.pointer.interact_pos(), i.key_pressed(egui::Key::Escape)));
        let away = pressed && !m.fresh && pos.is_some_and(|q| !card.contains(q));
        m.fresh = false;
        if let Some(a) = act {
            a(self);
        } else if !away && !escape && self.s.menu.is_none() {
            self.s.menu = Some(m);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::names::{FilterKind, Warp};
    use crate::spec::{self, f, o};

    #[test]
    fn the_long_lists_have_headings() {
        let of = |i: usize, k: usize| group_of(&spec::specs()[i], k);
        let warp = spec::osc(2, o::WARP2);
        assert_eq!(["Phase", "Distortion", "Vocode and mask"], [Warp::Off, Warp::Tube, Warp::MaskSub].map(|w| of(warp, w.index())));
        assert_eq!(of(spec::filter(1, f::KIND), FilterKind::CombP.index()), "Comb");
        assert_eq!(of(spec::osc(0, o::KIND), 1), "");
    }
}
