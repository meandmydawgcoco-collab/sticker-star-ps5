//! Paper Mario: Sticker Star (Europe, 00040000000A5F00), the remaster's own part for it
//!
//! where things are: in the save data, the same 9904 bytes as a pm4_N.bin save file, kept in memory while playing.
//! it's at 0x082BE68C after a new game and 0x082BE77C after one continued (copies of it follow), so it's found by
//! its header. in it: +0x48 the area (MAC_1, W2_OAS...), +0x58 the map (mac_1_31...), +0x148 coins, +0x14C HP,
//! +0x150 max HP, +0x1E0 the album (pages of a 10 byte header and 15 stickers of 10 bytes), +0xD24 the album's
//! pages, +0x1B50 the story's flags
//! battles are told by their music: the game streams it from its RomFS, STRM_BGM_NORMAL_BATTLE_*, the bosses' own,
//! and STRM_BGM_BATTLE_WIN(_PERFECT) when one's won

use zakuro_core::System;

use crate::qol::achievements::{Achievement, Kind};
use crate::qol::remaster::{Ask, Facts, Left, MadePack, Profile, Remaster, Section, Split};
use crate::qol::Choice;

pub const PROGRAM_ID: u64 = 0x0004_0000_000A_5F00;

// where in the save data
const AREA: u32 = 0x48;
const MAP: u32 = 0x58;
const COINS: u32 = 0x148;
const HP: u32 = 0x14C;
const MAX_HP: u32 = 0x150;
const PAGES: u32 = 0xD24;
pub const ALBUM: u32 = 0x1E0;
pub const FLAGS: u32 = 0x1B50;
/// the save data's size, a save file's
pub const SAVE_SIZE: usize = 9904;

/// the save data's first bytes, every save's: a version and "product" in UTF-16
const SAVE_HEADER: [u8; 16] = [0xF6, 0x04, 0x33, 0x01, 0x14, 0x07, 0, 0, 0, 0, 0, 0, 0x70, 0, 0x72, 0];
/// where it's looked for
const SEARCH_FROM: u32 = 0x0820_0000;
const SEARCH_LEN: usize = 0x20_0000;

/// where the save data was last found
static BASE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// the save data's address, 0 while there's none (the title screen)
/// the game keeps up to three copies w/ the same header: the live one, first in memory, the one it writes to the
/// save file, and the file select's (made at the title screen, before the live one); the first is used, looked
/// for again about every second, so the file select's isn't kept once the game's loaded
pub fn base(system: &mut System) -> u32 {
    use std::sync::atomic::Ordering;
    static LAST_LOOK: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let known = BASE.load(Ordering::Relaxed);
    let due = {
        let mut last = LAST_LOOK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let due = last.is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(1));
        if due {
            *last = Some(std::time::Instant::now());
        }
        due
    };
    if !due && known == 0 {
        return 0;
    }
    let mut still = false;
    if known != 0 {
        let mut head = [0u8; 16];
        system.memory.read_bytes(known, &mut head);
        still = head == SAVE_HEADER;
        if still && !due {
            return known;
        }
    }
    // the one known's still there: only one before it would be used instead
    let mut area = vec![0u8; if still { (known - SEARCH_FROM) as usize + SAVE_HEADER.len() } else { SEARCH_LEN }];
    system.memory.read_bytes(SEARCH_FROM, &mut area);
    let found = first_save(&area).map_or(0, |at| SEARCH_FROM + at as u32);
    if found != known {
        log::info!("sticker star: save data at {found:#010X}");
    }
    BASE.store(found, Ordering::Relaxed);
    found
}

/// where the first save header is in area
fn first_save(area: &[u8]) -> Option<usize> {
    // its first word alone rules nearly everything out
    let first = u32::from_le_bytes([SAVE_HEADER[0], SAVE_HEADER[1], SAVE_HEADER[2], SAVE_HEADER[3]]);
    area.chunks_exact(4)
        .enumerate()
        .filter(|(_, word)| u32::from_le_bytes([word[0], word[1], word[2], word[3]]) == first)
        .map(|(at, _)| at * 4)
        .find(|&at| area.get(at..at + SAVE_HEADER.len()) == Some(&SAVE_HEADER[..]))
}

/// the most coins the game shows
const COINS_MOST: u32 = 9999;
/// the max HP level-ups go to, the game's own HP-Up hearts go on past it
const LEVEL_HP_MOST: u32 = 100;

/// reads from the save data, 0 while there's none
fn word(system: &mut System, at: u32) -> u32 {
    let base = base(system);
    if base == 0 {
        return 0;
    }
    let mut bytes = [0u8; 4];
    system.memory.read_bytes(base + at, &mut bytes);
    u32::from_le_bytes(bytes)
}

/// writes into the save data, nothing while there's none
fn set_word(system: &mut System, at: u32, value: u32) {
    let base = base(system);
    if base != 0 {
        system.memory.write_bytes(base + at, &value.to_le_bytes());
    }
}

/// a piece of the save data
fn read(system: &mut System, at: u32, into: &mut [u8]) -> bool {
    let base = base(system);
    if base != 0 {
        system.memory.read_bytes(base + at, into);
    }
    base != 0
}

fn write(system: &mut System, at: u32, bytes: &[u8]) {
    let base = base(system);
    if base != 0 {
        system.memory.write_bytes(base + at, bytes);
    }
}

fn text(system: &mut System, at: u32) -> String {
    let base = base(system);
    if base == 0 {
        return String::new();
    }
    let mut bytes = [0u8; 16];
    system.memory.read_bytes(base + at, &mut bytes);
    let end = bytes.iter().position(|&byte| byte == 0).unwrap_or(bytes.len());
    bytes[..end].iter().filter(|byte| byte.is_ascii_graphic()).map(|&byte| byte as char).collect()
}

pub fn area(system: &mut System) -> String {
    text(system, AREA)
}

fn in_game(system: &mut System) -> bool {
    let area = area(system);
    let max = word(system, MAX_HP);
    area.len() >= 3 && area.bytes().next().is_some_and(|byte| byte.is_ascii_uppercase()) && (5..=999).contains(&max)
}

/// the world an area is in, 0 Decalburg and the rest of the hub
pub fn world(area: &str) -> u8 {
    match area.get(..3) {
        Some("HEI" | "IWA") => 1,
        Some(prefix) if prefix.starts_with('W') => prefix[1..2].parse().unwrap_or(0),
        _ => 0,
    }
}

fn place(system: &mut System) -> String {
    let area = area(system);
    let map = text(system, MAP);
    let world = world(&area);
    let hp = (word(system, HP), word(system, MAX_HP));
    match (world, area.as_str()) {
        (0, area) if area.starts_with("MAC") => format!("Decalburg, HP {}/{}", hp.0, hp.1),
        (0, _) => format!("{map}, HP {}/{}", hp.0, hp.1),
        (world, _) => format!("World {world} ({map}), HP {}/{}", hp.0, hp.1),
    }
}

fn music(name: &str) -> u8 {
    if name.starts_with("STRM_BGM_BATTLE_WIN_PERFECT") {
        4
    } else if name.starts_with("STRM_BGM_BATTLE_WIN") {
        3
    } else if name.contains("NORMAL_BATTLE") {
        1
    } else if name.contains("BOSS_BATTLE") || name.contains("_BATTLE") || name.starts_with("STRM_BGM_BTL_") {
        // the bosses': world bosses, Kamek, Bowser, Bowser Jr., Petey (HANACHAN), and the Things' own
        2
    } else {
        0
    }
}

/// the top screen has the game's paper speech box across it (tan paper over most of a band at the top or bottom)
fn talking(top: &[u8]) -> bool {
    const WIDTH: usize = 400;
    if top.len() < WIDTH * 240 * 4 {
        return false;
    }
    let parchment = |x: usize, y: usize| {
        let at = (y * WIDTH + x) * 4;
        let [r, g, b] = [top[at] as i32, top[at + 1] as i32, top[at + 2] as i32];
        // warm tan paper: the game's own cream box and the TTYD pack's darker brown one both are
        (110..=250).contains(&r) && r >= g && g >= b && (25..=110).contains(&(r - b)) && g - b >= 15 && r - g <= 40
    };
    let band = |from: usize, to: usize| {
        let (mut hits, mut all) = (0, 0);
        for y in (from..to).step_by(2) {
            for x in (40..360).step_by(4) {
                all += 1;
                hits += usize::from(parchment(x, y));
            }
        }
        // a box is 0.93 and up of its band, the rest of the game 0.24 at most (tried on both looks)
        hits * 10 > all * 6
    };
    band(8, 70) || band(170, 232)
}

const REMASTER: &[Choice] = &[
    Choice {
        key: "rewards",
        label: "Battle rewards",
        note: "Every win pays coins: more for a win streak, a lot for a boss. Gives battles a point.",
        choices: &["Off", "On"],
        default: 1,
    },
    Choice {
        key: "heal",
        label: "Heal after battles",
        note: "Some HP back after every win.",
        choices: &["Off", "25%", "50%", "Full"],
        default: 1,
    },
    Choice {
        key: "levels",
        label: "Level-ups",
        note: "Like Thousand-Year Door: wins give Star Points by how much stronger the enemies are than Mario's level (weak ones give 1), 100 is a level: +5 max HP and a full heal, up to the game's own 100 max HP. Off keeps HP-Up hearts the only way up.",
        choices: &["Off", "On"],
        default: 0,
    },
    Choice {
        key: "battle_speed",
        label: "Battle speed",
        note: "Battles run faster, the field at normal speed. Sound is off while faster.",
        choices: &["1x", "2x", "4x"],
        default: 0,
    },
    Choice {
        key: "boss_checkpoint",
        label: "Boss checkpoint",
        note: "A save state as each boss battle starts. Retry it from this tab, sticker choices and all.",
        choices: &["Off", "On"],
        default: 1,
    },
    Choice {
        key: "autosave",
        label: "Autosave",
        note: "A save state every few minutes on the field, the last 3 kept. Load it from the Save states tab.",
        choices: &["Off", "5 min", "10 min", "15 min"],
        default: 2,
    },
    Choice {
        key: "backups",
        label: "Save backups",
        note: "The game's own save files copied at every start, the last 10 kept (backups folder in Zakuro's data).",
        choices: &["Off", "On"],
        default: 1,
    },
    Choice {
        key: "drops",
        label: "Sticker drops",
        note: "A chance of a free sticker after each win (Jumps, Hammers, Mushrooms, Flowers), so fights pay you back in stickers too.",
        choices: &["Off", "Sometimes", "Always"],
        default: 1,
    },
    Choice {
        key: "block",
        label: "Timed block",
        note: "In battle, tap A once just as an enemy's attack lands (not before): no damage. With counter, the attacker takes a hit back too. Mashing A doesn't count.",
        choices: &["Off", "Block", "Block + counter"],
        default: 2,
    },
    Choice {
        key: "block_timing",
        label: "Block timing",
        note: "How exact the timed block's press must be. Easy: from when the gold cue appears until a moment after the hit (half a second). Regular: half that, around the moment the cue is brightest. Hard: a quarter, right on that moment.",
        choices: &["Easy", "Regular", "Hard"],
        default: 1,
    },
    Choice {
        key: "basics",
        label: "Jump & Hammer never run out",
        note: "Out of battle, when your album has no Jump (or no Hammer) left, a used one comes back.",
        choices: &["Off", "On"],
        default: 1,
    },
    Choice {
        key: "refund",
        label: "Give back Jumps & Hammers after battle",
        note: "Plain Jump and Hammer stickers you used in a battle come back to the same spot in your album after it ends, so basic attacks are free. Shiny and other stickers are still used up.",
        choices: &["Off", "On"],
        default: 1,
    },
    Choice {
        key: "hard",
        label: "Difficulty",
        note: "Hard: enemies have 1.5x HP and hit 1 harder, and battles give half the coins. Very hard: 2x HP, hit 2 harder, a quarter of the coins. Normal is the game as it shipped.",
        choices: &["Normal", "Hard", "Very hard"],
        default: 0,
    },
    Choice {
        key: "slowmo",
        label: "Battle slow motion",
        note: "Runs battles at half speed so the Battle Spinner and action commands are easier to time. Hold ZL: only while the left trigger is held. Always: every battle.",
        choices: &["Off", "Hold ZL", "Always"],
        default: 0,
    },
    Choice {
        key: "hud",
        label: "One-screen layout",
        note: "With Display > Smart layout on: one 16:9 picture. Out of battle the bottom screen is a small corner map; in battle the sticker album sits as a panel at the top middle, over the sky. Off: Zakuro's own layout.",
        choices: &["Off", "On"],
        default: 1,
    },
    Choice {
        key: "target",
        label: "Choose target",
        note: "In battle, LT / RT (ZL / ZR) picks which enemy your stickers go for, before or after you pick them: the game's red marker moves to it. Stickers that hit several enemies still hit them all. Off: the game picks the front enemy.",
        choices: &["Off", "On"],
        default: 1,
    },
    Choice {
        key: "enemy_hp",
        label: "Enemy HP",
        note: "In battle, each enemy's own HP in a small list on the right, front to back. The game only shows them added together. The one you picked with Choose target is marked.",
        choices: &["Off", "On"],
        default: 0,
    },
    Choice {
        key: "menu_pause",
        label: "Pause while this menu is open",
        note: "The game waits while you're in here, so nothing walks into you. Off: it keeps running behind the menu.",
        choices: &["Off", "On"],
        default: 1,
    },
    Choice {
        key: "minimap",
        label: "Mini map",
        note: "A map in the top right corner while exploring: the room's floor, the path you've walked, you and icons for what's in the room. It hides in battles, menus and on the world map. On a controller, flick the right stick: up shows or hides it, down opens its icon list, left / right zoom. On a keyboard, M shows or hides it and N opens the icon list.",
        choices: &["Off", "On"],
        default: 0,
    },
    Choice { key: "map_enemies", label: "Show enemies", note: "Enemies where they are right now; beaten ones are gone.", choices: &["Off", "On"], default: 1 },
    Choice { key: "map_secrets", label: "Show secrets (spoilers)", note: "HP-Up Hearts, hidden blocks, blocks only Paperize finds, and Luigi.", choices: &["Off", "On"], default: 1 },
    Choice { key: "map_items", label: "Show collectibles", note: "Comet Pieces, Things, scraps, ? Blocks not hit yet, stickers and hearts still lying in the room.", choices: &["Off", "On"], default: 1 },
    Choice { key: "map_places", label: "Show places", note: "Save Blocks, Heart Blocks, exits, pipes, doors, Toads and signs.", choices: &["Off", "On"], default: 1 },
    Choice { key: "map_coins", label: "Show coins", note: "Small dots for coins lying in the room.", choices: &["Off", "On"], default: 0 },
    Choice { key: "map_zoom", label: "Zoom", note: "Whole room, or closer in around you.", choices: &["Whole room", "2x", "3x", "4x"], default: 0 },
    Choice { key: "map_opacity", label: "Opacity", note: "How see-through the map is.", choices: &["100%", "85%", "70%", "50%"], default: 1 },
    Choice { key: "map_debug", label: "Debug readout", note: "Shows what the map read, in the bottom left corner: which Zakuro this is, the room, where Mario is, and whether the room's shape and the icon pictures were found.", choices: &["Off", "On"], default: 0 },
    Choice { key: "map_size", label: "Size", note: "How big the map is. With a mouse it can also be dragged anywhere (double-click puts it back in the corner).", choices: &["Small", "Medium", "Large"], default: 1 },
    Choice {
        key: "block_cue",
        label: "Block cue",
        note: "A gold shine on Mario's glove just before an enemy's hit: press B (A) when it's brightest for a counter. It works from an enemy's first attack when the enemy comes over to Mario; attacks from afar (throws) get it from their second time on.",
        choices: &["Off", "On"],
        default: 1,
    },
    Choice {
        key: "album_peek",
        label: "Album while exploring",
        note: "With the one-screen layout: Shown keeps the album in the corner. On tap: it shows for a few seconds when you tap the screen or press SELECT or START, and in menus and battles as before.",
        choices: &["Shown", "On tap"],
        default: 1,
    },
    Choice {
        key: "start_speed",
        label: "Hold START for 4x speed",
        note: "Holding START runs the game 4 times as fast while held; a short press is START as always.",
        choices: &["Off", "On"],
        default: 1,
    },
    Choice {
        key: "rumble",
        label: "Controller rumble",
        note: "Shakes the controller on a block, a counter, a hit you take, a win and a new sticker. Uses the controller's rumble motors (the Ally's included).",
        choices: &["Off", "Light", "Strong"],
        default: 1,
    },
    Choice {
        key: "mod_ttyd",
        label: "Mod: TTYD-style pack",
        note: "The TTYD-style look pack's game files (models and the like), if installed. Its pictures are the Texture pack row. From the next start.",
        choices: &["Off", "On"],
        default: 1,
    },
    Choice {
        key: "mod_music",
        label: "Mod music",
        note: "Off: the game's own music everywhere, with the TTYD-style pack's looks kept. From the next start.",
        choices: &["Original", "TTYD-style pack's"],
        default: 1,
    },
    Choice {
        key: "mod_icons",
        label: "Sticker pictures",
        note: "Original: the game's own sticker pictures (in the album and everywhere), with the rest of the texture pack kept. Changes at once.",
        choices: &["Original", "Texture pack's"],
        default: 1,
    },
    Choice {
        key: "mod_boss",
        label: "Mod: Royal Sticker boss defense",
        note: "HunterXuman's mod, if installed: Royal Sticker bosses defend like Shiny enemies, Bowser Jr. and Whomp have no defense. From the next start.",
        choices: &["Off", "On"],
        default: 1,
    },
    Choice {
        key: "mod_dialogue",
        label: "Mod: Skippable dialogue",
        note: "A community mod, if installed, that lets you skip speech. From the next start.",
        choices: &["Off", "On"],
        default: 0,
    },
    Choice {
        key: "mod_intro",
        label: "Mod: Skip intro (community)",
        note: "A community mod, if installed, that cuts the opening. The remaster's own Skip the intro option is separate. From the next start.",
        choices: &["Off", "On"],
        default: 0,
    },
    Choice {
        key: "rando",
        label: "Sticker randomizer",
        note: "Shuffles which battle sticker lies at each spot in the world (same-size stickers trade places). Things, HP-Up hearts, Decalburg and its tutorial stay as they were. Best on a new game. From the next start.",
        choices: &["Off", "On"],
        default: 0,
    },
    Choice {
        key: "rando_seed",
        label: "Randomizer seed",
        note: "Which shuffle: the same seed always gives the same stickers, so a seed can be shared. From the next start.",
        choices: &SEEDS,
        default: 0,
    },
    Choice {
        key: "run_mash",
        label: "Running away",
        note: "Mash A: after tapping Run Away, mash A while Mario runs; the screen darkens as you go and he gets away when it's dark. Stronger enemies take faster mashing. Battles the game won't let you leave stay that way. Game's own: a roll of the dice. From the next start.",
        choices: &["Game's own", "Mash A"],
        default: 1,
    },
    Choice {
        key: "skip_intro",
        label: "Skip the intro",
        note: "A NEW game: once you land in the wrecked town, the hide-and-seek is skipped. The game restarts; pick the file it names. You start in the fixed Decalburg with a set of starter stickers.",
        choices: &["Off", "On"],
        default: 0,
    },
];

/// the Remaster tab's pages
const SECTIONS: &[Section] = &[
    Section { title: "Battle", note: "Blocking, targets, running away, difficulty, speed and boss retries.", keys: &["block", "block_timing", "block_cue", "target", "enemy_hp", "run_mash", "hard", "battle_speed", "slowmo", "boss_checkpoint"] },
    Section { title: "Rewards and stickers", note: "What a win gives you, and how stickers come back.", keys: &["rewards", "heal", "levels", "drops", "basics", "refund"] },
    Section { title: "Mini map", note: "The live map while exploring, and what it shows.", keys: &["minimap", "map_zoom", "map_size", "map_opacity", "map_enemies", "map_items", "map_places", "map_secrets", "map_coins", "map_debug"] },
    Section { title: "Screen and controls", note: "The one-screen layout, the album, rumble and this menu.", keys: &["hud", "album_peek", "rumble", "start_speed", "menu_pause"] },
    Section { title: "Saves and new game", note: "Autosaves, backups, and skipping the intro.", keys: &["autosave", "backups", "skip_intro"] },
    Section { title: "Mods and randomizer", note: "Texture packs and other mods you installed, and the sticker shuffle.", keys: &["mod_ttyd", "mod_icons", "mod_music", "mod_boss", "mod_dialogue", "mod_intro", "rando", "rando_seed"] },
];

const CHEATS: &[Choice] = &[
    Choice { key: "c_hp", label: "Infinite HP", note: "HP stays full, in battle and out.", choices: &["Off", "On"], default: 0 },
    Choice { key: "c_maxhp", label: "Max HP", note: "Max HP set high. Turning it off keeps what it set.", choices: &["Off", "100", "175"], default: 0 },
    Choice { key: "c_coins", label: "Max coins", note: "Coins kept at 9,999.", choices: &["Off", "On"], default: 0 },
    Choice {
        key: "c_pages",
        label: "Full album",
        note: "The album's pages at the most (the CTRPF list's 18 pages code). Not tried in a game far along yet.",
        choices: &["Off", "On"],
        default: 0,
    },
];

