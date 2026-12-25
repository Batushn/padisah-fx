//! Finds and opens what a patch names: wavetables, samples, sets. Serum's
//! presets only name their files; when this computer has a Serum 2 folder
//! they come from there, otherwise a built-in sound of the same kind steps
//! in and the patch says so.

use crate::instruments;
use crate::patch::{Audio, Multi, Source};
use crate::sample::{parse_sfz, MultiSet, Sample};
use crate::wave::{self, Wavetable, FRAME};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock, Weak};

// ---------------------------------------------------------------- decoding

fn u16le(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}
fn u32le(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

/// What a file held besides sound.
#[derive(Default)]
struct Extra {
    /// Samples per frame, from Serum's `clm ` chunk.
    frame: Option<usize>,
}

fn wav(b: &[u8]) -> Result<(Audio, Extra), String> {
    let mut at = 12;
    let mut fmt = None;
    let mut data: Option<&[u8]> = None;
    let mut extra = Extra::default();
    let (mut looped, mut root) = (None, None);
    while at + 8 <= b.len() {
        let len = u32le(b, at + 4).unwrap() as usize;
        let body = &b[at + 8..(at + 8 + len).min(b.len())];
        match &b[at..at + 4] {
            b"fmt " => {
                let mut kind = u16le(body, 0).ok_or("broken header")?;
                if kind == 0xfffe {
                    kind = u16le(body, 24).unwrap_or(1);
                }
                fmt = Some((kind, u16le(body, 2).ok_or("broken header")? as usize, u32le(body, 4).ok_or("broken header")?, u16le(body, 14).ok_or("broken header")?));
            }
            b"data" => data = Some(body),
            b"clm " => {
                // `<!>2048 ...`
                let t = String::from_utf8_lossy(&body[..body.len().min(16)]).to_string();
                extra.frame = t.strip_prefix("<!>").and_then(|t| t.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok());
            }
            b"smpl" => {
                root = u32le(body, 12).filter(|n| (1..128).contains(n)).map(|n| n as f32);
                if u32le(body, 28).unwrap_or(0) > 0 {
                    if let (Some(s), Some(e)) = (u32le(body, 44), u32le(body, 48)) {
                        looped = Some((s as usize, e as usize + 1));
                    }
                }
            }
            _ => {}
        }
        at += 8 + len + (len & 1);
    }
    let (kind, channels, rate, bits) = fmt.ok_or("no format")?;
    let data = data.ok_or("no sound data")?;
    if channels == 0 || channels > 32 {
        return Err("broken header".into());
    }
    let read: fn(&[u8]) -> f32 = match (kind, bits) {
        (1, 8) => |b| (b[0] as f32 - 128.0) / 128.0,
        (1, 16) => |b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0,
        (1, 24) => |b| (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8388608.0,
        (1, 32) => |b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2147483648.0,
        (3, 32) => |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        (3, 64) => |b| f64::from_le_bytes(b[..8].try_into().unwrap()) as f32,
        _ => return Err(format!("{bits}-bit WAV of type {kind} isn't supported")),
    };
    let w = bits as usize / 8;
    let n = data.len() / (w * channels);
    let keep = channels.min(2);
    let out = (0..keep).map(|c| (0..n).map(|i| read(&data[(i * channels + c) * w..])).collect()).collect();
    Ok((Audio { rate: rate as f32, channels: out, looped, root }, extra))
}

fn aiff(b: &[u8]) -> Result<Audio, String> {
    let be = |i: usize| b.get(i..i + 4).map(|x| u32::from_be_bytes(x.try_into().unwrap()) as usize);
    let mut at = 12;
    let (mut fmt, mut data) = (None, None);
    while at + 8 <= b.len() {
        let len = be(at + 4).unwrap();
        let body = &b[at + 8..(at + 8 + len).min(b.len())];
        match &b[at..at + 4] {
            b"COMM" if body.len() >= 18 => {
                let channels = u16::from_be_bytes([body[0], body[1]]) as usize;
                let bits = u16::from_be_bytes([body[6], body[7]]);
                // an 80-bit float
                let exp = (u16::from_be_bytes([body[8], body[9]]) & 0x7fff) as i32 - 16383;
                let mant = u64::from_be_bytes(body[10..18].try_into().unwrap()) as f64 / (1u64 << 63) as f64;
                fmt = Some((channels, bits, (mant * 2f64.powi(exp)) as f32, body.len() >= 22 && &body[18..22] == b"sowt"));
            }
            b"SSND" if body.len() > 8 => data = Some(&body[8..]),
            _ => {}
        }
        at += 8 + len + (len & 1);
    }
    let ((channels, bits, rate, little), data) = (fmt.ok_or("no format")?, data.ok_or("no sound data")?);
    let w = bits as usize / 8;
    if channels == 0 || !(2..=4).contains(&w) {
        return Err("this AIFF isn't supported".into());
    }
    let n = data.len() / (w * channels);
    let read = |p: usize| {
        let mut v = 0i32;
        for k in 0..w {
            let byte = data[p + if little { w - 1 - k } else { k }];
            v |= (byte as i32) << (24 - 8 * k);
        }
        v as f32 / 2147483648.0
    };
    let out = (0..channels.min(2)).map(|c| (0..n).map(|i| read((i * channels + c) * w)).collect()).collect();
    Ok(Audio { rate, channels: out, looped: None, root: None })
}

fn flac(b: &[u8]) -> Result<Audio, String> {
    let mut r = claxon::FlacReader::new(b).map_err(|e| e.to_string())?;
    let info = r.streaminfo();
    let ch = info.channels as usize;
    let scale = 1.0 / (1i64 << (info.bits_per_sample - 1)) as f32;
    let mut out = vec![Vec::with_capacity(info.samples.unwrap_or(0).min(1 << 26) as usize); ch.clamp(1, 2)];
    let mut blocks = r.blocks();
    let mut buf = Vec::new();
    while let Some(block) = blocks.read_next_or_eof(buf).map_err(|e| e.to_string())? {
        for (c, o) in out.iter_mut().enumerate() {
            o.extend(block.channel(c as u32).iter().map(|v| *v as f32 * scale));
        }
        buf = block.into_buffer();
    }
    Ok(Audio { rate: info.sample_rate as f32, channels: out, looped: None, root: None })
}

fn decode(b: &[u8]) -> Result<(Audio, Extra), String> {
    let (a, e) = match b.get(..4) {
        Some(b"RIFF") => wav(b)?,
        Some(b"fLaC") => (flac(b)?, Extra::default()),
        Some(b"FORM") => (aiff(b)?, Extra::default()),
        _ => return Err("not a WAV, FLAC or AIFF file".into()),
    };
    if a.frames() == 0 {
        return Err("the file is empty".into());
    }
    Ok((a, e))
}

/// Opens a WAV, FLAC or AIFF file.
pub fn open(path: &Path) -> Result<Audio, String> {
    let b = std::fs::read(path).map_err(|e| e.to_string())?;
    decode(&b).map(|(a, _)| a)
}

/// A sound file, and whether it looks like a wavetable: Serum marks its
/// own, others are a single channel of whole 2048-sample frames.
pub fn open_sound(path: &Path) -> Result<(Audio, bool), String> {
    let b = std::fs::read(path).map_err(|e| e.to_string())?;
    let (a, e) = decode(&b)?;
    let n = a.frames();
    let table = e.frame.is_some() || (a.channels.len() == 1 && n % FRAME == 0 && (2..=wave::MAX_FRAMES).contains(&(n / FRAME)));
    Ok((a, table))
}

/// Cuts a file into frames: the size Serum noted in it, or 2048.
fn frames(a: &Audio, e: &Extra) -> Vec<f32> {
    let x = a.left();
    let size = e.frame.filter(|n| (32..=65536).contains(n)).unwrap_or(if x.len() < FRAME { x.len() } else { FRAME }).max(2);
    if size == FRAME {
        return x.to_vec();
    }
    // stretch every frame to the size this synth uses
    let mut out = Vec::new();
    for f in x.chunks_exact(size).take(wave::MAX_FRAMES) {
        for i in 0..FRAME {
            let p = i as f32 * size as f32 / FRAME as f32;
            let k = p as usize;
            let t = p - k as f32;
            let at = |j: usize| f[j % size];
            let (a, b, c, d) = (at(k + size - 1), at(k), at(k + 1), at(k + 2));
            let c1 = 0.5 * (c - a);
            let c2 = a - 2.5 * b + 2.0 * c - 0.5 * d;
            let c3 = 0.5 * (d - a) + 1.5 * (b - c);
            out.push(((c3 * t + c2) * t + c1) * t + b);
        }
    }
    out
}

// ----------------------------------------------------------------- folders

/// The folders searched, the user's own first.
fn roots() -> &'static RwLock<Vec<PathBuf>> {
    static ROOTS: OnceLock<RwLock<Vec<PathBuf>>> = OnceLock::new();
    ROOTS.get_or_init(|| RwLock::new(find_roots()))
}

fn config() -> Option<PathBuf> {
    Some(padisah_fx_dsp::preset::user_dir("synth")?.parent()?.parent()?.join("synth-folder.txt"))
}

/// Wherever Serum 2 keeps its folder on this system, Wine included.
fn find_roots() -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = Vec::new();
    if let Some(p) = std::env::var_os("PADISAH_SERUM_FOLDER") {
        list.push(p.into());
    }
    if let Some(t) = config().and_then(|c| std::fs::read_to_string(c).ok()) {
        list.extend(t.lines().filter(|l| !l.trim().is_empty()).map(PathBuf::from));
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default();
    let docs = [home.join("Documents"), home.join("OneDrive/Documents")];
    for d in docs {
        list.push(d.join("Xfer/Serum 2 Presets"));
        list.push(d.join("Serum 2 Presets"));
    }
    list.push(home.join("Library/Audio/Presets/Xfer Records/Serum 2 Presets"));
    list.push("/Library/Audio/Presets/Xfer Records/Serum 2 Presets".into());
    for prefix in [".wine", ".local/share/yabridge", ".local/share/wineprefixes/default"] {
        if let Ok(users) = std::fs::read_dir(home.join(prefix).join("drive_c/users")) {
            for u in users.flatten() {
                list.push(u.path().join("Documents/Xfer/Serum 2 Presets"));
            }
        }
    }
    list.retain(|p| p.is_dir());
    // Wine's Documents is often a link to the real one
    let mut seen = std::collections::HashSet::new();
    list.retain(|p| seen.insert(p.canonicalize().unwrap_or_else(|_| p.clone())));
    list
}

/// The Serum folders in use.
pub fn folders() -> Vec<PathBuf> {
    roots().read().unwrap().clone()
}

/// Points the synth at a Serum 2 folder and remembers it. Takes the folder
/// itself, one above it or one inside it.
pub fn add_folder(path: &Path) -> Result<PathBuf, String> {
    let has = |p: &Path| ["Tables", "Noises", "Multisamples", "Samples", "Presets"].iter().filter(|d| p.join(d).is_dir()).count() >= 1;
    let pick = [path.to_path_buf(), path.join("Serum 2 Presets"), path.join("Xfer/Serum 2 Presets")]
        .into_iter()
        .chain(path.parent().map(|p| p.to_path_buf()))
        .find(|p| has(p))
        .ok_or("This folder has no Serum 2 tables or samples in it.")?;
    if let Some(c) = config() {
        if let Some(d) = c.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(c, format!("{}\n", pick.display()));
    }
    let mut r = roots().write().unwrap();
    r.retain(|p| *p != pick);
    r.insert(0, pick.clone());
    index().lock().unwrap().clear();
    Ok(pick)
}

type Index = HashMap<String, Vec<PathBuf>>;

/// Every sound file of a root by its lowercase name.
fn index() -> &'static Mutex<HashMap<PathBuf, Arc<Index>>> {
    static INDEX: OnceLock<Mutex<HashMap<PathBuf, Arc<Index>>>> = OnceLock::new();
    INDEX.get_or_init(Default::default)
}

