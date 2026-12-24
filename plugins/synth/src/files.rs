//! Whatever the user hands the synth as a file: presets of its own, Serum 2
//! presets, tables, samples, sets, a whole Serum folder. And the user's
//! presets on disk.

use crate::library;
use crate::patch::{Multi, Patch, Source};
use crate::serum;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What a file turned out to be.
pub enum Opened {
    /// A preset, and what in it this synth reads differently.
    Preset(Box<Patch>, Vec<String>),
    /// Sound for an oscillator, and whether it is a wavetable.
    Sound(Source, bool),
    Set(Multi),
    /// A Serum 2 folder, now searched for tables and samples.
    Folder(PathBuf),
}

/// Sound up to this long (in samples of all channels) travels inside the
/// patch; longer files are played from where they are.
const PACK: usize = 3_000_000;

pub const SOUNDS: &[&str] = &["wav", "flac", "aif", "aiff"];
pub const PRESETS: &[&str] = &["serumpreset", "json"];

pub fn is_a(path: &Path, kinds: &[&str]) -> bool {
    path.extension().is_some_and(|e| kinds.iter().any(|k| e.eq_ignore_ascii_case(k)))
}

pub fn title(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

pub fn open(path: &Path) -> Result<Opened, String> {
    if path.is_dir() {
        return library::add_folder(path).map(Opened::Folder);
    }
    if is_a(path, &["fxp", "fxb"]) {
        return Err("That is a Serum 1 preset. Open it in Serum 2, save it there, and drop the new file here.".into());
    }
    if is_a(path, &["sfz"]) {
        let sfz = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        return Ok(Opened::Set(Multi { path: path.to_string_lossy().into_owned(), sfz, ..Multi::default() }));
    }
    if is_a(path, SOUNDS) {
        let (audio, table) = library::open_sound(path)?;
        let table = table || path.components().any(|c| c.as_os_str().eq_ignore_ascii_case("Tables"));
        let short = audio.frames() * audio.channels.len() <= PACK;
        return Ok(Opened::Sound(Source { path: path.to_string_lossy().into_owned(), audio: short.then(|| Arc::new(audio)) }, table));
    }
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > 256 << 20 {
        return Err("That file is too big to be a preset.".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if serum::is_serum2(&bytes) {
        let mut x = serum::import(&bytes)?;
        if x.patch.name.trim().is_empty() || x.patch.name == "Init" {
            x.patch.name = title(path);
        }
        return Ok(Opened::Preset(Box::new(x.patch), x.notes));
    }
    if bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{') {
        let text = String::from_utf8_lossy(&bytes);
        if text.contains("\"padisah-synth") {
            return Patch::from_json(&text).map(|p| Opened::Preset(Box::new(p), Vec::new()));
        }
    }
    Err("That isn't a preset, a sound or a folder this synth knows.".into())
}

/// The files named in pasted or dropped text: plain paths or `file://`
/// links, one per line.
pub fn named_in(text: &str) -> Vec<PathBuf> {
    text.lines()
        .map(|l| l.trim().trim_matches(['"', '\'']))
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            if let Some(rest) = l.strip_prefix("file://") {
                // a host name may stand before the path
                let rest = &rest[rest.find('/')?..];
                let p = unescape(rest);
                // `/C:/...` on Windows
                let p = if p.as_bytes().get(2) == Some(&b':') { p[1..].to_string() } else { p };
                return Some(PathBuf::from(p));
            }
            let p = PathBuf::from(l);
            p.is_absolute().then_some(p)
        })
        .filter(|p| p.exists())
        .collect()
}

fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Where the user's presets are kept.
pub fn home() -> Option<PathBuf> {
    padisah_fx_dsp::preset::user_dir("synth")
}

fn file_name(name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if c.is_alphanumeric() || " -_&'(),".contains(c) { c } else { '_' }).collect();
    let s = s.trim_matches(['.', ' ']).to_string();
    format!("{}.json", if s.is_empty() { "Preset".into() } else { s })
}

/// Writes a preset into `dir`, over one of the same name.
pub fn save_in(dir: &Path, p: &Patch) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(file_name(&p.name));
    // whole or not at all
    let part = path.with_extension("part");
    std::fs::write(&part, p.to_json()).and_then(|_| std::fs::rename(&part, &path)).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn save(p: &Patch) -> Result<PathBuf, String> {
    save_in(&home().ok_or("There is no home folder to save in.")?, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasted_text_names_files() {
        let dir = std::env::temp_dir().join(format!("padisah synth {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("A pad & more.json");
        std::fs::write(&f, "{}").unwrap();
        // links have forward slashes, and one more before a drive letter
        let path = f.to_string_lossy().replace('\\', "/");
        let path = format!("/{}", path.trim_start_matches('/'));
        let link = format!("file://{}", path.replace(' ', "%20").replace('&', "%26"));
        assert_eq!(named_in(&format!("# list\r\n{link}\r\n")), [f.clone()]);
        assert_eq!(named_in(&link.replace("file://", "file://localhost")), [f.clone()]);
        assert_eq!(named_in(&format!("\"{}\"", f.display())), [f.clone()]);
        assert!(named_in("hello there\n/no/such/file").is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn presets_save_and_open_again() {
        let dir = std::env::temp_dir().join(format!("padisah-synth-save-{}", std::process::id()));
        let p = Patch { name: "Warm / Pad: 2".into(), ..Patch::default() };
        let path = save_in(&dir, &p).unwrap();
        assert_eq!(path.file_name().unwrap(), "Warm _ Pad_ 2.json");
        let Ok(Opened::Preset(q, _)) = open(&path) else { panic!() };
        assert_eq!(*q, p);
        std::fs::write(dir.join("x.json"), "{\"a\":1}").unwrap();
        assert!(open(&dir.join("x.json")).is_err());
        std::fs::write(dir.join("x.fxp"), "CcnK").unwrap();
        assert!(open(&dir.join("x.fxp")).err().unwrap().contains("Serum 1"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
