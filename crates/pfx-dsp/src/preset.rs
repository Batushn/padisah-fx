//! Presets: the factory ones each effect ships with, and the user's own,
//! saved as small text files that the plugins and Padisah share.
//!
//! A preset is a list of parameter ids and plain values (what the knob
//! shows: dB, ms, an index for a choice, 0/1 for a switch). Parameters it
//! doesn't name go back to their defaults, so a preset made for the plugin
//! loads in Padisah's mixer too, which knows a subset of the parameters.
//!
//! A user preset file:
//!
//! ```text
//! # Padisah FX preset
//! effect = compressor
//! name = My vocal
//! mode = 1
//! threshold = -22.5
//! ```

use std::path::PathBuf;

/// A factory preset.
#[derive(Clone, Copy, Debug)]
pub struct Preset {
    pub name: &'static str,
    /// The group it is listed under ("Drums", "Vocals", ..).
    pub tag: &'static str,
    pub values: &'static [(&'static str, f32)],
}

impl Preset {
    pub fn value(&self, id: &str) -> Option<f32> {
        self.values.iter().find(|(k, _)| *k == id).map(|(_, v)| *v)
    }
}

/// A preset read from a file (or about to be written to one).
#[derive(Clone, Debug, PartialEq)]
pub struct UserPreset {
    pub name: String,
    pub values: Vec<(String, f32)>,
}

impl UserPreset {
    pub fn value(&self, id: &str) -> Option<f32> {
        self.values.iter().find(|(k, _)| k == id).map(|(_, v)| *v)
    }

    pub fn to_text(&self, effect: &str) -> String {
        let mut s = format!("# Padisah FX preset\neffect = {effect}\nname = {}\n", self.name.trim());
        for (k, v) in &self.values {
            s += &format!("{k} = {v}\n");
        }
        s
    }

    /// Reads a preset file's text; `None` if it is for another effect or
    /// has no name.
    pub fn parse(text: &str, effect: &str) -> Option<Self> {
        let mut name = None;
        let mut values = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            match k {
                "effect" if v != effect => return None,
                "effect" => {}
                "name" => name = Some(v.to_string()),
                _ => {
                    if let Ok(x) = v.parse::<f32>() {
                        if x.is_finite() {
                            values.push((k.to_string(), x));
                        }
                    }
                }
            }
        }
        Some(Self { name: name.filter(|n| !n.is_empty())?, values })
    }
}

/// Where the user's presets for `effect` live:
/// - Linux: `$XDG_CONFIG_HOME/padisah-fx/presets/<effect>` (or `~/.config/..`)
/// - macOS: `~/Library/Application Support/Padisah FX/Presets/<effect>`
/// - Windows: `%APPDATA%\Padisah FX\Presets\<effect>`
pub fn user_dir(effect: &str) -> Option<PathBuf> {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(target_os = "windows") {
        env("APPDATA")?.join("Padisah FX").join("Presets")
    } else if cfg!(target_os = "macos") {
        env("HOME")?.join("Library/Application Support/Padisah FX/Presets")
    } else {
        env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config")))?.join("padisah-fx").join("presets")
    };
    Some(base.join(effect))
}

/// A file name for a preset name: letters, digits, spaces, `-` and `_`.
fn file_name(name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }).collect();
    format!("{}.txt", if s.is_empty() { "Preset".into() } else { s })
}

/// The user's presets for `effect`, sorted by name.
pub fn list_user(effect: &str) -> Vec<UserPreset> {
    let Some(dir) = user_dir(effect) else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<UserPreset> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "txt"))
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .filter_map(|t| UserPreset::parse(&t, effect))
        .collect();
    v.sort_by_key(|p| p.name.to_lowercase());
    v
}

/// Saves (or overwrites) a user preset.
pub fn save_user(effect: &str, preset: &UserPreset) -> std::io::Result<PathBuf> {
    let dir = user_dir(effect).ok_or_else(|| std::io::Error::other("no home folder"))?;
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(file_name(&preset.name));
    std::fs::write(&path, preset.to_text(effect))?;
    Ok(path)
}

/// Deletes a user preset by name.
pub fn delete_user(effect: &str, name: &str) -> std::io::Result<()> {
    let dir = user_dir(effect).ok_or_else(|| std::io::Error::other("no home folder"))?;
    // the file may have been named by hand: find it by the name inside
    for e in std::fs::read_dir(&dir)?.flatten() {
        if let Ok(t) = std::fs::read_to_string(e.path()) {
            if UserPreset::parse(&t, effect).is_some_and(|p| p.name == name) {
                return std::fs::remove_file(e.path());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_round_trips() {
        let p = UserPreset { name: "Big vocal".into(), values: vec![("mode".into(), 1.0), ("threshold".into(), -22.5)] };
        let t = p.to_text("compressor");
        assert_eq!(UserPreset::parse(&t, "compressor"), Some(p));
        assert_eq!(UserPreset::parse(&t, "limiter"), None);
    }

    #[test]
    fn odd_names_make_safe_files() {
        assert_eq!(file_name("../a/b: c"), "___a_b_ c.txt");
        assert_eq!(file_name("   "), "Preset.txt");
    }
}