fn scan(root: &Path) -> Arc<Index> {
    if let Some(i) = index().lock().unwrap().get(root) {
        return i.clone();
    }
    let mut map = Index::new();
    let mut todo = vec![(root.to_path_buf(), 0)];
    let mut left = 200_000;
    while let Some((dir, depth)) = todo.pop() {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            left -= 1;
            if left == 0 {
                break;
            }
            let p = e.path();
            if p.is_dir() {
                if depth < 10 {
                    todo.push((p, depth + 1));
                }
            } else if p.extension().is_some_and(|x| ["wav", "flac", "aif", "aiff", "sfz"].iter().any(|k| x.eq_ignore_ascii_case(k))) {
                let name = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
                map.entry(name).or_default().push(p);
            }
        }
    }
    let map = Arc::new(map);
    index().lock().unwrap().insert(root.to_path_buf(), map.clone());
    map
}

/// The file a preset's path means, if it is here.
pub fn find(path: &str) -> Option<PathBuf> {
    let path = path.trim_start_matches("./");
    if path.is_empty() || path.starts_with("own:") {
        return None;
    }
    let p = Path::new(path);
    if p.is_absolute() && p.is_file() {
        return Some(p.to_path_buf());
    }
    let want: Vec<String> = path.to_lowercase().split(['/', '\\']).filter(|s| !s.is_empty() && *s != "..").map(String::from).collect();
    let name = want.last()?;
    for root in folders() {
        // the file of that name whose folders agree the most
        let map = scan(&root);
        let best = map.get(name).into_iter().flatten().max_by_key(|p| {
            let have: Vec<String> = p.iter().map(|s| s.to_string_lossy().to_lowercase()).collect();
            have.iter().rev().zip(want.iter().rev()).take_while(|(a, b)| a == b).count()
        });
        if best.is_some() {
            return best.cloned();
        }
    }
    None
}

