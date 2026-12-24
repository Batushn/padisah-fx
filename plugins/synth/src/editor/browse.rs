//! The preset browser: the synth's own presets, the user's, whatever lies
//! in a Serum 2 folder or anywhere else. A click loads. The same page
//! fetches tables, samples and folders when a control asks for one.

use super::kit::{at, fit, fit_left, Kit};
use super::Tab;
use crate::files::{self, Opened};
use crate::names::{NoiseKind, OscKind};
use crate::patch::{Dest, Source};
use crate::spec::{self, n, o, NOISE};
use crate::{library, presets};
use padisah_fx_ui::egui::{self, Align2, CursorIcon, Key, Pos2, Rect, Sense, Vec2};
use padisah_fx_ui::{bold, display, mix, sans, stroke};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// What a control asked the browser to fetch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Want {
    Table(usize),
    Sample(usize),
    Set(usize),
    Noise,
    /// The impulse of a convolver.
    Impulse(u32),
    /// Where Serum 2 keeps its files.
    Folder,
}

impl Want {
    fn title(self) -> String {
        let osc = |i: usize| ["A", "B", "C"][i];
        match self {
            Want::Table(i) => format!("Wavetable for {}", osc(i)),
            Want::Sample(i) => format!("Sample for {}", osc(i)),
            Want::Set(i) => format!("Instrument for {}", osc(i)),
            Want::Noise => "Noise".into(),
            Want::Impulse(_) => "Impulse".into(),
            Want::Folder => "Serum 2 folder".into(),
        }
    }

    /// The part of a Serum folder that has it.
    fn shelf(self) -> &'static str {
        match self {
            Want::Table(_) => "Tables",
            Want::Sample(_) => "Samples",
            Want::Set(_) => "Multisamples",
            Want::Noise => "Noises",
            Want::Impulse(_) => "Impulses",
            Want::Folder => "",
        }
    }

    fn kinds(self) -> &'static [&'static str] {
        match self {
            Want::Set(_) => &["sfz"],
            Want::Folder => &[],
            _ => files::SOUNDS,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
enum Place {
    #[default]
    Factory,
    Yours,
    /// A Serum folder, everything in it at once.
    Serum(PathBuf),
    /// Any folder, one level at a time.
    Dir(PathBuf),
}

#[derive(Clone, Debug, PartialEq)]
enum What {
    Factory(usize),
    File(PathBuf),
    Folder(PathBuf),
}

#[derive(Clone, Debug)]
struct Entry {
    name: String,
    group: String,
    what: What,
}

type Key2 = (Place, Option<&'static str>, Option<Want>);

#[derive(Default)]
pub struct Browser {
    place: Place,
    want: Option<Want>,
    /// The page to go back to.
    back: Tab,
    search: String,
    list: Arc<Vec<Entry>>,
    /// What `list` is a list of.
    has: Option<Key2>,
    /// Being read on another thread.
    coming: Option<(Key2, Arc<Mutex<Option<Vec<Entry>>>>)>,
    /// What was loaded last.
    now: Option<What>,
    /// How far down the list is, and whether to bring `now` into view.
    down: f32,
    reveal: bool,
    /// What a Serum preset has that plays differently here.
    notes: Vec<String>,
    /// The name being typed to save under.
    save: Option<(String, String)>,
    /// The file Delete was pressed for, and when.
    doomed: Option<(PathBuf, f64)>,
}

impl Browser {
    pub fn leave(&mut self) {
        self.want = None;
        self.save = None;
    }

    fn key(&self) -> Key2 {
        (self.place.clone(), None, self.want)
    }

    /// Lists again what is on screen, e.g. after saving.
    fn stale(&mut self) {
        self.has = None;
    }
}

/// All files of some kinds under a folder, grouped by where they sit.
fn deep(root: &Path, kinds: &[&str]) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut todo = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = todo.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                if depth < 8 {
                    todo.push((p, depth + 1));
                }
            } else if files::is_a(&p, kinds) && out.len() < 50_000 {
                let group = dir.strip_prefix(root).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
                out.push(Entry { name: files::title(&p), group, what: What::File(p) });
            }
        }
    }
    out.sort_by_cached_key(|e| (e.group.to_lowercase(), e.name.to_lowercase()));
    out
}

