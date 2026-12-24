//! What the editor, the host and the sound engine share: the patch, the way
//! a new program gets to the audio thread, and what the engine shows.
//!
//! Turning a knob goes straight through as a parameter. Everything else (a
//! table, a new effect, a line of the matrix) edits the patch here; a worker
//! thread turns it into a [`Program`] and leaves it for the engine to pick
//! up between two blocks.

use crate::engine::Glimpse;
use crate::patch::Patch;
use crate::program::{Knobs, Program};
use crate::sample::{MultiSet, Sample};
use crate::spec::{self, LFOS, OSCS};
use crate::wave::Wavetable;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::Duration;

/// A program on its way to the audio thread.
pub struct Next {
    pub program: Box<Program>,
    /// All knobs at once, when another preset is loaded.
    pub values: Option<Vec<f32>>,
}

/// The parts of the running program the editor draws and turns.
#[derive(Default)]
pub struct Live {
    pub tables: [Option<Arc<Wavetable>>; OSCS],
    pub samples: [Option<Arc<Sample>>; OSCS],
    pub sets: [Option<Arc<MultiSet>>; OSCS],
    pub noise: Option<Arc<Sample>>,
    pub knobs: Vec<(u32, Arc<Knobs>)>,
    /// What the matrix moves, in the order of [`Seen::moved`] and
    /// [`Seen::fx_moved`].
    pub targets: Vec<usize>,
    pub fx_targets: Vec<(u32, usize)>,
    pub missing: Vec<String>,
}

impl Live {
    fn of(p: &Program) -> Self {
        Self {
            tables: std::array::from_fn(|i| Some(p.oscs[i].table.clone())),
            samples: std::array::from_fn(|i| p.oscs[i].sample.clone()),
            sets: std::array::from_fn(|i| p.oscs[i].set.clone()),
            noise: p.noise.clone(),
            knobs: p.racks.iter().flatten().map(|m| (m.uid, m.knobs.clone())).collect(),
            targets: p.targets.clone(),
            fx_targets: p.fx_targets.iter().map(|t| (p.racks[t.rack][t.module].uid, t.param)).collect(),
            missing: p.missing.clone(),
        }
    }
}

/// Numbers the audio thread leaves for the editor.
pub struct Seen {
    pub voices: AtomicU32,
    lfo: [AtomicU32; LFOS],
    osc: [AtomicU32; OSCS],
    amp: AtomicU32,
    peak: [AtomicU32; 2],
    pure: [AtomicU32; 12],
    drift: [AtomicU32; 8],
    polish: [AtomicU32; 3],
    tempo: AtomicU32,
    /// Knob positions after modulation, by [`Live::targets`].
    pub moved: Vec<AtomicU32>,
    pub fx_moved: Vec<AtomicU32>,
    /// The last few thousand output samples, mono.
    scope: Vec<AtomicU32>,
    at: AtomicU32,
    /// Hz of the newest note, to hold the scope still.
    pub pitch: AtomicU32,
    /// Keys held by the host.
    pub held: [AtomicU8; 128],
}

pub const SCOPE: usize = 4096;

fn zeros(n: usize) -> Vec<AtomicU32> {
    (0..n).map(|_| AtomicU32::new(0)).collect()
}

fn put(a: &AtomicU32, v: f32) {
    a.store(v.to_bits(), Relaxed);
}

pub fn take(a: &AtomicU32) -> f32 {
    f32::from_bits(a.load(Relaxed))
}

impl Seen {
    fn new() -> Self {
        Self {
            voices: AtomicU32::new(0),
            lfo: Default::default(),
            osc: Default::default(),
            amp: AtomicU32::new(0),
            peak: Default::default(),
            pure: Default::default(),
            drift: Default::default(),
            polish: Default::default(),
            tempo: AtomicU32::new(120f32.to_bits()),
            moved: zeros(spec::SLOTS),
            fx_moved: zeros(spec::SLOTS),
            scope: zeros(SCOPE),
            at: AtomicU32::new(0),
            pitch: AtomicU32::new(0),
            held: [const { AtomicU8::new(0) }; 128],
        }
    }

    pub fn show(&self, g: &Glimpse) {
        self.voices.store(g.voices as u32, Relaxed);
        for (a, v) in self.lfo.iter().zip(g.lfo) {
            put(a, v);
        }
        for (a, v) in self.osc.iter().zip(g.osc) {
            put(a, v);
        }
        put(&self.amp, g.amp);
        put(&self.tempo, g.tempo);
        // no number means the note isn't there
        self.pure.iter().zip(g.pure).for_each(|(a, v)| put(a, v.unwrap_or(f32::NAN)));
        self.drift.iter().zip(g.drift).for_each(|(a, v)| put(a, v));
        self.polish.iter().zip(g.polish).for_each(|(a, v)| put(a, v));
        for (a, v) in self.peak.iter().zip(g.peak) {
            if v > take(a) {
                put(a, v);
            }
        }
    }