/// What the Serum folders hold under `Tables`, `Noises`, `Multisamples` or
/// `Impulses`: the folder a file sits in and its path as presets write it.
pub fn shelf(dir: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for root in folders() {
        let base = root.join(dir);
        for p in scan(&root).values().flatten().filter(|p| p.starts_with(&base)) {
            let sfz = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("sfz"));
            if sfz != (dir == "Multisamples") {
                continue;
            }
            let Ok(rel) = p.strip_prefix(&base) else { continue };
            let group = rel.parent().and_then(|d| d.file_name()).map_or("Other".into(), |d| d.to_string_lossy().into_owned());
            out.push((group, rel.to_string_lossy().replace('\\', "/")));
        }
    }
    out.sort();
    out.dedup();
    out
}

// ------------------------------------------------------------------- cache

type Cache<T> = Mutex<HashMap<String, Weak<T>>>;

fn cached<T>(cache: &Cache<T>, key: &str, make: impl FnOnce() -> Option<T>) -> Option<Arc<T>> {
    if let Some(x) = cache.lock().unwrap().get(key).and_then(|w| w.upgrade()) {
        return Some(x);
    }
    let x = Arc::new(make()?);
    let mut c = cache.lock().unwrap();
    c.retain(|_, w| w.strong_count() > 0);
    c.insert(key.into(), Arc::downgrade(&x));
    Some(x)
}