/// One folder: the folders in it, then the files.
fn flat(dir: &Path, kinds: &[&str]) -> Vec<Entry> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if p.is_dir() {
            out.push(Entry { name, group: "Folders".into(), what: What::Folder(p) });
        } else if files::is_a(&p, kinds) {
            out.push(Entry { name: files::title(&p), group: "Files".into(), what: What::File(p) });
        }
    }
    out.sort_by_cached_key(|e| (e.group == "Files", e.name.to_lowercase()));
    out
}

fn read(place: &Place, want: Option<Want>) -> Vec<Entry> {
    let kinds = want.map_or(files::PRESETS, |w| w.kinds());
    match place {
        Place::Factory => presets::list().iter().enumerate().map(|(i, p)| Entry { name: p.name.into(), group: p.group.into(), what: What::Factory(i) }).collect(),
        Place::Yours => files::home().map(|d| deep(&d, kinds)).unwrap_or_default(),
        Place::Serum(root) => deep(&root.join(want.map_or("Presets", |w| w.shelf())), kinds),
        Place::Dir(d) => flat(d, kinds),
    }
}

fn home() -> PathBuf {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default()
}

const ROW: f32 = 25.0;

impl Kit<'_> {
    /// Opens the browser to fetch something for a control.
    pub fn browse_for(&mut self, want: Want) {
        let b = &mut self.s.browser;
        if self.s.tab != Tab::Browse {
            b.back = self.s.tab;
        }
        b.want = Some(want);
        b.search.clear();
        b.place = match library::folders().into_iter().next() {
            Some(f) if want != Want::Folder && f.join(want.shelf()).is_dir() => Place::Serum(f),
            _ => match &b.place {
                Place::Dir(d) => Place::Dir(d.clone()),
                _ => Place::Dir(home()),
            },
        };
        self.s.sheet = None;
        self.s.tab = Tab::Browse;
    }

    pub fn browse(&mut self) {
        self.fetch();
        self.places();
        self.shelf();
        match self.s.browser.want {
            Some(w) => self.wanted(w),
            None => self.about(),
        }
    }

    /// Keeps the list in step with the place.
    fn fetch(&mut self) {
        let b = &mut self.s.browser;
        let key = b.key();
        if let Some((k, slot)) = b.coming.take() {
            let done = slot.lock().unwrap().take();
            match done {
                Some(list) if k == key => {
                    b.list = Arc::new(list);
                    b.has = Some(k);
                }
                None if k == key => b.coming = Some((k, slot)),
                _ => {}
            }
        }
        if b.has.as_ref() == Some(&key) || b.coming.is_some() {
            return;
        }
        if key.0 == Place::Factory {
            b.list = Arc::new(read(&key.0, key.2));
            b.has = Some(key);
            return;
        }
        let slot = Arc::new(Mutex::new(None));
        b.coming = Some((key.clone(), slot.clone()));
        let _ = std::thread::Builder::new().name("padisah-browse".into()).spawn(move || {
            let list = read(&key.0, key.2);
            *slot.lock().unwrap() = Some(list);
        });
    }

    fn places(&mut self) {
        let want = self.s.browser.want;
        let mut list: Vec<(String, Place)> = Vec::new();
        if want.is_none() {
            list.push(("Factory".into(), Place::Factory));
            list.push(("Yours".into(), Place::Yours));
        }
        if want != Some(Want::Folder) {
            for (i, f) in library::folders().into_iter().enumerate() {
                list.push((if i == 0 { "Serum 2".into() } else { format!("Serum 2 ({})", i + 1) }, Place::Serum(f)));
            }
        }
        let home = home();
        for d in ["Downloads", "Documents", "Music", "Desktop"] {
            if home.join(d).is_dir() {
                list.push((d.into(), Place::Dir(home.join(d))));
            }
        }
        list.push(("Home".into(), Place::Dir(home)));
        for root in ["/run/media", "/media", "/Volumes", "C:\\", "D:\\"] {
            if Path::new(root).is_dir() {
                list.push((if root.starts_with('/') { "Drives".into() } else { root.trim_end_matches('\\').into() }, Place::Dir(root.into())));
            }
        }
        let p = self.paint();
        let pal = self.pal;
        for (i, (name, place)) in list.into_iter().enumerate() {
            let r = at(20.0, 60.0 + 30.0 * i as f32, 150.0, 27.0);
            let resp = self.ui.interact(r, self.ui.id().with(("place", i)), Sense::click());
            let on = match (&self.s.browser.place, &place) {
                (Place::Dir(a), Place::Dir(b)) => a == b,
                (a, b) => a == b,
            };
            if on {
                p.rect_filled(r, 13.5, pal.type_);
            } else if resp.hovered() {
                p.rect_filled(r, 13.5, mix(pal.paper, pal.type_, 0.1));
                self.ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            fit_left(&p, Pos2::new(r.min.x + 12.0, r.center().y), &name, 15.0, if on { pal.paper } else { pal.type_ }, 130.0);
            if resp.clicked() {
                self.s.browser.place = place;
                self.s.browser.search.clear();
            }
        }
    }

    /// The entries that match the search, in order.
    fn found(&self) -> Vec<usize> {
        let b = &self.s.browser;
        let words: Vec<String> = b.search.to_lowercase().split_whitespace().map(String::from).collect();
        (0..b.list.len())
            .filter(|i| {
                let e = &b.list[*i];
                words.is_empty() || {
                    let t = format!("{} {}", e.name, e.group).to_lowercase();
                    words.iter().all(|w| t.contains(w))
                }
            })
            .collect()
    }

    fn shelf(&mut self) {
        let pal = self.pal;
        let p = self.paint();
        let left = 186.0;
        let w = 640.0;
        let mut text = std::mem::take(&mut self.s.browser.search);
        self.field("search", at(left, 58.0, 300.0, 28.0), &mut text, "Search");
        self.s.browser.search = text;
        if let Place::Dir(d) = self.s.browser.place.clone() {
            if let Some(up) = d.parent() {
                if self.button("up", at(left + 308.0, 60.0, 40.0, 24.0), "Up", false) {
                    self.s.browser.place = Place::Dir(up.into());
                    self.s.browser.search.clear();
                }
            }
            // the end of a long path says more than its start
            let t = d.to_string_lossy().into_owned();
            let from = t.char_indices().rev().nth(42).map_or(0, |c| c.0);
            let t = if from > 0 { format!("…{}", &t[from..]) } else { t };
            fit(&p, Pos2::new(left + 495.0, 72.0), &t, 12.5, pal.soft(), 270.0, false);
        } else {
            let n = self.found().len();
            self.small(Pos2::new(left + 312.0, 72.0), &if n == 1 { "1 here".to_string() } else { format!("{n} here") });
        }
        let body = at(left, 96.0, w, 508.0);
        let found = self.found();
        if found.is_empty() {
            let b = &self.s.browser;
            let t = if b.coming.is_some() {
                "Looking"
            } else if !b.search.is_empty() {
                "Nothing by that name"
            } else if b.place == Place::Yours {
                "Presets you save show up here"
            } else {
                "Nothing here that the synth can open"
            };
            p.text(Pos2::new(body.center().x, body.min.y + 90.0), Align2::CENTER_CENTER, t, sans(16.0), pal.soft());
            return;
        }
        // headings, and entries two by two
        let list = self.s.browser.list.clone();
        let mut rows: Vec<Result<(usize, Option<usize>), usize>> = Vec::new();
        let mut last: Option<&str> = None;
        for i in found {
            let g = list[i].group.as_str();
            if last != Some(g) {
                last = Some(g);
                if !g.is_empty() {
                    rows.push(Err(i));
                }
                rows.push(Ok((i, None)));
            } else if let Some(Ok((_, b @ None))) = rows.last_mut() {
                *b = Some(i);
            } else {
                rows.push(Ok((i, None)));
            }
        }
        let mut hit: Option<What> = None;
        let now = self.current();
        let mut inner = self.ui.new_child(egui::UiBuilder::new().max_rect(body));
        inner.set_clip_rect(body);
        inner.spacing_mut().item_spacing = Vec2::ZERO;
        let salt = format!("{:?}", self.s.browser.place);
        let mut area = egui::ScrollArea::vertical().id_salt(("browse", salt)).auto_shrink([false, false]);
        if std::mem::take(&mut self.s.browser.reveal) {
            let is = |i: usize| now.as_ref() == Some(&list[i].what);
            if let Some(k) = rows.iter().position(|r| matches!(r, Ok((a, b)) if is(*a) || b.is_some_and(is))) {
                let (y, now) = (k as f32 * ROW, self.s.browser.down);
                if y < now || y + ROW > now + body.height() {
                    area = area.vertical_scroll_offset((y - body.height() * 0.4).max(0.0));
                }
            }
        }
        let shown = area.show_rows(&mut inner, ROW, rows.len(), |ui, range| {
            for row in &rows[range] {
                let (r, _) = ui.allocate_exact_size(Vec2::new(w - 14.0, ROW), Sense::hover());
                let p = ui.painter().clone();
                match row {
                    Err(i) => {
                        fit_left(&p, Pos2::new(r.min.x + 4.0, r.center().y + 2.0), &list[*i].group, 13.0, pal.soft(), r.width());
                    }
                    Ok((a, b)) => {
                        for (k, i) in [Some(*a), *b].into_iter().flatten().enumerate() {
                            let e = &list[i];
                            let c = Rect::from_min_size(r.min + Vec2::new(k as f32 * r.width() * 0.5, 0.5), Vec2::new(r.width() * 0.5 - 4.0, ROW - 1.0));
                            let resp = ui.interact(c, ui.id().with(("entry", i)), Sense::click());
                            let on = now.as_ref() == Some(&e.what);
                            if on {
                                p.rect_filled(c, 12.0, pal.type_);
                            } else if resp.hovered() {
                                p.rect_filled(c, 12.0, mix(pal.paper, pal.type_, 0.1));
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            }
                            let col = if on { pal.paper } else { pal.type_ };
                            let folder = matches!(e.what, What::Folder(_));
                            let x = c.min.x + if folder { 30.0 } else { 12.0 };
                            if folder {
                                let f = Rect::from_min_size(Pos2::new(c.min.x + 11.0, c.center().y - 4.5), Vec2::new(13.0, 10.0));
                                p.rect_filled(f, 2.0, col);
                                p.rect_filled(Rect::from_min_size(f.min - Vec2::new(0.0, 2.5), Vec2::new(6.0, 4.0)), 1.0, col);
                            }
                            fit_left(&p, Pos2::new(x, c.center().y), &e.name, 14.5, col, c.max.x - x - 8.0);
                            if resp.clicked() {
                                hit = Some(e.what.clone());
                            }
                        }
                    }
                }
            }
        });
        self.s.browser.down = shown.state.offset.y;
        if let Some(w) = hit {
            self.take_entry(w);
        }
        // the arrow keys walk through the presets
        if self.s.browser.want.is_none() && !self.ui.ctx().wants_keyboard_input() {
            let d = self.ui.input(|i| i.key_pressed(Key::ArrowDown) as i32 - i.key_pressed(Key::ArrowUp) as i32);
            if d != 0 {
                self.step_preset(d);
            }
        }
    }

    /// What is playing, also when the host brought it back.
    fn current(&self) -> Option<What> {
        let named = || presets::list().iter().position(|f| f.name == self.patch.name).map(What::Factory);
        self.s.browser.now.clone().or_else(named)
    }

    fn take_entry(&mut self, w: What) {
        match &w {
            What::Factory(i) => {
                let p = presets::list()[*i].patch();
                self.s.browser.notes.clear();
                self.s.browser.now = Some(w);
                self.load(p);
            }
            What::Folder(d) => {
                self.s.browser.place = Place::Dir(d.clone());
                self.s.browser.search.clear();
            }
            What::File(path) => match self.s.browser.want {
                Some(want) => {
                    match files::open(path) {
                        Ok(x) => self.give(want, x),
                        Err(e) => self.say(e),
                    }
                    self.s.browser.now = Some(w);
                }
                None => self.open_file(&path.clone(), None),
            },
        }
    }

    /// The preset before or after this one.
    pub fn step_preset(&mut self, d: i32) {
        let b = &self.s.browser;
        let mut order = if b.want.is_none() && b.has.as_ref().is_some_and(|h| h.2.is_none()) { self.found() } else { Vec::new() };
        order.retain(|i| !matches!(self.s.browser.list[*i].what, What::Folder(_)));
        if order.is_empty() {
            let b = &mut self.s.browser;
            b.list = Arc::new(read(&Place::Factory, None));
            b.has = Some((Place::Factory, None, None));
            if b.want.is_none() {
                b.place = Place::Factory;
                b.search.clear();
            }
            order = (0..b.list.len()).collect();
        }
        if order.is_empty() {
            return;
        }
        let now = self.current();
        let b = &self.s.browser;
        let at = now.and_then(|n| order.iter().position(|i| b.list[*i].what == n));
        let next = match at {
            Some(k) => (k as i32 + d).rem_euclid(order.len() as i32) as usize,
            None if d > 0 => 0,
            None => order.len() - 1,
        };
        let w = b.list[order[next]].what.clone();
        self.s.browser.reveal = true;
        self.take_entry(w);
    }

    // ------------------------------------------------------------ opening

    /// Opens any file or folder, dropped at `pos` or named otherwise.
    pub fn open_file(&mut self, path: &Path, pos: Option<Pos2>) {
        let osc = pos.filter(|q| self.s.tab == Tab::Sound && (52.0..348.0).contains(&q.y)).map(|q| ((q.x - 18.0) / 304.0) as usize).filter(|i| *i < 3);
        match files::open(path) {
            Err(e) => self.say(e),
            Ok(Opened::Preset(p, notes)) => {
                self.s.browser.now = Some(What::File(path.into()));
                self.s.browser.notes = notes;
                let name = p.name.clone();
                self.load(*p);
                self.say(format!("{name} is loaded."));
            }
            Ok(Opened::Folder(f)) => {
                self.s.browser.stale();
                self.p.link.mark_stale();
                self.say(format!("Tables and samples now come from {}.", f.display()));
            }
            Ok(x) => {
                let noise = pos.is_some_and(|q| self.s.tab == Tab::Sound && q.x > 928.0 && (52.0..200.0).contains(&q.y));
                let i = osc.unwrap_or(0);
                let want = match &x {
                    Opened::Set(_) => Want::Set(i),
                    _ if noise => Want::Noise,
                    Opened::Sound(_, true) => Want::Table(i),
                    _ => Want::Sample(i),
                };
                self.give(want, x);
            }
        }
    }

    /// Hands an opened file to the control that asked.
    fn give(&mut self, want: Want, x: Opened) {
        let kind = |i: usize| spec::osc(i, o::KIND);
        let play = |k: &Self, i: usize, to: OscKind| {
            k.put_param(kind(i), to.index() as f32);
            k.put_param(spec::osc(i, o::ON), 1.0);
        };
        match (want, x) {
            (Want::Table(i), Opened::Sound(s, _)) => {
                let t = s.title();
                self.edit(|p| p.waves[i] = s);
                play(self, i, OscKind::Wavetable);
                self.say(format!("Oscillator {} plays {t}.", ["A", "B", "C"][i]));
            }
            (Want::Sample(i), Opened::Sound(s, _)) => {
                let t = s.title();
                self.edit(|p| p.samples[i] = s);
                let now = OscKind::at(self.val(kind(i)));
                play(self, i, if matches!(now, OscKind::Granular | OscKind::Spectral) { now } else { OscKind::Sample });
                self.say(format!("Oscillator {} plays {t}.", ["A", "B", "C"][i]));
            }
            (Want::Set(i), Opened::Set(m)) => {
                let t = Source::named(m.path.clone()).title();
                self.edit(|p| p.multis[i] = m);
                play(self, i, OscKind::Multisample);
                self.say(format!("Oscillator {} plays {t}.", ["A", "B", "C"][i]));
            }
            (Want::Noise, Opened::Sound(s, _)) => {
                self.edit(|p| p.noise = s);
                self.put(Dest::Param(NOISE + n::KIND), NoiseKind::Sample.index() as f32);
                self.put(Dest::Param(NOISE + n::ON), 1.0);
            }
            (Want::Impulse(uid), Opened::Sound(s, _)) => {
                self.edit(|p| {
                    if let Some(m) = p.module_mut(uid) {
                        m.impulse = s;
                    }
                });
            }
            _ => self.say("That kind of file doesn't fit here."),
        }
    }

    // ---------------------------------------------------------- the right

    fn wanted(&mut self, w: Want) {
        let b = at(846.0, 56.0, 334.0, 548.0);
        self.panel(b);
        let pal = self.pal;
        let p = self.paint();
        let x = b.min.x + 20.0;
        fit_left_big(&p, Pos2::new(x, b.min.y + 34.0), &w.title(), 28.0, pal.type_, b.width() - 40.0);
        let text = match w {
            Want::Table(_) => "A wavetable: WAV, FLAC or AIFF, 2048 samples a frame. Files made for Serum say how long their frames are. Click one to hear it right away.",
            Want::Sample(_) => "Any recording: WAV, FLAC or AIFF. Short ones are kept inside the preset, long ones stay where they are.",
            Want::Set(_) => "An SFZ file with its samples beside it.",
            Want::Noise => "A recording to loop as noise.",
            Want::Impulse(_) => "The recording of a room, or of anything else worth playing through.",
            Want::Folder => "Go to the folder Serum 2 keeps its files in, usually Documents, Xfer, Serum 2 Presets. It has Presets, Tables and Noises inside. The synth reads its tables and samples from there, so Serum presets sound the way they were made.",
        };
        let g = p.layout(text.into(), sans(14.5), pal.type_, b.width() - 40.0);
        let mut y = b.min.y + 62.0 + g.size().y;
        p.galley(Pos2::new(x, b.min.y + 62.0), g, pal.type_);
        y += 18.0;
        if w == Want::Folder {
            if let Place::Dir(d) = self.s.browser.place.clone() {
                if self.button("use-folder", at(x, y, 150.0, 30.0), "Use this folder", true) {
                    match library::add_folder(&d) {
                        Ok(f) => {
                            self.p.link.mark_stale();
                            self.s.browser.want = None;
                            self.s.browser.place = Place::Serum(f);
                            self.say("Serum's tables and samples are in use.");
                        }
                        Err(e) => self.say(e),
                    }
                }
            }
        }
        if self.button("done-want", at(x + if w == Want::Folder { 160.0 } else { 0.0 }, y, 80.0, 30.0), if w == Want::Folder { "Back" } else { "Done" }, w != Want::Folder) {
            let back = self.s.browser.back;
            self.s.browser.leave();
            if w != Want::Folder {
                self.s.tab = back;
            }
        }
    }

    fn about(&mut self) {
        let b = at(846.0, 56.0, 334.0, 548.0);
        self.panel(b);
        let pal = self.pal;
        let p = self.paint();
        let (x, w) = (b.min.x + 20.0, b.width() - 40.0);
        let patch = self.patch.clone();
        fit_left_big(&p, Pos2::new(x, b.min.y + 34.0), &patch.name, 30.0, pal.type_, w);
        let mut y = b.min.y + 60.0;
        let say = |text: &str, size: f32, col: egui::Color32, heavy: bool, y: &mut f32, most: f32| {
            let g = p.layout(text.into(), if heavy { bold(size) } else { sans(size) }, col, w);
            let h = g.size().y.min(most);
            p.with_clip_rect(Rect::from_min_size(Pos2::new(x, *y), Vec2::new(w, h))).galley(Pos2::new(x, *y), g, col);
            *y += h + 6.0;
        };
        if !patch.author.is_empty() {
            say(&format!("by {}", patch.author), 14.5, pal.type_, true, &mut y, 20.0);
        }
        if !patch.tags.is_empty() {
            say(&patch.tags.join(", "), 13.0, pal.soft(), false, &mut y, 34.0);
        }
        if !patch.about.is_empty() {
            say(&patch.about, 14.0, pal.type_, false, &mut y, 90.0);
        }
        let missing = self.live.missing.clone();
        if !missing.is_empty() {
            y += 8.0;
            say(if library::folders().is_empty() { "It plays files that came with Serum 2" } else { "These files weren't found" }, 15.0, pal.type_, true, &mut y, 40.0);
            for m in missing.iter().take(6) {
                say(&Source::named(m.clone()).title(), 13.0, pal.type_, false, &mut y, 18.0);
                y -= 3.0;
            }
            if missing.len() > 6 {
                say(&format!("and {} more", missing.len() - 6), 13.0, pal.soft(), false, &mut y, 18.0);
            }
            say("Close relatives made by this synth play in their place. With Serum's own folder at hand it uses the real ones.", 13.0, pal.soft(), false, &mut y, 70.0);
        }
        let notes = self.s.browser.notes.clone();
        if !notes.is_empty() {
            y += 6.0;
            say("Plays differently here", 15.0, pal.type_, true, &mut y, 20.0);
            for n in notes.iter().take(4) {
                say(n, 13.0, pal.soft(), false, &mut y, 36.0);
            }
        }
        let foot = b.max.y - 96.0;
        if self.button("serum-folder", at(x, foot - 8.0, 176.0, 28.0), if library::folders().is_empty() { "Show me Serum's folder" } else { "Another Serum folder" }, !missing.is_empty()) {
            self.browse_for(Want::Folder);
            return;
        }
        p.line_segment([Pos2::new(x, foot + 34.0), Pos2::new(x + w, foot + 34.0)], stroke(1.2, pal.faint()));

        // saving
        // what is typed stays until the preset changes: the click on Save takes
        // the keyboard away from the line first
        let typed = self.s.browser.save.take().filter(|(of, _)| *of == patch.name).map(|t| t.1);
        let mut name = typed.unwrap_or_else(|| patch.name.clone());
        let r = self.field("save-name", at(x, foot + 48.0, w - 76.0, 30.0), &mut name, "Name");
        let enter = r.lost_focus() && self.ui.input(|i| i.key_pressed(Key::Enter));
        let save = self.button("save", at(x + w - 68.0, foot + 48.0, 68.0, 30.0), "Save", true);
        if r.has_focus() || name != patch.name {
            self.s.browser.save = Some((patch.name.clone(), name.clone()));
        }
        if (save || enter) && !name.trim().is_empty() {
            let mut now = self.p.patch();
            now.name = name.trim().to_string();
            match files::save(&now) {
                Ok(path) => {
                    let n = now.name.clone();
                    self.p.link.note(|p| p.name = n);
                    self.say(format!("Saved as {}.", now.name));
                    self.s.browser.now = Some(What::File(path));
                    self.s.browser.place = Place::Yours;
                    self.s.browser.search.clear();
                    self.s.browser.stale();
                }
                Err(e) => self.say(format!("It couldn't be saved: {e}")),
            }
        }
        // only the user's own files can go
        if let (Some(What::File(f)), Some(h)) = (self.s.browser.now.clone(), files::home()) {
            if f.starts_with(&h) {
                let sure = self.s.browser.doomed.as_ref().is_some_and(|(p, t)| *p == f && self.now - t < 3.0);
                if self.button("delete", at(b.max.x - 90.0, foot - 8.0, 70.0, 28.0), if sure { "Really?" } else { "Delete" }, sure) {
                    if sure {
                        match std::fs::remove_file(&f) {
                            Ok(()) => self.say(format!("{} is deleted.", files::title(&f))),
                            Err(e) => self.say(e.to_string()),
                        }
                        self.s.browser.doomed = None;
                        self.s.browser.now = None;
                        self.s.browser.stale();
                    } else {
                        self.s.browser.doomed = Some((f, self.now));
                    }
                }
            }
        }
    }
}

