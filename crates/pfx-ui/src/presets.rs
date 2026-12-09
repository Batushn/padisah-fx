//! The preset picker every poster carries: `‹ Name ›` with arrows to step
//! through, and a card that opens on a click with the factory presets by
//! group, the user's own, and a field to save the current sound.
//!
//! Presets are applied parameter by parameter through the host (proper
//! begin/set/end gestures), so they undo and automate like any knob move.
//! A preset that doesn't name a parameter sets it to its default.

use crate::{bold, mix, sans, stroke, Palette};
use nih_plug::prelude::{ParamPtr, ParamSetter, Params};
use nih_plug_egui::egui::{self, Align2, Color32, CursorIcon, Pos2, Rect, Sense, Vec2};
use padisah_fx_dsp::preset::{self, Preset, UserPreset};
use std::sync::RwLock;

/// Stored as the current preset's name for a user preset.
const USER: &str = "user/";
/// The empty preset: everything at its default.
const INIT: &str = "Init";

/// The picker's state; keep one in the editor's state.
pub struct Presets {
    effect: &'static str,
    factory: &'static [Preset],
    map: Vec<(String, ParamPtr)>,
    user: Vec<UserPreset>,
    open: bool,
    naming: String,
    note: Option<(String, f64)>,
    modified: bool,
    checked: f64,
    /// Development only: a preset to load on the first frame.
    demo: Option<String>,
}

#[derive(Clone)]
enum Entry {
    Init,
    Factory(usize),
    User(usize),
}

impl Presets {
    /// `effect` is the id user presets are filed under ("compressor").
    pub fn new(effect: &'static str, factory: &'static [Preset]) -> Self {
        Self {
            effect,
            factory,
            map: Vec::new(),
            user: preset::list_user(effect),
            // development only: screenshots of the open card
            open: std::env::var_os("PFX_DEMO_PRESET_CARD").is_some(),
            naming: String::new(),
            note: None,
            modified: false,
            checked: -1.0,
            demo: std::env::var("PFX_DEMO_PRESET_LOAD").ok(),
        }
    }

    fn entries(&self) -> Vec<Entry> {
        let mut v = vec![Entry::Init];
        v.extend((0..self.factory.len()).map(Entry::Factory));
        v.extend((0..self.user.len()).map(Entry::User));
        v
    }

    fn key(&self, e: &Entry) -> String {
        match e {
            Entry::Init => INIT.into(),
            Entry::Factory(i) => self.factory[*i].name.into(),
            Entry::User(i) => format!("{USER}{}", self.user[*i].name),
        }
    }

    fn find(&self, key: &str) -> Option<Entry> {
        self.entries().into_iter().find(|e| self.key(e) == key)
    }

    /// The plain value `e` gives parameter `id`, if it names it.
    fn value(&self, e: &Entry, id: &str) -> Option<f32> {
        match e {
            Entry::Init => None,
            Entry::Factory(i) => self.factory[*i].value(id),
            Entry::User(i) => self.user[*i].value(id),
        }
    }

    fn apply(&self, e: &Entry, setter: &ParamSetter) {
        let ctx = setter.raw_context;
        for (id, ptr) in &self.map {
            // SAFETY: the pointers come from the params object that outlives
            // the editor
            unsafe {
                let target = match self.value(e, id) {
                    Some(plain) => ptr.preview_normalized(plain),
                    None => ptr.default_normalized_value(),
                };
                if (target - ptr.unmodulated_normalized_value()).abs() > 1e-6 {
                    ctx.raw_begin_set_parameter(*ptr);
                    ctx.raw_set_parameter_normalized(*ptr, target);
                    ctx.raw_end_set_parameter(*ptr);
                }
            }
        }
    }

    /// Whether the parameters still match `e`.
    fn matches(&self, e: &Entry) -> bool {
        self.map.iter().all(|(id, ptr)| unsafe {
            let target = match self.value(e, id) {
                Some(plain) => ptr.preview_normalized(plain),
                None => ptr.default_normalized_value(),
            };
            (target - ptr.unmodulated_normalized_value()).abs() < 2e-4
        })
    }

    fn snapshot(&self, name: &str) -> UserPreset {
        let values = self.map.iter().map(|(id, ptr)| (id.clone(), unsafe { ptr.unmodulated_plain_value() })).collect();
        UserPreset { name: name.trim().to_string(), values }
    }

    fn show_name(key: &str) -> &str {
        key.strip_prefix(USER).unwrap_or(key)
    }