fn audio_key(a: &Arc<Audio>) -> String {
    format!("mem:{:p}:{}", Arc::as_ptr(a), a.frames())
}

/// What was found for a name.
pub struct Found<T> {
    pub item: Arc<T>,
    /// The file that wasn't here, when something else stands in.
    pub missing: Option<String>,
}

pub fn table(s: &Source) -> Found<Wavetable> {
    static CACHE: OnceLock<Cache<Wavetable>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let own = |name: &str| cached(cache, &format!("own:{}", name.to_lowercase()), || wave::own(name));
    if let Some(a) = &s.audio {
        if let Some(t) = cached(cache, &audio_key(a), || Some(Wavetable::new(s.title(), &frames(a, &Extra::default())))) {
            return Found { item: t, missing: None };
        }
    }
    if let Some(n) = s.path.strip_prefix("own:") {
        if let Some(t) = own(n) {
            return Found { item: t, missing: None };
        }
    }
    if let Some(p) = find(&s.path) {
        let t = cached(cache, &p.to_string_lossy(), || {
            let (a, e) = decode(&std::fs::read(&p).ok()?).ok()?;
            Some(Wavetable::new(s.title(), &frames(&a, &e)))
        });
        if let Some(t) = t {
            return Found { item: t, missing: None };
        }
    }
    let (name, guess) = if s.path.is_empty() { ("Default Shapes", false) } else { wave::stand_in(&s.path) };
    Found { item: own(name).expect("built-in tables exist"), missing: guess.then(|| s.path.clone()) }
}

