//! the remaster's engine, the same for every game: a game's profile (games/*.rs) lists its options, its cheats,
//! its achievements and what they do to its memory, this runs them each frame, keeps them between sessions,
//! and tells the app what to do for them (save a state, run faster, show a toast)
//!
//! what a game does is read from where it can be seen w/o knowing its code: the files it reads from its RomFS
//! (the music playing says battle, boss, victory) and the few places in its memory a profile knows

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use zakuro_core::System;

use super::achievements::{Achievement, Tracker};
use super::romfs_map::RomfsMap;
use super::{Choice, Options};

/// what a game brings to the remaster
pub struct Profile {
    pub program_id: u64,
    pub name: &'static str,
    /// its id in RecompLauncher's catalog, the achievement list's "game"
    pub launcher_id: &'static str,
    pub version: &'static str,
    /// the Remaster tab's options, each one's first choice is the game as it shipped
    pub remaster: &'static [Choice],
    /// the Cheats tab's, all off by default; any on and no achievement is earned
    pub cheats: &'static [Choice],
    pub achievements: &'static [Achievement],
    /// the statistics the Progress tab shows, by key, w/ their names
    pub stats: &'static [(&'static str, &'static str)],
    /// a music file's name (STRM_BGM_...) to 0 no battle, 1 a battle, 2 a boss, 3 the fanfare of a win, 4 a perfect win
    pub music: fn(&str) -> u8,
    /// is a game file loaded and being played (not the title screen)
    pub in_game: fn(&mut System) -> bool,
    /// what the player's doing, for RecompLauncher's presence and the save states' names
    pub place: fn(&mut System) -> String,
    /// is there text to read on the top screen (its RGBA), fast text presses A while there is
    pub talking: Option<fn(&[u8]) -> bool>,
    /// the game's own part of the frame: options and cheats doing what they say
    pub tick: fn(&mut Remaster, &mut System, &Facts),
    /// the player's buttons and touch, changed as the remaster needs before the game sees them
    pub input: fn(&mut Remaster, &mut zakuro_core::services::hid::InputState),
    /// the Journal tab: headings and hints, each a (title, short answer, longer note), a "" answer makes a heading
    pub journal: &'static [(&'static str, &'static str, &'static str)],
    /// mods kept apart in the mods folder's packs folder: an option's key and its pack's folder name, in the order
    /// they're laid (later ones win), each used from the next start while its option's on
    pub packs: &'static [(&'static str, &'static str)],
    /// packs the remaster makes itself from the game's own files (a randomizer), each used while its option's on
    pub made: &'static [MadePack],
    /// a folder of an installed pack moved to a pack of its own, used only while both packs' options are on
    pub splits: &'static [Split],
    /// the texture pack's top folders left out, as the options say
    pub textures_left_out: fn(&Remaster) -> &'static [&'static str],
    /// the Remaster tab's pages, every option on one of them
    pub sections: &'static [Section],
    /// the stickers (or items) that can be given, by family: each its id and name
    pub gifts: &'static [(&'static str, &'static [(u16, &'static str)])],
    /// and ready-made sets of them: a name, what's in it, the ids
    pub gift_sets: &'static [(&'static str, &'static str, &'static [u16])],
    /// the levels that can be warped to: area, map, name
    pub warps: &'static [(&'static str, &'static str, &'static str)],
    /// is there a battle w/ enemies still standing, by the game's own memory
    pub fighting: fn(&mut System) -> bool,
    /// does what was asked once, and says how it went
    pub ask: fn(&mut Remaster, &mut System, Ask) -> String,
    /// what's found and what's left, place by place
    pub left: fn(&Remaster, &mut System) -> Vec<Left>,
}

/// a page of the Remaster tab: the options on it, by key
pub struct Section {
    pub title: &'static str,
    pub note: &'static str,
    pub keys: &'static [&'static str],
}

/// something the player asked the game for once, from the menu (not an option that stays on)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// a sticker by its id and name, this many
    Give(u16, &'static str, u32),
    /// one of the profile's gift sets
    GiveSet(usize),
    Heal,
    /// back to where the player came into the room
    Entrance,
    /// one of the profile's warps
    Warp(usize),
}