    /// Draws the picker in `rect` (about 240×30) and handles it.
    pub fn ui(&mut self, ui: &mut egui::Ui, rect: Rect, setter: &ParamSetter, params: &dyn Params, current: &RwLock<String>, pal: &Palette) {
        if self.map.is_empty() {
            self.map = params.param_map().into_iter().map(|(id, ptr, _)| (id, ptr)).collect();
        }
        let now = ui.input(|i| i.time);
        let key = current.read().map(|s| s.clone()).unwrap_or_default();
        let key = if key.is_empty() { INIT.to_string() } else { key };
        let entry = self.find(&key);
        // a few times a second is plenty to notice a tweak
        if now - self.checked > 0.2 {
            self.checked = now;
            self.modified = match &entry {
                Some(e) => !self.matches(e),
                None => true,
            };
        }

        let mut pick: Option<Entry> = self.demo.take().and_then(|k| self.find(&k));
        let entries = self.entries();
        let at = entry.as_ref().map(|e| self.key(e)).and_then(|k| entries.iter().position(|x| self.key(x) == k));

        // ‹ name ›
        let p = ui.painter();
        let arrow = Vec2::new(26.0, rect.height());
        let left = Rect::from_min_size(rect.min, arrow);
        let right = Rect::from_min_size(Pos2::new(rect.max.x - arrow.x, rect.min.y), arrow);
        let mid = Rect::from_min_max(Pos2::new(left.max.x, rect.min.y), Pos2::new(right.min.x, rect.max.y));
        for (r, glyph, step) in [(left, "‹", -1i32), (right, "›", 1)] {
            let resp = ui.interact(r, ui.id().with(("preset-step", step)), Sense::click());
            let c = if resp.hovered() { pal.type_ } else { pal.soft() };
            p.text(r.center(), Align2::CENTER_CENTER, glyph, bold(22.0), c);
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                let n = entries.len() as i32;
                let i = match at {
                    Some(i) => (i as i32 + step).rem_euclid(n),
                    None => 0,
                };
                pick = Some(entries[i as usize].clone());
            }
        }
        let name_resp = ui.interact(mid, ui.id().with("preset-name"), Sense::click());
        let hot = name_resp.hovered() || self.open;
        if hot {
            p.rect_filled(mid, mid.height() * 0.5, mix(pal.paper, pal.type_, 0.14));
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let mut shown = Self::show_name(&key).to_string();
        if self.modified {
            shown.push('*');
        }
        let galley = p.layout_no_wrap(shown, bold(15.0), pal.type_);
        let w = galley.size().x;
        let clip = p.with_clip_rect(mid.shrink2(Vec2::new(10.0, 0.0)));
        let x = (mid.center().x - w * 0.5).max(mid.min.x + 10.0);
        clip.galley(Pos2::new(x, mid.center().y - galley.size().y * 0.5), galley, pal.type_);
        if let Some((msg, t)) = &self.note {
            let a = (1.0 - ((now - t) as f32 - 1.6).max(0.0) / 0.6).clamp(0.0, 1.0);
            if a > 0.0 {
                p.text(Pos2::new(mid.center().x, rect.max.y + 12.0), Align2::CENTER_CENTER, msg, sans(12.0), pal.soft().gamma_multiply(a));
                ui.ctx().request_repaint();
            }
        }
        if name_resp.clicked() {
            self.open = !self.open;
            if self.open {
                self.user = preset::list_user(self.effect);
                self.naming = match &entry {
                    Some(Entry::User(i)) => self.user.get(*i).map(|p| p.name.clone()).unwrap_or_default(),
                    _ => String::new(),
                };
            }
        }
        name_resp.on_hover_text("Presets: click for the list, the arrows step through");

        if self.open {
            self.card(ui, rect, setter, current, &key, pal, &mut pick);
        }

        if let Some(e) = pick {
            self.apply(&e, setter);
            if let Ok(mut c) = current.write() {
                *c = self.key(&e);
            }
            self.modified = false;
            self.checked = now;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn card(&mut self, ui: &mut egui::Ui, bar: Rect, setter: &ParamSetter, current: &RwLock<String>, key: &str, pal: &Palette, pick: &mut Option<Entry>) {
        let _ = setter;
        let ink = pal.ink;
        let bone = pal.type_;
        let soft = mix(bone, ink, 0.55);
        let width = 270.0;
        let screen = ui.ctx().screen_rect();
        let x = (bar.center().x - width * 0.5).clamp(screen.min.x + 8.0, screen.max.x - width - 8.0);
        let area = egui::Area::new(ui.id().with("preset-card"))
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::new(x, bar.max.y + 6.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(bone)
                    .corner_radius(14.0)
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(width - 24.0);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let max_h = (screen.max.y - bar.max.y - 120.0).clamp(120.0, 360.0);
                        egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| {
                            let mut item = |ui: &mut egui::Ui, label: &str, k: String, e: Entry, delete: bool| -> bool {
                                let on = k == key;
                                let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::click());
                                let p = ui.painter();
                                if on {
                                    p.rect_filled(r, 13.0, pal.paper);
                                } else if resp.hovered() {
                                    p.rect_filled(r, 13.0, mix(bone, ink, 0.1));
                                }
                                let c = if on { bone } else { ink };
                                p.text(Pos2::new(r.min.x + 12.0, r.center().y), Align2::LEFT_CENTER, label, sans(15.0), c);
                                let mut gone = false;
                                if delete && resp.hovered() {
                                    let xr = Rect::from_center_size(Pos2::new(r.max.x - 14.0, r.center().y), Vec2::splat(20.0));
                                    let over = ui.rect_contains_pointer(xr);
                                    p.text(xr.center(), Align2::CENTER_CENTER, "×", bold(17.0), if over { Color32::from_rgb(200, 40, 50) } else { c });
                                    if over && resp.clicked() {
                                        gone = true;
                                    }
                                }
                                if resp.hovered() {
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                }
                                if resp.clicked() && !gone {
                                    *pick = Some(e);
                                }
                                gone
                            };
                            item(ui, "Init", INIT.into(), Entry::Init, false);
                            let mut tag = "";
                            for (i, f) in self.factory.iter().enumerate() {
                                if f.tag != tag {
                                    tag = f.tag;
                                    ui.add_space(6.0);
                                    ui.label(egui::RichText::new(tag).font(sans(12.0)).color(soft));
                                }
                                item(ui, f.name, f.name.into(), Entry::Factory(i), false);
                            }
                            ui.add_space(6.0);
                            ui.label(egui::RichText::new("Yours").font(sans(12.0)).color(soft));
                            if self.user.is_empty() {
                                ui.label(egui::RichText::new("Save a sound below and it shows up here").font(sans(13.0)).color(soft));
                            }
                            let mut remove = None;
                            for (i, u) in self.user.iter().enumerate() {
                                if item(ui, &u.name, format!("{USER}{}", u.name), Entry::User(i), true) {
                                    remove = Some(u.name.clone());
                                }
                            }
                            if let Some(name) = remove {
                                let _ = preset::delete_user(self.effect, &name);
                                self.user = preset::list_user(self.effect);
                                self.note = Some((format!("Deleted {name}"), ui.input(|i| i.time)));
                            }
                        });
                        ui.add_space(8.0);
                        ui.painter().line_segment(
                            [ui.cursor().min, ui.cursor().min + Vec2::new(ui.available_width(), 0.0)],
                            stroke(1.0, mix(bone, ink, 0.2)),
                        );
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            let field = egui::TextEdit::singleline(&mut self.naming)
                                .hint_text("Name your sound")
                                .font(sans(14.0))
                                .text_color(ink)
                                .background_color(mix(bone, ink, 0.08))
                                .desired_width(ui.available_width() - 64.0);
                            let resp = ui.add(field);
                            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            let (r, save) = ui.allocate_exact_size(Vec2::new(58.0, 26.0), Sense::click());
                            let ok = !self.naming.trim().is_empty();
                            ui.painter().rect_filled(r, 13.0, if ok { pal.paper } else { mix(bone, ink, 0.15) });
                            ui.painter().text(r.center(), Align2::CENTER_CENTER, "Save", bold(14.0), bone);
                            if ok && save.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            }
                            if ok && (save.clicked() || enter) {
                                let snap = self.snapshot(&self.naming);
                                let now = ui.input(|i| i.time);
                                match preset::save_user(self.effect, &snap) {
                                    Ok(_) => {
                                        self.user = preset::list_user(self.effect);
                                        if let Ok(mut c) = current.write() {
                                            *c = format!("{USER}{}", snap.name);
                                        }
                                        self.note = Some((format!("Saved {}", snap.name), now));
                                        self.open = false;
                                    }
                                    Err(e) => self.note = Some((format!("Couldn't save: {e}"), now)),
                                }
                            }
                        });
                    });
            });
        if pick.is_some() {
            self.open = false;
        }
        // a click anywhere else closes it
        let card = area.response.rect;
        if ui.input(|i| i.pointer.any_pressed()) {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                if !card.contains(pos) && !bar.contains(pos) {
                    self.open = false;
                }
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.open = false;
        }
    }
}

/// For tests: every value in `presets` names a parameter of `params` and
/// lands on it (within its range, a choice's index, a switch 0 or 1).
pub fn check(params: &dyn Params, presets: &[Preset]) -> Result<(), String> {
    let map = params.param_map();
    for p in presets {
        for (id, v) in p.values {
            let Some((_, ptr, _)) = map.iter().find(|(k, _, _)| k == id) else {
                return Err(format!("{}: no parameter {id}", p.name));
            };
            // SAFETY: `params` is alive for the whole call
            let back = unsafe { ptr.preview_plain(ptr.preview_normalized(*v)) };
            if (back - v).abs() > 1e-3 * v.abs().max(1.0) {
                return Err(format!("{}: {id} = {v} lands on {back}", p.name));
            }
        }
    }
    Ok(())
}