fn sample_cache() -> &'static Cache<Sample> {
    static CACHE: OnceLock<Cache<Sample>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

fn sample_file(p: &Path, name: &str) -> Option<Arc<Sample>> {
    cached(sample_cache(), &p.to_string_lossy(), || Some(Sample::new(name, &open(p).ok()?)))
}

/// A single sample; `None` when the patch names none.
pub fn sample(s: &Source) -> Option<Found<Sample>> {
    if s.is_empty() {
        return None;
    }
    if let Some(a) = &s.audio {
        if a.frames() > 0 {
            let x = cached(sample_cache(), &audio_key(a), || Some(Sample::new(s.title(), a)))?;
            return Some(Found { item: x, missing: None });
        }
    }
    if let Some(x) = find(&s.path).and_then(|p| sample_file(&p, &s.title())) {
        return Some(Found { item: x, missing: None });
    }
    let own = s.path.strip_prefix("own:");
    let name = own.unwrap_or_else(|| instruments::sample_for(&s.path));
    let x = cached(sample_cache(), &format!("own:{name}"), || instruments::sample(name))?;
    Some(Found { item: x, missing: own.is_none().then(|| s.path.clone()) })
}

/// A noise recording by name.
pub fn noise(s: &Source) -> Option<Found<Sample>> {
    if s.is_empty() {
        return None;
    }
    if s.audio.is_some() || find(&s.path).is_some() {
        return sample(s);
    }
    let own = s.path.strip_prefix("own:");
    let name = own.unwrap_or_else(|| instruments::noise_for(&s.path));
    let x = cached(sample_cache(), &format!("own:noise:{name}"), || instruments::noise(name))?;
    Some(Found { item: x, missing: own.is_none().then(|| s.path.clone()) })
}