/// how much there is to find in a place, and how much has been
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Left {
    pub place: String,
    pub found: u32,
    pub all: u32,
    pub note: String,
}

/// a pack's romfs folder, moved out to a pack of its own
pub struct Split {
    pub pack: &'static str,
    pub folder: &'static str,
    pub into: &'static str,
}

/// a pack made from one of the game's own files, remade when what it's made from changes
pub struct MadePack {
    /// the option turning it on
    pub option: &'static str,
    /// its folder in the packs folder
    pub pack: &'static str,
    /// the game file it changes, its path in the RomFS
    pub file: &'static str,
    /// what this make depends on (the options it reads), it's remade when that changes
    pub stamp: fn(&Remaster) -> String,
    /// changes the game's file
    pub make: fn(&Remaster, &mut Vec<u8>),
}

/// the file the stamp a made pack was made with is kept in, in its folder
const MADE_STAMP: &str = "made-with.txt";

/// what happened this frame, for the game's tick and its achievements
#[derive(Debug, Clone, Default)]
pub struct Facts {
    /// the music playing, its file's name w/o the extension
    pub music: String,
    /// a new piece of music started this frame
    pub music_started: Option<String>,
    /// 0 out of battle, 1 a battle, 2 a boss battle
    pub battle: u8,
    /// a battle started this frame, 1 or 2 as above
    pub battle_started: u8,
    /// a battle was won this frame, w/ a perfect bonus or not
    pub won: bool,
    pub perfect: bool,
    /// the boss music was playing when it was won
    pub won_boss: bool,
    /// a battle's music stopped w/o a win (ran away, lost)
    pub battle_left: bool,
    /// a won battle's fanfare ended, the game's back on the field w/ its HP and coins its own again
    pub battle_done: bool,
    /// the RomFS files read this frame
    pub read: Vec<String>,
    pub in_game: bool,
    pub cheating: bool,
    /// the statistics as they are after the game's tick
    pub stats: BTreeMap<String, i64>,
}

impl Facts {
    pub fn stat(&self, key: &str) -> i64 {
        self.stats.get(key).copied().unwrap_or(0)
    }

    pub fn reads(&self, part: &str) -> bool {
        self.read.iter().any(|name| name.contains(part))
    }
}

/// what the app is asked to do for the remaster
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    SaveState { path: PathBuf, label: String, quiet: bool },
    Toast(String),
    /// the game started over (its save files changed under it), and what to tell the player after
    Restart(String),
    /// a picture (PNG bytes) popped up over the game for a moment
    Splash(&'static [u8]),
    /// the controller shaken: big motor, small motor (0 to 65535), milliseconds
    Rumble(u16, u16, u32),
    /// the texture pack opened again, leaving out what the profile's textures_left_out says
    Textures,
    /// a quick shine over Mario: press now (the block's cue)
    Cue,
    /// a mini map to show, or none to hide it
    Minimap(Option<MinimapView>),
    /// the enemies' HP to show in battle, front to back (empty hides them)
    EnemyHp(Vec<EnemyHp>),
    /// what the mini map read, as lines to show (its debug readout), or none when that's off
    MinimapDebug(Option<Vec<String>>),
}

/// an enemy's HP, and whether it's the one the player picked to hit
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnemyHp {
    pub hp: u32,
    pub max: u32,
    pub picked: bool,
}

/// the icon groups a mini map can show, each turned on and off on its own
pub const MAP_GROUPS: [&str; 5] = ["Enemies", "Secrets", "Collectibles", "Places", "Coins"];

/// a thing on a mini map: where it is (x, depth, height), its group (MAP_GROUPS) and its kind within it
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapIcon {
    pub x: f32,
    pub depth: f32,
    pub height: f32,
    pub group: u8,
    pub kind: u8,
    /// already got, shown faint
    pub done: bool,
    /// its own name, when its kind's isn't enough (which enemy)
    pub name: String,
}

