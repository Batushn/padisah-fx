//! The presets that come with the synth, written as code: each starts from
//! the initial patch and turns what it needs.

use crate::patch::Patch;

pub struct Factory {
    pub name: &'static str,
    pub group: &'static str,
    pub about: &'static str,
    make: fn(&mut Patch),
}

impl Factory {
    pub fn patch(&self) -> Patch {
        let mut p = Patch { name: self.name.into(), author: "Padisah".into(), about: self.about.into(), tags: vec![self.group.into()], ..Patch::default() };
        (self.make)(&mut p);
        p
    }
}

pub fn list() -> &'static [Factory] {
    &[Factory { name: "Init", group: "Start here", about: "One oscillator, wide open.", make: |_| {} }]
}