/// the Give a sticker cheat: a page a family, each sticker its id (its record in kdm_item_data) and its English name
const G_JUMP: [(u16, &str); 27] = [(0x0F, "Worn-Out Jump"), (0x10, "Jump"), (0x11, "Shiny Jump"), (0x12, "Flashy Jump"), (0x13, "Iron Jump"), (0x14, "Shiny Iron Jump"), (0x15, "Flashy Iron Jump"), (0x16, "Big Shiny Iron Jump"), (0x17, "Megaflash Iron Jump"), (0x18, "Big Shiny Jump"), (0x19, "Megaflash Jump"), (0x1A, "Hopslipper"), (0x1B, "Shiny Hopslipper"), (0x1C, "Flashy Hopslipper"), (0x1D, "Big Shiny Hopslipper"), (0x1E, "Megaflash Hopslipper"), (0x1F, "Flashy Infinijump"), (0x20, "Big Shiny Infinijump"), (0x21, "Megaflash Infinijump"), (0x22, "Line Jump"), (0x23, "Shiny Line Jump"), (0x24, "Flashy Line Jump"), (0x25, "Big Shiny Line Jump"), (0x26, "Megaflash Line Jump"), (0x27, "Flashy Clone Jump"), (0x28, "Big Shiny Clone Jump"), (0x29, "Megaflash Clone Jump")];
const G_HAMMER: [(u16, &str); 30] = [(0x2A, "Worn-Out Hammer"), (0x2B, "Hammer"), (0x2C, "Shiny Hammer"), (0x2D, "Flashy Hammer"), (0x2E, "Big Shiny Hammer"), (0x2F, "Megaflash Hammer"), (0x30, "Eekhammer"), (0x31, "Shiny Eekhammer"), (0x32, "Flashy Eekhammer"), (0x33, "Big Shiny Eekhammer"), (0x34, "Megaflash Eekhammer"), (0x35, "Hurlhammer"), (0x36, "Shiny Hurlhammer"), (0x37, "Flashy Hurlhammer"), (0x38, "Big Shiny Hurlhammer"), (0x39, "Megaflash Hurlhammer"), (0x3A, "Slaphammer"), (0x3B, "Shiny Slaphammer"), (0x3C, "Flashy Slaphammer"), (0x3D, "Big Shiny Slaphammer"), (0x3E, "Megaflash Slaphammer"), (0x3F, "Baahammer"), (0x40, "Big Shiny Baahammer"), (0x41, "Megaflash Baahammer"), (0x42, "Burnhammer"), (0x43, "Big Shiny Burnhammer"), (0x44, "Megaflash Burnhammer"), (0x45, "Chillhammer"), (0x46, "Big Shiny Chillhammer"), (0x47, "Megaflash Chillhammer")];
const G_BOOT: [(u16, &str); 9] = [(0x5A, "Super Boot"), (0x5B, "Shiny Super Boot"), (0x5C, "Tail"), (0x5D, "Shiny Tail"), (0x5E, "Frog Suit"), (0x5F, "Shiny Frog Suit"), (0x60, "Spike Helmet"), (0x61, "Shiny Spike Helmet"), (0x62, "Flashy Spike Helmet")];
const G_FLOWER: [(u16, &str); 6] = [(0x63, "Fire Flower"), (0x64, "Shiny Fire Flower"), (0x65, "Flashy Fire Flower"), (0x66, "Ice Flower"), (0x67, "Shiny Ice Flower"), (0x68, "Flashy Ice Flower")];
const G_POW: [(u16, &str); 6] = [(0x69, "POW Block"), (0x6A, "Shiny POW Block"), (0x6B, "Flashy POW Block"), (0x6C, "Shell"), (0x6D, "Shiny Shell"), (0x6E, "Flashy Shell")];
const G_MUSH: [(u16, &str); 6] = [(0x6F, "Mushroom"), (0x70, "Shiny Mushroom"), (0x71, "Flashy Mushroom"), (0x72, "Big 1-Up"), (0x73, "Big Shiny 1-Up"), (0x74, "Poison Mushroom")];
const G_LEAF: [(u16, &str); 12] = [(0x75, "Leaf"), (0x76, "Shiny Leaf"), (0x77, "Secret Door"), (0x78, "Snowball"), (0x79, "Spike Ball"), (0x7A, "Barrel"), (0x7B, "Spanner"), (0x7C, "Bone"), (0x7D, "Boomerang"), (0x7E, "Bomb"), (0x7F, "Sombrero"), (0x80, "Throwing Star")];
const G_THING: [(u16, &str); 64] = [(0x82, "Scissors"), (0x83, "Tailor's Shears"), (0x84, "Sewing Clippers"), (0x85, "Barber's Scissors"), (0x86, "Tape"), (0x87, "Drawing Pin"), (0x88, "Stapler"), (0x89, "Fan"), (0x8A, "Paper Fan"), (0x8B, "Bellows"), (0x8C, "Matches"), (0x8D, "Lighter"), (0x8E, "Cat o' Luck"), (0x8F, "Watering Can"), (0x90, "Kettle"), (0x91, "Tap"), (0x92, "Goat"), (0x93, "Guitar"), (0x94, "Violin"), (0x95, "Trumpet"), (0x96, "Square Can"), (0x97, "Drum"), (0x98, "Basin"), (0x99, "Shaved Ice"), (0x9A, "Air Conditioner"), (0x9B, "Fridge"), (0x9C, "Newspaper"), (0x9D, "Toy Bat"), (0x9E, "Baseball Bat"), (0x9F, "Mini Vacuum"), (0xA0, "Upright Vacuum"), (0xA1, "Vacuum"), (0xA2, "Torch"), (0xA3, "Searchlight"), (0xA4, "Light Bulb"), (0xA5, "Fish Hook"), (0xA6, "Hairdryer"), (0xA7, "High Heel"), (0xA8, "Pool Ball"), (0xA9, "Curling Stone"), (0xAA, "Bowling Ball"), (0xAB, "D-Cell Battery"), (0xAC, "Watch Battery"), (0xAD, "Car Battery"), (0xAE, "Magnifying Glass"), (0xAF, "Turkey"), (0xB0, "Rubber Ducky"), (0xB1, "Cake"), (0xB2, "Powder Puff"), (0xB3, "Sponge"), (0xB4, "Car Sponge"), (0xB5, "Pocket Watch"), (0xB6, "Bed"), (0xB7, "Pillow"), (0xB8, "Four-Poster Bed"), (0xB9, "Pneumatic Drill"), (0xBA, "Mobile Phone"), (0xBB, "Balloon"), (0xBC, "Fizzy Drink"), (0xBD, "Water Pistol"), (0xBE, "Oven"), (0xBF, "Radiator"), (0xC0, "Trophy"), (0xC1, "Stereo")];
const GIFTS: &[(&str, &[(u16, &str)])] = &[
    ("Jumps", &G_JUMP),
    ("Hammers", &G_HAMMER),
    ("Boots, tails and hats", &G_BOOT),
    ("Flowers", &G_FLOWER),
    ("POW Blocks and shells", &G_POW),
    ("Mushrooms", &G_MUSH),
    ("Leaves and enemy items", &G_LEAF),
    ("Things", &G_THING),
];

/// sets to give in one go, for a fresh start or a hard fight
const GIFT_SETS: &[(&str, &str, &[u16])] = &[
    ("Starter set", "4 Jump, 2 Shiny Jump, 4 Hammer, Shiny Hammer, 2 Mushroom, Fire Flower, Ice Flower.", &STARTER),
    ("Healing set", "3 Mushroom, 2 Shiny Mushroom, 1 Big 1-Up.", &[0x6F, 0x6F, 0x6F, 0x70, 0x70, 0x72]),
    ("Fire and ice set", "2 Fire Flower, 2 Ice Flower, 1 Shiny Fire Flower, 1 Shiny Ice Flower.", &[0x63, 0x63, 0x66, 0x66, 0x64, 0x67]),
    ("Secret doors", "3 Secret Door stickers, for the door spots the Journal lists.", &[0x77, 0x77, 0x77]),
];

const STATS: &[(&str, &str)] = &[
    ("wins", "Battles won"),
    ("perfect", "Perfect wins"),
    ("bosses", "Bosses beaten"),
    ("left", "Battles left (ran away or lost)"),
    ("best_streak", "Best win streak"),
    ("reward_coins", "Coins from battle rewards"),
    ("drops", "Stickers from battle drops"),
    ("blocks", "Perfect blocks"),
    ("refunded", "Jumps & Hammers given back"),
    ("counters", "Counters"),
    ("level", "Level (level-ups)"),
    ("xp", "XP"),
    ("seconds", "Play time (seconds)"),
];

/// XP to the next level from this one
/// Star Points to a level, like Thousand-Year Door
fn xp_needed(_level: i64) -> i64 {
    100
}

/// a battle's Star Points, like Thousand-Year Door: each enemy's level less Mario's, times 0.5 for one or two
/// enemies (0.55, 0.65, 0.75 for three, four, five or more), rounded down; at least 1, at most 100. Sticker Star
/// has no enemy levels, so an enemy's is half its max HP and twice its attack (a Goomba's 6, about TTYD's 7)
fn star_points(enemies: &[(u32, u32)], level: i64) -> i64 {
    let times = match enemies.len() {
        0..=2 => 50,
        3 => 55,
        4 => 65,
        _ => 75,
    };
    let points: i64 = enemies.iter().map(|&(max, attack)| (i64::from(max / 2 + attack * 2) - level).max(0) * times / 100).sum();
    points.clamp(1, 100)
}