/// a piece of a room's floor, all about one height: its triangles and the lines around it, in x, depth
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FloorBand {
    pub height: f32,
    pub triangles: Vec<[[f32; 2]; 3]>,
    pub edges: Vec<[f32; 4]>,
}

/// what a mini map shows, all as (x, depth) on the room's floor
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MinimapView {
    /// where Mario's walked in this room
    pub trail: Vec<[f32; 2]>,
    pub mario: [f32; 2],
    pub mario_height: f32,
    /// which way he last walked (x, depth), none before he has
    pub facing: Option<[f32; 2]>,
    /// the room's floor, lowest first (none: the trail and icons set the bounds)
    pub floor: std::sync::Arc<Vec<FloorBand>>,
    pub icons: Vec<MapIcon>,
    /// MAP_GROUPS shown
    pub groups: [bool; 5],
    /// 1 the whole room, more is closer in around Mario
    pub zoom: f32,
    /// 0 to 1
    pub opacity: f32,
    /// the map's side, as a share of the window's height
    pub size: f32,
    /// where it's been dragged to: its top left corner, as shares of the window (none: the top right corner)
    pub at: Option<[f32; 2]>,
    /// its debug readout's on
    pub debug: bool,
    /// the room's name, for the legend
    pub room: String,
    /// the folder of the player's own icon pictures (<mods>/minimap-icons), if there's one
    pub pictures: Option<PathBuf>,
}

pub struct Remaster {
    pub profile: &'static Profile,
    pub options: Options,
    pub stats: Options,
    pub tracker: Tracker,
    map: RomfsMap,
    pub facts: Facts,
    pub requests: Vec<Request>,
    /// where its save states go, <data>/states/<title id>
    states: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    /// the game's file (a CIA, 3DS...), made packs read the game's own files from it
    rom: Option<PathBuf>,
    /// the frame now, counted from the start
    pub frame: u64,
    /// the game's own working numbers, kept while it runs (not saved): a profile's notes to itself
    pub scratch: BTreeMap<&'static str, i64>,
    last_autosave: u64,
    autosave_next: u32,
    /// the battle music the last frame, and whether the battle was a boss's
    in_battle: u8,
    /// since when its music's been quiet, while it's going
    silent_since: Option<u64>,
    was_boss: bool,
    /// the music being read, by the frame it was last read
    playing: BTreeMap<String, u64>,
    /// when the battle's music stopped w/o a fanfare yet
    battle_over: Option<u64>,
    /// a win's fanfare is playing
    fanfare: bool,
    told_casual: bool,
    was_in_game: bool,
    /// RomFS files made up for a test, as if the game read them next frame
    pub injected: Vec<String>,
    /// what the player's doing, as the profile says it, now and then
    pub facts_place: String,
}

impl Drop for Remaster {
    fn drop(&mut self) {
        self.keep();
    }
}

/// the autosaves kept, round
pub const AUTOSAVES: u32 = 3;
/// a piece of music not read for this many frames has stopped (the game reads each about every 26)
const PLAYING_FRAMES: u64 = 45;
/// how long a battle goes on for w/o its music
const SILENT_BATTLE: u64 = 300;

impl Remaster {
    /// the remaster for the running game, none for a game w/o a profile
    pub fn new(profile: &'static Profile, system: &System, data_dir: Option<&Path>) -> Remaster {
        let program_id = profile.program_id;
        let map = system.title.as_ref().map(RomfsMap::new).unwrap_or_else(RomfsMap::empty);
        log::info!("remaster: {} w/ {} RomFS files known", profile.name, map.len());
        let options = Options::load(data_dir, program_id);
        let stats = Options::load_named(data_dir, program_id, "stats");
        let tracker = Tracker::new(profile.achievements, data_dir, program_id, profile.launcher_id, profile.version);
        let states = data_dir.map(|dir| dir.join("states").join(format!("{program_id:016X}")));
        let remaster = Remaster {
            profile,
            options,
            stats,
            tracker,
            map,
            facts: Facts::default(),
            requests: Vec::new(),
            states,
            data_dir: data_dir.map(Path::to_path_buf),
            rom: system.title.as_ref().map(|title| title.image().path().to_path_buf()),
            frame: 0,
            scratch: BTreeMap::new(),
            last_autosave: 0,
            autosave_next: 1,
            in_battle: 0,
            silent_since: None,
            was_boss: false,
            playing: BTreeMap::new(),
            battle_over: None,
            fanfare: false,
            told_casual: false,
            was_in_game: false,
            injected: Vec::new(),
            facts_place: String::new(),
        };
        if remaster.on("backups") {
            match remaster.back_up_saves() {
                Ok(Some(folder)) => log::info!("remaster: the game's saves backed up to {}", folder.display()),
                Ok(None) => {}
                Err(error) => log::warn!("remaster: the saves weren't backed up, {error}"),
            }
        }
        remaster.write_packs();
        remaster
    }