    pub fn write_scope(&self, l: &[f32], r: &[f32]) {
        let mut at = self.at.load(Relaxed) as usize;
        for (l, r) in l.iter().zip(r) {
            put(&self.scope[at & (SCOPE - 1)], 0.5 * (l + r));
            at += 1;
        }
        self.at.store((at & (SCOPE - 1)) as u32, Relaxed);
    }

    /// The output, oldest sample first.
    pub fn scope(&self, out: &mut Vec<f32>) {
        out.clear();
        let at = self.at.load(Relaxed) as usize;
        out.extend((0..SCOPE).map(|i| take(&self.scope[(at + i) & (SCOPE - 1)])));
    }

    /// Peaks since the last call, and the rest as it is.
    pub fn glimpse(&self) -> Glimpse {
        Glimpse {
            voices: self.voices.load(Relaxed) as usize,
            lfo: std::array::from_fn(|i| take(&self.lfo[i])),
            osc: std::array::from_fn(|i| take(&self.osc[i])),
            amp: take(&self.amp),
            pure: std::array::from_fn(|i| Some(take(&self.pure[i])).filter(|v| !v.is_nan() && self.voices.load(Relaxed) > 0)),
            drift: std::array::from_fn(|i| take(&self.drift[i])),
            polish: std::array::from_fn(|i| take(&self.polish[i])),
            tempo: take(&self.tempo),
            peak: std::array::from_fn(|i| f32::from_bits(self.peak[i].swap(0, Relaxed))),
        }
    }
}

pub struct Link {
    patch: Mutex<Patch>,
    /// Where the knobs are, as the audio thread last saw them. The ones in
    /// `patch` are only what it was loaded with.
    values: Vec<AtomicU32>,
    /// Counts edits, so the editor knows when to look again.
    revision: AtomicU64,
    next: Mutex<Option<Next>>,
    trash: Mutex<Vec<(Box<Program>, Option<Vec<f32>>)>>,
    live: Mutex<Arc<Live>>,
    pub live_revision: AtomicU64,
    stale: AtomicBool,
    fresh: AtomicBool,
    /// Another preset is on its way; until it is here the knobs of the host
    /// may already be the new ones.
    pub loading: AtomicBool,
    rate: AtomicU32,
    /// Velocities of the editor's keyboard, 0 up.
    pub keys: [AtomicU8; 128],
    /// The wheels, moved by the host and by the editor.
    bend: AtomicU32,
    wheel: AtomicU32,
    pub seen: Seen,
    /// Asks the engine to let go of everything.
    pub panic: AtomicBool,
    /// Voices at four times the host's rate instead of two. A choice about
    /// this computer, so presets leave it alone.
    pub fine: AtomicBool,
    worker: OnceLock<std::thread::Thread>,
}