/// A set of samples over the keyboard.
pub fn multi(m: &Multi) -> Option<Found<MultiSet>> {
    static CACHE: OnceLock<Cache<MultiSet>> = OnceLock::new();
    if m.is_empty() {
        return None;
    }
    let cache = CACHE.get_or_init(Default::default);
    let title = Source::named(m.path.clone()).title();
    if !m.path.starts_with("own:") {
        let file = find(&m.path);
        let text = if m.sfz.is_empty() { file.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default() } else { m.sfz.clone() };
        let key = format!("{}:{}", m.path, text.len());
        let set = cached(cache, &key, || {
            let list = parse_sfz(&text);
            let beside = file.as_ref().and_then(|p| p.parent()).map(|p| p.to_path_buf());
            let mut paths: Vec<&str> = list.iter().map(|r| r.sample.as_str()).collect();
            paths.sort();
            paths.dedup();
            // sets can hold hundreds of files: a few at a time
            let loaded: Mutex<HashMap<&str, Arc<Sample>>> = Default::default();
            let next = std::sync::atomic::AtomicUsize::new(0);
            std::thread::scope(|s| {
                for _ in 0..4 {
                    s.spawn(|| loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(name) = paths.get(i) else { break };
                        let near = beside.as_ref().map(|b| b.join(name)).filter(|p| p.is_file());
                        if let Some(x) = near.or_else(|| find(name)).and_then(|p| sample_file(&p, name)) {
                            loaded.lock().unwrap().insert(name, x);
                        }
                    });
                }
            });
            let loaded = loaded.into_inner().unwrap();
            let regions: Vec<_> = list.iter().filter_map(|r| Some(r.region.with(loaded.get(r.sample.as_str())?.clone()))).collect();
            (!regions.is_empty()).then(|| MultiSet { name: title.clone(), regions })
        });
        if let Some(set) = set {
            return Some(Found { item: set, missing: None });
        }
    }
    let own = m.path.strip_prefix("own:");
    let name = own.unwrap_or_else(|| instruments::set_for(&m.path));
    let set = cached(cache, &format!("own:{name}"), || instruments::set(name))?;
    Some(Found { item: set, missing: own.is_none().then(|| m.path.clone()) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav_bytes(kind: u16, bits: u16, data: &[u8], extra: &[u8]) -> Vec<u8> {
        let mut b = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        b.extend(16u32.to_le_bytes());
        b.extend(kind.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(44100u32.to_le_bytes());
        b.extend((44100 * bits as u32 / 8).to_le_bytes());
        b.extend((bits / 8).to_le_bytes());
        b.extend(bits.to_le_bytes());
        b.extend(extra);
        b.extend(b"data");
        b.extend((data.len() as u32).to_le_bytes());
        b.extend(data);
        b
    }

    #[test]
    fn wavs_of_every_depth_open() {
        let want = [0.5f32, -0.25, 0.0];
        for (kind, bits) in [(1, 16), (1, 24), (1, 32), (3, 32), (3, 64)] {
            let mut d = Vec::new();
            for v in want {
                match (kind, bits) {
                    (1, 16) => d.extend(((v * 32768.0) as i16).to_le_bytes()),
                    (1, 24) => d.extend(&((v * 8388608.0) as i32).to_le_bytes()[..3]),
                    (1, 32) => d.extend(((v * 2147483648.0) as i32).to_le_bytes()),
                    (3, 32) => d.extend(v.to_le_bytes()),
                    _ => d.extend((v as f64).to_le_bytes()),
                }
            }
            let (a, _) = decode(&wav_bytes(kind, bits, &d, &[])).unwrap();
            for (x, y) in a.left().iter().zip(want) {
                assert!((x - y).abs() < 1e-4, "{kind} {bits}");
            }
        }
        for junk in [&b""[..], b"RIFF", b"RIFF\0\0\0\0WAVEfmt \xff\xff\xff\xff", b"fLaC\0\0", b"FORM\0\0\0\0AIFF"] {
            assert!(decode(junk).is_err());
        }
    }

    #[test]
    fn short_frames_stretch() {
        let n = 256;
        let d: Vec<u8> = (0..n * 3).flat_map(|i| ((std::f32::consts::TAU * i as f32 / n as f32).sin()).to_le_bytes()).collect();
        let mut clm = b"clm ".to_vec();
        clm.extend(8u32.to_le_bytes());
        clm.extend(b"<!>256 1");
        let (a, e) = decode(&wav_bytes(3, 32, &d, &clm)).unwrap();
        let t = Wavetable::new("x", &frames(&a, &e));
        assert_eq!(t.frames, 3);
        assert!((t.cycle(0, 1).read(0.25) - 1.0).abs() < 0.01);
    }

    #[test]
    fn missing_files_have_stand_ins() {
        let f = table(&Source::named("S2 Tables/Digital/Nope Vox.wav"));
        assert!(f.missing.is_some());
        assert!(table(&Source::named("S2 Tables/Default Shapes.wav")).missing.is_none());
        assert!(noise(&Source::named("Organics/AC hum99.wav")).unwrap().missing.is_some());
        let m = Multi { path: "Factory/Strings/Full Strings Nope.sfz".into(), sfz: "<region> sample=nope.flac".into(), ..Multi::default() };
        assert!(multi(&m).unwrap().missing.is_some());
    }
}