    /// the game's mods folder (<data>/mods/<title id>), where the player's own files for it go
    pub fn mods_dir(&self) -> Option<PathBuf> {
        Some(zakuro_core::mods::dir(self.data_dir.as_deref()?, self.profile.program_id))
    }

    /// one of the game's own files, as it shipped, read from the game (slow: it opens the game, so once a while)
    pub fn game_file(&self, file: &str) -> Option<Vec<u8>> {
        game_file(self.rom.as_deref()?, file)
    }

    /// an option's value, remaster's or cheat's
    pub fn value(&self, key: &str) -> i64 {
        let choice = self.profile.remaster.iter().chain(self.profile.cheats).find(|choice| choice.key == key);
        match choice {
            Some(choice) => choice.value(&self.options),
            None => self.options.get(key, 0),
        }
    }

    pub fn on(&self, key: &str) -> bool {
        self.value(key) != 0
    }

    pub fn cheating(&self) -> bool {
        self.profile.cheats.iter().any(|choice| choice.value(&self.options) != 0)
    }

    /// a statistic grown by some
    pub fn count(&mut self, key: &str, by: i64) {
        let now = self.stats.get(key, 0);
        self.stats.set(key, now.saturating_add(by));
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.requests.push(Request::Toast(text.into()));
    }

