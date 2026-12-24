//! the quality-of-life toolkit, kept apart from any one game so the next port can use it as it is:
//! a game's own options, kept between sessions, its statistics, its achievements and the link to RecompLauncher
//! a game brings what's its own (games/*.rs): which options it has, what they do to its memory, what counts as an achievement

pub mod achievements;
pub mod launcher_link;
pub mod remaster;
pub mod romfs_map;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// a game's options, each a whole number by its key, kept in <data>/qol/<title id>.toml
/// a key the file doesn't have reads as the option's default, so a new option never needs the file changed
#[derive(Debug, Default, Clone)]
pub struct Options {
    values: BTreeMap<String, i64>,
    path: Option<PathBuf>,
    /// changed since it was last written
    dirty: bool,
}

impl Options {
    /// the game's options from its file, none set when there's no file yet
    pub fn load(data_dir: Option<&Path>, program_id: u64) -> Options {
        let path = data_dir.map(|dir| dir.join("qol").join(format!("{program_id:016X}.toml")));
        let values = path
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| toml::from_str::<BTreeMap<String, i64>>(&text).ok())
            .unwrap_or_default();
        Options { values, path, dirty: false }
    }

    /// another file of the game's whole numbers, <data>/qol/<title id>-<name>.toml (its statistics)
    pub fn load_named(data_dir: Option<&Path>, program_id: u64, name: &str) -> Options {
        let mut options = Options::load(None, program_id);
        let path = data_dir.map(|dir| dir.join("qol").join(format!("{program_id:016X}-{name}.toml")));
        options.values = path.as_ref().and_then(|path| std::fs::read_to_string(path).ok()).and_then(|text| toml::from_str(&text).ok()).unwrap_or_default();
        options.path = path;
        options
    }

    pub fn all(&self) -> &BTreeMap<String, i64> {
        &self.values
    }

    pub fn get(&self, key: &str, default: i64) -> i64 {
        self.values.get(key).copied().unwrap_or(default)
    }

    pub fn on(&self, key: &str) -> bool {
        self.get(key, 0) != 0
    }

    pub fn set(&mut self, key: &str, value: i64) {
        if self.values.get(key) != Some(&value) {
            self.values.insert(key.to_owned(), value);
            self.dirty = true;
        }
    }

    /// every option back to its default, the game as it shipped
    pub fn clear(&mut self, keys: &[&str]) {
        for key in keys {
            if self.values.remove(*key).is_some() {
                self.dirty = true;
            }
        }
    }

    /// writes the file when something changed
    pub fn save(&mut self) {
        if !self.dirty {
            return;
        }
        let Some(path) = &self.path else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match toml::to_string(&self.values) {
            Ok(text) => {
                // written whole to a new file first, a crash halfway never leaves half a file
                let temp = path.with_extension("toml.new");
                if std::fs::write(&temp, text).is_ok() && std::fs::rename(&temp, path).is_ok() {
                    self.dirty = false;
                }
            }
            Err(error) => log::warn!("qol: options not saved, {error}"),
        }
    }
}

/// an option the menu shows: its choices' names, the first is always the game as it shipped (off),
/// default is the choice it has till the player picks one, the remaster's recommendation
pub struct Choice {
    pub key: &'static str,
    pub label: &'static str,
    pub note: &'static str,
    pub choices: &'static [&'static str],
    pub default: i64,
}

impl Choice {
    /// the option's choice, by its place in choices
    pub fn value(&self, options: &Options) -> i64 {
        options.get(self.key, self.default).clamp(0, self.choices.len() as i64 - 1)
    }

    /// the option's value as the name of its choice
    pub fn shown(&self, options: &Options) -> String {
        self.choices[self.value(options) as usize].to_owned()
    }

    /// to the next or previous choice, round
    pub fn step(&self, options: &mut Options, step: i32) {
        let count = self.choices.len() as i64;
        let at = self.value(options);
        let step = if step == 0 { 1 } else { step as i64 };
        options.set(self.key, (at + step).rem_euclid(count));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_keep_and_default() {
        let dir = std::env::temp_dir().join(format!("zakuro-qol-test-{}", std::process::id()));
        let mut options = Options::load(Some(&dir), 0x1234);
        assert_eq!(options.get("speed", 1), 1, "an option the file doesn't have is its default");
        options.set("speed", 3);
        options.save();
        let again = Options::load(Some(&dir), 0x1234);
        assert_eq!(again.get("speed", 1), 3, "kept between sessions");
        let choice = Choice { key: "speed", label: "", note: "", choices: &["1x", "2x", "3x", "4x"], default: 0 };
        let mut options = again;
        choice.step(&mut options, 1);
        assert_eq!(choice.shown(&options), "1x", "goes round");
        choice.step(&mut options, -1);
        assert_eq!(choice.shown(&options), "4x");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
