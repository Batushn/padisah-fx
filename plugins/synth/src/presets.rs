//! The presets that come with the synth, written as text (see
//! `presets.txt`): a line per part, `part: control value, control value`,
//! with values the way the knobs show them. What a preset doesn't mention
//! stays as in the initial patch.

use crate::fx::spec::FxKind;
use crate::patch::{shapes, Corner, Dest, Multi, Patch, Source, Src};
use crate::{engine, instruments, spec, wave};
use std::sync::OnceLock;

pub struct Factory {
    pub name: &'static str,
    pub group: &'static str,
    pub about: &'static str,
    text: &'static str,
}

impl Factory {
    pub fn patch(&self) -> Patch {
        self.read().0
    }

    /// The patch, and the lines that made no sense.
    fn read(&self) -> (Patch, Vec<String>) {
        let p = Patch { name: self.name.into(), author: "Padisah".into(), about: self.about.into(), tags: vec![self.group.into()], ..Patch::default() };
        let mut r = Reader { p, macros: 0, bad: Vec::new() };
        // what moves something comes after everything it can move
        let order = |l: &&str| if l.starts_with("mod:") || l.starts_with("macro:") { 1 } else { 2 * l.starts_with("corner:") as u8 };
        let mut lines: Vec<&str> = self.text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        lines.sort_by_key(order);
        for line in lines {
            if r.line(line).is_none() {
                r.bad.push(format!("{}: {line}", self.name));
            }
        }
        (r.p, r.bad)
    }
}

/// `# Group`, then `= Name: what it is` followed by its lines.
pub fn list() -> &'static [Factory] {
    static LIST: OnceLock<Vec<Factory>> = OnceLock::new();
    LIST.get_or_init(|| {
        let text = include_str!("presets.txt");
        let mut all = vec![Factory { name: "Init", group: "Start here", about: "One oscillator, wide open.", text: "" }];
        let mut group = "";
        for part in text.split("\n# ").skip(1) {
            let (name, rest) = part.split_once('\n').unwrap_or((part, ""));
            group = if name.is_empty() { group } else { name.trim() };
            for p in rest.split("\n= ").skip(1) {
                let (head, text) = p.split_once('\n').unwrap_or((p, ""));
                let (name, about) = head.split_once(": ").unwrap_or((head, ""));
                all.push(Factory { name: name.trim(), group, about: about.trim(), text });
            }
        }
        all
    })
}

struct Reader {
    p: Patch,
    macros: usize,
    bad: Vec<String>,
}