    /// once a frame, after the game ran it
    pub fn frame(&mut self, system: &mut System, frame: u64) {
        self.frame = frame;
        let mut read = self.map.take(&mut system.services.fs.romfs_reads);
        read.append(&mut self.injected);
        let mut facts = Facts { read, ..Facts::default() };
        facts.music = self.facts.music.clone();
        // the music playing: each piece is read again about every 26 frames while it plays, one not read for 45 has stopped
        let mut started = Vec::new();
        for name in facts.read.iter().filter_map(|name| name.strip_prefix("/sound/stream/")).filter(|name| name.starts_with("STRM_BGM_")) {
            let name = name.trim_end_matches(".bcstm").to_owned();
            if self.playing.insert(name.clone(), frame).is_none() {
                started.push(name);
            }
        }
        self.playing.retain(|_, last| frame.saturating_sub(*last) <= PLAYING_FRAMES);
        if let Some(music) = started.last() {
            log::debug!("remaster: music {music}");
            facts.music_started = Some(music.clone());
            facts.music = music.clone();
        }
        let kinds: Vec<u8> = self.playing.keys().map(|name| (self.profile.music)(name)).collect();
        facts.battle = if kinds.contains(&2) { 2 } else if kinds.contains(&1) { 1 } else { 0 };
        let fanfare = kinds.iter().any(|&kind| kind == 3 || kind == 4);
        // between a battle's opening tune and its music (and when its music changes) there's a moment of neither: it's
        // still the same battle while there's someone to fight, for a few seconds at most
        if facts.battle != 0 {
            self.silent_since = None;
        } else if self.in_battle != 0 && !fanfare {
            let since = *self.silent_since.get_or_insert(frame);
            if frame.saturating_sub(since) < SILENT_BATTLE && (self.profile.fighting)(system) {
                facts.battle = self.in_battle;
            }
        }
        if facts.battle != 0 {
            if self.in_battle == 0 && self.battle_over.is_none() {
                facts.battle_started = facts.battle;
                self.was_boss = false;
            }
            self.was_boss |= facts.battle == 2;
            self.battle_over = None;
        } else if self.in_battle != 0 {
            // its music stopped, the win's fanfare comes right after or it was lost or run from
            self.battle_over = Some(frame);
        }
        for kind in started.iter().map(|name| (self.profile.music)(name)).filter(|&kind| kind == 3 || kind == 4) {
            if facts.battle != 0 || self.battle_over.is_some() {
                facts.won = true;
                facts.perfect = kind == 4;
                facts.won_boss = self.was_boss;
                self.battle_over = None;
                self.fanfare = true;
            }
        }
        if facts.won {
            // the battle's over, its music fading out after the fanfare's begun isn't running away
            let music = self.profile.music;
            self.playing.retain(|name, _| !matches!(music(name), 1 | 2));
            facts.battle = 0;
        }
        if self.battle_over.is_some_and(|over| frame.saturating_sub(over) > 150) {
            facts.battle_left = true;
            self.battle_over = None;
        }
        // the win's fanfare over, the game's done w/ the battle
        if self.fanfare && !fanfare && facts.battle == 0 {
            self.fanfare = false;
            facts.battle_done = true;
        }
        self.in_battle = facts.battle;
        facts.in_game = (self.profile.in_game)(system);
        facts.cheating = self.cheating();
        if facts.cheating && !self.told_casual {
            self.tracker.link.casual("Cheats");
            self.told_casual = true;
        }
        if facts.in_game {
            if frame % 60 == 0 {
                self.count("seconds", 1);
            }
            (self.profile.tick)(self, system, &facts);
            if facts.battle_started == 2 && self.on("boss_checkpoint") {
                if let Some(path) = self.boss_path() {
                    self.requests.push(Request::SaveState { path, label: "Boss checkpoint".into(), quiet: false });
                }
            }
            self.autosave(frame, &facts);
            if frame % 30 == 0 {
                self.facts_place = (self.profile.place)(system);
                if facts.battle != 0 {
                    self.facts_place = format!("{} battle, {}", if facts.battle == 2 { "Boss" } else { "In a" }, self.facts_place);
                }
                if frame % 300 == 0 {
                    let place = self.facts_place.clone();
                    self.tracker.link.presence(&place);
                }
            }
        }
        facts.stats = self.stats.all().clone();
        // a file loaded from the title screen: what it already has isn't earned now, each check is seen false first
        if facts.in_game && !self.was_in_game {
            self.tracker.save_loaded(frame);
        }
        self.was_in_game = facts.in_game;
        if facts.in_game {
            self.tracker.frame(system, &facts, frame);
        }
        for achievement in std::mem::take(&mut self.tracker.news) {
            if !self.tracker.link.heard.quiet {
                self.toast(format!("Achievement: {} ({} points)", achievement.title, achievement.points));
            }
        }
        self.facts = facts;
        // kept every 10 seconds and when the game closes
        if frame % 600 == 0 {
            self.keep();
        }
    }

    fn autosave(&mut self, frame: u64, facts: &Facts) {
        let minutes = match self.value("autosave") {
            1 => 5,
            2 => 10,
            3 => 15,
            _ => return,
        };
        if self.last_autosave == 0 {
            self.last_autosave = frame;
        }
        // not in the middle of a battle, the field's the place to come back to
        if facts.battle != 0 || frame < self.last_autosave + minutes * 60 * 60 {
            return;
        }
        self.last_autosave = frame;
        if let Some(path) = self.autosave_path(self.autosave_next) {
            self.requests.push(Request::SaveState { path, label: format!("Autosave {}", self.autosave_next), quiet: true });
        }
        self.autosave_next = self.autosave_next % AUTOSAVES + 1;
    }

    pub fn boss_path(&self) -> Option<PathBuf> {
        Some(self.states.as_ref()?.join("boss-checkpoint.state"))
    }

    pub fn autosave_path(&self, number: u32) -> Option<PathBuf> {
        Some(self.states.as_ref()?.join(format!("autosave-{number}.state")))
    }

