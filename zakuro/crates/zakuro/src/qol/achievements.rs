//! achievements kept by Zakuro itself, so they work w/o RecompLauncher too, and sent on to it when it's there
//! a game lists them w/ a check on its memory; like rcheevos' rules, a check has to be seen false once before it can fire,
//! so loading a finished save never unlocks everything at once

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use zakuro_core::System;

use super::launcher_link::LauncherLink;
use super::remaster::Facts;

/// what an achievement counts for, as Recomp Achievements' list says it
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Progression,
    Win,
    Missable,
    Other,
}

pub struct Achievement {
    /// the event name RecompLauncher's list maps to it, short and stable
    pub event: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// 5, 10, 25 or 50
    pub points: u32,
    pub kind: Kind,
    /// a bonus one counts for points, not for Beaten or Mastered
    pub bonus: bool,
    /// true when it's earned, read from the game's memory and what it did this frame
    pub check: fn(&mut System, &Facts) -> bool,
}

pub struct Tracker {
    list: &'static [Achievement],
    /// earned ones, by event, w/ when (seconds since 1970)
    unlocked: BTreeMap<String, u64>,
    /// checks seen false since the session started, or since the last save load
    armed: BTreeSet<&'static str>,
    path: Option<PathBuf>,
    pub link: LauncherLink,
    /// what's been earned and not yet told to the player
    pub news: Vec<&'static Achievement>,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

impl Tracker {
    pub fn new(list: &'static [Achievement], data_dir: Option<&Path>, program_id: u64, game: &str, version: &str) -> Tracker {
        let path = data_dir.map(|dir| dir.join("qol").join(format!("{program_id:016X}-achievements.toml")));
        let unlocked = path
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| toml::from_str::<BTreeMap<String, u64>>(&text).ok())
            .unwrap_or_default();
        Tracker { list, unlocked, armed: BTreeSet::new(), path, link: LauncherLink::new(game, version), news: Vec::new() }
    }

    pub fn list(&self) -> &'static [Achievement] {
        self.list
    }

    pub fn has(&self, event: &str) -> bool {
        self.unlocked.contains_key(event)
    }

    pub fn when(&self, event: &str) -> Option<u64> {
        self.unlocked.get(event).copied()
    }

    pub fn count(&self) -> (usize, usize) {
        (self.list.iter().filter(|achievement| self.has(achievement.event)).count(), self.list.len())
    }

    pub fn points(&self) -> (u32, u32) {
        let earned = self.list.iter().filter(|achievement| self.has(achievement.event)).map(|achievement| achievement.points).sum();
        (earned, self.list.iter().map(|achievement| achievement.points).sum())
    }

    /// a save was loaded: every check has to be seen false again before it fires
    pub fn save_loaded(&mut self, frame: u64) {
        self.armed.clear();
        self.link.save_loaded(frame);
    }

    /// once a frame, while the game's running; w/ cheats on nothing is earned, a check has to be seen false again after
    pub fn frame(&mut self, system: &mut System, facts: &Facts, frame: u64) {
        self.link.frame();
        if facts.cheating {
            self.armed.clear();
            return;
        }
        for achievement in self.list {
            if self.has(achievement.event) {
                continue;
            }
            let earned = (achievement.check)(system, facts);
            if !earned {
                self.armed.insert(achievement.event);
            } else if self.armed.contains(achievement.event) {
                self.unlock(achievement, frame);
            }
        }
    }

    fn unlock(&mut self, achievement: &'static Achievement, frame: u64) {
        log::info!("achievement: {} ({})", achievement.title, achievement.event);
        self.unlocked.insert(achievement.event.to_owned(), now());
        self.link.event(achievement.event, frame, false);
        self.news.push(achievement);
        self.save();
    }

    fn save(&self) {
        let Some(path) = &self.path else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = toml::to_string(&self.unlocked) {
            let temp = path.with_extension("toml.new");
            if std::fs::write(&temp, text).is_ok() {
                let _ = std::fs::rename(&temp, path);
            }
        }
    }

    /// the list RecompLauncher hosts, made from the same table the game checks
    /// cheats are the game's own menu's, not boot settings, so no voids: turning one on sends casual instead
    pub fn events_list_json(list: &[Achievement], game: &str, console: &str, versions: &str) -> String {
        let mut out = format!("{{\n  \"format\": 1,\n  \"game\": \"{game}\",\n  \"source\": \"events\",\n  \"console\": \"{console}\",\n  \"versions\": \"{versions}\",\n  \"achievements\": [\n");
        for (index, achievement) in list.iter().enumerate() {
            let kind = match achievement.kind {
                Kind::Progression => ", \"type\": \"progression\"",
                Kind::Win => ", \"type\": \"win\"",
                Kind::Missable => ", \"type\": \"missable\"",
                Kind::Other => "",
            };
            let bonus = if achievement.bonus { ", \"bonus\": true" } else { "" };
            out.push_str(&format!(
                "    {{\"id\": {}, \"title\": \"{}\", \"description\": \"{}\", \"points\": {}{kind}{bonus}, \"event\": \"{}\"}}{}\n",
                index + 1,
                achievement.title,
                achievement.description,
                achievement.points,
                achievement.event,
                if index + 1 < list.len() { "," } else { "" }
            ));
        }
        out.push_str("  ]\n}\n");
        out
    }
}