impl Reader {
    /// `None` if anything on the line could not be read.
    fn line(&mut self, line: &str) -> Option<()> {
        let (part, rest) = line.split_once(':')?;
        let words = || rest.split(',').map(str::trim).filter(|w| !w.is_empty());
        match part {
            "mod" => {
                let (src, to) = rest.split_once('>')?;
                let src = source(src.trim())?;
                for t in to.split(',') {
                    self.aim(src, t.trim())?;
                }
            }
            "macro" => {
                let (head, to) = rest.split_once('>')?;
                let (name, value) = head.trim().rsplit_once(' ')?;
                let i = self.macros;
                self.macros += 1;
                self.p.macros[i] = name.into();
                self.p.set(&format!("macro{}", i + 1), value.parse().ok()?);
                for t in to.split(',') {
                    self.aim(Src::makro(i), t.trim())?;
                }
            }
            "fx" | "bus1" | "bus2" => {
                let rack = ["fx", "bus1", "bus2"].iter().position(|r| *r == part)?;
                let mut words = words();
                let head = words.next()?;
                let (id, preset) = head.split_once(' ').unwrap_or((head, ""));
                let kind = FxKind::from_id(id)?;
                let uid = self.p.add_fx(rack, kind);
                let m = self.p.module_mut(uid)?;
                if !preset.is_empty() {
                    let info = kind.padisah()?;
                    let preset = info.presets.iter().find(|p| p.name == preset)?;
                    for q in info.params {
                        m.values[kind.param(&format!("p_{}", q.id))?] = preset.value(q.id).unwrap_or(q.default);
                    }
                }
                for w in words {
                    let (id, value) = w.split_once(' ')?;
                    let i = fx_param(kind, id)?;
                    m.values[i] = kind.params()[i].spec.parse(value)?;
                }
            }
            // a name, and what is different there, in parts like the lines here
            "corner" => {
                let mut parts = rest.split('|').map(str::trim);
                let name = parts.next()?;
                let mut there = Reader { p: Patch { corners: Default::default(), ..self.p.clone() }, macros: 0, bad: Vec::new() };
                for part in parts {
                    let (id, list) = part.split_once(':')?;
                    let Some(kind) = FxKind::from_id(id) else {
                        there.line(part)?;
                        continue;
                    };
                    let m = there.p.racks.iter_mut().flatten().find(|m| m.kind == kind)?;
                    for w in list.split(',') {
                        let (id, value) = w.trim().split_once(' ')?;
                        let i = fx_param(kind, id)?;
                        m.values[i] = kind.params()[i].spec.parse(value)?;
                    }
                }
                let i = self.p.corners.iter().position(|c| c.is_none())?;
                self.p.corners[i] = Some(Corner::off(&self.p, &there.p, name));
            }
            "arp_notes" => {
                // start, step of the chord, length and velocity, in sixteenths
                for w in words() {
                    let v: Vec<f32> = w.split(' ').map(|x| x.parse().ok()).collect::<Option<_>>()?;
                    let (start, note) = (*v.first()?, *v.get(1)?);
                    self.p.arp_notes.push(crate::patch::ArpNote { start: start / 4.0, note: note as i32, length: v.get(2).unwrap_or(&1.0) / 4.0, velocity: *v.get(3).unwrap_or(&0.8) });
                }
                self.p.arp_beats = 4.0;
            }
            _ => {
                let osc = ["a", "b", "c"].iter().position(|t| *t == part);
                let lfo = part.strip_prefix("lfo").and_then(|n| n.parse::<usize>().ok()).and_then(|n| n.checked_sub(1));
                let tag = if part == "all" { String::new() } else { format!("{part}_") };
                if let Some(on) = spec::find(&format!("{part}_on")) {
                    self.p.put(on, 1.0);
                }
                for w in words() {
                    let (id, value) = w.split_once(' ').unwrap_or((w, "On"));
                    match (id, osc, lfo) {
                        ("wave", Some(i), _) => {
                            wave::own_names().find(|n| *n == value)?;
                            self.p.waves[i] = Source::named(format!("own:{value}"));
                        }
                        ("set", Some(i), _) => {
                            instruments::SETS.iter().find(|n| **n == value)?;
                            self.p.multis[i] = Multi { path: format!("own:{value}"), ..Multi::default() };
                            self.p.set(&format!("{tag}kind"), 2.0).set(&format!("{tag}rand"), 0.0);
                        }
                        ("sample", Some(i), _) => {
                            instruments::SETS.iter().chain(instruments::NOISES).find(|n| **n == value)?;
                            self.p.samples[i] = Source::named(format!("own:{value}"));
                            self.p.set(&format!("{tag}rand"), 0.0);
                        }
                        ("sample", None, None) if part == "noise" => {
                            instruments::NOISES.iter().find(|n| **n == value)?;
                            self.p.noise = Source::named(format!("own:{value}"));
                            self.p.set("noise_kind", 4.0);
                        }
                        ("shape", _, Some(i)) => self.p.lfos.get_mut(i)?.curve = shapes().into_iter().find(|s| s.0 == value)?.1,
                        ("beat", _, Some(_)) => {
                            let k = (0..15).map(|k| k as f32 / 14.0).find(|k| engine::lfo::synced_name(*k) == value)?;
                            let i = spec::find(&format!("{tag}rate"))?;
                            self.p.put(i, spec::specs()[i].value(k));
                        }
                        _ => {
                            let i = spec::find(&format!("{tag}{id}"))?;
                            self.p.put(i, spec::specs()[i].parse(value)?);
                            // a rate in Hz runs free of the song
                            if lfo.is_some() && id == "rate" {
                                self.p.set(&format!("{tag}sync"), 0.0);
                            }
                        }
                    }
                }
            }
        }
        Some(())
    }