    /// the newest autosave
    pub fn newest_autosave(&self) -> Option<PathBuf> {
        (1..=AUTOSAVES)
            .filter_map(|number| self.autosave_path(number))
            .filter_map(|path| Some((std::fs::metadata(&path).ok()?.modified().ok()?, path)))
            .max_by_key(|(when, _)| *when)
            .map(|(_, path)| path)
    }

    /// a save state was loaded: what was seen b4 doesn't count, and it's not a Ranked run any more
    pub fn state_loaded(&mut self) {
        self.tracker.save_loaded(self.frame);
        self.tracker.link.casual("Save states");
        self.in_battle = 0;
        // code a game's options put in is looked at again (the state may have its own, or the game's own)
        self.scratch.remove("target_patched");
        self.scratch.remove("escape_patched");
        self.playing.clear();
        self.battle_over = None;
        self.fanfare = false;
        self.facts.music.clear();
    }

    /// writes the options and statistics when they changed
    pub fn keep(&mut self) {
        self.options.save();
        self.stats.save();
        self.write_packs();
    }

    /// the packs list for the next start, the packs whose options are on (and any not in the profile), when it changed
    pub fn write_packs(&self) {
        let Some(data_dir) = &self.data_dir else { return };
        for made in self.profile.made.iter().filter(|made| self.on(made.option)) {
            self.make_pack(data_dir, made);
        }
        let packs_dir = zakuro_core::mods::dir(data_dir, self.profile.program_id).join(zakuro_core::mods::PACKS);
        for split in self.profile.splits {
            let from = packs_dir.join(split.pack).join("romfs").join(split.folder);
            if from.is_dir() {
                let to = packs_dir.join(split.into).join("romfs").join(split.folder);
                match move_tree(&from, &to) {
                    Ok(()) => log::info!("remaster: {} moved to its own pack, {}", from.display(), split.into),
                    Err(error) => log::warn!("remaster: moving {}: {error}", from.display()),
                }
            }
        }
        let have = zakuro_core::mods::packs(data_dir, self.profile.program_id);
        if have.is_empty() {
            return;
        }
        let known = |name: &String| {
            self.profile.packs.iter().any(|(_, folder)| folder == name) || self.profile.made.iter().any(|made| made.pack == name)
        };
        let every = self.profile.packs.iter().copied().chain(self.profile.made.iter().map(|made| (made.option, made.pack)));
        // a split pack is used w/ the pack it came out of
        let source_on = |folder: &str| match self.profile.splits.iter().find(|split| split.into == folder) {
            Some(split) => self.profile.packs.iter().find(|(_, name)| *name == split.pack).is_none_or(|(key, _)| self.on(key)),
            None => true,
        };
        let mut on: Vec<String> = every
            .filter(|(key, folder)| self.on(key) && source_on(folder) && have.iter().any(|name| name == folder))
            .map(|(_, folder)| folder.to_owned())
            .collect();
        on.extend(have.iter().filter(|name| !known(name)).cloned());
        let file = zakuro_core::mods::dir(data_dir, self.profile.program_id).join(zakuro_core::mods::PACKS_ON);
        let text = on.join("\n") + "\n";
        if std::fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
            match std::fs::write(&file, &text) {
                Ok(()) => log::info!("remaster: mod packs from the next start: {on:?}"),
                Err(error) => log::warn!("remaster: writing {}: {error}", file.display()),
            }
        }
    }

    /// a made pack's file made again from the game's own, when what it's made with changed
    fn make_pack(&self, data_dir: &Path, made: &MadePack) {
        let folder = zakuro_core::mods::dir(data_dir, self.profile.program_id).join(zakuro_core::mods::PACKS).join(made.pack);
        let stamp = (made.stamp)(self);
        let target = folder.join("romfs").join(made.file);
        if target.is_file() && std::fs::read_to_string(folder.join(MADE_STAMP)).ok().as_deref() == Some(stamp.as_str()) {
            return;
        }
        let Some(mut bytes) = self.rom.as_deref().and_then(|rom| game_file(rom, made.file)) else {
            log::warn!("remaster: {} can't be made, the game's {} wasn't read", made.pack, made.file);
            return;
        };
        (made.make)(self, &mut bytes);
        let written = target.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&target, &bytes));
        match written.and_then(|()| std::fs::write(folder.join(MADE_STAMP), &stamp)) {
            Ok(()) => log::info!("remaster: made the {} pack ({stamp})", made.pack),
            Err(error) => log::warn!("remaster: making the {} pack: {error}", made.pack),
        }
    }

    /// the game's own saves copied into <data>/backups/<title id>/<date>, the newest 10 kept
    /// the game's own save files' folder
    pub fn save_dir(&self) -> Option<PathBuf> {
        Some(self.data_dir.as_ref()?.join("user").join("savedata").join(format!("{:016X}", self.profile.program_id)))
    }

    pub fn back_up_saves(&self) -> Result<Option<PathBuf>, String> {
        let Some(data_dir) = &self.data_dir else { return Ok(None) };
        let id = format!("{:016X}", self.profile.program_id);
        let saves = data_dir.join("user").join("savedata").join(&id);
        if !saves.is_dir() {
            return Ok(None);
        }
        let backups = data_dir.join("backups").join(&id);
        let folder = backups.join(stamp(std::time::SystemTime::now()));
        copy_dir(&saves, &folder).map_err(|error| error.to_string())?;
        let mut old: Vec<PathBuf> = std::fs::read_dir(&backups).map_err(|error| error.to_string())?.flatten().map(|entry| entry.path()).filter(|path| path.is_dir()).collect();
        old.sort();
        while old.len() > 10 {
            let _ = std::fs::remove_dir_all(old.remove(0));
        }
        Ok(Some(folder))
    }

    /// the Remaster tab's preset: the remaster as recommended, the game as it shipped, or the player's own mix
    pub fn style(&self) -> &'static str {
        let all = self.profile.remaster;
        if all.iter().all(|choice| choice.value(&self.options) == 0) {
            "Original game"
        } else if all.iter().all(|choice| choice.value(&self.options) == choice.default) {
            "Remaster (recommended)"
        } else {
            "Custom"
        }
    }

    /// to the next preset: recommended, then the game as it shipped
    pub fn next_style(&mut self) {
        let keys: Vec<&str> = self.profile.remaster.iter().map(|choice| choice.key).collect();
        if self.style() == "Remaster (recommended)" {
            for key in keys {
                self.options.set(key, 0);
            }
        } else {
            self.options.clear(&keys);
        }
        self.options.save();
    }

    /// every cheat off
    pub fn cheats_off(&mut self) {
        for choice in self.profile.cheats {
            self.options.set(choice.key, 0);
        }
        self.options.save();
    }
}