/// how long each part of the remaster takes a frame, printed every 600 frames w/ ZAKURO_QOL_TIME=1; nothing otherwise
struct Clock(Option<(std::time::Instant, Vec<(&'static str, f64)>)>);

impl Clock {
    fn start() -> Clock {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        Clock(ON.get_or_init(|| std::env::var_os("ZAKURO_QOL_TIME").is_some()).then(|| (std::time::Instant::now(), Vec::new())))
    }

    fn lap(&mut self, part: &'static str) {
        if let Some((since, laps)) = &mut self.0 {
            laps.push((part, since.elapsed().as_secs_f64() * 1000.0));
            *since = std::time::Instant::now();
        }
    }

    fn done(self, frame: u64) {
        // each part's total and its worst frame
        static TOTALS: std::sync::Mutex<Vec<(&'static str, f64, f64)>> = std::sync::Mutex::new(Vec::new());
        let Some((_, laps)) = self.0 else { return };
        let mut totals = TOTALS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for (part, took) in laps {
            match totals.iter_mut().find(|total| total.0 == part) {
                Some(total) => (total.1, total.2) = (total.1 + took, total.2.max(took)),
                None => totals.push((part, took, took)),
            }
        }
        if frame % 600 == 0 {
            let all: f64 = totals.iter().map(|total| total.1).sum();
            let parts: Vec<String> = totals.iter().filter(|total| total.2 > 0.05).map(|(part, sum, most)| format!("{part} {:.3} (worst {most:.2})", sum / 600.0)).collect();
            println!("frame {frame}: the remaster takes {:.3} ms a frame: {}", all / 600.0, parts.join(", "));
            totals.clear();
        }
    }
}

fn tick(remaster: &mut Remaster, system: &mut System, facts: &Facts) {
    // everyone starts at level 1 (the Progress tab showed 0 before the first level-up)
    if remaster.stats.get("level", 0) == 0 {
        remaster.stats.set("level", 1);
    }
    // cheats
    if remaster.on("c_hp") {
        let max = word(system, MAX_HP);
        if word(system, HP) != max {
            set_word(system, HP, max);
        }
    }
    match remaster.value("c_maxhp") {
        1 if word(system, MAX_HP) < 100 => set_word(system, MAX_HP, 100),
        2 if word(system, MAX_HP) < 175 => set_word(system, MAX_HP, 175),
        _ => {}
    }
    if remaster.on("c_coins") && word(system, COINS) != COINS_MOST {
        set_word(system, COINS, COINS_MOST);
    }
    if remaster.on("c_pages") && word(system, PAGES) < 0x12 {
        set_word(system, PAGES, 0x12);
    }

    // battles
    if facts.battle_left {
        remaster.stats.set("streak", 0);
        remaster.count("left", 1);
    }
    if facts.won {
        remaster.count("wins", 1);
        remaster.count("streak", 1);
        if facts.perfect {
            remaster.count("perfect", 1);
        }
        if facts.won_boss {
            remaster.count("bosses", 1);
        }
        let streak = remaster.stats.get("streak", 0);
        if streak > remaster.stats.get("best_streak", 0) {
            remaster.stats.set("best_streak", streak);
        }
        // paid and healed once the game's done w/ the battle's own HP and coins, when the field's music comes back
        remaster.stats.set("pending_win", if facts.won_boss { 2 } else { 1 } + if facts.perfect { 10 } else { 0 });
    }
    let mut clock = Clock::start();
    refund_basics(remaster, system, facts);
    clock.lap("refund_basics");
    hard_mode(remaster, system, facts);
    clock.lap("hard_mode");
    timed_block(remaster, system, facts);
    clock.lap("timed_block");
    pack_notices(remaster, system);
    clock.lap("pack_notices");
    run_mash(remaster, system, facts);
    clock.lap("run_mash");
    run_follows_mash(remaster, system);
    clock.lap("run_follows_mash");
    block_cue(remaster, system, facts);
    clock.lap("block_cue");
    choose_target(remaster, system, facts);
    clock.lap("choose_target");
    entrance(remaster, system, facts);
    clock.lap("entrance");
    enemy_hp(remaster, system);
    clock.lap("enemy_hp");
    widen_view(remaster, system);
    clock.lap("widen_view");
    minimap(remaster, system, facts);
    clock.lap("minimap");
    keep_hold(remaster, system, facts);
    clock.lap("keep_hold");
    keep_basics(remaster, system, facts);
    clock.lap("keep_basics");
    skip_intro(remaster, system, facts);
    clock.lap("skip_intro");
    clock.done(remaster.frame);
    let pending = remaster.stats.get("pending_win", 0);
    if pending != 0 && facts.battle_done {
        remaster.stats.set("pending_win", 0);
        after_win(remaster, system, pending % 10 == 2, pending >= 10);
    }
}

// the album: pages of a 10 byte header and 15 stickers, each its id, tilt, 0x3FFF when it's not there (an id w/
// 0x4000 one that was used up), and where on the page (cells 50 apart, 5 across and 3 down)

const PAGE_SIZE: u32 = 0xA0;
const SLOTS: u32 = 15;
const GONE: u16 = 0x3FFF;
const USED: u16 = 0x4000;
pub const JUMP: u16 = 0x10;
pub const HAMMER: u16 = 0x2B;
/// the Jumps and Hammers, worn-out ones too
const JUMPS: [u16; 2] = [0x0F, JUMP];
const HAMMERS: [u16; 2] = [0x2A, HAMMER];
/// given w/ the intro skipped: 4 Jump, 2 Shiny Jump, 4 Hammer, Shiny Hammer, 2 Mushroom, Fire Flower, Ice Flower
const STARTER: [u16; 15] = [0x10, 0x10, 0x10, 0x10, 0x11, 0x11, 0x2B, 0x2B, 0x2B, 0x2B, 0x2C, 0x6F, 0x6F, 0x63, 0x66];

#[derive(Clone, Copy, Debug)]
struct Slot {
    at: u32,
    id: u16,
    tilt: i16,
    mark: u16,
    x: i16,
    y: i16,
}

impl Slot {
    fn there(&self) -> bool {
        self.id != 0 && self.mark != GONE && self.id & USED == 0
    }

    fn bytes(&self) -> [u8; 10] {
        let mut out = [0u8; 10];
        out[0..2].copy_from_slice(&self.id.to_le_bytes());
        out[2..4].copy_from_slice(&self.tilt.to_le_bytes());
        out[4..6].copy_from_slice(&self.mark.to_le_bytes());
        out[6..8].copy_from_slice(&self.x.to_le_bytes());
        out[8..10].copy_from_slice(&self.y.to_le_bytes());
        out
    }
}

fn slots_in(save: &[u8], page: u32) -> Vec<Slot> {
    (0..SLOTS)
        .filter_map(|k| {
            let at = ALBUM + page * PAGE_SIZE + k * 10;
            let raw = save.get(at as usize..at as usize + 10)?;
            let half = |i: usize| u16::from_le_bytes([raw[i], raw[i + 1]]);
            Some(Slot { at, id: half(0), tilt: half(2) as i16, mark: half(4), x: half(6) as i16, y: half(8) as i16 })
        })
        .collect()
}

fn pages_in(save: &[u8]) -> u32 {
    save.get(PAGES as usize..PAGES as usize + 4).map_or(2, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).clamp(1, 18)
}

/// puts stickers on an empty page, a cell each, giving back how many went on
fn fill_page(save: &mut [u8], page: u32, ids: &[u16]) -> usize {
    let slots = slots_in(save, page);
    if slots.iter().any(Slot::there) {
        return 0;
    }
    let mut placed = 0;
    for (slot, &id) in slots.iter().zip(ids) {
        let cell = placed as i16;
        let new = Slot { id, tilt: 0, mark: 0, x: cell / 3 * 50, y: cell % 3 * 50, ..*slot };
        save[slot.at as usize..slot.at as usize + 10].copy_from_slice(&new.bytes());
        placed += 1;
    }
    placed
}

// the timed block: a single A press in the last frames before a hit, seen as the save's HP going down in battle

/// how many frames before the hit the press (of A, B on an Xbox pad) can be for a counter: the game's own guard
/// takes a press 4 to 15 frames before the HP goes down; ours takes one from the moment the block cue starts
/// (CUE_AHEAD) with a little to spare, up to the hit itself, and BLOCK_LATE frames after it. holding it on
/// after counts the same
const BLOCK_WINDOW: i64 = 24;
const BLOCK_LATEST: i64 = 0;
/// the Block timing setting's windows (Easy, Regular, Hard): the earliest and latest a press can be before the hit,
/// and how long after it a press still counts. Easy is the whole window above (30 frames); Regular is half and Hard
/// a quarter of it, around the moment the cue is brightest (10 frames before the hit), which is also the middle of
/// the game's own guard (4 to 15 frames before)
const BLOCK_TIMINGS: [(i64, i64, i64); 3] = [(BLOCK_WINDOW, BLOCK_LATEST, BLOCK_LATE), (16, 2, 0), (12, 5, 0)];

fn block_timing(remaster: &Remaster) -> (i64, i64, i64) {
    BLOCK_TIMINGS[remaster.value("block_timing").clamp(0, 2) as usize]
}
/// and no other press this long before it (no mashing)
const BLOCK_CLEAN: i64 = 30;
/// how long a block keeps the HP up, past the game's count down
const BLOCK_HOLD: i64 = 45;
/// a press this many frames after the hit lands still blocks it (the HP comes back): a screen or pad that
/// shows the hit a few frames late must not make the block impossible
const BLOCK_LATE: i64 = 6;

/// in battle Mario and each enemy are records of [class][id][attack][HP][max HP], 4 bytes each, after 16 zero
/// bytes, in the heap; the class says which is which (EU 1.0's)
const UNITS_FROM: u32 = 0x0800_0000;
const UNITS_LEN: usize = 0x200_0000;
/// what the units found are called by: Mario's and an enemy's type, which really are where the game made them
/// on the heap (they move from one start to the next); an enemy's is a whole number of ENEMY_AFTER_MARIO past Mario's
const MARIO_UNIT: u32 = 1;
const ENEMY_UNIT: u32 = 2;

#[derive(Clone, Copy, Debug)]
struct Unit {
    at: u32,
    class: u32,
    attack: u32,
    hp: u32,
    max: u32,
}

fn units(system: &mut System) -> Vec<Unit> {
    let Some((mario, enemies)) = fighters(system) else { return Vec::new() };
    let unit = |system: &mut System, at: u32, class: u32| Unit { at, class, attack: peek32(system, at + 8), hp: peek32(system, at + 12), max: peek32(system, at + 16) };
    let mut all = vec![unit(system, mario, MARIO_UNIT)];
    all.extend(enemies.into_iter().map(|at| unit(system, at, ENEMY_UNIT)));
    all
}

fn timed_block(remaster: &mut Remaster, system: &mut System, facts: &Facts) {
    let mode = remaster.value("block");
    let frame = remaster.frame as i64;
    let a_now = system.services.hid.input.buttons.contains(zakuro_core::services::hid::PadState::A);
    let a_before = remaster.scratch.insert("a_held", i64::from(a_now)).unwrap_or(0) == 1;
    if a_now && !a_before {
        let last = remaster.scratch.insert("a_pressed", frame).unwrap_or(i64::MIN / 2);
        remaster.scratch.insert("a_pressed_before", last);
    }
    // a block holds the HP where it was while the game counts its hit down a point a frame
    if let Some(&until) = remaster.scratch.get("block_until") {
        let held = remaster.scratch["block_hp"];
        if frame <= until && facts.battle != 0 {
            if (word(system, HP) as i64) < held {
                set_word(system, HP, held as u32);
            }
            // and the battle's own HP, which the save's is copied from
            if let Some(&mario) = remaster.scratch.get("block_unit") {
                let mut hp = [0u8; 4];
                system.memory.read_bytes(mario as u32 + 12, &mut hp);
                if (u32::from_le_bytes(hp) as i64) < held {
                    system.memory.write_bytes(mario as u32 + 12, &(held as u32).to_le_bytes());
                }
            }
            remaster.scratch.insert("battle_hp", held);
            return;
        }
        log::info!("sticker star: block over, HP {} (kept at {held})", word(system, HP));
        remaster.scratch.remove("block_until");
        remaster.scratch.remove("block_hp");
        remaster.scratch.remove("block_unit");
    }
    let hp = word(system, HP) as i64;
    let last_hp = remaster.scratch.insert("battle_hp", hp).unwrap_or(hp);
    if let Some(&missed) = remaster.scratch.get("late_hit") {
        if facts.battle == 0 || frame - missed > block_timing(remaster).2 {
            remaster.scratch.remove("late_hit");
        } else if a_now && !a_before && mode != 0 {
            let before = remaster.scratch.get("a_pressed_before").copied().unwrap_or(i64::MIN / 2);
            if frame - before >= BLOCK_CLEAN {
                remaster.scratch.remove("late_hit");
                let (was, damage) = (remaster.scratch["late_hp"], remaster.scratch["late_damage"] as u32);
                block(remaster, system, mode, frame, was, damage);
                return;
            }
        }
    }
    if facts.battle == 0 || hp >= last_hp || last_hp > 999 {
        return;
    }
    // the first frame of a hit (the game then counts it down a point a frame)
    let fresh = !remaster.scratch.contains_key("late_hit") && frame - remaster.scratch.get("hit_seen").copied().unwrap_or(i64::MIN / 2) > 1;
    remaster.scratch.insert("hit_seen", frame);
    if fresh {
        cue_learn(remaster, frame);
        guard_learn(remaster, frame);
    }
    if mode == 0 {
        hit_harder(remaster, system, frame, hp);
        return;
    }
    let pressed = remaster.scratch.get("a_pressed").copied().unwrap_or(i64::MIN / 2);
    let before = remaster.scratch.get("a_pressed_before").copied().unwrap_or(i64::MIN / 2);
    let (earliest, latest, _) = block_timing(remaster);
    if frame - pressed > earliest || frame - pressed < latest || pressed - before < BLOCK_CLEAN {
        if fresh {
            // not pressed yet: a press in the next few frames still counts
            remaster.scratch.insert("late_hit", frame);
            remaster.scratch.insert("late_hp", last_hp);
            remaster.scratch.insert("late_damage", last_hp - hp);
        }
        hit_harder(remaster, system, frame, hp);
        return;
    }
    // the game takes the hit a point at a time: what's left of it comes over the next frames, the attacker's
    // attack says how much it'll be
    block(remaster, system, mode, frame, last_hp, (last_hp - hp) as u32);
}

/// Mario takes no damage from the hit that took him from last_hp, and with counter on the attacker takes some back
fn block(remaster: &mut Remaster, system: &mut System, mode: i64, frame: i64, last_hp: i64, damage: u32) {
    let found = units(system);
    let Some(mario) = found.iter().find(|unit| unit.class == MARIO_UNIT && unit.max == word(system, MAX_HP)) else {
        log::warn!("sticker star: a block, but Mario's battle record wasn't found");
        return;
    };
    system.memory.write_bytes(mario.at + 12, &(last_hp as u32).to_le_bytes());
    remaster.scratch.insert("block_unit", mario.at as i64);
    set_word(system, HP, last_hp as u32);
    remaster.scratch.insert("battle_hp", last_hp);
    remaster.scratch.insert("block_hp", last_hp);
    remaster.scratch.insert("block_until", frame + BLOCK_HOLD);
    remaster.count("blocks", 1);
    let mut said = "Perfect block!".to_owned();
    let mut picture = BLOCKED;
    if mode == 2 {
        if let Some(hit) = counter(system, &found, damage) {
            said = format!("Perfect block! Counter -{hit}");
            picture = COUNTERED;
            remaster.count("counters", 1);
        }
    }
    remaster.toast(said);
    remaster.requests.push(crate::qol::remaster::Request::Splash(picture));
    if picture == COUNTERED {
        rumble(remaster, 1.0, 0.6, 260);
    } else {
        rumble(remaster, 0.0, 0.9, 120);
    }
}

/// shown on a block, and on a block that hit back (the player's own pictures)
pub static BLOCKED: &[u8] = include_bytes!("sticker_star_blocked.png");
pub static COUNTERED: &[u8] = include_bytes!("sticker_star_countered.png");

/// on Hard, a hit Mario takes costs 1 more HP (2 on Very hard), once per hit, never the last point
fn hit_harder(remaster: &mut Remaster, system: &mut System, frame: i64, hp: i64) {
    let more = remaster.value("hard") as i64;
    let last = remaster.scratch.insert("hit_at", frame).unwrap_or(i64::MIN / 2);
    if frame - last >= 20 {
        rumble(remaster, 0.7, 0.3, 180);
    }
    if more == 0 || frame - last < 20 || hp <= 1 {
        return;
    }
    let new = (hp - more).max(1);
    let max = word(system, MAX_HP);
    if let Some(mario) = units(system).into_iter().find(|unit| unit.class == MARIO_UNIT && unit.max == max) {
        let mut now = [0u8; 4];
        system.memory.read_bytes(mario.at + 12, &mut now);
        let now = i64::from(u32::from_le_bytes(now));
        system.memory.write_bytes(mario.at + 12, &((now - more).max(1) as u32).to_le_bytes());
    }
    set_word(system, HP, new as u32);
    remaster.scratch.insert("battle_hp", new);
}

/// takes HP off the enemy that hit (the one whose attack is the hit's, or 1 more: the game's own guard takes 1 off),
/// never down to 0 so beating it is still the game's own doing
/// how much a counter takes off the attacker
const COUNTER_HIT: u32 = 2;

/// the enemy that attacked loses a little HP, never its last point (the game still decides the win); which one
/// attacked isn't known for sure: the one left standing, of several the one whose third number matches the hit
/// (true of some), else the first
fn counter(system: &mut System, found: &[Unit], damage: u32) -> Option<u32> {
    let enemies = || found.iter().filter(|unit| unit.class == ENEMY_UNIT && unit.hp > 1 && unit.hp <= unit.max);
    let enemy = enemies().find(|unit| (damage..=damage + 1).contains(&unit.attack)).or_else(|| enemies().next())?;
    let hit = COUNTER_HIT.min(enemy.hp - 1);
    system.memory.write_bytes(enemy.at + 12, &(enemy.hp - hit).to_le_bytes());
    Some(hit)
}

// difficulty: each enemy's HP, max HP and attack put up once as the battle starts, and the coins the battle gave
// (its own, not the remaster's rewards) cut once the after-battle coins have been picked up

const HARD_KEYS: [&str; 8] = ["hard_0", "hard_1", "hard_2", "hard_3", "hard_4", "hard_5", "hard_6", "hard_7"];
/// how long into a battle new enemies are looked for
const HARD_LOOK: i64 = 300;
/// and how long after it the coins are counted, the ones it drops flying in
const HARD_COINS_AFTER: i64 = 420;

fn hard_mode(remaster: &mut Remaster, system: &mut System, facts: &Facts) {
    let level = remaster.value("hard");
    let frame = remaster.frame as i64;
    if facts.battle != 0 {
        if !remaster.scratch.contains_key("hard_since") {
            remaster.scratch.insert("hard_since", frame);
            remaster.scratch.insert("hard_coins", i64::from(word(system, COINS)));
            remaster.scratch.insert("given_coins", 0);
            remaster.scratch.remove("hard_count_at");
            for key in HARD_KEYS {
                remaster.scratch.remove(key);
            }
        }
        let since = remaster.scratch["hard_since"];
        if level == 0 || frame - since > HARD_LOOK || (frame - since) % 30 != 10 {
            return;
        }
        let done: Vec<i64> = HARD_KEYS.iter().filter_map(|key| remaster.scratch.get(key).copied()).collect();
        let fresh: Vec<Unit> = units(system).into_iter().filter(|unit| unit.class == ENEMY_UNIT && !done.contains(&i64::from(unit.at))).collect();
        for unit in fresh {
            let Some(key) = HARD_KEYS.iter().find(|key| !remaster.scratch.contains_key(*key)) else { break };
            remaster.scratch.insert(key, i64::from(unit.at));
            let (scale, more) = if level == 1 { (3, 1) } else { (4, 2) };
            let max = (unit.max * scale).div_ceil(2).min(999);
            let hp = (unit.hp * scale).div_ceil(2).min(max);
            let _ = more;
            system.memory.write_bytes(unit.at + 12, &hp.to_le_bytes());
            system.memory.write_bytes(unit.at + 16, &max.to_le_bytes());
        }
        return;
    }
    if let Some(since) = remaster.scratch.remove("hard_since") {
        let _ = since;
        remaster.scratch.insert("hard_count_at", frame + HARD_COINS_AFTER);
        return;
    }
    if remaster.scratch.get("hard_count_at").map_or(true, |&at| frame < at) {
        return;
    }
    remaster.scratch.remove("hard_count_at");
    let before = remaster.scratch.remove("hard_coins").unwrap_or(0);
    let given = remaster.scratch.remove("given_coins").unwrap_or(0);
    let now = i64::from(word(system, COINS));
    let earned = now - before - given;
    if level == 0 || earned <= 0 || remaster.on("c_coins") {
        return;
    }
    let lost = earned - if level == 1 { earned / 2 } else { earned / 4 };
    if lost > 0 {
        set_word(system, COINS, (now - lost).max(0) as u32);
        remaster.toast(format!("{} difficulty: -{lost} coins", if level == 1 { "Hard" } else { "Very hard" }));
    }
}

// giving back the basic stickers a battle used: where each Jump and Hammer was when it started, and after it's
// over (and the game's copied its album back) the ones used up since put back

/// how long after a battle the album's put right, past the game's own copy back
const REFUND_AFTER: i64 = 180;

fn refund_basics(remaster: &mut Remaster, system: &mut System, facts: &Facts) {
    let frame = remaster.frame as i64;
    let in_battle = facts.battle != 0;
    let mut save = vec![0u8; SAVE_SIZE];
    if in_battle && !remaster.scratch.contains_key("refund_taken") {
        remaster.scratch.insert("refund_taken", 1);
        remaster.scratch.remove("refund_at");
        if !remaster.on("refund") || !read(system, 0, &mut save) {
            return;
        }
        // the basics there now, as album offsets, kept as scratch keys can't be made up: a bit per slot
        let pages = pages_in(&save);
        let mut bits = [0i64; 5];
        for page in 0..pages {
            for (k, slot) in slots_in(&save, page).iter().enumerate() {
                if slot.there() && (JUMPS.contains(&slot.id) || HAMMERS.contains(&slot.id)) {
                    let n = (page * SLOTS) as usize + k;
                    bits[n / 60] |= 1 << (n % 60);
                }
            }
        }
        for (i, key) in ["refund_0", "refund_1", "refund_2", "refund_3", "refund_4"].into_iter().enumerate() {
            remaster.scratch.insert(key, bits[i]);
        }
        return;
    }
    if !in_battle && remaster.scratch.remove("refund_taken").is_some() {
        remaster.scratch.insert("refund_at", frame + REFUND_AFTER);
        return;
    }
    if remaster.scratch.get("refund_at").map_or(true, |&at| frame < at) {
        return;
    }
    remaster.scratch.remove("refund_at");
    let bits: Vec<i64> = ["refund_0", "refund_1", "refund_2", "refund_3", "refund_4"].iter().map(|key| remaster.scratch.remove(key).unwrap_or(0)).collect();
    if !remaster.on("refund") || !read(system, 0, &mut save) {
        return;
    }
    let pages = pages_in(&save);
    let all: Vec<(u32, Slot)> = (0..pages).flat_map(|page| slots_in(&save, page).into_iter().map(move |slot| (page, slot))).collect();
    let mut back = 0;
    for (n, (page, slot)) in all.iter().enumerate() {
        let had = n < 300 && bits[n / 60] & (1 << (n % 60)) != 0;
        let used = slot.mark == GONE && slot.id & USED != 0;
        let free = !all.iter().any(|(other, near)| other == page && near.there() && (near.x - slot.x).abs() < 50 && (near.y - slot.y).abs() < 50);
        if had && used && free {
            let again = Slot { id: slot.id & !USED, mark: 0, ..*slot };
            write(system, again.at, &again.bytes());
            back += 1;
        }
    }
    if back > 0 {
        remaster.count("refunded", back);
        remaster.toast(format!("{back} Jump/Hammer sticker{} back in your album (START there shows {})", if back == 1 { "" } else { "s" }, if back == 1 { "it" } else { "them" }));
    }
}

/// shakes the controller when rumble is on: how hard (0 to 1 on each motor) and how long
fn rumble(remaster: &mut Remaster, strong: f32, weak: f32, ms: u32) {
    let scale = match remaster.value("rumble") {
        1 => 0.55,
        2 => 1.0,
        _ => return,
    };
    let motor = |amount: f32| (amount * scale * 65535.0).clamp(0.0, 65535.0) as u16;
    remaster.requests.push(crate::qol::remaster::Request::Rumble(motor(strong), motor(weak), ms));
}

/// what a win can drop: mostly basics, now and then a shiny one, a Mushroom or a Flower
const DROPS: [(u16, &str); 11] = [
    (0x10, "Jump"),
    (0x10, "Jump"),
    (0x11, "Shiny Jump"),
    (0x13, "Iron Jump"),
    (0x1A, "Hopslipper"),
    (0x2B, "Hammer"),
    (0x2B, "Hammer"),
    (0x2C, "Shiny Hammer"),
    (0x6F, "Mushroom"),
    (0x63, "Fire Flower"),
    (0x66, "Ice Flower"),
];

/// how big each sticker is on an album page, in 25s (2 small, 3 middle, 4 large; the game's kdm_item_data), 0 not one
const STICKER_SIZE: [u8; 194] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 2, 2, 2, 2, 2, 2, 3, 4, 3, 4, 2, 2, 2, 3, 4, 2, 3, 4, 2, 2, 2, 3, 4, 2, 3, 4, 2, 2, 2, 2, 3, 4, 2, 2, 2, 3, 4, 2, 2, 2, 3, 4, 2, 2, 2, 3, 4, 2, 3, 4, 2, 3, 4, 2, 3, 4, 2, 3, 4, 2, 3, 4, 2, 3, 4, 2, 3, 4, 2, 3, 4, 2, 3, 4, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3, 3, 2, 2, 2, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3, 4, 2, 3, 2, 3, 4, 4, 3, 2, 3, 4, 4, 2, 4, 3, 4, 4, 3, 2, 2, 4, 3, 2, 3, 4, 2, 3, 4, 2, 3, 4, 3, 4, 2, 4, 3, 4, 2, 3, 4, 3, 2, 4, 2, 3, 4, 4, 2, 3, 4, 4, 3, 2, 4, 4, 2, 4, 2, 3, 4, 2, 4, 3];
/// an album page, in the same units as a sticker's place (its top left corner)
const PAGE_WIDE: i16 = 250;
const PAGE_HIGH: i16 = 150;

fn album_size(id: u16) -> i16 {
    i16::from(STICKER_SIZE.get(usize::from(id & 0x3FFF)).copied().filter(|&n| n > 0).unwrap_or(2)) * 25
}

/// puts a sticker on the first page w/ room for it: a free entry and a spot it covers no other sticker on,
/// false when there's none
fn give_sticker(system: &mut System, id: u16) -> bool {
    let mut save = vec![0u8; SAVE_SIZE];
    if !read(system, 0, &mut save) {
        return false;
    }
    let size = album_size(id);
    for page in 0..pages_in(&save) {
        let slots = slots_in(&save, page);
        let Some(entry) = slots.iter().find(|slot| !slot.there()) else { continue };
        let taken: Vec<(i16, i16, i16)> = slots.iter().filter(|slot| slot.there()).map(|slot| (slot.x, slot.y, album_size(slot.id))).collect();
        let free = |x: i16, y: i16| taken.iter().all(|&(ox, oy, os)| x + size <= ox || ox + os <= x || y + size <= oy || oy + os <= y);
        let spot = (0..=(PAGE_WIDE - size) / 25).flat_map(|cx| (0..=(PAGE_HIGH - size) / 25).map(move |cy| (cx * 25, cy * 25))).find(|&(x, y)| free(x, y));
        if let Some((x, y)) = spot {
            let new = Slot { id, tilt: 0, mark: 0, x, y, ..*entry };
            write(system, new.at, &new.bytes());
            return true;
        }
    }
    false
}

/// a used up Jump (or Hammer) back in its place, or a new one on an empty page, when the album has none
fn keep_basics(remaster: &mut Remaster, system: &mut System, facts: &Facts) {
    if !remaster.on("basics") || facts.battle != 0 || !facts.in_game || remaster.frame % 60 != 0 || remaster.scratch.contains_key("hold_until") {
        return;
    }
    let mut save = vec![0u8; SAVE_SIZE];
    if !read(system, 0, &mut save) {
        return;
    }
    // not in the intro (the album's empty till it hands the first ones out)
    if save[FLAGS as usize..FLAGS as usize + 8].iter().all(|&b| b == 0) {
        return;
    }
    let pages = pages_in(&save);
    for (family, give, name) in [(JUMPS, JUMP, "Jump"), (HAMMERS, HAMMER, "Hammer")] {
        let all: Vec<(u32, Slot)> = (0..pages).flat_map(|page| slots_in(&save, page).into_iter().map(move |slot| (page, slot))).collect();
        if all.iter().any(|(_, slot)| slot.there() && family.contains(&slot.id)) {
            continue;
        }
        // a used one whose cell nothing's taken since
        let used = all.iter().find(|(page, slot)| {
            slot.mark == GONE
                && slot.id & USED != 0
                && family.contains(&(slot.id & !USED))
                && !all.iter().any(|(other, near)| other == page && near.there() && (near.x - slot.x).abs() < 50 && (near.y - slot.y).abs() < 50)
        });
        let wrote = if let Some((_, slot)) = used {
            let back = Slot { id: slot.id & !USED, mark: 0, ..*slot };
            write(system, back.at, &back.bytes());
            true
        } else if let Some(page) = all.iter().any(|(_, slot)| slot.id & USED != 0 && family.contains(&(slot.id & !USED))).then(|| (0..pages).find(|&page| !slots_in(&save, page).iter().any(Slot::there))).flatten() {
            // one was used up and its cell's taken: a new one on an empty page
            let at = ALBUM + page * PAGE_SIZE;
            let new = Slot { at, id: give, tilt: 0, mark: 0, x: 0, y: 0 };
            write(system, at, &new.bytes());
            true
        } else {
            false
        };
        if wrote {
            remaster.toast(format!("A {name} sticker is back in your album (START there shows it)"));
            read(system, 0, &mut save);
        }
    }
}

// skipping the intro: the game plays its opening while a save's never been saved (its play time, +0x1C, is 0), and
// its story flags say how far it's got. a save w/ both as they are right after the intro, written to the slot
// the new game's in, and the game started again, continues in the fixed Decalburg

/// the story's flags right after the intro, from a save made there, OR'd in
const POST_INTRO_FLAGS: [(u32, [u8; 4]); 3] = [(0x1B50, [0x00, 0x10, 0x00, 0xFE]), (0x1B54, [0x6B, 0x7F, 0x63, 0x00]), (0x1BC4, [0, 0, 0, 0x20])];
/// set as they are right after the intro
const POST_INTRO_SET: [(u32, [u8; 4]); 4] = [(0x1C84, [0x36, 0x00, 0xB8, 0xFF]), (0x1C88, [1, 0, 0, 0]), (0x144, [1, 0, 0, 0]), (0x1B44, [4, 0, 0, 0])];
const PLAY_TIME: u32 = 0x1C;
const SAVE_SLOTS: usize = 3;

/// the save data w/ the intro done and the starter stickers in, ready to be a save file
pub fn skipped_intro(mut save: Vec<u8>) -> Vec<u8> {
    for (at, bits) in POST_INTRO_FLAGS {
        for (i, bit) in bits.iter().enumerate() {
            save[at as usize + i] |= bit;
        }
    }
    for (at, bytes) in POST_INTRO_SET {
        save[at as usize..at as usize + 4].copy_from_slice(&bytes);
    }
    save[PLAY_TIME as usize..PLAY_TIME as usize + 4].copy_from_slice(&[1, 0, 0, 0]);
    let name = |save: &mut Vec<u8>, at: usize, text: &[u8]| {
        save[at..at + 16].fill(0);
        save[at..at + text.len()].copy_from_slice(text);
    };
    // the file list's place, the area and the map (the world map, where a continued file starts)
    name(&mut save, 0x34, b"mac_1");
    name(&mut save, AREA as usize, b"mac_1");
    name(&mut save, MAP as usize, b"wld");
    fill_page(&mut save, 0, &STARTER);
    save
}

/// the first save slot that's never been used, pm4_0.bin to pm4_2.bin
fn free_slot(saves: &std::path::Path) -> Option<usize> {
    (0..SAVE_SLOTS).find(|n| std::fs::read(saves.join(format!("pm4_{n}.bin"))).map_or(true, |bytes| bytes.iter().all(|&b| b == 0)))
}

fn skip_intro(remaster: &mut Remaster, system: &mut System, facts: &Facts) {
    if !remaster.on("skip_intro") || !facts.in_game || remaster.scratch.contains_key("intro_seen") {
        return;
    }
    if !facts.reads("STRM_BGM_MAP_TOWN1_DESTROYED") {
        return;
    }
    remaster.scratch.insert("intro_seen", 1);
    let mut save = vec![0u8; SAVE_SIZE];
    if !read(system, 0, &mut save) {
        return;
    }
    let never_saved = save[PLAY_TIME as usize..PLAY_TIME as usize + 4] == [0; 4];
    let flags_clear = save[FLAGS as usize..FLAGS as usize + 8].iter().all(|&b| b == 0);
    if !never_saved || !flags_clear {
        return;
    }
    let Some(saves) = remaster.save_dir() else { return };
    let Some(slot) = free_slot(&saves) else {
        remaster.toast("Skip the intro: every save file is in use, so it plays as usual");
        return;
    };
    let _ = remaster.back_up_saves();
    let file = saves.join(format!("pm4_{slot}.bin"));
    match std::fs::create_dir_all(&saves).and_then(|()| std::fs::write(&file, skipped_intro(save))) {
        Ok(()) => {
            log::info!("sticker star: the intro skipped into {}", file.display());
            remaster.requests.push(crate::qol::remaster::Request::Restart(format!(
                "Intro skipped! Pick File {} (Continue), then Decalburg on the map",
                slot + 1
            )));
        }
        Err(error) => remaster.toast(format!("Skip the intro didn't work: {error}")),
    }
}

/// HP and max HP put up after a win, and kept up for a while on the field: the game copies its battle's own HP back
/// to the save's after the fanfare, which would undo it (the coins aren't copied, so they stay)
const HOLD_FRAMES: i64 = 600;

fn hold(remaster: &mut Remaster, system: &mut System, hp: u32, max: u32) {
    let hp = hp.max(remaster.scratch.get("hold_hp").copied().unwrap_or(0) as u32).min(max);
    remaster.scratch.insert("hold_hp", i64::from(hp));
    remaster.scratch.insert("hold_max", i64::from(max));
    remaster.scratch.insert("hold_until", remaster.frame as i64 + HOLD_FRAMES);
    let was = word(system, MAX_HP);
    set_word(system, MAX_HP, max.max(was));
    set_word(system, HP, hp);
}

/// puts the held HP back if the game copied its own over it, until the hold ends or the player's in a battle again
fn keep_hold(remaster: &mut Remaster, system: &mut System, facts: &Facts) {
    let Some(&until) = remaster.scratch.get("hold_until") else { return };
    if remaster.frame as i64 > until || facts.battle != 0 {
        for key in ["hold_hp", "hold_max", "hold_until"] {
            remaster.scratch.remove(key);
        }
        return;
    }
    let (hp, max) = (remaster.scratch["hold_hp"] as u32, remaster.scratch["hold_max"] as u32);
    if word(system, MAX_HP) < max {
        set_word(system, MAX_HP, max);
    }
    if word(system, HP) < hp {
        set_word(system, HP, hp);
    }
}

fn after_win(remaster: &mut Remaster, system: &mut System, boss: bool, perfect: bool) {
    let mut said = Vec::new();
    rumble(remaster, if boss { 1.0 } else { 0.4 }, 0.5, if boss { 500 } else { 200 });
    if remaster.on("rewards") {
        let streak = remaster.stats.get("streak", 1).max(1);
        let reward = 3 + 2 * (streak - 1).min(5) + if perfect { 5 } else { 0 } + if boss { 50 } else { 0 };
        let coins = word(system, COINS);
        let now = (coins + reward as u32).min(COINS_MOST);
        set_word(system, COINS, now);
        remaster.count("reward_coins", i64::from(now - coins));
        *remaster.scratch.entry("given_coins").or_insert(0) += i64::from(now - coins);
        said.push(if streak > 1 { format!("+{reward} coins ({streak} win streak)") } else { format!("+{reward} coins") });
    }
    let mut max = word(system, MAX_HP);
    if remaster.on("levels") {
        let earned = remaster.scratch.get("battle_points").copied().unwrap_or(if boss { 30 } else { 1 });
        remaster.count("xp", earned);
        said.push(format!("+{earned} Star Points"));
        loop {
            let level = remaster.stats.get("level", 1).max(1);
            let xp = remaster.stats.get("xp", 0);
            if xp < xp_needed(level) {
                break;
            }
            remaster.stats.set("xp", xp - xp_needed(level));
            remaster.stats.set("level", level + 1);
            if max < LEVEL_HP_MOST {
                max = (max + 5).min(LEVEL_HP_MOST);
                said.push(format!("Level {}! Max HP {max}", level + 1));
            } else {
                said.push(format!("Level {}! HP refilled", level + 1));
            }
            hold(remaster, system, max, max);
        }
    }
    let chance = match remaster.value("drops") {
        1 => 40,
        2 => 100,
        _ => 0,
    };
    // a roll from the frame count and the wins so far, no game state touched
    let roll = (remaster.frame.wrapping_mul(2_654_435_761) ^ remaster.stats.get("wins", 0) as u64).wrapping_mul(0x9E37_79B9) >> 7;
    if chance > 0 && roll % 100 < chance {
        let (id, name) = DROPS[(roll / 100) as usize % DROPS.len()];
        if give_sticker(system, id) {
            said.push(format!("Got {} {name} sticker (START in the album shows it)", if name.starts_with(['A', 'E', 'I', 'O', 'U']) { "an" } else { "a" }));
            rumble(remaster, 0.0, 0.5, 90);
            remaster.count("drops", 1);
        } else {
            said.push("Album full, no sticker".to_owned());
        }
    }
    let heal = match remaster.value("heal") {
        1 => max / 4,
        2 => max / 2,
        3 => max,
        _ => 0,
    };
    if heal > 0 {
        let hp = word(system, HP);
        let now = (hp + heal).min(max);
        if now > hp {
            hold(remaster, system, now, max);
            said.push(format!("+{} HP", now - hp));
        }
    }
    if !said.is_empty() {
        remaster.toast(said.join(" · "));
    }
}

// the achievements: what can be seen for sure (the music, the area, the save's numbers), events fired from here

fn reached(system: &mut System, world: u8) -> bool {
    self::world(&area(system)) >= world
}

const ACHIEVEMENTS: &[Achievement] = &[
    Achievement {
        event: "decalburg",
        title: "Festival Crasher",
        description: "Wake up in Decalburg after the Sticker Fest goes wrong.",
        points: 5,
        kind: Kind::Progression,
        bonus: false,
        check: |system, facts| facts.music_started.as_deref().is_some_and(|music| music.starts_with("STRM_BGM_MAP_TOWN1")) && area(system).starts_with("MAC"),
    },
    Achievement {
        event: "first_win",
        title: "Paper Cut",
        description: "Win a battle.",
        points: 5,
        kind: Kind::Progression,
        bonus: false,
        check: |_, facts| facts.won,
    },
    Achievement {
        event: "perfect",
        title: "Not a Scratch",
        description: "Win a battle with a Perfect bonus.",
        points: 10,
        kind: Kind::Other,
        bonus: false,
        check: |_, facts| facts.won && facts.perfect,
    },
    Achievement {
        event: "first_boss",
        title: "Royal Rumble",
        description: "Beat a boss.",
        points: 10,
        kind: Kind::Progression,
        bonus: false,
        check: |_, facts| facts.won && facts.won_boss,
    },
    Achievement {
        event: "world2",
        title: "Sand in Your Shoes",
        description: "Reach World 2.",
        points: 10,
        kind: Kind::Progression,
        bonus: false,
        check: |system, _| reached(system, 2),
    },
    Achievement {
        event: "world3",
        title: "Into the Woods",
        description: "Reach World 3.",
        points: 10,
        kind: Kind::Progression,
        bonus: false,
        check: |system, _| reached(system, 3),
    },
    Achievement {
        event: "world4",
        title: "Cold Feet",
        description: "Reach World 4.",
        points: 10,
        kind: Kind::Progression,
        bonus: false,
        check: |system, _| reached(system, 4),
    },
    Achievement {
        event: "world5",
        title: "Into the Jungle",
        description: "Reach World 5.",
        points: 25,
        kind: Kind::Progression,
        bonus: false,
        check: |system, _| reached(system, 5),
    },
    Achievement {
        event: "world6",
        title: "Bowser's Doorstep",
        description: "Reach World 6.",
        points: 25,
        kind: Kind::Progression,
        bonus: false,
        check: |system, _| reached(system, 6),
    },
    Achievement {
        event: "ending",
        title: "Sticker Star",
        description: "See the ending.",
        points: 50,
        kind: Kind::Win,
        bonus: false,
        check: |_, facts| facts.music_started.as_deref() == Some("STRM_BGM_EVT_ENDING"),
    },
    Achievement {
        event: "wins_25",
        title: "Sticker Savvy",
        description: "Win 25 battles.",
        points: 10,
        kind: Kind::Other,
        bonus: false,
        check: |_, facts| facts.stat("wins") >= 25,
    },
    Achievement {
        event: "wins_100",
        title: "Battle-Scarred Paper",
        description: "Win 100 battles.",
        points: 25,
        kind: Kind::Other,
        bonus: false,
        check: |_, facts| facts.stat("wins") >= 100,
    },
    Achievement {
        event: "coins_999",
        title: "Pocket Change",
        description: "Hold 999 coins.",
        points: 10,
        kind: Kind::Other,
        bonus: false,
        check: |system, _| word(system, COINS) >= 999,
    },
    Achievement {
        event: "hp_100",
        title: "Big Heart",
        description: "Reach 100 max HP.",
        points: 25,
        kind: Kind::Other,
        bonus: false,
        check: |system, _| (100..=999).contains(&word(system, MAX_HP)),
    },
    Achievement {
        event: "streak_10",
        title: "On a Roll",
        description: "Win 10 battles in a row without running away or losing.",
        points: 10,
        kind: Kind::Other,
        bonus: true,
        check: |_, facts| facts.stat("streak") >= 10,
    },
    Achievement {
        event: "level_10",
        title: "Seasoned Paper",
        description: "Reach level 10 (Level-ups on).",
        points: 10,
        kind: Kind::Other,
        bonus: true,
        check: |_, facts| facts.stat("level") >= 10,
    },
];


/// the Journal tab: which Thing a boss or a spot wants and where it is, from guides and the Super Mario Wiki,
/// put in our own words; "may" where the guides don't agree
const JOURNAL: &[(&str, &str, &str)] = &[
    ("Bosses", "", "Thing stickers that make boss fights short. Use them in battle when the note says."),
    ("1-1 Bowser Jr.", "Scissors", "Cutting him ends the fight. Scissors: in 1-1, peel the Bowser tape to find a hidden cave."),
    ("1-6 Megasparkle Goomba", "Scissors or Fan", "Use it when the Goombas show and start to flip: they fall and he's left at 1 HP. Scissors: 1-1. Fan: 1-2 Bouquet Gardens, switch the big fan off and take it."),
    ("2-5 Tower Power Pokey", "Bat", "Knocks out every bare segment at once. Don't hammer the spiky segments. Bat: 2-3 Sandshifter Ruins."),
    ("3-12 Gooper Blooper", "Sponge", "Soaks up his poison and blinds him. Best when he turns purple (about turn 3). Sponge: 3-9 Gauntlet Pond."),
    ("Harbor: Big Cheep Cheep", "Fishhook", "The only way to pull it out of the water. Fishhook: 3-6 Outlook Point, behind the secret door (buy a Secret Door sticker in the 3-6 shop)."),
    ("4-3 Big Boo", "Fan", "Blows the candles out so the Boo shows itself. Don't use fire Things here. Fan: 1-2."),
    ("4-6 Mizzter Blizzard", "Fire Things", "Radiator (3-10 Stump Glade), Hair Dryer (4-2, secret door), Matches (1-4, secret door), Lighter (2-3, secret door), Oven (4-3). Fire Flowers help too. Avoid the Bowling Ball here: it can crash the game."),
    ("5-4/5-6 Big Chain Chomp", "Put it to sleep", "Make it sleep (a Baahammer from 5-4, or a sleepy Thing may work), hammer its stake in, then wake it so it throws itself out."),
    ("5-6 Petey Piranha", "Jump his belly", "No Thing is needed. After his leaf spin he's dizzy: Jump on him then. Kersti is swallowed here, so pick your Things before the fight."),
    ("6-3 Bowser, part 1", "Thumbtack/Tape/Stapler", "Pins the doors shut so no more helpers come. Thumbtack: 1-1 secret door. Tape: 3-8 secret door. Stapler: 4-3."),
    ("6-3 Bowser, part 2", "Scissors", "Knock the block over with an Eekhammer, then Scissors or Tailor Shears (5-1, secret door)."),
    ("6-3 Bowser, part 3", "Ice Things", "Air Conditioner (5-4, secret door), Shaved Ice (2-4) or Refrigerator (4-3) freezes the lava bubbles; a Fan blows them away."),
    ("6-3 Bowser, part 4", "Tail", "A Tail sends the Chain Chomp into Bowser. Without one, Slaphammers."),
    ("Spots that need a Thing", "", "Paperize the Thing onto the marked spot."),
    ("1-4 Windmill", "Fan", "Spins the windmill to open the pipe. Fan: 1-2."),
    ("Harbor: boat rope", "Scissors", "Cuts the rope so the boat can go. Scissors: 1-1. Hair Shears (2-4, secret door) also work."),
    ("Harbor: dark basement", "Lightbulb", "Lights the warehouse basement. Lightbulb: World 2 (may be 2-2 or 2-5)."),
    ("2-4 Sandstorm", "Vacuum", "Sucks up the sandstorm. Vacuum: Surfshine Harbor, 2nd floor of the left warehouse."),
    ("2-4 Dry oasis", "Faucet", "Brings the water back. Faucet: 1-3, the cave behind the Bowser statue's waterfall."),
    ("3-1 Sleeping Wiggler", "Trumpet", "Wakes him. Trumpet: top of the 1-6 tower, or the Shady Toad sells one for 90 coins."),
    ("3-4 Giant pins", "Bowling Ball", "Knocks the pins down. Not while a Wiggler segment follows you. Bowling Ball: 3-2 The Bafflewood."),
    ("3-6 Shop", "Secret Door", "Sold in the 3-6 shop (80 coins), put it south of the shop."),
    ("4-1 Snowy wall", "Radiator", "Melts the snow. Radiator: 3-10 Stump Glade."),
    ("4-1 Big snowball", "Fire Flower", "A Fire Flower or Burnhammer melts it."),
    ("5-1 Jungle spot", "Goat or Vacuum", "May be optional. Goat: 4-1 Snow Rise."),
    ("5-5 Lava", "Ice Things", "Put one on the volcano in the background: Refrigerator (4-3), Shaved Ice (2-4) or Air Conditioner (5-4)."),
    ("HP-Up Hearts", "", "16 in all, +5 max HP each."),
    ("1-2 Bouquet Gardens", "Heart", "Give the gardener Toad 3 Fire or Ice Flowers."),
    ("1-4 Hither Thither Hill", "Heart", "For beating the Big Buzzy Beetle under the windmill."),
    ("Surfshine Harbor", "Heart", "Fix the 3rd building's door, climb the crates in the last room."),
    ("2-1 Drybake Desert", "Heart", "Top of the pyramid: stairs, ramp, hop to the next platform."),
    ("2-2 Yoshi Sphinx", "Heart", "Walk north off the sphinx's top, drop to the platform below."),
    ("2-3 Sandshifter Ruins", "Heart", "Underground maze: 3rd coffin from the left."),
    ("3-1 Leaflitter Path", "Heart", "After 3-12, in front of the Comet Piece."),
    ("3-3 Wiggler's Tree House", "Heart", "Secret door in the room with the table and fireplace."),
    ("3-8 Tree Branch Trail", "Heart", "2nd area, back ledge right of the first big tree, a hidden cave."),
    ("3-9 Gauntlet Pond", "Heart", "2nd area, follow the arrow to a hole the poison hid."),
    ("3-10 Stump Glade", "Heart", "Play the quiz again after Gooper Blooper: storage room."),
    ("4-2 Ice Flow", "Heart", "2nd trip up the ice: drop to the lower ledge, go right."),
    ("4-3 The Enigmansion", "Heart", "After 4-5: sit in the lobby chair and let the old Boo finish."),
    ("5-1 Shy Guy Jungle", "Heart", "Behind the big red flower at the right exit, a hidden hole."),
    ("5-6 Rumble Volcano", "Heart", "Left of the moving Chain Chomp platform, before Petey."),
    ("Decalburg", "Heart", "Rescue the Traveling Toad in all 5 worlds, read the 5th postcard in a house."),
    ("Secret doors", "", "Secret Door stickers come in World 3. What each door holds:"),
    ("World 1", "6 doors", "1-1 Thumbtack (below the Hammer sign). 1-2 stickers (below the Comet Piece). 1-3 Bed (hole outside the statue). 1-4 Matches (green then red pipe). 1-5 Bellows. 1-6 Squirt Gun (drop right in the gusty pipe area)."),
    ("World 2", "5 doors", "2-1 Car Battery (back of the pyramid top). 2-2 Paper Fan (past the paws). 2-3 Lighter (underground sand path). 2-4 Hair Shears (rock left of the entrance). 2-5 stickers (by the entrance)."),
    ("World 3", "12 doors", "3-1 Searchlight. 3-2 Violin. 3-3 HP-Up Heart. 3-4 Drum. 3-5 Pillow. 3-6 Fishhook (needed). 3-7 Upright Vacuum. 3-8 Tape. 3-9 stickers. 3-10 Square Can. 3-11 Balloon. 3-12 Newspaper."),
    ("World 4", "5 doors", "4-1 Cell Phone (lower path). 4-2 Hair Dryer (past the frozen waterfall). 4-3 shortcut home. 4-5 Flashlight. 4-6 VIP minecart."),
    ("World 5", "6 doors", "5-1 Tailor Shears. 5-2 Mini Vacuum. 5-3 Luxurious Bed. 5-4 Air Conditioner (hammer the wall, 2nd floor). 5-5 Basin (after the lava). 5-6 Guitar (after Petey)."),
    ("World 6", "1 door", "6-2 stickers, inside the airship right behind you."),
];

/// the randomizer's seeds, as the menu shows them
const SEEDS: [&str; 99] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16", "17", "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29", "30", "31", "32", "33", "34", "35", "36", "37", "38", "39", "40", "41", "42", "43", "44", "45", "46", "47", "48", "49", "50", "51", "52", "53", "54", "55", "56", "57", "58", "59", "60", "61", "62", "63", "64", "65", "66", "67", "68", "69", "70", "71", "72", "73", "74", "75", "76", "77", "78", "79", "80", "81", "82", "83", "84", "85", "86", "87", "88", "89", "90", "91", "92", "93", "94", "95", "96", "97", "98", "99"];

/// the file saying what lies where in each room
const DISPOS: &str = "Data/kdm_dispos_data.bin";

/// a field item's record in kdm_dispos_data.bin: name, type (offsets of strings in the file), type list,
/// x, y, z, rotation, a flag, the save flag it's collected by, how it's peeled
const ITEM_SIZE: usize = 40;

/// a string in the file at offset at, printable and short like the file's names
fn name_at(data: &[u8], at: u32) -> Option<&str> {
    let rest = data.get(at as usize..)?;
    let end = rest.iter().position(|&byte| byte == 0)?;
    let text = std::str::from_utf8(&rest[..end]).ok()?;
    (at != 0 && (1..48).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_graphic())).then_some(text)
}

fn file_word(data: &[u8], at: usize) -> u32 {
    data.get(at..at + 4).map_or(0, |bytes| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// every battle sticker lying in the world: where its type is in the file, its room, its spot's name and its type
/// a room's items are found by their header, the room's name, where its items start and how many
fn sticker_spots(data: &[u8]) -> Vec<(usize, String, String, String)> {
    let mut spots: Vec<(usize, String, String, String)> = Vec::new();
    for header in (0..=data.len().saturating_sub(12)).step_by(4) {
        let (count, items) = (file_word(data, header + 8) as usize, file_word(data, header + 4) as usize);
        if !(1..=64).contains(&count) || items == 0 || items % 4 != 0 || items + ITEM_SIZE * count > data.len() {
            continue;
        }
        let Some(room) = name_at(data, file_word(data, header)) else { continue };
        if !room.contains('_') || !room.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_') {
            continue;
        }
        let records: Option<Vec<(usize, &str, Option<&str>)>> = (0..count)
            .map(|index| {
                let at = items + ITEM_SIZE * index;
                let rotation = f32::from_bits(file_word(data, at + 0x18));
                let flag = file_word(data, at + 0x20) as i32;
                let name = name_at(data, file_word(data, at))?;
                ((-360.0..=360.0).contains(&rotation) && (-1..20000).contains(&flag)).then_some((at, name, name_at(data, file_word(data, at + 4))))
            })
            .collect();
        for (at, name, kind) in records.into_iter().flatten() {
            if let Some(kind) = kind.filter(|kind| kind.starts_with("SL_")) {
                if !spots.iter().any(|spot| spot.0 == at + 4) {
                    spots.push((at + 4, room.to_owned(), name.to_owned(), kind.to_owned()));
                }
            }
        }
    }
    spots.sort_by_key(|spot| spot.0);
    spots
}

/// may a spot's sticker be swapped: not in the town (its tutorial teaches peeling a Jump) or a test room, not
/// one a script hands over (a Toad's gift) or a story one
fn shuffled(room: &str, name: &str, kind: &str) -> bool {
    let room = room.to_ascii_lowercase();
    let name = name.to_ascii_lowercase();
    let plain = (name.starts_with("sln_") && !name.contains("kinopio") && !name.contains("test"))
        || name.starts_with("sl_0")
        || name.starts_with("item_")
        || name.contains("tree_item");
    !room.starts_with("mac_") && !room.starts_with("tst") && plain && kind != "SL_DOOR"
}

/// a sticker's size: plain, big (DEKA) or giant (DODEKA), a spot keeps its size
fn sticker_size(kind: &str) -> u8 {
    if kind.contains("DODEKA") {
        2
    } else if kind.contains("DEKA") {
        1
    } else {
        0
    }
}

/// shuffles which battle sticker lies at each spot that may change, by seed, same-size stickers trading places;
/// the file keeps its size, only the 4-byte type of each spot changes. how many spots changed
pub fn shuffle_stickers(data: &mut [u8], seed: u64) -> usize {
    let mut state = seed ^ 0x5354_4943_4B45_5253;
    let mut next = move || {
        // splitmix64
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };
    let spots: Vec<(usize, String, String, String)> = sticker_spots(data).into_iter().filter(|(_, room, name, kind)| shuffled(room, name, kind)).collect();
    let mut changed = 0;
    for size in 0..=2 {
        let places: Vec<usize> = spots.iter().filter(|spot| sticker_size(&spot.3) == size).map(|spot| spot.0).collect();
        let mut kinds: Vec<u32> = places.iter().map(|&at| file_word(data, at)).collect();
        for last in (1..kinds.len()).rev() {
            kinds.swap(last, (next() % (last as u64 + 1)) as usize);
        }
        for (&at, kind) in places.iter().zip(kinds) {
            changed += usize::from(file_word(data, at) != kind);
            data[at..at + 4].copy_from_slice(&kind.to_le_bytes());
        }
    }
    changed
}

fn rando_stamp(remaster: &Remaster) -> String {
    format!("stickers, seed {}", remaster.value("rando_seed") + 1)
}

fn rando_make(remaster: &Remaster, data: &mut Vec<u8>) {
    let changed = shuffle_stickers(data, remaster.value("rando_seed") as u64 + 1);
    log::info!("sticker star: the randomizer moved {changed} stickers");
}

// running away: the game's own run has the player mash A while Mario runs in place (the screen darkens a step a
// press and lightens a little a frame, he gets away when it's dark), but first a roll can end it w/o the mash, and
// a light screen still gets away half the time. two words of the game's scripts changed take those rolls out, and
// against stronger enemies only some presses get to the game

const ESCAPE_SCRIPT: &str = "Script/Battle/Event/btl_escape.bin";
const MARIO_SCRIPT: &str = "Script/Battle/Player/btl_mario.bin";
/// in btl_escape, the failed roll's "escape_miss" made "escape_success", the one w/ the mash
const ESCAPE_MISS_AT: (usize, u32, u32) = (0x304, 0x40be_23f4, 0x40be_23f3);
/// in btl_mario's escape, "a roll under 50 gets away anyway" made "under 0"
const LUCK_AT: (usize, u32, u32) = (0x2af0, 0x40c8_b731, 0x40c8_b6ff);

fn run_stamp(_: &Remaster) -> String {
    "run away by mashing A, 2 (rating sounds)".to_owned()
}

/// the edits that make the game's own btl_mario the one w/ the run's rating sounds (Good, Great, Excellent as the
/// screen darkens) and no luck: written in the game's script language and compiled w/ gibberish, kept as edits to
/// the player's own file (tools/make_run_patch.py), used only on the game's own version of it
const RUN_SOUNDS: &[u8] = include_bytes!("sticker_star_run_sounds.bin");

/// the file w/ the edits made, none when it isn't the file they're for
fn apply_edits(edits: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    let word = |at: usize| edits.get(at..at + 4).map(|bytes| u32::from_le_bytes(bytes.try_into().expect("4 bytes")));
    if edits.get(..4)? != b"RUNS" || word(4)? as usize != data.len() || data.len() % 4 != 0 {
        return None;
    }
    let hash = data.iter().fold(0xcbf2_9ce4_8422_2325u64, |hash, &byte| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3));
    if u64::from_le_bytes(edits.get(8..16)?.try_into().ok()?) != hash {
        return None;
    }
    let mut out = Vec::with_capacity(data.len() + 1024);
    let (mut from, mut at) = (0usize, 20usize);
    for _ in 0..word(16)? {
        let (start, cut, put) = (word(at)? as usize * 4, word(at + 4)? as usize * 4, word(at + 8)? as usize * 4);
        at += 12;
        out.extend_from_slice(data.get(from..start)?);
        out.extend_from_slice(edits.get(at..at + put)?);
        at += put;
        from = start + cut;
    }
    out.extend_from_slice(data.get(from..)?);
    Some(out)
}

/// the word at at made new, when it's old (another version or a mod's file is left alone)
fn patch_word(data: &mut [u8], (at, old, new): (usize, u32, u32), what: &str) {
    match data.get(at..at + 4) {
        Some(word) if u32::from_le_bytes(word.try_into().expect("4 bytes")) == old => {
            data[at..at + 4].copy_from_slice(&new.to_le_bytes());
        }
        _ => log::warn!("sticker star: {what} isn't the game's own, left alone"),
    }
}

fn run_make_escape(_: &Remaster, data: &mut Vec<u8>) {
    patch_word(data, ESCAPE_MISS_AT, "btl_escape");
}

fn run_make_mario(_: &Remaster, data: &mut Vec<u8>) {
    match apply_edits(RUN_SOUNDS, data) {
        Some(edited) => *data = edited,
        // another version or a mod's: the luck alone taken out, no sounds
        None => patch_word(data, LUCK_AT, "btl_mario"),
    }
}

/// where Run Away is on the bottom screen in battle
const RUN_BUTTON: (u16, u16) = (80, 26);
/// how long after the tap the run's mash lasts, at most
const RUN_LONG: i64 = 400;

/// how many presses it takes for one to reach the game, by how strong the enemies are (their HP, all together)
fn run_every(enemy_hp: u32) -> i64 {
    match enemy_hp {
        0..=20 => 1,
        21..=80 => 2,
        _ => 3,
    }
}

fn input(remaster: &mut Remaster, input: &mut zakuro_core::services::hid::InputState) {
    use zakuro_core::services::hid::PadState;
    let frame = remaster.frame as i64;
    if remaster.value("run_mash") == 0 || remaster.facts.battle == 0 {
        remaster.scratch.remove("run_until");
        return;
    }
    if let Some((x, y)) = input.touch {
        if x < RUN_BUTTON.0 && y < RUN_BUTTON.1 && !remaster.scratch.contains_key("run_until") {
            remaster.scratch.insert("run_until", frame + RUN_LONG);
            remaster.scratch.insert("run_presses", 0);
            remaster.scratch.insert("run_told", 0);
        }
    }
    let Some(&until) = remaster.scratch.get("run_until") else { return };
    if frame > until {
        remaster.scratch.remove("run_until");
        return;
    }
    let every = remaster.scratch.get("run_every").copied().unwrap_or(1).max(1);
    let a = input.buttons.contains(PadState::A);
    let was = remaster.scratch.insert("run_a", i64::from(a)).unwrap_or(0) == 1;
    if a && !was {
        let presses = remaster.scratch.get("run_presses").copied().unwrap_or(0) + 1;
        remaster.scratch.insert("run_presses", presses);
        remaster.scratch.insert("run_pass", i64::from(presses % every == 0));
    }
    if a && remaster.scratch.get("run_pass").copied().unwrap_or(1) == 0 {
        input.buttons.set(PadState::A, false);
    }
}

/// w/ the mash, the run's roll is taken out: battle_is_escape_success, the game's answer to "does this run get away",
/// asked by btl_escape right after the roll, first goes through a few lines of Zakuro's that make a failed roll a
/// good one (the roll's byte and "ran away" in the battle, as a good roll leaves them). the mash alone says then:
/// too slow and the game's own script trips him and takes "ran away" back. w/o it, a good mash after a bad roll
/// faded the battle black, hid Mario, and the battle went on (btl_escape's edit runs the mash on either roll)
const ESCAPE_CHECK_AT: u32 = 0x0016_FBE8;
/// what's there in the game: ldrsb r0, [r0, #0xc8], the roll's byte
const ESCAPE_CHECK_WAS: u32 = 0xE1D0_0CD8;
/// bl ESCAPE_CAVE_AT, which leaves r0 the battle (never 0, so the game's own next lines answer yes)
const ESCAPE_CHECK_NOW: u32 = 0xEB00_0000 | ((ESCAPE_CAVE_AT.wrapping_sub(ESCAPE_CHECK_AT + 8) >> 2) & 0x00FF_FFFF);
/// after Choose target's lines, in the zeros past the game's code
const ESCAPE_CAVE_AT: u32 = 0x003D_6C80;
/// r0 the battle: if its roll (byte 0xC8) is 0, it's made 1 and the battle's command (0xB0) 3, ran away
const ESCAPE_CAVE: [u32; 7] = [
    0xE1D0_1CD8, // ldrsb r1, [r0, #0xc8]
    0xE351_0000, // cmp r1, #0
    0x03A0_1001, // moveq r1, #1
    0x05C0_10C8, // strbeq r1, [r0, #0xc8]
    0x03A0_2003, // moveq r2, #3
    0x0580_20B0, // streq r2, [r0, #0xb0]
    0xE12F_FF1E, // bx lr
];

/// Some(true) w/ Zakuro's lines in, Some(false) the game's own, None something else (another version)
fn escape_is(system: &mut System) -> Option<bool> {
    let call = peek32(system, ESCAPE_CHECK_AT);
    let cave: Vec<u32> = (0..ESCAPE_CAVE.len() as u32).map(|i| peek32(system, ESCAPE_CAVE_AT + 4 * i)).collect();
    if call == ESCAPE_CHECK_NOW && cave == ESCAPE_CAVE {
        Some(true)
    } else if call == ESCAPE_CHECK_WAS && cave.iter().all(|&w| w == 0) {
        Some(false)
    } else {
        None
    }
}

fn run_follows_mash(remaster: &mut Remaster, system: &mut System) {
    let want = remaster.value("run_mash") != 0;
    let Some(is) = escape_is(system) else {
        if remaster.scratch.insert("escape_patched", 0).is_none() {
            log::warn!("sticker star: the run's check isn't the one Zakuro knows (another version of the game?), left alone");
        }
        return;
    };
    if is == want {
        // in already from a save state: the recompiled game still has to be told
        if remaster.scratch.insert("escape_patched", i64::from(want)).is_none() && want {
            code_recheck(system, "the run's roll");
        }
        return;
    }
    if !system.memory.is_executable(ESCAPE_CAVE_AT) {
        return;
    }
    for (i, &word) in ESCAPE_CAVE.iter().enumerate() {
        system.memory.write32_privileged(ESCAPE_CAVE_AT + 4 * i as u32, if want { word } else { 0 });
    }
    system.memory.write32_privileged(ESCAPE_CHECK_AT, if want { ESCAPE_CHECK_NOW } else { ESCAPE_CHECK_WAS });
    remaster.scratch.insert("escape_patched", i64::from(want));
    code_recheck(system, if want { "the run's roll, taken out" } else { "the run's roll, the game's own" });
}

/// has the recompiled game look at its code again, so what Zakuro changed runs in the interpreter
fn code_recheck(system: &mut System, what: &str) {
    if let Some(library) = system.recompiled.as_mut() {
        if library.checks_itself() {
            let stale = library.check(&mut system.memory);
            log::info!("sticker star: {what}, {stale} functions run in the interpreter");
        } else {
            log::warn!("sticker star: the recompiled game can't tell its code changed ({what}), it needs recompiling again");
        }
    }
}

/// how hard running away is, worked out once a battle's enemies are out; and said as the run starts
fn run_mash(remaster: &mut Remaster, system: &mut System, facts: &Facts) {
    if facts.battle == 0 {
        remaster.scratch.remove("run_every");
        return;
    }
    if !remaster.scratch.contains_key("run_every") {
        let since = remaster.scratch.get("hard_since").copied().unwrap_or(remaster.frame as i64);
        if remaster.frame as i64 - since < 40 {
            return;
        }
        let found = units(system);
        let enemies: Vec<&Unit> = found.iter().filter(|unit| unit.class == ENEMY_UNIT).collect();
        let hp: u32 = enemies.iter().map(|unit| unit.max).sum();
        remaster.scratch.insert("run_every", run_every(hp));
        let level = remaster.stats.get("level", 1).max(1);
        let stats: Vec<(u32, u32)> = enemies.iter().map(|unit| (unit.max, unit.attack)).collect();
        remaster.scratch.insert("battle_points", star_points(&stats, level));
        log::debug!("sticker star: the battle's fighters {} (enemies' max HP and attack {stats:?})", found.len());
        cue_scan(remaster, &found);
    } else if remaster.frame % 30 == 0 {
        // an enemy that joins later (the second Goomba dropping in, say) is looked out for too
        let found = units(system);
        let enemies = found.iter().filter(|unit| unit.class == ENEMY_UNIT).count();
        let known = CUE_KEYS.iter().filter(|key| remaster.scratch.contains_key(leak(&format!("{key}_at")))).count();
        if enemies > known {
            log::debug!("sticker star: {} more enemies joined the battle", enemies - known);
            cue_scan(remaster, &found);
        }
    }
    if remaster.scratch.get("run_told") == Some(&0) && remaster.scratch.contains_key("run_until") {
        remaster.scratch.insert("run_told", 1);
        let said = match remaster.scratch["run_every"] {
            1 => "Mash A to run away!",
            2 => "Mash A fast to run away! (strong enemies)",
            _ => "Mash A really fast to run away! (very strong enemies)",
        };
        remaster.toast(said.to_owned());
    }
}

// the block's cue: each fighter's place (x, y, z) is kept a little before its battle record; an enemy leaving its
// spot starts its attack, and how long from there its hit takes is learned (by its max HP and attack) the first
// time it lands, so from then on a shine shows the moment to press

/// where a fighter's place is, back from its record
const PLACE_BEFORE: u32 = 0x99C;
/// an enemy this far from where it stood has started moving
const CUE_MOVED: f32 = 3.0;
/// the shine starts this many frames before the hit, at its brightest CUE_PEAK later, the middle of the counter's
/// window, so there's time to see it coming
const CUE_AHEAD: i64 = 20;
/// how close (hundredths) an enemy that hasn't hit yet is taken to come before its hit lands
const CUE_REACH: i64 = 1300;
/// how far (past its reach) an attacker's step toward Mario is taken as its attack, not its run up
const CUE_NEAR: f32 = 40.0;
/// the hit lands this many frames after the attacker reaches Mario
const CUE_HIT_AFTER: f32 = 3.0;

/// how many frames till an attacker covers distance, moving step every `every` frames, each step `ratio` of the one
/// before and that ratio itself shrinking by `shrink` (most brake as they come); none when it'll stop short
fn frames_to_reach(distance: f32, step: f32, ratio: f32, shrink: f32, every: f32) -> Option<f32> {
    if step <= 0.2 {
        return None;
    }
    let (mut left, mut step, mut ratio) = (distance, step, ratio.clamp(0.3, 1.0));
    let shrink = shrink.clamp(0.8, 1.0);
    for steps in 0..90 {
        if left <= 0.0 {
            return Some(steps as f32 * every);
        }
        step *= ratio;
        ratio *= shrink;
        if step < 0.2 {
            return None;
        }
        left -= step;
    }
    None
}
const CUE_KEYS: [&str; 8] = ["cue_e0", "cue_e1", "cue_e2", "cue_e3", "cue_e4", "cue_e5", "cue_e6", "cue_e7"];

fn fighter_place(system: &mut System, record: u32) -> [f32; 3] {
    let mut bytes = [0u8; 12];
    system.memory.read_bytes(record - PLACE_BEFORE, &mut bytes);
    let f = |at: usize| f32::from_le_bytes(bytes[at..at + 4].try_into().expect("4 bytes"));
    [f(0), f(4), f(8)]
}

fn bits(place: [f32; 3]) -> i64 {
    i64::from(place[0].to_bits()) | (i64::from(place[2].to_bits()) << 32)
}

fn unbits(packed: i64) -> (f32, f32) {
    (f32::from_bits(packed as u32), f32::from_bits((packed >> 32) as u32))
}

/// a battle's enemies and what they're learned as
fn cue_scan(remaster: &mut Remaster, found: &[Unit]) {
    let enemies: Vec<&Unit> = found.iter().filter(|unit| unit.class == ENEMY_UNIT).collect();
    for (n, key) in CUE_KEYS.iter().enumerate() {
        let names = [format!("{key}_at"), format!("{key}_kind"), format!("{key}_home"), format!("{key}_since"), format!("{key}_last"), format!("{key}_still")];
        for name in &names {
            remaster.scratch.remove(name.as_str());
        }
        let Some(unit) = enemies.get(n) else { continue };
        // where it stands is learned once it's kept still (they're put in place as the battle opens)
        remaster.scratch.insert(leak(&names[0]), i64::from(unit.at));
        if let Some(mario) = found.iter().find(|unit| unit.class == MARIO_UNIT) {
            remaster.scratch.insert("cue_mario", i64::from(mario.at));
        }
        remaster.scratch.insert(leak(&names[1]), i64::from(unit.max) * 1000 + i64::from(unit.attack));
    }
}

/// the scratch keys are static; the few names here are made once
fn leak(name: &str) -> &'static str {
    use std::sync::Mutex;
    static NAMES: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut names = NAMES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(&have) = names.iter().find(|&&have| have == name) {
        return have;
    }
    let made: &'static str = Box::leak(name.to_owned().into_boxed_str());
    names.push(made);
    made
}

/// the game's own guard, its action command object (a word at FIGHTERS' table + AC_SLOT): it's on from the moment an
/// enemy's attack starts till it's over, for every enemy (one that throws or shoots from where it stands too)
const AC_SLOT: u32 = 0x88;
/// a byte, 1 while it's on
const AC_ON: u32 = 0x1C28;
/// what for: 1 an enemy's attack (Mario's guard), 2 Mario's own attack
const AC_KIND: u32 = 0x1C2C;
/// in an enemy's unit (the word in FIGHTERS' table): a byte, 1 while it's the one acting (the bytes after it are
/// other things), and the script it's running (its
/// attack, an address in the game's code, the same every time and on every machine)
const UNIT_ACTING: u32 = 0x2EC;
const UNIT_SCRIPT: u32 = 0x2F0;

/// frames from an attack's start (the guard coming on) to each of its hits, by the enemy's kind (unit_kind), as
/// measured in the game (EU 1.0), so even the first time an attack's seen its shine comes on time; what's played adds
/// to these. Only for attacks made from where the enemy stands: one walking over is timed by how fast it closes in.
/// (The "script" is the enemy's slot in the game's script threads, ENEMY_0 and on, not its kind.)
const GUARD_DELAYS: &[(i64, u8, i64)] = &[
    // measured with tools/brawl.py in every level (the median of the attacks made where the enemy stood)
    (0x1539_9C60, 0, 18),  // Swoop
    (0x1539_9EB0, 0, 66),  // Piranha Plant
    (0x1539_9F44, 0, 78),  // Fire Piranha Plant
    (0x1539_9FD8, 0, 124), // Rocky Wrench
    (0x1539_A5A0, 0, 100), // Hammer Bro
    (0x1539_A634, 0, 54),  // Boomerang Bro, the boomerang out
    (0x1539_A634, 1, 114), // and back
    (0x1539_A75C, 0, 68),  // Fire Bro, Ice Bro
    (0x1539_ABFC, 0, 36),  // Snifit, Ninji
    (0x1539_AC90, 0, 68),  // Spear Guy
    (0x1539_B8B4, 0, 46),  // Spike
    (0x1539_B9DC, 0, 66),  // Ice Spike
];

/// None out of battle, else the enemy attacking and its attack's script (Some(None) when none is; the unit 0 for the
/// frame or two between one enemy's attack and the next's, the guard staying on through both)
fn guard_attack(system: &mut System) -> Option<Option<(u32, u32)>> {
    let heap = UNITS_FROM..UNITS_FROM + UNITS_LEN as u32;
    let table = peek32(system, FIGHTERS);
    if !heap.contains(&table) {
        return None;
    }
    let ac = peek32(system, table + AC_SLOT);
    if !heap.contains(&ac) {
        return None;
    }
    let mut on = [0u8; 1];
    system.memory.read_bytes(ac + AC_ON, &mut on);
    if on[0] != 1 || peek32(system, ac + AC_KIND) != 1 {
        return Some(None);
    }
    // the one acting, by any slot of the table: fighters() leaves out some the game uses (W3-1's, W2-2's)
    let mut acting = (0, 0);
    for slot in 2..2 + FIGHTER_SLOTS {
        let unit = peek32(system, table + 4 * slot);
        if heap.contains(&unit) && heap.contains(&(unit + UNIT_SCRIPT)) && peek32(system, unit + UNIT_ACTING) & 0xFF == 1 {
            acting = (unit, peek32(system, unit + UNIT_SCRIPT));
            break;
        }
    }
    Some(Some(acting))
}

/// frames from the attack's start to its hit number n, as learned or measured
fn guard_delay(remaster: &Remaster, script: u32, kind: i64, n: i64) -> Option<i64> {
    let _ = script;
    let learned = remaster.stats.get(&format!("cue_k_{kind:x}_{n}"), 0);
    if learned > 0 {
        return Some(learned);
    }
    GUARD_DELAYS.iter().find(|&&(k, hit, _)| k == kind && i64::from(hit) == n).map(|&(_, _, delay)| delay)
}

/// an enemy's kind: the first word of its record, its entry in the game's table of enemy types (the same address
/// every time: kinds with the same HP and attack, a Snifit and a Goomba say, attack w/ different timings)
fn unit_kind(system: &mut System, unit: u32) -> i64 {
    i64::from(peek32(system, unit.wrapping_add(UNIT_BEFORE)))
}

/// the shine for the attack's next hit, when its time's known
fn guard_schedule(remaster: &mut Remaster, frame: i64) {
    let (Some(&start), Some(&script), Some(&n)) = (remaster.scratch.get("guard_start"), remaster.scratch.get("guard_script"), remaster.scratch.get("guard_hits")) else { return };
    let kind = remaster.scratch.get("guard_kind").copied().unwrap_or(0);
    remaster.scratch.remove("guard_when");
    let Some(delay) = guard_delay(remaster, script as u32, kind, n) else {
        log::debug!("sticker star: cue attack {script:x} kind {kind} hit {n}: its time isn't known yet");
        return;
    };
    let when = (start + delay - CUE_AHEAD).max(frame + 1);
    log::debug!("sticker star: cue attack {script:x} hit {n} due at frame {}, the shine at {when}", start + delay);
    remaster.scratch.insert("guard_when", when);
}

/// a hit in an attack: how long after its start, kept for the next time, and the shine for its next hit
fn guard_learn(remaster: &mut Remaster, frame: i64) {
    let (Some(&start), Some(&script), Some(&n)) = (remaster.scratch.get("guard_start"), remaster.scratch.get("guard_script"), remaster.scratch.get("guard_hits")) else { return };
    let kind = remaster.scratch.get("guard_kind").copied().unwrap_or(0);
    let took = frame - start;
    // one that walked over: its time changes with how far, the distance cue times it instead
    let walking = remaster.scratch.contains_key("guard_walked");
    log::info!("sticker star: attack {script:x} kind {kind:x} hit {n}, {took} frames after it started, walking {walking}");
    if script != 0 && kind != 0 && !walking && (CUE_AHEAD + 2..900).contains(&took) {
        remaster.stats.set(&format!("cue_k_{kind:x}_{n}"), took);
    }
    remaster.scratch.insert("guard_hits", n + 1);
    guard_schedule(remaster, frame);
}

/// the game's own guard read: an attack starting sets its shine from its time, none running means no shine
fn guard_watch(remaster: &mut Remaster, system: &mut System, frame: i64) -> Option<bool> {
    match guard_attack(system)? {
        Some((unit, script)) => {
            // the guard stays on while enemies attack one after another: the next one's attack starts its own time
            let other = unit != 0 && remaster.scratch.get("guard_unit").is_some_and(|&was| was != i64::from(unit));
            if !remaster.scratch.contains_key("guard_start") || other {
                let kind = if unit != 0 { unit_kind(system, unit) } else { 0 };
                log::debug!("sticker star: cue attack {script:x} kind {kind} starts at frame {frame}");
                remaster.scratch.insert("guard_kind", kind);
                remaster.scratch.remove("guard_walked");
                remaster.scratch.insert("guard_start", frame);
                remaster.scratch.insert("guard_script", i64::from(script));
                remaster.scratch.insert("guard_hits", 0);
                guard_schedule(remaster, frame);
            }
            if unit != 0 {
                remaster.scratch.insert("guard_unit", i64::from(unit));
                // the guard came on a frame before the enemy was set acting: its kind's known now
                if remaster.scratch.get("guard_kind") == Some(&0) {
                    remaster.scratch.insert("guard_kind", unit_kind(system, unit));
                    remaster.scratch.insert("guard_script", i64::from(script));
                    guard_schedule(remaster, frame);
                }
            }
            Some(true)
        }
        None => {
            for key in ["guard_start", "guard_script", "guard_hits", "guard_when", "guard_unit", "guard_kind", "guard_walked"] {
                remaster.scratch.remove(key);
            }
            Some(false)
        }
    }
}

fn block_cue(remaster: &mut Remaster, system: &mut System, facts: &Facts) {
    if facts.battle == 0 {
        for key in ["guard_start", "guard_script", "guard_hits", "guard_when", "guard_unit", "guard_kind", "guard_walked"] {
            remaster.scratch.remove(key);
        }
        remaster.scratch.remove("cue_when");
        remaster.scratch.remove("cue_mario");
        remaster.scratch.remove("cue_mario_home");
        remaster.scratch.remove("cue_mario_last");
        remaster.scratch.remove("cue_mario_still");
        remaster.scratch.remove("mario_attacking");
        return;
    }
    let frame = remaster.frame as i64;
    // while Mario's away from his spot it's his turn: enemies knocked about aren't attacking
    let mario_place = remaster.scratch.get("cue_mario").map(|&at| fighter_place(system, at as u32));
    let mario_away = match remaster.scratch.get("cue_mario").copied() {
        Some(at) => {
            let [x, y, z] = fighter_place(system, at as u32);
            // his spot is wherever he's kept still a second
            let (lx, lz) = remaster.scratch.get("cue_mario_last").map_or((f32::NAN, f32::NAN), |&packed| unbits(packed));
            remaster.scratch.insert("cue_mario_last", bits([x, y, z]));
            let moved = ((x - lx).powi(2) + (z - lz).powi(2)).sqrt();
            let kept = if moved < 0.3 { remaster.scratch.get("cue_mario_still").copied().unwrap_or(0) + 1 } else { 0 };
            remaster.scratch.insert("cue_mario_still", kept);
            // the first time a third of a second will do: he stands still as the battle opens, and one who
            // attacks at once would otherwise get no cue for the enemies' first turn
            if kept >= 60 || (kept >= 20 && !remaster.scratch.contains_key("cue_mario_home")) {
                if !remaster.scratch.contains_key("cue_mario_home") {
                    log::debug!("sticker star: cue Mario's spot {x:.0},{z:.0} at frame {}", remaster.frame);
                }
                remaster.scratch.insert("cue_mario_home", bits([x, y, z]));
            }
            match remaster.scratch.get("cue_mario_home") {
                Some(&home) => {
                    let (hx, hz) = unbits(home);
                    ((x - hx).powi(2) + (z - hz).powi(2)).sqrt() > CUE_MOVED
                }
                None => true,
            }
        }
        None => false,
    };
    // his own turn, once he's set off from his spot: the album isn't needed while he attacks
    let attacking = mario_away && remaster.scratch.contains_key("cue_mario_home");
    remaster.scratch.insert("mario_attacking", i64::from(attacking));
    if mario_away {
        remaster.scratch.remove("cue_when");
    }
    for key in CUE_KEYS {
        let Some(&at) = remaster.scratch.get(leak(&format!("{key}_at"))) else { continue };
        // its spot's kept through his turn: one he's hit can set off on its own attack before it's stood still again
        if mario_away {
            remaster.scratch.remove(leak(&format!("{key}_since")));
            remaster.scratch.remove(leak(&format!("{key}_cued")));
            remaster.scratch.remove(leak(&format!("{key}_learned")));
            continue;
        }
        let [x, y, z] = fighter_place(system, at as u32);
        // where it stands is wherever it's kept still a third of a second (walking in, or a new spot), unless
        // it's set off on an attack
        let since = leak(&format!("{key}_since"));
        let (last, still) = (leak(&format!("{key}_last")), leak(&format!("{key}_still")));
        let (lx, lz) = remaster.scratch.get(last).map_or((f32::NAN, f32::NAN), |&packed| unbits(packed));
        remaster.scratch.insert(last, bits([x, y, z]));
        let moved = ((x - lx).powi(2) + (z - lz).powi(2)).sqrt();
        let kept = if moved < 0.3 { remaster.scratch.get(still).copied().unwrap_or(0) + 1 } else { 0 };
        remaster.scratch.insert(still, kept);
        // one knocked to a new spot that stays there a second's not on its way: that's its spot now
        if kept >= 60 && remaster.scratch.contains_key(since) {
            remaster.scratch.remove(since);
            remaster.scratch.remove(leak(&format!("{key}_cued")));
            if remaster.scratch.remove(leak(&format!("{key}_learned"))).is_some() {
                remaster.scratch.remove("cue_when");
            }
        }
        if kept >= 20 && !remaster.scratch.contains_key(since) {
            if !remaster.scratch.contains_key(leak(&format!("{key}_home"))) {
                log::debug!("sticker star: cue {key} spot {x:.0},{z:.0} at frame {frame}");
            }
            remaster.scratch.insert(leak(&format!("{key}_home")), bits([x, y, z]));
        }
        let Some(&home) = remaster.scratch.get(leak(&format!("{key}_home"))) else { continue };
        let (hx, hz) = unbits(home);
        let away = ((x - hx).powi(2) + (z - hz).powi(2)).sqrt();
        // how far it is from Mario, and how fast that's closing: the hit comes as it reaches him, so the shine goes
        // up as it's CUE_AHEAD frames off, its first attack too (an enemy that doesn't come over, a thrower say,
        // gets it from the time its hit took last)
        let gap_key = leak(&format!("{key}_gap"));
        let step_key = leak(&format!("{key}_step"));
        let moved_key = leak(&format!("{key}_moved"));
        let cued_key = leak(&format!("{key}_cued"));
        if let Some([mx, _, mz]) = mario_place {
            let gap = ((x - mx).powi(2) + (z - mz).powi(2)).sqrt();
            let last_gap = remaster.scratch.get(gap_key).map(|&g| g as f32 / 100.0);
            // the game moves fighters every other frame: only a frame where it moved counts
            if last_gap.is_none_or(|last| (last - gap).abs() > 0.05) {
                remaster.scratch.insert(gap_key, (gap * 100.0) as i64);
                let every = remaster.scratch.insert(moved_key, frame).map_or(2, |was| (frame - was).clamp(1, 4)) as f32;
                let step = last_gap.map_or(0.0, |last| last - gap);
                let before = remaster.scratch.insert(step_key, (step * 100.0) as i64).map_or(0.0, |s| s as f32 / 100.0);
                let ratio = if before > 0.2 && step > 0.2 { step / before } else { 1.0 };
                let ratio_key = leak(&format!("{key}_ratio"));
                let ratio_before = remaster.scratch.insert(ratio_key, (ratio * 1000.0) as i64).map_or(1.0, |r| r as f32 / 1000.0);
                let shrink = if ratio_before > 0.3 { ratio / ratio_before } else { 1.0 };
                // a cue set from the time its kind took (scaled by how far back it started) stands; how close it is
                // only says when for one w/o a time learned
                let learned_key = leak(&format!("{key}_learned"));
                // only steady closing counts: the end of a run up slows to a stop short of him, the hop comes after
                let steady = before > 0.2 && step > 0.2 && ratio > 0.8;
                if steady && remaster.scratch.contains_key(since) && !remaster.scratch.contains_key(cued_key) && remaster.value("block_cue") == 1 {
                    // how close its kind came as it hit before, or any enemy did, Mario's own size as the guess
                    let kind = remaster.scratch[leak(&format!("{key}_kind"))];
                    let reach = remaster.stats.get(&format!("cue_reach_{kind}"), remaster.stats.get("cue_reach", CUE_REACH)) as f32 / 100.0;
                    // a run up from far off ends short of him first, the attack comes from close by
                    let near = gap - reach <= CUE_NEAR;
                    if let Some(frames) = frames_to_reach(gap - reach, step, ratio, shrink, every) {
                        log::debug!("sticker star: cue {key} gap {gap:.1} step {step:.2} reach {reach:.1}: {frames:.1} frames");
                        if near && frames + CUE_HIT_AFTER <= CUE_AHEAD as f32 {
                            remaster.scratch.insert(cued_key, 1);
                            remaster.scratch.remove(learned_key);
                            remaster.scratch.insert("cue_when", frame);
                        }
                    }
                }
            }
        }
        if !away.is_finite() || away < CUE_MOVED {
            remaster.scratch.remove(since);
            remaster.scratch.remove(cued_key);
            // back on its spot w/o a hit (knocked back and walked home, say): the shine it was timed for is off
            if remaster.scratch.remove(leak(&format!("{key}_learned"))).is_some() {
                remaster.scratch.remove("cue_when");
            }
        } else if !remaster.scratch.contains_key(since) {
            remaster.scratch.insert(since, frame);
            let kind = remaster.scratch[leak(&format!("{key}_kind"))];
            // how far it starts from Mario, kept for learning: one further back takes longer (the second of two
            // Goombas), so the time learned is scaled by it
            let start = remaster.scratch.get(gap_key).copied().unwrap_or(0);
            remaster.scratch.insert(leak(&format!("{key}_start")), start);
            let learned_start = remaster.stats.get(&format!("cue_start_{kind}"), 0);
            let mut learned = remaster.stats.get(&format!("cue_{kind}"), 0);
            if learned_start > 1000 && start > 1000 {
                learned = (learned as f32 * (start as f32 / learned_start as f32).clamp(0.5, 2.0)) as i64;
            }
            log::debug!("sticker star: cue {key} sets off at frame {frame}, {:.0} from Mario, its hit due in {learned}", start as f32 / 100.0);
            if learned > CUE_AHEAD && remaster.value("block_cue") == 1 {
                remaster.scratch.insert("cue_when", frame + learned - CUE_AHEAD);
                remaster.scratch.insert(cued_key, 1);
                remaster.scratch.insert(leak(&format!("{key}_learned")), 1);
            }
        }
    }
    // the game's own guard says when: an attack's known time stands over the guess from how the enemy moves, and
    // w/o an attack running there's no shine at all (an enemy walking back, or knocked about)
    let walking = !mario_away && CUE_KEYS.iter().any(|key| remaster.scratch.contains_key(leak(&format!("{key}_since"))));
    if walking && remaster.scratch.contains_key("guard_start") {
        remaster.scratch.insert("guard_walked", 1);
    }
    match guard_watch(remaster, system, frame) {
        Some(false) => {
            remaster.scratch.remove("cue_when");
        }
        // one walking over is timed by how fast it closes in (its attack's time from the start changes with how far
        // it walks); the attack's time is for one that attacks from where it stands (a Snifit's shot, W6-2's)
        Some(true) if !walking && (remaster.scratch.contains_key("guard_known") || remaster.scratch.contains_key("guard_when")) => {
            remaster.scratch.insert("guard_known", 1);
            match remaster.scratch.get("guard_when").copied() {
                Some(when) => {
                    remaster.scratch.insert("cue_when", when);
                }
                None => {
                    remaster.scratch.remove("cue_when");
                }
            }
        }
        _ => {}
    }
    if !remaster.scratch.contains_key("guard_start") {
        remaster.scratch.remove("guard_known");
    }
    if remaster.scratch.get("cue_when") == Some(&frame) {
        remaster.scratch.remove("cue_when");
        if remaster.scratch.get("guard_when") == Some(&frame) {
            remaster.scratch.remove("guard_when");
        }
        remaster.requests.push(crate::qol::remaster::Request::Cue);
        rumble(remaster, 0.0, 0.35, 60);
    }
}

/// a hit landed: the enemy that set off last is the one that hit, and how long it took is kept for its kind
fn cue_learn(remaster: &mut Remaster, frame: i64) {
    let mut latest: Option<(i64, i64, Option<i64>, i64)> = None;
    for key in CUE_KEYS {
        let Some(&since) = remaster.scratch.get(leak(&format!("{key}_since"))) else { continue };
        let kind = remaster.scratch[leak(&format!("{key}_kind"))];
        if latest.is_none_or(|(had, _, _, _)| since > had) {
            let start = remaster.scratch.get(leak(&format!("{key}_start"))).copied().unwrap_or(0);
            latest = Some((since, kind, remaster.scratch.get(leak(&format!("{key}_gap"))).copied(), start));
        }
    }
    let Some((since, kind, gap, start)) = latest else { return };
    // how close it was to Mario as it hit, for the next time's shine
    if let Some(gap) = gap.filter(|gap| (0..20_000).contains(gap)) {
        remaster.stats.set("cue_reach", gap);
        remaster.stats.set(&format!("cue_reach_{kind}"), gap);
    }
    let took = frame - since;
    if (CUE_AHEAD + 2..600).contains(&took) {
        let name = format!("cue_{kind}");
        if remaster.stats.get(&name, 0) != took {
            remaster.stats.set(&name, took);
        }
        remaster.stats.set(&format!("cue_start_{kind}"), start);
    }
}

/// the levels the warp goes to: the save's area, the room it starts in (the world map's own list,
/// kdm_worldmap_data) and its name (worldmap.msbt)
const WARPS: [(&str, &str, &str); 40] = [
    ("MAC_1", "mac_1_00", "Decalburg"),
    ("MAC_2", "mac_2_00", "Surfshine Harbour"),
    ("HEI_5", "hei_5_00", "W1-1 Warm Fuzzy Plains"),
    ("HEI_3", "hei_3_00", "W1-2 Bouquet Gardens"),
    ("HEI_2", "hei_2_00", "W1-3 Water's Edge Way"),
    ("HEI_4", "hei_4_00", "W1-4 Hither Thither Hill"),
    ("IWA_4", "iwa_4_00", "W1-5 Whammino Mountain"),
    ("IWA_2", "iwa_2_00", "W1-6 Goomba Fortress"),
    ("W2_SAB", "w2_sab_00", "W2-1 Drybake Desert"),
    ("W2_YOS", "w2_yos_00", "W2-2 Yoshi Sphinx"),
    ("W2_ISE", "w2_ise_00", "W2-3 Sandshifter Ruins"),
    ("W2_OAS", "w2_oas_00", "W2-4 Damp Oasis"),
    ("W2_TOW", "w2_tow_00", "W2-5 Drybake Stadium"),
    ("W3_DOK", "w3_dok_04", "W3-1 Leaflitter Path"),
    ("W3_CHO", "w3_cho_00", "W3-2 The Bafflewood"),
    ("W3_TRE", "w3_tre_00", "W3-3 Wiggler's Tree House"),
    ("W3_THR", "w3_thr_00", "W3-4 Strike Lake"),
    ("W3_STR", "w3_str_04", "W3-5 Loop Loop River"),
    ("W3_DOR", "w3_dor_00", "W3-6 Outlook Point"),
    ("W3_SAR", "w3_sar_00", "W3-7 Scuttlebug Burrow"),
    ("W3_STA", "w3_sta_00", "W3-8 Tree Branch Trail"),
    ("W3_PAZ", "w3_paz_00", "W3-9 Gauntlet Pond"),
    ("W3_BEA", "w3_bea_00", "W3-10 Stump Glade"),
    ("W3_FOR", "w3_for_00", "W3-11 Holey Thicket"),
    ("W3_BOS", "w3_bos_00", "W3-12 Whitecap Beach"),
    ("W4_YUK", "w4_yuk_00", "W4-1 Snow Rise"),
    ("W4_KAW", "w4_kaw_00", "W4-2 Ice Flow"),
    ("W4_YAK", "w4_yak_00", "W4-3 The Enigmansion"),
    ("W4_SHO", "w4_sho_00", "W4-4 Shaved Ice Cave"),
    ("W4_LIF", "w4_lif_00", "W4-5 White-Out Valley"),
    ("W4_BOS", "w4_bos_00", "W4-6 Bowser's Snow Fort"),
    ("W5_JUN", "w5_jun_00", "W5-1 Shy Guy Jungle"),
    ("W5_CRU", "w5_cru_00", "W5-2 Jungle Rapids"),
    ("W5_BAK", "w5_bak_00", "W5-3 Long Fall Falls"),
    ("W5_WAN", "w5_wan_00", "W5-4 Chomp Ruins"),
    ("W5_MAG", "w5_mag_10", "W5-5 Rugged Road"),
    ("W5_BOS", "w5_bos_00", "W5-6 Rumble Volcano"),
    ("W6_GAK", "w6_gak_00", "W6-1 Gate Cliff"),
    ("W6_SKY", "w6_sky_01", "W6-2 Bowser Jr.'s Flotilla"),
    ("W6_BOS", "w6_bos_00", "W6-3 Bowser's Sky Castle"),
];

/// the save's area (the level, "HEI_5"), map ("hei_5_00") and the map it came from, which the map screen and Continue
/// go by
const SAVE_AREA: usize = 0x48;
const SAVE_MAP: usize = 0x58;
const SAVE_LAST_MAP: usize = 0x1FC8;

/// the TTYD-style pack's "You got 0 Star Points!" in place of the game's win banner, a picture w/ the 0 drawn in:
/// always left out, the game's own banner back
const STAR_POINTS_BANNER: &str = "tex1_512x128_AEE04E69EB56A50C";
/// texture pack pictures that clash w/ the TTYD-style pack's rooms (w3_dok_04 and others): it uses some of the game's
/// textures w/o the colour the game's own rooms tint them, so the pack's grey masks for them stay white or black and
/// white (treetops, the path, a branch), and gives others pictures meant for something else (rainbow lace on roofs);
/// w/ that pack on they're left out and its rooms keep their own textures
/// left out in the TTYD-style pack's rooms: the pack's pictures of rooms, and what's left out everywhere
const TTYD_ROOM: &[&str] = &["map", "environment", "areas", "background", STAR_POINTS_BANNER];
const TTYD_ROOM_NO_ICONS: &[&str] = &["map", "environment", "areas", "background", "sticker", STAR_POINTS_BANNER];
const T0: &str = "tex1_128x128_6967FA5A59D4C82B";
const T1: &str = "tex1_128x128_1761017F13903764";
const T2: &str = "tex1_128x128_83FF0B671B1CAD01";
const T3: &str = "tex1_32x32_AF2848C5586F587C";
const T4: &str = "tex1_128x128_37741EAFF32D6641";
const T5: &str = "tex1_32x32_1703E25AF350FD6E";

/// the screen shape the game decides what's in view by (EU 1.0's, a constant its code reads from memory): w/ the
/// 3D drawn wider, things at the sides were left out till they were well inside, so it's widened a bit past the
/// screen's shape (a sticker turning sticks out further than it stands)
const CULL_ASPECT: u32 = 0x0017_15C8;
const CONSOLE_ASPECT: f32 = 400.0 / 240.0;

fn widen_view(remaster: &mut Remaster, system: &mut System) {
    if remaster.frame % 60 != 1 {
        return;
    }
    let aspect = zakuro_gpu::widescreen::wide_aspect().map_or(CONSOLE_ASPECT, |aspect| aspect * 1.15);
    let mut had = [0u8; 4];
    system.memory.read_bytes(CULL_ASPECT, &mut had);
    let had = f32::from_le_bytes(had);
    // only ever over the game's own value or ours, in case another version has something else there
    if (had - CONSOLE_ASPECT).abs() < 1e-4 || (1.7..3.0).contains(&had) {
        if (had - aspect).abs() > 1e-4 {
            system.memory.write_bytes(CULL_ASPECT, &aspect.to_le_bytes());
        }
    }
}

/// Choose target: the game's target picker (EU 1.0, 0x27FDEC) keeps the entries of a unit's target list whose "chosen"
/// flag is set, the front enemy for one-enemy stickers. It's called all the time, so it's left as it is (recompiled);
/// the one call to it from battle_unit_auto_target, which only an attack's script makes, goes through CAVE first, code
/// put in the zeros after the game's last function (run in the interpreter, once an attack). When the game chose
/// exactly one and the unit WANT names can be hit, CAVE moves "chosen" to it. Made by tools/re/target_patch.py.
const CALL_AT: u32 = 0x0016_C608;
const CAVE_AT: u32 = 0x003D_6BC0;
/// the word in CAVE naming the wanted target (its entry in the list, ENTRY_BEFORE before its record), 0 = the game's
const PICKER_WANT: u32 = CAVE_AT + 4 * (CAVE_CODE.len() as u32 - 1);
const ENTRY_BEFORE: u32 = 0x818;
const CALL_WAS: u32 = 0xeb044df7;
const CALL_NOW: u32 = 0xeb09a96c;
const CAVE_CODE: [u32; 39] = [
    0xe92d01f0, 0xe2805b31, 0xe5953004, 0xe59f1084, 0xe3a02000, 0xe3e07000, 0xe3a08000, 0xe1520003, 0xaa00000a, 0xe062c182, 0xe080c18c, 0xe5dc4035, 0xe0888004, 0xe59c4004, 0xe1540001, 0x05dc4034, 0x03540001, 0x01a07002, 0xe2822001, 0xeafffff2, 0xe3580001, 0x1a00000d, 0xe3770001, 0x0a00000b, 0xe3a02000, 0xe1520003, 0xaa000008, 0xe062c182, 0xe080c18c, 0xe1520007, 0x03a04001, 0x13a04000, 0xe5cc4035, 0xe5cc4036, 0xe2822001, 0xeafffff4, 0xe8bd01f0, 0xeafaa464, 0x00000000,
];

/// what's in memory now: Some(true) Choose target's code, Some(false) the game's own, None something else (another version)
fn picker_is(system: &mut System) -> Option<bool> {
    let mut cave = [0u8; 4 * CAVE_CODE.len()];
    system.memory.read_bytes(CAVE_AT, &mut cave);
    let call = peek32(system, CALL_AT);
    // WANT, the last word, changes
    let code = &cave[..cave.len() - 4];
    let mine = CAVE_CODE[..CAVE_CODE.len() - 1].iter().flat_map(|w| w.to_le_bytes()).eq(code.iter().copied());
    if call == CALL_NOW && mine {
        Some(true)
    } else if call == CALL_WAS && cave.iter().all(|&b| b == 0) {
        Some(false)
    } else {
        None
    }
}

/// puts the new picker in or the game's back, then has the recompiled code run it in the interpreter (or the recompiled one again)
fn picker_set(system: &mut System, new: bool) -> bool {
    match picker_is(system) {
        None => return false,
        Some(is) if is == new => return true,
        Some(_) => {}
    }
    if !system.memory.is_executable(CAVE_AT) {
        return false;
    }

    // the game's code is read-only to it, written the way Zakuro's cheats write code; the call last, once CAVE's there
    for (i, &word) in CAVE_CODE.iter().enumerate() {
        system.memory.write32_privileged(CAVE_AT + 4 * i as u32, if new { word } else { 0 });
    }
    system.memory.write32_privileged(CALL_AT, if new { CALL_NOW } else { CALL_WAS });
    picker_recheck(system, new);
    true
}

/// has the recompiled game look at its code again, so what Choose target changed runs in the interpreter
fn picker_recheck(system: &mut System, new: bool) {
    if let Some(library) = system.recompiled.as_mut() {
        if library.checks_itself() {
            let stale = library.check(&mut system.memory);
            log::info!("sticker star: Choose target's code {}, {stale} functions run in the interpreter", if new { "in" } else { "out" });
        } else {
            log::warn!("sticker star: the recompiled game can't tell its code changed, Choose target needs it recompiled again");
        }
    }
}

/// a word of the game's memory, and one written
fn peek32(system: &mut System, at: u32) -> u32 {
    let mut b = [0u8; 4];
    system.memory.read_bytes(at, &mut b);
    u32::from_le_bytes(b)
}
fn poke32(system: &mut System, at: u32, value: u32) {
    system.memory.write_bytes(at, &value.to_le_bytes());
}

/// a target list (the picker's kind): entries of ENTRY_SIZE from 4 in, each naming its unit's entry first,
/// flags "can be hit", "chosen" and "first" LIST_FLAGS into it, how many LIST_COUNT in
const ENTRY_SIZE: u32 = 0x38;
/// a fighter's unit is UNIT_BEFORE before its record; ATTACK_LIST into it, the list its attack picks from
const UNIT_BEFORE: u32 = 0x9A8;
const ATTACK_LIST: u32 = 0x9D0;
const LIST_FLAGS: u32 = 0x30;
const LIST_COUNT: u32 = 0xC404;
/// where the heap the lists live in is, to look for the album's preview list in
const HEAP: (u32, u32) = (0x0800_0000, 0x0200_0000);

/// the album's preview of who a sticker hits, the list the game's red marker is drawn from: made once a battle,
/// a target list holding every enemy standing (and nobody else), not the one Mario's attack picks from
fn preview_lists(system: &mut System, entries: &[u32], attack_list: u32) -> Vec<u32> {
    // page by page, the ones the game has: on a console w/ less memory the heap's top isn't there, and reading it
    // would warn once a page, thousands of lines (the PS5 stalled for minutes writing them)
    let mut heap = vec![0u8; HEAP.1 as usize];
    for (page, bytes) in heap.chunks_mut(0x1000).enumerate() {
        let at = HEAP.0 + 0x1000 * page as u32;
        if system.memory.is_readable(at, 0x1000) {
            system.memory.read_bytes(at, bytes);
        }
    }
    let word = |at: u32| -> Option<u32> {
        let i = at.checked_sub(HEAP.0)? as usize;
        heap.get(i..i + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
    };
    let mut found = Vec::new();
    for i in (0..heap.len() - 4).step_by(4) {
        let at = HEAP.0 + i as u32;
        if !entries.contains(&word(at).unwrap_or(0)) {
            continue;
        }
        for slot in 0..entries.len() as u32 {
            let Some(list) = at.checked_sub(4 + slot * ENTRY_SIZE) else { continue };
            if list == attack_list || found.contains(&list) || word(list + LIST_COUNT) != Some(entries.len() as u32) {
                continue;
            }
            let mut named: Vec<u32> = (0..entries.len() as u32).filter_map(|k| word(list + 4 + k * ENTRY_SIZE)).collect();
            named.sort_unstable();
            let mut want = entries.to_vec();
            want.sort_unstable();
            if named == want {
                found.push(list);
            }
        }
    }
    found
}

/// puts entry first in a preview list and makes it the one chosen, the rest only "can be hit", as the game has it for
/// the nearest; false when the list isn't one any more
fn preview_pick(system: &mut System, list: u32, entries: &[u32], entry: u32) -> bool {
    let count = peek32(system, list + LIST_COUNT);
    if count as usize != entries.len() {
        return false;
    }
    let at = |k: u32| list + 4 + k * ENTRY_SIZE;
    let names: Vec<u32> = (0..count).map(|k| peek32(system, at(k))).collect();
    if !names.iter().all(|name| entries.contains(name)) {
        return false;
    }
    let Some(k) = names.iter().position(|&name| name == entry) else { return false };
    let flags = |k: u32| list + k * ENTRY_SIZE + LIST_FLAGS + 4;
    let flag = |system: &mut System, at: u32| {
        let mut b = [0u8; 1];
        system.memory.read_bytes(at, &mut b);
        b[0] != 0
    };
    // a sticker that hits several (Fire Flower, shells, POW Block, Things) or one that can't hit the pick: the game's own
    let chosen = (0..count).filter(|&j| flag(system, flags(j) + 1)).count();
    if chosen != 1 || !flag(system, flags(k as u32)) {
        return true;
    }
    let k = k as u32;
    if k != 0 {
        // whole entries swapped, flags and all
        for w in 0..ENTRY_SIZE / 4 {
            let (a, b) = (peek32(system, at(0) + 4 * w), peek32(system, at(k) + 4 * w));
            poke32(system, at(0) + 4 * w, b);
            poke32(system, at(k) + 4 * w, a);
        }
    }
    for j in 0..count {
        let f = flags(j);
        let mut hit = [0u8; 1];
        system.memory.read_bytes(f, &mut hit);
        let on = u8::from(j == 0 && hit[0] != 0);
        system.memory.write_bytes(f + 1, &[on, on]);
    }
    true
}

/// the entries a preview list says the sticker now in the album can hit, None when it isn't a preview list any more
/// or the sticker hits several at once
fn preview_hittable(system: &mut System, list: u32, entries: &[u32]) -> Option<Vec<u32>> {
    let count = peek32(system, list + LIST_COUNT);
    if count as usize != entries.len() {
        return None;
    }
    let mut hits = Vec::new();
    let mut chosen = 0;
    for k in 0..count {
        let name = peek32(system, list + 4 + k * ENTRY_SIZE);
        if !entries.contains(&name) {
            return None;
        }
        let mut f = [0u8; 2];
        system.memory.read_bytes(list + k * ENTRY_SIZE + LIST_FLAGS + 4, &mut f);
        chosen += usize::from(f[1] != 0);
        if f[0] != 0 {
            hits.push(name);
        }
    }
    (chosen == 1).then_some(hits)
}

/// the game's own table of who's fighting (EU 1.0's): a word at FIGHTERS points at it, Mario's unit first, then a
/// word left empty, then the enemies' units, a slot each, those defeated or not made yet among them; no battle, no Mario
const FIGHTERS: u32 = 0x0043_E70C;
const FIGHTER_SLOTS: u32 = 16;

/// Mario's record and the enemies standing (record each), straight from the game's table; None out of battle
fn fighters(system: &mut System) -> Option<(u32, Vec<u32>)> {
    let heap = UNITS_FROM..UNITS_FROM + UNITS_LEN as u32;
    let table = peek32(system, FIGHTERS);
    if !heap.contains(&table) {
        return None;
    }
    let record = |system: &mut System, unit: u32| {
        let at = unit.wrapping_add(UNIT_BEFORE);
        (heap.contains(&unit) && heap.contains(&at)).then(|| (at, peek32(system, at), peek32(system, at + 12), peek32(system, at + 16)))
    };
    let mario_unit = peek32(system, table);
    let (mario, mario_class, _, mario_max) = record(system, mario_unit)?;
    if !(0x1000_0000..0x2000_0000).contains(&mario_class) || mario_max == 0 || mario_max > 999 {
        return None;
    }
    let mut enemies = Vec::new();
    for slot in 2..2 + FIGHTER_SLOTS {
        let unit = peek32(system, table + 4 * slot);
        let Some((at, class, hp, max)) = record(system, unit) else { continue };
        // an enemy by its slot: their types aren't all a whole number of entries past Mario's (a Koopa isn't)
        if (0x1000_0000..0x2000_0000).contains(&class) && class != mario_class && 0 < hp && hp <= max && max <= 999 {
            enemies.push(at);
        }
    }
    Some((mario, enemies))
}

/// Mario's record and the enemies standing (record, x), as last looked for
static TARGET_UNITS: std::sync::Mutex<(u32, Vec<(u32, f32)>)> = std::sync::Mutex::new((0, Vec::new()));

fn choose_target(remaster: &mut Remaster, system: &mut System, _facts: &Facts) {
    use zakuro_core::services::hid::PadState;
    let buttons = system.services.hid.input.buttons;
    let (zl, zr) = (buttons.contains(PadState::ZL), buttons.contains(PadState::ZR));
    let held = remaster.scratch.insert("target_keys", i64::from(zl) | i64::from(zr) << 1).unwrap_or(0);
    let pressed = |bit: i64, now: bool| now && held & bit == 0;
    let (back, on) = (pressed(1, zl), pressed(2, zr));
    let want = |system: &mut System, entry: u32| system.memory.write32_privileged(PICKER_WANT, entry);
    if remaster.value("target") == 0 {
        // the Original game preset: the game's own code again
        // (a save state made w/ it on brings Zakuro's code back w/ it)
        if remaster.scratch.remove("target_patched").is_some() || picker_is(system) == Some(true) {
            picker_set(system, false);
            picker_recheck(system, false);
        }
        remaster.scratch.remove("target_rec");
        return;
    }
    // checked every frame: a loaded save state brings the game's own code back
    match picker_is(system) {
        // already in, from a save state made w/ it on: the recompiled game still has to be told its code changed
        Some(true) if remaster.scratch.get("target_patched") != Some(&1) => {
            picker_recheck(system, true);
            want(system, 0);
            remaster.scratch.remove("target_rec");
            remaster.scratch.insert("target_patched", 1);
        }
        Some(true) => {}
        Some(false) if remaster.scratch.get("target_patched") == Some(&0) => return,
        Some(false) => {
            picker_set(system, true);
            if picker_is(system) != Some(true) {
                log::warn!("sticker star: the target picker couldn't be swapped in, Choose target is off");
                remaster.scratch.insert("target_patched", 0);
                return;
            }
            // a new picker names no one; a pick made before a state was loaded is gone with it
            want(system, 0);
            remaster.scratch.remove("target_rec");
            remaster.scratch.insert("target_patched", 1);
        }
        None => {
            if remaster.scratch.insert("target_patched", 0).is_none() {
                log::warn!("sticker star: the target picker isn't the one Choose target knows (another version of the game?), left alone");
            }
            return;
        }
    }
    let fighting = fighters(system).is_some_and(|(_, enemies)| !enemies.is_empty());
    if !fighting {
        // nothing of one battle is kept for the next: the game makes its fighters and lists anew each time
        if remaster.scratch.remove("target_rec").is_some() {
            want(system, 0);
        }
        for key in ["target_lists", "target_scan_tries", "target_scan_wait"] {
            remaster.scratch.remove(key);
        }
        let mut known = TARGET_UNITS.lock().unwrap_or_else(|e| e.into_inner());
        if known.0 != 0 || !known.1.is_empty() {
            *known = (0, Vec::new());
        }
        return;
    }
    let picked = remaster.scratch.get("target_rec").map(|&at| at as u32);
    // who's fighting, from the game's own table each frame (a few words read): any battle, whatever its music
    let mut known = TARGET_UNITS.lock().unwrap_or_else(|e| e.into_inner());
    match fighters(system) {
        Some((mario, standing)) => {
            if back || on || known.0 != mario || known.1.len() != standing.len() {
                let mut enemies: Vec<(u32, f32)> = standing.iter().map(|&at| (at, fighter_place(system, at)[0])).collect();
                // front to back, as they stand
                enemies.sort_by(|a, b| a.1.total_cmp(&b.1));
                *known = (mario, enemies);
            }
        }
        None => *known = (0, Vec::new()),
    }
    let (mario, enemies) = known.clone();
    drop(known);
    // a defeated pick: the game's own again
    if let Some(at) = picked {
        if !enemies.iter().any(|e| e.0 == at) {
            remaster.scratch.remove("target_rec");
            want(system, 0);
        }
    }
    // the album's red marker on the pick, every frame (the game redoes its preview when the sticker changes)
    let attacking = remaster.scratch.get("mario_attacking").copied().unwrap_or(0) != 0;
    if let Some(at) = remaster.scratch.get("target_rec").map(|&at| at as u32).filter(|_| !attacking) {
        let entries: Vec<u32> = enemies.iter().map(|e| e.0 - ENTRY_BEFORE).collect();
        let attack_list = if mario == 0 { 0 } else { peek32(system, mario - UNIT_BEFORE + ATTACK_LIST) };
        let mut lists: Vec<u32> = remaster.scratch.get("target_lists").map(|&v| v as u64).map_or(Vec::new(), |v| [v as u32, (v >> 32) as u32].into_iter().filter(|&l| l != 0).collect());
        let mut fine = !lists.is_empty();
        for &list in &lists {
            fine &= preview_pick(system, list, &entries, at - ENTRY_BEFORE);
        }
        // looked for again half a second apart, 4 times at most till the next press (it's a big piece of memory)
        let wait = remaster.scratch.get("target_scan_wait").copied().unwrap_or(0);
        remaster.scratch.insert("target_scan_wait", (wait - 1).max(0));
        let tries = remaster.scratch.get("target_scan_tries").copied().unwrap_or(0);
        if !fine && entries.len() >= 2 && wait <= 0 && tries < 4 {
            remaster.scratch.insert("target_scan_wait", 30);
            remaster.scratch.insert("target_scan_tries", tries + 1);
            lists = preview_lists(system, &entries, attack_list);
            log::debug!("sticker star: preview lists {:x?}", lists);
            let packed = lists.iter().take(2).enumerate().fold(0u64, |v, (i, &l)| v | u64::from(l) << (32 * i));
            remaster.scratch.insert("target_lists", packed as i64);
            for &list in &lists {
                preview_pick(system, list, &entries, at - ENTRY_BEFORE);
            }
        }
    }
    if !back && !on {
        return;
    }
    // not once Mario's off attacking: that attack's target is set
    if attacking {
        log::debug!("sticker star: no target change while Mario attacks");
        return;
    }
    // the ones the sticker in the album can hit (no flying enemy for a Hammer), when the preview's known
    let all: Vec<u32> = enemies.iter().map(|e| e.0 - ENTRY_BEFORE).collect();
    let mut lists: Vec<u32> = remaster.scratch.get("target_lists").map(|&v| v as u64).map_or(Vec::new(), |v| [v as u32, (v >> 32) as u32].into_iter().filter(|&l| l != 0).collect());
    if !lists.iter().any(|&l| preview_hittable(system, l, &all).is_some()) && all.len() >= 2 {
        let attack_list = if mario == 0 { 0 } else { peek32(system, mario - UNIT_BEFORE + ATTACK_LIST) };
        lists = preview_lists(system, &all, attack_list);
        let packed = lists.iter().take(2).enumerate().fold(0u64, |v, (i, &l)| v | u64::from(l) << (32 * i));
        remaster.scratch.insert("target_lists", packed as i64);
    }
    let hittable = lists.iter().find_map(|&l| preview_hittable(system, l, &all));
    let enemies: Vec<(u32, f32)> = match &hittable {
        Some(hits) if !hits.is_empty() => enemies.into_iter().filter(|e| hits.contains(&(e.0 - ENTRY_BEFORE))).collect(),
        _ => enemies,
    };
    log::debug!("sticker star: target press, {} enemies standing {:x?}, can hit {:?}, lists {:x?}", all.len(), enemies.iter().map(|e| e.0).collect::<Vec<_>>(), hittable.as_ref().map(Vec::len), lists);
    if enemies.len() < 2 {
        if all.len() >= 2 {
            remaster.requests.push(crate::qol::remaster::Request::Toast("Target: this sticker can only hit one of them".into()));
        }
        return;
    }
    let picked = remaster.scratch.get("target_rec").map(|&at| at as u32);
    let now = picked.and_then(|at| enemies.iter().position(|e| e.0 == at)).unwrap_or(0);
    let next = if on { (now + 1) % enemies.len() } else { (now + enemies.len() - 1) % enemies.len() };
    let at = enemies[next].0;
    remaster.scratch.insert("target_rec", i64::from(at));
    remaster.scratch.remove("target_scan_tries");
    want(system, at - ENTRY_BEFORE);
    remaster.requests.push(crate::qol::remaster::Request::Toast(format!("Target: enemy {} of {} (LT / RT)", next + 1, enemies.len())));
}

/// where Mario is out of battle (EU 1.0): a pointer kept here leads to him, his place (x, height, depth) 0x190 in;
/// another one's 8 in should agree, else what's there isn't him (a menu, a scene w/o him) and the map hides
const MARIO_AT: u32 = 0x0800_1F5C;
const MARIO_PLACE: u32 = 0x190;
const MARIO_ALSO_AT: u32 = 0x0800_8780;

/// the mini map's trail: the room's name, and the places Mario's been in it
static TRAIL: std::sync::Mutex<(String, Vec<[f32; 2]>)> = std::sync::Mutex::new((String::new(), Vec::new()));

/// which mini map this is, for its debug readout: raised when it changes, so an old Zakuro's easy to tell
const MAP_VERSION: &str = "mini map 4";

/// what's in the room now (star_map's icons), looked at again a few times a second
static LIVE: std::sync::Mutex<(Vec<crate::qol::remaster::MapIcon>, usize)> = std::sync::Mutex::new((Vec::new(), 0));

/// the mini map's debug readout, twice a second while it's on: it shows when the map's hidden too, and says why
fn map_debug(remaster: &mut Remaster, system: &mut System, room: &str, in_room: bool, fighting: bool, found: Option<[f32; 3]>) {
    use crate::qol::remaster::Request;
    if remaster.value("map_debug") == 0 {
        if remaster.scratch.remove("map_debug_shown").is_some() {
            remaster.requests.push(Request::MinimapDebug(None));
        }
        return;
    }
    if remaster.frame % 30 != 0 && remaster.scratch.contains_key("map_debug_shown") {
        return;
    }
    remaster.scratch.insert("map_debug_shown", 1);
    let exe = std::env::current_exe().map(|path| path.display().to_string()).unwrap_or_default();
    let mut lines = vec![format!("{MAP_VERSION}, {exe}")];
    lines.push(format!("Room: {room:?}, save data at {:#010x}", base(system)));
    lines.push(match found {
        Some([x, height, depth]) => format!("Mario: x {x:.1}, height {height:.1}, depth {depth:.1}"),
        None if remaster.value("minimap") == 0 => "Map hidden: it's turned off".to_owned(),
        None if fighting => "Map hidden: in a battle".to_owned(),
        None if !in_room => "Map hidden: not in a room (no save loaded, or the world map)".to_owned(),
        None => "Map hidden: Mario wasn't found in memory".to_owned(),
    });
    if found.is_some() {
        let things = super::star_map::live(system);
        let (map, rooms) = super::star_map::current(remaster, room, &things);
        let shape = format!("Room shape: {} pieces, {} triangles, {} exits and pipes", map.floor.len(), map.floor.iter().map(|band| band.triangles.len()).sum::<usize>(), map.exits.len());
        if map.drawn != room {
            lines.push(format!("This room uses {}'s shape", map.drawn));
        }
        lines.push(if map.floor.is_empty() { "Room shape: no file for this room, trail only".to_owned() } else { shape });
        let live = LIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let groups: Vec<String> = crate::qol::remaster::MAP_GROUPS.iter().enumerate().map(|(group, name)| format!("{name} {}", live.0.iter().filter(|icon| usize::from(icon.group) == group).count())).collect();
        lines.push(format!("Live in the room: {} things, shown: {}", live.1, groups.join(", ")));
        let unlisted = super::star_map::unlisted(&map, &things);
        if !unlisted.is_empty() {
            lines.push(format!("Live but not listed: {}", unlisted.iter().take(12).cloned().collect::<Vec<_>>().join(", ")));
        }
        lines.push(format!("Listed for this room: {} ({rooms} rooms read)", map.placed.len()));
    }
    let dir = remaster.mods_dir().map(|dir| dir.join("minimap-icons"));
    let pictures = dir.as_deref().and_then(|dir| std::fs::read_dir(dir).ok()).map(|files| files.flatten().filter(|file| file.path().extension().is_some_and(|kind| kind == "png")).count());
    lines.push(format!("Icon folder: {}, {}", pictures.map_or("NOT FOUND".to_owned(), |count| format!("{count} pictures")), dir.map_or("no data folder".to_owned(), |dir| dir.display().to_string())));
    remaster.requests.push(Request::MinimapDebug(Some(lines)));
}

/// where Mario is (x, height, depth), none when he isn't in a room
fn mario_place(system: &mut System) -> Option<[f32; 3]> {
    let (mario, also) = (peek32(system, MARIO_AT), peek32(system, MARIO_ALSO_AT));
    if !(0x0800_0000..0x0C00_0000).contains(&mario) || !(0x0800_0000..0x0C00_0000).contains(&also) {
        return None;
    }
    let three = |system: &mut System, at: u32| -> [f32; 3] { [0, 4, 8].map(|by| f32::from_bits(peek32(system, at + by))) };
    let (place, also) = (three(system, mario + MARIO_PLACE), three(system, also + 8));
    // the same place on the floor, near enough (one copy's height can be -0.000000005 where the other's 0, and they
    // differ in a jump, so the height's left out)
    if (place[0] - also[0]).abs() < 8.0 && (place[2] - also[2]).abs() < 8.0 {
        return place.iter().all(|v| v.is_finite() && v.abs() < 100_000.0).then_some(place);
    }
    // riding something (a ski lift, the roller coaster) they drift apart: then where the game draws him, if one of
    // them's close by
    let drawn = super::star_map::live(system).into_iter().filter(|(name, _)| name == "mario").map(|(_, at)| at);
    drawn.into_iter().find(|at| [place, also].iter().any(|copy| (copy[0] - at[0]).abs() < 60.0 && (copy[2] - at[2]).abs() < 60.0))
}

fn minimap(remaster: &mut Remaster, system: &mut System, facts: &Facts) {
    let shown = remaster.scratch.get("minimap_shown").copied().unwrap_or(0) != 0;
    // hidden from a battle's start till its win screen's gone (or it's run from, or lost)
    if facts.battle != 0 || fighters(system).is_some_and(|(_, enemies)| !enemies.is_empty()) {
        remaster.scratch.insert("minimap_battle", 1);
    } else if facts.battle_done || facts.battle_left || fighters(system).is_none() {
        remaster.scratch.remove("minimap_battle");
    }
    let fighting = remaster.scratch.contains_key("minimap_battle");
    // the room Mario's in, by the save's name for it: none on the world map ("wld") or before a game's loaded
    let room = text(system, MAP).to_ascii_lowercase();
    let in_room = room.len() >= 5 && room.contains('_') && room != "wld" && in_game(system);
    let found = (remaster.value("minimap") != 0 && !fighting && in_room).then(|| mario_place(system)).flatten();
    map_debug(remaster, system, &room, in_room, fighting, found);
    let Some([x, height, depth]) = found else {
        if shown {
            log::debug!("sticker star: mini map hidden, battle {fighting}, room {room:?} {in_room}");
            remaster.scratch.insert("minimap_shown", 0);
            remaster.requests.push(crate::qol::remaster::Request::Minimap(None));
        }
        return;
    };
    // what's live, looked at again six times a second
    static ROOM_NOW: std::sync::Mutex<Option<super::star_map::RoomMap>> = std::sync::Mutex::new(None);
    let (map, icons) = {
        let mut live = LIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut map = ROOM_NOW.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if remaster.frame % 10 == 0 || !shown || map.as_ref().is_none_or(|map| map.room != room) {
            let things = super::star_map::live(system);
            let now = super::star_map::current(remaster, &room, &things).0;
            let save = base(system);
            *live = (super::star_map::icons(system, &now, &things, save), things.len());
            *map = Some(now);
        }
        (map.clone().unwrap_or_default(), live.0.clone())
    };
    let mut trail = TRAIL.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let last = trail.1.last().copied();
    // a new room, or a jump no walk makes (a pipe, a door within the room)
    if trail.0 != room || last.is_some_and(|[lx, ld]| (lx - x).abs() + (ld - depth).abs() > 250.0) {
        *trail = (room.clone(), Vec::new());
    }
    // the last thousand places, a step apart
    if trail.1.last().is_none_or(|[lx, ld]| (lx - x).hypot(ld - depth) > 6.0) {
        if trail.1.len() >= 1000 {
            trail.1.remove(0);
        }
        trail.1.push([x, depth]);
    }
    if remaster.frame % 2 == 0 || !shown {
        remaster.scratch.insert("minimap_shown", 1);
        // the way he last walked: from where he was a couple of steps back
        let facing = trail.1.len().checked_sub(3).map(|back| trail.1[back]).map(|[bx, bd]| [x - bx, depth - bd]).filter(|[dx, dd]| dx.hypot(*dd) > 4.0);
        let groups = ["map_enemies", "map_secrets", "map_items", "map_places", "map_coins"].map(|key| remaster.value(key) != 0);
        let view = crate::qol::remaster::MinimapView {
            trail: trail.1.clone(),
            mario: [x, depth],
            mario_height: height,
            facing,
            floor: map.floor,
            icons,
            groups,
            zoom: (remaster.value("map_zoom").clamp(0, 3) + 1) as f32,
            opacity: [1.0, 0.85, 0.7, 0.5][remaster.value("map_opacity").clamp(0, 3) as usize],
            size: [0.22, 0.28, 0.36][remaster.value("map_size").clamp(0, 2) as usize],
            at: {
                let (left, top) = (remaster.options.get("map_left", -1), remaster.options.get("map_top", -1));
                (left >= 0 && top >= 0).then(|| [left as f32 / 1000.0, top as f32 / 1000.0])
            },
            debug: remaster.value("map_debug") != 0,
            room,
            pictures: remaster.mods_dir().map(|dir| dir.join("minimap-icons")),
        };
        remaster.requests.push(crate::qol::remaster::Request::Minimap(Some(view)));
    }
}

/// what the menu asked for once: done right away, and how it went
fn ask(remaster: &mut Remaster, system: &mut System, ask: Ask) -> String {
    if !in_game(system) {
        return "Load your save file first".to_owned();
    }
    let fighting = remaster.facts.battle != 0 || fighters(system).is_some_and(|(_, enemies)| !enemies.is_empty());
    if fighting {
        return "Only while exploring, not in a battle".to_owned();
    }
    match ask {
        Ask::Give(id, name, count) => {
            let given = (0..count).take_while(|_| give_sticker(system, id)).count() as u32;
            remaster.tracker.link.casual("Cheats");
            match given {
                0 => format!("No room in the album for {name}"),
                1 if count == 1 => format!("Got {name} (START in the album shows it)"),
                given if given == count => format!("Got {given} x {name} (START in the album shows them)"),
                given => format!("Got {given} x {name}, then the album was full"),
            }
        }
        Ask::GiveSet(index) => {
            let Some(&(name, _, ids)) = GIFT_SETS.get(index) else { return String::new() };
            let given = ids.iter().filter(|&&id| give_sticker(system, id)).count();
            remaster.tracker.link.casual("Cheats");
            if given == ids.len() { format!("Got the {name}") } else { format!("Got {given} of the {name}'s {} stickers, the album's full", ids.len()) }
        }
        Ask::Heal => {
            let max = word(system, MAX_HP);
            set_word(system, HP, max);
            remaster.tracker.link.casual("Cheats");
            format!("HP {max}/{max}")
        }
        Ask::Entrance => {
            let room = text(system, MAP).to_ascii_lowercase();
            let known = ENTRY.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
            match known {
                Some((of, _)) if of == room => {
                    remaster.scratch.insert("to_entrance", ENTRANCE_FRAMES);
                    "Back to where you came in".to_owned()
                }
                _ => "Walk into a room first: this goes back to its entrance".to_owned(),
            }
        }
        Ask::Warp(index) => warp(remaster, system, index),
    }
}

/// the save being played written as standing on a level, and the game started again from it
fn warp(remaster: &mut Remaster, system: &mut System, index: usize) -> String {
    let Some(&(area, map, name)) = WARPS.get(index) else { return String::new() };
    let mut save = vec![0u8; SAVE_SIZE];
    let Some(saves) = remaster.save_dir() else { return "Warp needs a data folder".to_owned() };
    if !read(system, 0, &mut save) {
        return "Load your save file first".to_owned();
    }
    // the file being played is the one most like what's in memory
    let slot = (0..SAVE_SLOTS)
        .max_by_key(|n| std::fs::read(saves.join(format!("pm4_{n}.bin"))).map_or(0, |file| file.iter().zip(&save).filter(|(a, b)| a == b).count()))
        .unwrap_or(0);
    for (at, text) in [(SAVE_AREA, area), (SAVE_MAP, map), (SAVE_LAST_MAP, map)] {
        save[at..at + 16].fill(0);
        save[at..at + text.len()].copy_from_slice(text.as_bytes());
    }
    // never over the only copy
    if let Err(error) = remaster.back_up_saves() {
        return format!("Warp stopped, your saves couldn't be backed up first: {error}");
    }
    match std::fs::write(saves.join(format!("pm4_{slot}.bin")), &save) {
        Ok(()) => {
            let said = format!("Warp to {name}: pick File {}, Continue, and press A on the level", slot + 1);
            remaster.requests.push(crate::qol::remaster::Request::Restart(said.clone()));
            said
        }
        Err(error) => format!("Warp didn't work: {error}"),
    }
}

/// where Mario came into the room he's in: the room, and x, height, depth
static ENTRY: std::sync::Mutex<Option<(String, [f32; 3])>> = std::sync::Mutex::new(None);
/// his place is written this many frames in a row, else the game puts him back
const ENTRANCE_FRAMES: i64 = 3;

/// for tests: Mario put at place (x, height, depth) for this frame, as the entrance puts him back (written a few
/// frames in a row, else the game puts him back)
pub fn put_mario(system: &mut System, place: [f32; 3]) {
    if mario_place(system).is_none() {
        return;
    }
    let mut bytes = [0u8; 12];
    for (at, value) in place.iter().enumerate() {
        bytes[at * 4..at * 4 + 4].copy_from_slice(&value.to_le_bytes());
    }
    let (mario, also) = (peek32(system, MARIO_AT), peek32(system, MARIO_ALSO_AT));
    system.memory.write_bytes(mario + MARIO_PLACE, &bytes);
    for at in [8, 0x14, 0x20] {
        system.memory.write_bytes(also + at, &bytes);
    }
}

/// keeps where he came in, and puts him back there when it's asked
fn entrance(remaster: &mut Remaster, system: &mut System, facts: &Facts) {
    if facts.battle != 0 {
        remaster.scratch.remove("to_entrance");
        return;
    }
    let left = remaster.scratch.get("to_entrance").copied().unwrap_or(0);
    if left > 0 {
        remaster.scratch.insert("to_entrance", left - 1);
        let known = ENTRY.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        if let Some((_, place)) = known.filter(|_| mario_place(system).is_some()) {
            let mut bytes = [0u8; 12];
            for (at, value) in place.iter().enumerate() {
                bytes[at * 4..at * 4 + 4].copy_from_slice(&value.to_le_bytes());
            }
            let (mario, also) = (peek32(system, MARIO_AT), peek32(system, MARIO_ALSO_AT));
            system.memory.write_bytes(mario + MARIO_PLACE, &bytes);
            // his unit keeps where he is, was and is going
            for at in [8, 0x14, 0x20] {
                system.memory.write_bytes(also + at, &bytes);
            }
        }
        return;
    }
    if remaster.frame % 10 != 0 {
        return;
    }
    let room = text(system, MAP).to_ascii_lowercase();
    let Some(place) = mario_place(system).filter(|_| room.contains('_')) else { return };
    let frame = remaster.frame as i64;
    let mut entry = ENTRY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    match &mut *entry {
        Some((of, at)) if *of == room => {
            // he comes in through the door by himself: it's where he stops, or is after a second and a half (the door
            // itself would take him out again)
            let Some(&since) = remaster.scratch.get("entry_since") else { return };
            let stopped = (place[0] - at[0]).hypot(place[2] - at[2]) < 2.0 && frame - since >= 30;
            if place[1] >= at[1] - 30.0 {
                *at = place;
            }
            if stopped || frame - since >= 90 {
                remaster.scratch.remove("entry_since");
            }
        }
        _ => {
            *entry = Some((room, place));
            remaster.scratch.insert("entry_since", frame);
        }
    }
}

/// the enemies' HP while a battle's on, told to the app when it changes
fn enemy_hp(remaster: &mut Remaster, system: &mut System) {
    use crate::qol::remaster::{EnemyHp, Request};
    static SHOWN: std::sync::Mutex<Vec<EnemyHp>> = std::sync::Mutex::new(Vec::new());
    let picked = remaster.scratch.get("target_rec").map(|&at| at as u32);
    let now: Vec<EnemyHp> = if remaster.on("enemy_hp") {
        let mut standing: Vec<(f32, EnemyHp)> = fighters(system)
            .map(|(_, enemies)| enemies)
            .unwrap_or_default()
            .into_iter()
            .map(|at| (fighter_place(system, at)[0], EnemyHp { hp: peek32(system, at + 12), max: peek32(system, at + 16), picked: picked == Some(at) }))
            .collect();
        // front to back, like Choose target counts them
        standing.sort_by(|a, b| a.0.total_cmp(&b.0));
        standing.into_iter().map(|(_, enemy)| enemy).collect()
    } else {
        Vec::new()
    };
    let mut shown = SHOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if *shown != now {
        shown.clone_from(&now);
        remaster.requests.push(Request::EnemyHp(now));
    }
}

/// the Comet Pieces and HP-Up Hearts, level by level, by the save's own flags for them
fn left(remaster: &Remaster, system: &mut System) -> Vec<Left> {
    let Some(finds) = super::star_map::finds(remaster) else { return Vec::new() };
    let base = base(system);
    let mut levels: Vec<Left> = Vec::new();
    let mut totals = [(0u32, 0u32); 2];
    for &(_, map, name) in &WARPS {
        let level = map.rsplit_once('_').map_or(map, |(level, _)| level);
        let mut counts = [(0u32, 0u32); 2];
        for find in finds.iter().filter(|find| find.room.starts_with(level)) {
            let kind = usize::from(find.heart);
            counts[kind].1 += 1;
            counts[kind].0 += u32::from(base != 0 && find.flags.iter().any(|&flag| super::star_map::flagged(system, base, flag)));
        }
        for kind in 0..2 {
            totals[kind].0 += counts[kind].0;
            totals[kind].1 += counts[kind].1;
        }
        let [(comets, all_comets), (hearts, all_hearts)] = counts;
        if all_comets + all_hearts == 0 {
            continue;
        }
        let mut parts = Vec::new();
        if all_comets > 0 {
            parts.push(format!("Comet Pieces {comets} of {all_comets}"));
        }
        if all_hearts > 0 {
            parts.push(format!("HP-Up Heart {hearts} of {all_hearts}"));
        }
        let done = comets + hearts == all_comets + all_hearts;
        levels.push(Left {
            place: name.to_owned(),
            found: comets + hearts,
            all: all_comets + all_hearts,
            note: format!("{}.{}", parts.join(", "), if done { " All found." } else { " The Journal says where the hearts are; the mini map shows both once you're in the room." }),
        });
    }
    let total = |name: &str, (found, all): (u32, u32), note: &str| Left { place: name.to_owned(), found, all, note: note.to_owned() };
    let mut rows = vec![
        total("All Comet Pieces", totals[0], "The exits that clear a level, counted from your save."),
        total("All HP-Up Hearts", totals[1], "The hearts lying in levels. Three more are gifts (the gardener in 1-2, the old Boo in 4-3, the Traveling Toad) and aren't counted here."),
    ];
    rows.extend(levels);
    rows
}

pub static PROFILE: Profile = Profile {
    program_id: PROGRAM_ID,
    name: "Paper Mario: Sticker Star",
    launcher_id: "sticker-star-pc",
    version: "1.0.0",
    remaster: REMASTER,
    cheats: CHEATS,
    achievements: ACHIEVEMENTS,
    stats: STATS,
    music,
    in_game,
    place,
    talking: Some(talking),
    tick,
    input,
    journal: JOURNAL,
    packs: &[("mod_ttyd", "ttyd"), ("mod_music", "ttyd-music"), ("mod_boss", "boss-defense"), ("mod_dialogue", "skippable-dialogue"), ("mod_intro", "skip-intro")],
    made: &[
        MadePack { option: "rando", pack: "randomizer", file: DISPOS, stamp: rando_stamp, make: rando_make },
        MadePack { option: "run_mash", pack: "run-mash-escape", file: ESCAPE_SCRIPT, stamp: run_stamp, make: run_make_escape },
        MadePack { option: "run_mash", pack: "run-mash-mario", file: MARIO_SCRIPT, stamp: run_stamp, make: run_make_mario },
    ],
    // the TTYD-style pack's music is its own pack, so it can be left out, used only with the pack's looks
    splits: &[Split { pack: "ttyd", folder: "sound", into: "ttyd-music" }],
    // the pack's "You got 0 Star Points!" always: the game gives none, its own banner's the one that's right
    sections: SECTIONS,
    gifts: GIFTS,
    gift_sets: GIFT_SETS,
    warps: &WARPS,
    fighting: |system| fighters(system).is_some_and(|(_, enemies)| !enemies.is_empty()),
    ask,
    left,
    textures_left_out: |remaster| match (remaster.value("mod_icons") == 0, remaster.value("mod_ttyd") == 1) {
        // the TTYD-style pack's own rooms: the pack (made for the game as it was) has their textures in other colours
        (true, true) if remaster.scratch.get("ttyd_room") == Some(&1) => TTYD_ROOM_NO_ICONS,
        (false, true) if remaster.scratch.get("ttyd_room") == Some(&1) => TTYD_ROOM,
        (true, false) => &["sticker", STAR_POINTS_BANNER],
        (false, false) => &[STAR_POINTS_BANNER],
        (true, true) => &["sticker", STAR_POINTS_BANNER, T0, T1, T2, T3, T4, T5],
        (false, true) => &[STAR_POINTS_BANNER, T0, T1, T2, T3, T4, T5],
    },
};

/// what changes only from the next start, said once when it's changed; the sticker pictures change at once
fn pack_notices(remaster: &mut Remaster, system: &mut System) {
    let packs = format!("{} {} {} {}", remaster.value("rando"), remaster.value("rando_seed"), remaster.value("mod_music"), remaster.value("run_mash"));
    let before = remaster.scratch.insert("packs_were", hash_text(&packs)).unwrap_or(hash_text(&packs));
    if before != hash_text(&packs) {
        remaster.toast("Close Zakuro and start the game again to use this (the game reads it once, as it starts)".to_owned());
    }
    // the TTYD-style pack's clashes count too, its rooms are in the game from the start
    // and in its own rooms (World 3's, their battles too) the pack's pictures of rooms are left out
    if remaster.frame % 30 == 0 {
        let room = text(system, MAP).to_ascii_lowercase();
        let ttyd_room = remaster.value("mod_ttyd") == 1 && room.starts_with("w3_");
        remaster.scratch.insert("ttyd_room", i64::from(ttyd_room));
    }
    let ttyd_room = remaster.scratch.get("ttyd_room").copied().unwrap_or(0);
    let icons = remaster.value("mod_icons") * 2 + remaster.value("levels").min(1) + remaster.value("mod_ttyd") * 4 + ttyd_room * 8;
    let changed = match remaster.scratch.insert("icons_were", icons) {
        Some(was) => was != icons,
        // the game's start opened the whole pack
        None => icons != 2,
    };
    if changed {
        remaster.requests.push(crate::qol::remaster::Request::Textures);
    }
}

fn hash_text(text: &str) -> i64 {
    text.bytes().fold(0i64, |hash, byte| hash.wrapping_mul(31).wrapping_add(i64::from(byte)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// every option's on exactly one page of the menu, and every page's key is an option
    #[test]
    fn every_option_has_its_page() {
        let mut keys: Vec<&str> = SECTIONS.iter().flat_map(|section| section.keys.iter().copied()).collect();
        let mut options: Vec<&str> = REMASTER.iter().map(|choice| choice.key).collect();
        keys.sort_unstable();
        options.sort_unstable();
        assert_eq!(keys, options);
    }

    #[test]
    fn warps_are_in_level_order() {
        let names: Vec<&str> = WARPS.iter().map(|warp| warp.2).filter(|name| name.starts_with('W')).collect();
        let numbers: Vec<(u32, u32)> = names
            .iter()
            .map(|name| {
                let (world, rest) = name[1..].split_once('-').expect("W1-1 ...");
                (world.parse().unwrap(), rest.split(' ').next().unwrap().parse().unwrap())
            })
            .collect();
        for pair in numbers.windows(2) {
            assert!(pair[1] == (pair[0].0, pair[0].1 + 1) || pair[1] == (pair[0].0 + 1, 1), "{pair:?}");
        }
    }

    /// Thousand-Year Door's Star Points: a Goomba gives Mario at level 1 what TTYD's does (3, near enough), weak
    /// enemies stop paying as he levels, groups pay more each, never under 1 or over 100
    /// the edits make what they were made from into what they were made to, and leave any other file alone
    #[test]
    fn edits_apply_only_to_their_file() {
        let data: Vec<u8> = (0u32..8).flat_map(u32::to_le_bytes).collect();
        let hash = data.iter().fold(0xcbf2_9ce4_8422_2325u64, |hash, &byte| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3));
        let mut edits = b"RUNS".to_vec();
        edits.extend((data.len() as u32).to_le_bytes());
        edits.extend(hash.to_le_bytes());
        edits.extend(2u32.to_le_bytes());
        // word 1 becomes 100 and 101, words 5 and 6 go
        for word in [1u32, 1, 2, 100, 101, 5, 2, 0] {
            edits.extend(word.to_le_bytes());
        }
        let out = apply_edits(&edits, &data).unwrap();
        let words: Vec<u32> = out.chunks(4).map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap())).collect();
        assert_eq!(words, vec![0, 100, 101, 2, 3, 4, 7]);
        let mut other = data.clone();
        other[0] = 9;
        assert!(apply_edits(&edits, &other).is_none());
        assert!(apply_edits(RUN_SOUNDS, &data).is_none());
    }

    #[test]
    fn star_points_follow_thousand_year_door() {
        assert_eq!(star_points(&[(5, 2)], 1), 2);
        assert_eq!(star_points(&[(5, 2)], 6), 1);
        assert_eq!(star_points(&[(5, 2)], 20), 1);
        assert_eq!(star_points(&[(30, 5)], 5), 10);
        assert_eq!(star_points(&[(30, 5), (30, 5), (30, 5)], 5), 3 * 11);
        assert_eq!(star_points(&[(400, 10)], 1), 100);
    }

    #[test]
    fn music_tells_battles() {
        assert_eq!(music("STRM_BGM_NORMAL_BATTLE_N_INTRO1"), 1);
        assert_eq!(music("STRM_BGM_NORMAL_BATTLE_PINCH"), 1);
        assert_eq!(music("STRM_BGM_BOSS_BATTLE_2_NORMAL"), 2);
        assert_eq!(music("STRM_BGM_KAMEK_BATTLE"), 2);
        assert_eq!(music("STRM_BGM_KOOPA_JR_BATTLE_PINCH"), 2);
        assert_eq!(music("STRM_BGM_BTL_ELECTRIC_FAN"), 2);
        assert_eq!(music("STRM_BGM_BATTLE_WIN"), 3);
        assert_eq!(music("STRM_BGM_BATTLE_WIN_PERFECT"), 4);
        assert_eq!(music("STRM_BGM_MAP_TOWN1_DESTROYED"), 0);
        assert_eq!(music("STRM_BGM_FF_MARIO"), 0);
    }

    #[test]
    fn worlds_from_areas() {
        assert_eq!(world("MAC_1"), 0);
        assert_eq!(world("HEI_2"), 1);
        assert_eq!(world("IWA_4"), 1);
        assert_eq!(world("W2_OAS"), 2);
        assert_eq!(world("W6_BOS"), 6);
    }

    #[test]
    fn every_achievement_has_an_event_once() {
        let mut events: Vec<&str> = ACHIEVEMENTS.iter().map(|achievement| achievement.event).collect();
        events.sort();
        events.dedup();
        assert_eq!(events.len(), ACHIEVEMENTS.len());
        assert!(ACHIEVEMENTS.iter().all(|achievement| [5, 10, 25, 50].contains(&achievement.points)));
    }
}

#[cfg(test)]
mod skip_tests {
    use super::*;

    #[test]
    fn a_skipped_intro_continues_with_the_starter_stickers() {
        let save = skipped_intro(vec![0u8; SAVE_SIZE]);
        assert_eq!(&save[PLAY_TIME as usize..PLAY_TIME as usize + 4], &[1, 0, 0, 0]);
        assert_eq!(&save[MAP as usize..MAP as usize + 4], b"wld\0");
        assert_eq!(save[0x1B51], 0x10);
        let page = slots_in(&save, 0);
        assert!(page.iter().all(Slot::there));
        assert_eq!(page.iter().map(|slot| slot.id).collect::<Vec<_>>(), STARTER);
        // 5 across, 3 down, a cell each
        let mut cells: Vec<_> = page.iter().map(|slot| (slot.x, slot.y)).collect();
        cells.sort();
        cells.dedup();
        assert_eq!(cells.len(), 15);
        assert!(cells.iter().all(|&(x, y)| x % 50 == 0 && x <= 200 && y % 50 == 0 && y <= 100));
    }

    #[test]
    fn a_full_page_is_left_alone() {
        let mut save = skipped_intro(vec![0u8; SAVE_SIZE]);
        assert_eq!(fill_page(&mut save, 0, &[JUMP]), 0);
    }
}

#[cfg(test)]
mod rando_tests {
    use super::*;

    /// a made-up placement file: strings, then each room's items (40 bytes each), then the rooms' headers
    fn fake_file(rooms: &[(&str, &[(&str, &str)])]) -> Vec<u8> {
        let mut data = vec![0u8; 16];
        let mut text = |data: &mut Vec<u8>, s: &str| -> u32 {
            let at = data.len() as u32;
            data.extend_from_slice(s.as_bytes());
            data.push(0);
            while data.len() % 4 != 0 {
                data.push(0);
            }
            at
        };
        let mut lists = Vec::new();
        for (room, items) in rooms {
            let room_at = text(&mut data, room);
            let named: Vec<(u32, u32)> = items.iter().map(|(name, kind)| (text(&mut data, name), text(&mut data, kind))).collect();
            lists.push((room_at, named));
        }
        let mut headers = Vec::new();
        for (room_at, named) in lists {
            let start = data.len() as u32;
            for (name, kind) in &named {
                let mut item = [0u8; ITEM_SIZE];
                item[0..4].copy_from_slice(&name.to_le_bytes());
                item[4..8].copy_from_slice(&kind.to_le_bytes());
                item[0x18..0x1C].copy_from_slice(&180.0f32.to_bits().to_le_bytes());
                item[0x20..0x24].copy_from_slice(&10300i32.to_le_bytes());
                data.extend_from_slice(&item);
            }
            headers.push((room_at, start, named.len() as u32));
        }
        for (room, start, count) in headers {
            for value in [room, start, count] {
                data.extend_from_slice(&value.to_le_bytes());
            }
        }
        data
    }

    fn kinds(data: &[u8]) -> Vec<(String, String)> {
        sticker_spots(data).into_iter().map(|(_, room, _, kind)| (room, kind)).collect()
    }

    #[test]
    fn the_randomizer_shuffles_by_seed_and_leaves_the_town_alone() {
        let field: Vec<(String, String)> = (0..20).map(|n| (format!("SLN_{n:02}"), if n % 2 == 0 { "SL_JUMP".into() } else { format!("SL_KIND_{n}") })).collect();
        let field: Vec<(&str, &str)> = field.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let original = fake_file(&[
            ("mac_1_31", &[("SLN_01", "SL_PICO_HAMMER"), ("SLN_KINOPIO", "SL_JUMP")]),
            ("hei_2_00", &field),
            ("w2_sab_00", &[("SLN_01", "SL_DEKA_JUMP"), ("SLN_02", "SL_HAMMER"), ("SLN_03", "SL_DEKA_HAMMER")]),
        ]);
        assert_eq!(kinds(&original).len(), 25, "every sticker is found");
        let mut once = original.clone();
        let changed = shuffle_stickers(&mut once, 7);
        let mut again = original.clone();
        shuffle_stickers(&mut again, 7);
        let mut other = original.clone();
        shuffle_stickers(&mut other, 8);
        assert!(changed > 5, "a shuffle moves stickers, moved {changed}");
        assert_eq!(once, again, "the same seed, the same stickers");
        assert_ne!(once, other, "another seed, other stickers");
        assert_eq!(once.len(), original.len(), "the file keeps its size");
        let (before, after) = (kinds(&original), kinds(&once));
        assert_eq!(&after[..2], &before[..2], "the town's stickers stay");
        let mut sorted_before = before.iter().map(|(_, kind)| kind.clone()).collect::<Vec<_>>();
        let mut sorted_after = after.iter().map(|(_, kind)| kind.clone()).collect::<Vec<_>>();
        sorted_before.sort();
        sorted_after.sort();
        assert_eq!(sorted_before, sorted_after, "the same stickers, only moved");
        for ((_, was), (_, now)) in before.iter().zip(&after) {
            assert_eq!(sticker_size(was), sticker_size(now), "a spot keeps its size: {was} became {now}");
        }
    }
}