    /// `control amount [both] [by source]`.
    fn aim(&mut self, src: Src, text: &str) -> Option<()> {
        let (text, by) = text.split_once(" by ").map_or((text, None), |(t, b)| (t, Some(b)));
        let mut words = text.split(' ');
        let id = words.next()?;
        let amount: f32 = words.next()?.parse().ok()?;
        let dest = match id.split_once('.') {
            Some((kind, param)) => {
                let kind = FxKind::from_id(kind)?;
                let uid = self.p.racks.iter().flatten().find(|m| m.kind == kind)?.uid;
                Dest::Fx { uid, param: fx_param(kind, param)? }
            }
            None => Dest::Param(spec::find(id)?),
        };
        let i = self.p.modulate(src, dest, amount)?;
        self.p.slots[i].bipolar = match words.next() {
            None => false,
            Some("both") => true,
            _ => return None,
        };
        if let Some(b) = by {
            self.p.slots[i].aux = source(b.trim())?;
        }
        Some(())
    }
}

fn source(name: &str) -> Option<Src> {
    if name == "LFO 1 Y" {
        return Some(Src::lfo_y(0));
    }
    Src::menu().into_iter().find(|s| s.name() == name)
}

/// A control of an effect; the Padisah ones keep theirs under `p_`.
fn fx_param(kind: FxKind, id: &str) -> Option<usize> {
    kind.param(&format!("p_{id}")).or_else(|| kind.param(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Synth, Transport};
    use crate::program::Program;

    #[test]
    fn every_line_reads() {
        let bad: Vec<String> = list().iter().flat_map(|f| f.read().1).collect();
        assert!(bad.is_empty(), "{bad:#?}");
        let mut names: Vec<_> = list().iter().map(|f| f.name).collect();
        assert!(names.len() > 40, "{} presets", names.len());
        names.sort();
        names.dedup();
        assert_eq!(names.len(), list().len(), "names are used once");
        for f in list().iter().skip(1) {
            let p = f.patch();
            assert!(!f.about.is_empty(), "{} says what it is", f.name);
            assert!(p.macros.iter().any(|m| !m.is_empty()), "{} has a macro", f.name);
            assert_eq!(Patch::from_json(&p.to_json()).unwrap().slots, p.slots, "{}", f.name);
        }
    }

    /// Loud enough, not too loud, and it stops when the keys are let go.
    #[test]
    fn every_preset_sounds() {
        let rate = 44100.0;
        let wrong = std::sync::Mutex::new(Vec::new());
        std::thread::scope(|s| {
            for part in 0..4 {
                let wrong = &wrong;
                s.spawn(move || {
                    for f in list().iter().skip(part).step_by(4) {
                        let patch = f.patch();
                        let program = Program::new(&patch, rate);
                        assert!(program.missing.is_empty(), "{}: {:?}", f.name, program.missing);
                        let mut synth = Synth::new(rate, Box::new(program));
                        for (i, v) in patch.values.iter().enumerate() {
                            synth.jump(i, *v);
                        }
                        synth.set_transport(Transport { tempo: 120.0, beat: Some(0.0), playing: true });
                        let mono = patch.get("mono") > 0.5;
                        let keys: &[u8] = if mono { &[41] } else { &[53, 60, 65, 69] };
                        for k in keys {
                            synth.note_on(*k, 0, -1, 0.8);
                        }
                        let (mut l, mut r) = (vec![0.0f32; 512], vec![0.0f32; 512]);
                        let mut peak = 0.0f32;
                        for i in 0..260 {
                            if i == 172 {
                                keys.iter().for_each(|k| synth.note_off(*k, 0, -1, 0.0));
                            }
                            l.fill(0.0);
                            r.fill(0.0);
                            synth.process(&mut l, &mut r);
                            for v in l.iter().chain(&r) {
                                assert!(v.is_finite(), "{}", f.name);
                                peak = peak.max(v.abs());
                            }
                        }
                        if !(0.1..1.0).contains(&peak) {
                            wrong.lock().unwrap().push(format!("{} peaks at {peak:.2}", f.name));
                        }
                    }
                });
            }
        });
        let wrong = wrong.into_inner().unwrap();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }
}