/// a folder's files copied into another, folders and all
/// one of the game's own files, as it shipped (no mods), read from the game at rom
fn game_file(rom: &Path, file: &str) -> Option<Vec<u8>> {
    let title = zakuro_fs::Title::load(rom).ok()?;
    let entry = title.romfs.as_ref()?.lookup(file).ok()?;
    Some(title.read_romfs(&entry, 0, entry.data_size as usize)?.to_vec())
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// a time as 2026-12-10_21-47-05 (UTC), sorting as it reads
pub fn stamp(time: std::time::SystemTime) -> String {
    let seconds = time.duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs()) as i64;
    let (days, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // days since 1970 to a date, Howard Hinnant's civil_from_days
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}_{:02}-{:02}-{:02}", rest / 3600, rest / 60 % 60, rest % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_read_as_dates() {
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_796_939_225);
        assert_eq!(stamp(time), "2026-12-10_21-47-05");
        assert_eq!(stamp(std::time::UNIX_EPOCH), "1970-01-01_00-00-00");
    }
}

/// moves the files under from to the same places under to (over what's there), then takes away from's folders
fn move_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        if source.is_dir() {
            move_tree(&source, &target)?;
        } else {
            if target.is_file() {
                std::fs::remove_file(&target)?;
            }
            std::fs::rename(&source, &target)?;
        }
    }
    std::fs::remove_dir(from)
}