impl Default for Link {
    fn default() -> Self {
        Self {
            patch: Mutex::new(Patch::default()),
            values: spec::defaults().into_iter().map(|v| AtomicU32::new(v.to_bits())).collect(),
            revision: AtomicU64::new(1),
            next: Mutex::new(None),
            trash: Mutex::new(Vec::with_capacity(16)),
            live: Mutex::new(Arc::new(Live::default())),
            live_revision: AtomicU64::new(0),
            stale: AtomicBool::new(false),
            fresh: AtomicBool::new(false),
            loading: AtomicBool::new(false),
            rate: AtomicU32::new(48000f32.to_bits()),
            keys: [const { AtomicU8::new(0) }; 128],
            bend: AtomicU32::new(0),
            wheel: AtomicU32::new(0),
            seen: Seen::new(),
            panic: AtomicBool::new(false),
            fine: AtomicBool::new(true),
            worker: OnceLock::new(),
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Link {
    /// Starts the worker. It ends with the plugin.
    pub fn start(self: &Arc<Self>) {
        self.worker.get_or_init(|| {
            let weak: Weak<Link> = Arc::downgrade(self);
            let t = std::thread::Builder::new().name("padisah-synth".into()).spawn(move || loop {
                std::thread::park_timeout(Duration::from_millis(60));
                let Some(link) = weak.upgrade() else { break };
                link.clean();
                if link.stale.swap(false, Relaxed) {
                    link.build();
                }
            });
            match t {
                Ok(h) => h.thread().clone(),
                Err(_) => std::thread::current(),
            }
        });
    }

    fn clean(&self) {
        let old: Vec<_> = lock(&self.trash).drain(..).collect();
        drop(old);
    }

    fn build(&self) {
        let fresh = self.fresh.swap(false, Relaxed);
        let mut patch = lock(&self.patch).clone();
        for (v, now) in patch.values.iter_mut().zip(&self.values) {
            *v = take(now);
        }
        let program = Box::new(Program::new(&patch, take(&self.rate)));
        self.publish(&program);
        let mut next = lock(&self.next);
        // one that was never picked up leaves its knobs to this one
        let values = if fresh { Some(patch.values) } else { next.take().and_then(|n| n.values) };
        *next = Some(Next { program, values });
    }

    /// Tells the editor about a program.
    fn publish(&self, p: &Program) {
        let live = Live::of(p);
        {
            // knobs turned while it was being built
            let patch = lock(&self.patch);
            for (uid, knobs) in &live.knobs {
                if let Some(m) = patch.module(*uid) {
                    for (i, v) in m.values.iter().enumerate() {
                        knobs.set(i, *v);
                    }
                }
            }
        }
        *lock(&self.live) = Arc::new(live);
        self.live_revision.fetch_add(1, Relaxed);
    }

    /// A program made right here, for a plugin that is being started.
    pub fn program_now(&self, rate: f32) -> Box<Program> {
        put(&self.rate, rate);
        self.stale.store(false, Relaxed);
        self.fresh.store(false, Relaxed);
        lock(&self.next).take();
        let patch = lock(&self.patch).clone();
        let p = Box::new(Program::new(&patch, rate));
        self.publish(&p);
        self.loading.store(false, Relaxed);
        p
    }

    /// For the audio thread: the next program, if one is ready.
    pub fn take_next(&self) -> Option<Next> {
        self.next.try_lock().ok()?.take()
    }

    /// For the audio thread: hands back what is to be dropped elsewhere.
    pub fn discard(&self, old: (Box<Program>, Option<Vec<f32>>)) -> Result<(), (Box<Program>, Option<Vec<f32>>)> {
        match self.trash.try_lock() {
            Ok(mut t) if t.len() < t.capacity() => {
                t.push(old);
                Ok(())
            }
            _ => Err(old),
        }
    }

    /// Asks for a new program; safe on the audio thread.
    pub fn mark_stale(&self) {
        self.stale.store(true, Relaxed);
    }

    fn wake(&self) {
        self.mark_stale();
        if let Some(t) = self.worker.get() {
            t.unpark();
        }
    }

    /// Pitch bend -1..1.
    pub fn bend(&self) -> f32 {
        take(&self.bend)
    }
    pub fn set_bend(&self, v: f32) {
        put(&self.bend, v);
    }
    /// The mod wheel, 0..1.
    pub fn wheel(&self) -> f32 {
        take(&self.wheel)
    }
    pub fn set_wheel(&self, v: f32) {
        put(&self.wheel, v);
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Relaxed)
    }

    pub fn live(&self) -> Arc<Live> {
        lock(&self.live).clone()
    }

    pub fn patch(&self) -> Patch {
        lock(&self.patch).clone()
    }

    pub fn read<T>(&self, f: impl FnOnce(&Patch) -> T) -> T {
        f(&lock(&self.patch))
    }

    /// Changes the structure of the patch and has it rebuilt.
    pub fn edit<T>(&self, f: impl FnOnce(&mut Patch) -> T) -> T {
        let r = f(&mut lock(&self.patch));
        self.revision.fetch_add(1, Relaxed);
        self.wake();
        r
    }

    /// Changes something the sound doesn't need rebuilding for.
    pub fn note<T>(&self, f: impl FnOnce(&mut Patch) -> T) -> T {
        let r = f(&mut lock(&self.patch));
        self.revision.fetch_add(1, Relaxed);
        r
    }

    /// Turns a knob of an effect.
    pub fn set_fx(&self, uid: u32, param: usize, value: f32) {
        if let Some(m) = lock(&self.patch).module_mut(uid) {
            if let Some(v) = m.values.get_mut(param) {
                *v = value;
            }
            if m.kind == crate::fx::spec::FxKind::Convolve && param >= 2 {
                // baked into the impulse
                self.wake();
            }
        }
        if let Some((_, k)) = lock(&self.live).knobs.iter().find(|k| k.0 == uid) {
            k.set(param, value);
        }
    }

    /// Replaces everything (another preset). The caller moves the host's
    /// parameters too.
    pub fn load(&self, p: Patch) {
        self.loading.store(true, Relaxed);
        self.keep_all(&p.values);
        *lock(&self.patch) = p;
        self.revision.fetch_add(1, Relaxed);
        self.fresh.store(true, Relaxed);
        self.wake();
    }

    /// Replaces the patch while the plugin is about to be restarted.
    pub fn restore(&self, p: Patch) {
        self.keep_all(&p.values);
        *lock(&self.patch) = p;
        self.revision.fetch_add(1, Relaxed);
    }

    /// For the audio thread: notes where a knob is now, so the next program
    /// loads what it needs.
    pub fn keep(&self, i: usize, value: f32) {
        put(&self.values[i], value);
    }

    fn keep_all(&self, values: &[f32]) {
        for (to, v) in self.values.iter().zip(values) {
            put(to, *v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::names::OscKind;
    use crate::patch::Multi;
    use crate::spec::o;

    #[test]
    fn a_new_program_knows_the_knobs() {
        let link = Link::default();
        link.edit(|p| p.multis[0] = Multi { path: "own:Piano".into(), ..Multi::default() });
        link.build();
        assert!(link.live().sets[0].is_none(), "nothing plays it yet");
        link.keep(spec::osc(0, o::KIND), OscKind::Multisample.index() as f32);
        link.build();
        assert!(link.live().sets[0].is_some());
        assert!(link.take_next().unwrap().values.is_none());
        // another preset starts from its own knobs
        link.load(Patch::default());
        link.build();
        assert!(link.live().sets[0].is_none());
        assert_eq!(link.take_next().unwrap().values.unwrap(), spec::defaults());
    }
}