/// A poster-sized line that shrinks to fit.
fn fit_left_big(p: &egui::Painter, left: Pos2, text: &str, size: f32, col: egui::Color32, w: f32) {
    let g = p.layout_no_wrap(text.into(), display(size), col);
    let g = if g.size().x > w { p.layout_no_wrap(text.into(), display((size * w / g.size().x).max(13.0)), col) } else { g };
    p.with_clip_rect(Rect::from_min_size(Pos2::new(left.x, left.y - size), Vec2::new(w, size * 2.0))).galley(Pos2::new(left.x, left.y - g.size().y * 0.5), g, col);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_list_in_order() {
        let dir = std::env::temp_dir().join(format!("padisah-synth-browse-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Bass/Deep")).unwrap();
        for f in ["b.json", "A.SerumPreset", "Bass/z.serumpreset", "Bass/Deep/y.json", "notes.txt", ".hidden.json"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        let names = |v: Vec<Entry>| v.into_iter().map(|e| format!("{}/{}", e.group, e.name)).collect::<Vec<_>>();
        assert_eq!(names(flat(&dir, files::PRESETS)), ["Folders/Bass", "Files/A", "Files/b"]);
        let all = names(deep(&dir, files::PRESETS));
        assert!(all.contains(&"Bass/Deep/y".to_string()) && all.contains(&"Bass/z".to_string()) && !all.iter().any(|n| n.contains("notes")), "{all:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
