//! Sticker Star's mini map: what the game's own files say about a room (its floor, exits and what's placed in it)
//! and what's in it right now (the game's list of everything it draws there)

use crate::qol::remaster::{FloorBand, MapIcon, Remaster};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use zakuro_core::System;

/// the placement file: every room's people, objects and items
const DISPOS: &str = "Data/kdm_dispos_data.bin";

/// the collision files are a tenth of the size of the world Mario walks in
const SCALE: f32 = 10.0;

/// floor within this much of the same height is drawn as one piece, its edge around it
const BAND: f32 = 25.0;

/// the list of everything drawn in the room (EU 1.0): a pointer kept here leads to its keeper, the list's first
/// model LIST_FIRST in; a model's place (x, height, depth) is at 4, its name at MODEL_NAME, the next one at MODEL_NEXT
const LIST_AT: u32 = 0x0800_1F44;
const LIST_FIRST: u32 = 0x58;
const MODEL_NAME: u32 = 0xB4;
const MODEL_NEXT: u32 = 0x228;

/// the save's flags, bits from here on: the game's for good (a placement's flag below AREA_FLAG), and the level's,
/// cleared when it's left
const GAME_FLAGS: u32 = 0x1B44;
const AREA_FLAGS: u32 = 0x1E04;
const AREA_FLAG: i32 = 10000;

/// things the game isn't using yet are kept far below the floor
const PUT_AWAY: f32 = -500.0;

/// a thing the placement file puts in a room
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// its type ("KURIBOO", "BLOCK_SAVE"...)
    pub sort: String,
    /// touching it starts a battle
    pub fights: bool,
    /// the flag set once it's used or taken, -1 none
    pub flag: i32,
    /// x, height, depth; all 0 when it's the room's model that says where
    pub at: [f32; 3],
}

/// a room's things by name ("kuriboo2")
pub type Room = HashMap<String, Placed>;

/// the game's own marks for the places Paperize can do something
const PAPERIZE_MARK: &str = "pepalyze_mark";

/// what's known of a room before looking in memory
#[derive(Clone, Debug, Default)]
pub struct RoomMap {
    pub room: String,
    /// the room that's drawn, another's when they share one
    pub drawn: String,
    pub floor: Arc<Vec<FloorBand>>,
    pub exits: Vec<MapIcon>,
    pub placed: Arc<Room>,
}

static PLACED: std::sync::Mutex<Option<HashMap<String, Arc<Room>>>> = std::sync::Mutex::new(None);
static ROOM: std::sync::Mutex<Option<RoomMap>> = std::sync::Mutex::new(None);

/// names already looked for as shared rooms, w/o one (opening the game's file takes a moment, so each only once)
static NOT_ROOMS: std::sync::Mutex<std::collections::BTreeSet<String>> = std::sync::Mutex::new(std::collections::BTreeSet::new());

fn word(data: &[u8], at: usize) -> u32 {
    data.get(at..at + 4).map_or(0, |bytes| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn float(data: &[u8], at: usize) -> f32 {
    f32::from_bits(word(data, at))
}

fn text(data: &[u8], at: u32) -> Option<&str> {
    let rest = data.get(at as usize..)?;
    let end = rest.iter().take(48).position(|&byte| byte == 0)?;
    let text = std::str::from_utf8(&rest[..end]).ok()?;
    (at != 0 && !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_graphic())).then_some(text)
}

/// every room's things. The file keeps its tables one after another, each led by how many rows and what kind they
/// are; a room's row is its name, where its things start and how many, and the kind says how long each thing is
pub fn placements(data: &[u8]) -> HashMap<String, Room> {
    const PEOPLE: u16 = 0x23;
    const OBJECTS: u16 = 0x26;
    const ITEMS: u16 = 0x28;
    let mut rooms: HashMap<String, Room> = HashMap::new();
    for table in (0..data.len().saturating_sub(16)).step_by(4) {
        let lead = word(data, table);
        let (kind, fields) = (lead as u16, lead >> 16);
        if fields != 3 || ![PEOPLE, OBJECTS, ITEMS].contains(&kind) {
            continue;
        }
        let (start, count) = (word(data, table + 8) as usize, word(data, table + 12) as usize);
        let Some(room) = text(data, word(data, table + 4)) else { continue };
        let size = match kind {
            PEOPLE => 156,
            OBJECTS => 48,
            _ => 40,
        };
        // X_ rooms are an older version of a level, left in the file
        if room.starts_with("X_") || !(1..=256).contains(&count) || start % 4 != 0 || start + size * count > data.len() {
            continue;
        }
        let things = rooms.entry(room.to_ascii_lowercase()).or_default();
        for at in (0..count).map(|index| start + size * index) {
            let Some(name) = text(data, word(data, at)) else { continue };
            let place = if kind == PEOPLE { at + 8 } else { at + 12 };
            things.entry(name.to_owned()).or_insert_with(|| Placed {
                sort: text(data, word(data, at + 4)).unwrap_or("").to_owned(),
                fights: kind == PEOPLE && data[at + 0x1A] != 0,
                flag: if kind == PEOPLE { -1 } else { word(data, at + 0x20) as i32 },
                at: [0, 4, 8].map(|by| float(data, place + by)),
            });
        }
    }
    rooms
}

/// enemies' names by how their type starts, longer starts first
const ENEMIES: [(&str, &str); 40] = [
    ("PATA_KURIBO", "Paragoomba"),
    ("KURIBO", "Goomba"),
    ("PATAPATA", "Paratroopa"),
    ("NOKONOKO", "Koopa Troopa"),
    ("KARON", "Dry Bones"),
    ("HONE_MET", "Bony Beetle"),
    ("TOGE_MET", "Spike Top"),
    ("MET", "Buzzy Beetle"),
    ("DEKA_MET", "Big Buzzy Beetle"),
    ("TOGEZO", "Spiny"),
    ("HEIHO_YARI", "Spear Guy"),
    ("HEIHO_SOMBRERO", "Sombrero Guy"),
    ("HEIHO", "Shy Guy"),
    ("MUCHO", "Snifit"),
    ("HAKKUN", "Ninji"),
    ("GESSO", "Blooper"),
    ("BOSS_GES", "Big Blooper"),
    ("CHOROBON", "Fuzzy"),
    ("GASAGOSO", "Scuttlebug"),
    ("CO_GASAGOSO", "Scuttlebug"),
    ("DEKA_GASAGOSO", "Big Scuttlebug"),
    ("PACKUN_FLOWER", "Piranha Plant"),
    ("FIRE_PACKUN", "Fire Piranha Plant"),
    ("ICE_GABON", "Ice Spike"),
    ("GABON", "Spike"),
    ("BOOM_BROS", "Boomerang Bro"),
    ("HAMMER_BROS", "Hammer Bro"),
    ("FIRE_BROS", "Fire Bro"),
    ("ICE_BROS", "Ice Bro"),
    ("DEKA_PUKUPUKU", "Big Cheep Cheep"),
    ("PUKUPUKU", "Cheep Cheep"),
    ("SAMBO", "Pokey"),
    ("POO", "Rocky Wrench"),
    ("BASABASA", "Swoop"),
    ("TERESA", "Boo"),
    ("BOMBHEI", "Bob-omb"),
    ("PARABOMB", "Parabomb"),
    ("JUGEMU", "Lakitu"),
    ("DEKA_WANWAN", "Chain Chomp"),
    ("KOOPA_JR", "Bowser Jr."),
];

/// what a placed thing is on the map: its group (remaster's MAP_GROUPS), kind (the menus' MAP_KINDS) and, when the
/// kind's name isn't enough, its own; none for what isn't shown (scenery)
fn shown_as(thing: &Placed) -> Option<(u8, u8, String)> {
    let sort = thing.sort.as_str();
    let plain = |group: u8, kind: u8| Some((group, kind, String::new()));
    let enemy = ENEMIES.iter().find(|(start, _)| sort.starts_with(start)).map(|(_, name)| *name);
    // story versions of them (KOOPA_JR_PEPA, the pieces of Wiggler...) only when they fight
    if thing.fights || (enemy.is_some() && !sort.contains("PEPA")) {
        let name = enemy.unwrap_or("Enemy");
        return Some((0, 0, if sort.contains("KIRA") { format!("Shiny {name}") } else { name.to_owned() }));
    }
    match sort {
        "IC_HP_PLUS" => plain(1, 0),
        "BLOCK_KAKURE" | "BLOCK_KAKURE_HATENA" => plain(1, 1),
        "BLOCK_PEPALYZE" => plain(1, 2),
        "LUIGI_P" => plain(1, 3),
        "BLOCK_GOAL" => plain(2, 0),
        _ if sort.starts_with("REAL_") => plain(2, 1),
        _ if sort.starts_with("PK_FIELD") => plain(2, 2),
        _ if sort.starts_with("BLOCK_HATENA") || sort == "BLOCK_3_HATENA" => plain(2, 3),
        _ if sort.starts_with("SL_") => plain(2, 4),
        "IC_MUTEKI_STAR" => plain(2, 5),
        _ if sort.starts_with("IC_HEART") => plain(2, 6),
        "BLOCK_SAVE" => plain(3, 0),
        "BLOCK_RECOVERY" => plain(3, 1),
        _ if sort.starts_with("ACC_DOOR") => plain(3, 4),
        _ if sort.contains("KINOPIO") => plain(3, 5),
        "KANBAN" | "KANBAN_SEAL" | "KANBAN_SEKIHI" => plain(3, 6),
        "BLOCK_SWITCH" => plain(3, 7),
        _ if sort.starts_with("IC_COIN") => plain(4, 0),
        _ => None,
    }
}

/// a room's collision file (collision/<room>.csb): first its named places, balls (32 bytes) and boxes (88, the
/// middle at 4, half the sides at 28), then their names; after DEADBEEF its walls and floors: how many corners at
/// 0x3C, how many triangles at 0x40, the corners at 0x80 (12 bytes) and the triangles (24: three corners, which way
/// it faces)
fn floor_and_places(data: &[u8]) -> Option<(Vec<([[f32; 2]; 3], f32)>, Vec<(String, [f32; 3])>)> {
    const END: &[u8] = b"DEADBEEF";
    let balls = word(data, 0) as usize;
    let boxes_at = 4usize.checked_add(balls.checked_mul(32)?)?;
    let boxes = word(data, boxes_at) as usize;
    let after = (boxes_at + 4).checked_add(boxes.checked_mul(88)?)?;
    if after + 4 > data.len() {
        return None;
    }
    let middles: Vec<[f32; 3]> = (0..balls)
        .map(|index| 4 + 32 * index + 4)
        .chain((0..boxes).map(|index| boxes_at + 4 + 88 * index + 4))
        .map(|at| [0, 4, 8].map(|by| float(data, at + by) * SCALE))
        .collect();
    let others = word(data, after) as usize;
    let places = place_names(data, after, middles.len() + others).unwrap_or_default().into_iter().zip(middles).collect();

    let mark = data.windows(END.len()).position(|bytes| bytes == END)? + END.len();
    let (corners, triangles) = (word(data, mark + 0x3C) as usize, word(data, mark + 0x40) as usize);
    let corners_at = mark + 0x80;
    let triangles_at = corners_at.checked_add(corners.checked_mul(12)?)?;
    if triangles_at.checked_add(triangles.checked_mul(24)?)? > data.len() {
        return None;
    }
    let corner = |index: u32| -> Option<[f32; 3]> {
        let at = corners_at + 12 * index as usize;
        ((index as usize) < corners).then(|| [0, 4, 8].map(|by| float(data, at + by) * SCALE))
    };
    let mut floor = Vec::new();
    for at in (0..triangles).map(|index| triangles_at + 24 * index) {
        let (Some(a), Some(b), Some(c)) = (corner(word(data, at)), corner(word(data, at + 4)), corner(word(data, at + 8))) else { continue };
        if [a, b, c].iter().flatten().any(|v| !v.is_finite() || v.abs() > 100_000.0) {
            continue;
        }
        // flat enough to stand on, facing up
        let (u, v) = ([0, 1, 2].map(|n| b[n] - a[n]), [0, 1, 2].map(|n| c[n] - a[n]));
        let across = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let length = across.iter().map(|n| n * n).sum::<f32>().sqrt();
        if length < 1e-3 || across[1] / length < 0.5 {
            continue;
        }
        floor.push(([a, b, c].map(|p| [p[0], p[2]]), (a[1] + b[1] + c[1]) / 3.0));
    }
    Some((floor, places))
}

/// the places' names: where each starts (4 bytes a place), two more words' worth, then how long they are and the
/// names. How far in they are differs by what's before them, so they're looked for by that shape
fn place_names(data: &[u8], from: usize, count: usize) -> Option<Vec<String>> {
    if count == 0 || count > 1000 {
        return None;
    }
    (from + 10 * count..(from + 20_000).min(data.len().saturating_sub(8))).find_map(|at| {
        let length = word(data, at) as usize;
        if !(4..=4096).contains(&length) || at + 4 + length > data.len() {
            return None;
        }
        let names = &data[at + 4..at + 4 + length];
        (0..count)
            .map(|index| {
                let start = word(data, at - 10 * count + 4 * index) as usize;
                if start >= length || (index == 0) != (start == 0) || (start > 0 && names[start - 1] != 0) {
                    return None;
                }
                let end = names[start..].iter().position(|&byte| byte == 0)?;
                let name = std::str::from_utf8(&names[start..start + end]).ok()?;
                (name.len() > 1 && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')).then(|| name.to_owned())
            })
            .collect()
    })
}

/// floor triangles as pieces by height, lowest first, each w/ the sides no other triangle of it shares
fn bands(floor: &[([[f32; 2]; 3], f32)]) -> Vec<FloorBand> {
    let mut by_height: std::collections::BTreeMap<i32, FloorBand> = std::collections::BTreeMap::new();
    for (triangle, height) in floor {
        let level = (height / BAND).round() as i32;
        by_height.entry(level).or_insert_with(|| FloorBand { height: level as f32 * BAND, ..Default::default() }).triangles.push(*triangle);
    }
    let spot = |p: [f32; 2]| ((p[0] * 2.0).round() as i32, (p[1] * 2.0).round() as i32);
    let mut bands: Vec<FloorBand> = by_height.into_values().collect();
    for band in &mut bands {
        let mut sides: HashMap<((i32, i32), (i32, i32)), (u32, [f32; 4])> = HashMap::new();
        for triangle in &band.triangles {
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                let (p, q) = (triangle[a], triangle[b]);
                let key = if spot(p) <= spot(q) { (spot(p), spot(q)) } else { (spot(q), spot(p)) };
                sides.entry(key).or_insert((0, [p[0], p[1], q[0], q[1]])).0 += 1;
            }
        }
        band.edges = sides.into_values().filter(|(times, _)| *times == 1).map(|(_, side)| side).collect();
        band.edges.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    }
    bands
}

/// a room's exits and pipes, from its collision file's named places
fn exits(places: &[(String, [f32; 3])]) -> Vec<MapIcon> {
    let mut seen = HashSet::new();
    places
        .iter()
        .filter_map(|(name, [x, height, depth])| {
            let kind = if name.contains("bero") {
                2
            } else if name.contains("dokan") {
                3
            } else {
                return None;
            };
            seen.insert((kind, *x as i32 / 10, *depth as i32 / 10)).then(|| MapIcon { x: *x, depth: *depth, height: height - 50.0, group: 3, kind, ..Default::default() })
        })
        .collect()
}

/// a room's map from its files: the collision one for its shape, w/o which there's only the trail
pub fn room_map(room: &str, collision: Option<Vec<u8>>, placed: Arc<Room>) -> RoomMap {
    let (floor, places) = collision.as_deref().and_then(floor_and_places).unwrap_or_default();
    RoomMap { room: room.to_owned(), drawn: room.to_owned(), floor: Arc::new(bands(&floor)), exits: exits(&places), placed }
}

/// the room that's drawn: the save's, when it's among what's live; else another one that is. Caves share a few
/// shapes ("cave_m02"), and some rooms are another one in a new state (Decalburg's docks, the Bafflewood)
fn drawn_room(remaster: &Remaster, room: &str, live: &[(String, [f32; 3])]) -> String {
    if live.is_empty() || live.iter().any(|(name, _)| name == room) {
        return room.to_owned();
    }
    let mut not_rooms = NOT_ROOMS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut is_room = |name: &str| {
        if !name.contains('_') || not_rooms.contains(name) || !name.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_') {
            return false;
        }
        let found = remaster.game_file(&format!("collision/{name}.csb")).is_some();
        if !found {
            not_rooms.insert(name.to_owned());
        }
        found
    };
    live.iter().map(|(name, _)| name.as_str()).find(|name| is_room(name)).unwrap_or(room).to_owned()
}

/// every room's things, read from the game the first time
fn rooms<'a>(remaster: &Remaster, placed: &'a mut Option<HashMap<String, Arc<Room>>>) -> &'a HashMap<String, Arc<Room>> {
    placed.get_or_insert_with(|| {
        let rooms = remaster.game_file(DISPOS).map(|data| placements(&data)).unwrap_or_default();
        log::info!("sticker star: the mini map read {} rooms' things", rooms.len());
        rooms.into_iter().map(|(room, things)| (room, Arc::new(things))).collect()
    })
}

/// a Comet Piece or HP-Up Heart, and the flags that say it's been got (a room can have a later version of itself w/ a
/// flag of its own: either will do)
#[derive(Debug, Clone, PartialEq)]
pub struct Find {
    pub room: String,
    pub heart: bool,
    pub flags: Vec<i32>,
}

/// all of them in the game, by room
pub fn finds(remaster: &Remaster) -> Option<Arc<Vec<Find>>> {
    static FINDS: std::sync::Mutex<Option<Arc<Vec<Find>>>> = std::sync::Mutex::new(None);
    let mut known = FINDS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if known.is_none() {
        let mut placed = PLACED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let found = finds_in(rooms(remaster, &mut placed).iter().map(|(room, things)| (room.as_str(), things.as_ref())));
        *known = (!found.is_empty()).then(|| Arc::new(found));
    }
    known.clone()
}

fn finds_in<'a>(rooms: impl Iterator<Item = (&'a str, &'a Room)>) -> Vec<Find> {
    let mut found: std::collections::BTreeMap<(String, String), Find> = std::collections::BTreeMap::new();
    for (room, things) in rooms {
        // "w2_ise_05_1" and "w4_yak_15_after" are w2_ise_05 and w4_yak_15 later on
        let plain = room.split('_').take(3).collect::<Vec<_>>().join("_");
        for (name, thing) in things {
            let heart = match thing.sort.as_str() {
                "BLOCK_GOAL" => false,
                "IC_HP_PLUS" => true,
                _ => continue,
            };
            if !(0..AREA_FLAG).contains(&thing.flag) {
                continue;
            }
            let find = found.entry((plain.clone(), name.to_ascii_lowercase())).or_insert_with(|| Find { room: plain.clone(), heart, flags: Vec::new() });
            find.flags.push(thing.flag);
        }
    }
    found.into_values().collect()
}

/// the map of the room Mario's in, read once when he walks in; how many rooms the placement file had
pub fn current(remaster: &Remaster, room: &str, live: &[(String, [f32; 3])]) -> (RoomMap, usize) {
    let mut placed = PLACED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let rooms = rooms(remaster, &mut placed);
    let drawn = match ROOM.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref() {
        // the same as last time while it's still there
        Some(map) if map.room == room && live.iter().any(|(name, _)| *name == map.drawn) => map.drawn.clone(),
        _ => drawn_room(remaster, room, live),
    };
    let mut now = ROOM.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if now.as_ref().is_none_or(|map| map.room != room || map.drawn != drawn) {
        let started = std::time::Instant::now();
        // a room's people can differ by how far the story is ("hei_5_00_a"): all of them, the drawn room's and the
        // plain one's first
        let mut things = Room::new();
        for of in [&drawn, room] {
            let later = format!("{of}_");
            for more in rooms.get(of).into_iter().chain(rooms.iter().filter(|(name, _)| name.starts_with(&later)).map(|(_, more)| more)) {
                for (name, thing) in more.iter() {
                    things.entry(name.clone()).or_insert_with(|| thing.clone());
                }
            }
        }
        let map = RoomMap { room: room.to_owned(), ..room_map(&drawn, remaster.game_file(&format!("collision/{drawn}.csb")), Arc::new(things)) };
        log::info!("sticker star: mini map for {room} ({drawn}), {} floor pieces, {} exits, {} things placed, in {:.1} ms", map.floor.len(), map.exits.len(), map.placed.len(), started.elapsed().as_secs_f32() * 1000.0);
        *now = Some(map);
    }
    (now.clone().unwrap_or_default(), rooms.len())
}

/// everything the game has in the room now, by name and place
pub fn live(system: &mut System) -> Vec<(String, [f32; 3])> {
    let heap = 0x0800_0000..0x0C00_0000;
    let read = |system: &mut System, at: u32| {
        let mut bytes = [0u8; 4];
        system.memory.read_bytes(at, &mut bytes);
        u32::from_le_bytes(bytes)
    };
    let keeper = read(system, LIST_AT);
    if !heap.contains(&keeper) {
        return Vec::new();
    }
    let mut things = Vec::new();
    let mut seen = HashSet::new();
    let mut model = read(system, keeper + LIST_FIRST);
    while heap.contains(&model) && model % 4 == 0 && seen.len() < 600 && seen.insert(model) {
        let mut bytes = [0u8; 12];
        system.memory.read_bytes(model + 4, &mut bytes);
        let place = [0, 4, 8].map(|by| float(&bytes, by));
        let mut name = [0u8; 32];
        system.memory.read_bytes(model + MODEL_NAME, &mut name);
        let end = name.iter().position(|&byte| byte == 0).unwrap_or(name.len());
        if let Ok(name) = std::str::from_utf8(&name[..end]) {
            if !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_graphic()) && place.iter().all(|v| v.is_finite() && v.abs() < 100_000.0) {
                things.push((name.to_owned(), place));
            }
        }
        model = read(system, model + MODEL_NEXT);
    }
    things
}

/// is a placement's flag set: it's been used (a ? Block) or taken
pub fn flagged(system: &mut System, save: u32, flag: i32) -> bool {
    let (from, bit) = match flag {
        0.. if flag >= AREA_FLAG => (AREA_FLAGS, (flag - AREA_FLAG) as u32),
        0.. => (GAME_FLAGS, flag as u32),
        _ => return false,
    };
    let mut byte = [0u8];
    system.memory.read_bytes(save + from + bit / 8, &mut byte);
    bit < 4096 && byte[0] >> (bit % 8) & 1 != 0
}

/// the icons to show now: the live things the placement file knows, where they are now, and the room's exits.
/// What's been beaten, taken or used is gone; a comet piece already won stays, marked done
pub fn icons(system: &mut System, map: &RoomMap, live: &[(String, [f32; 3])], save: u32) -> Vec<MapIcon> {
    let mut icons = map.exits.clone();
    let mut drawn = HashSet::new();
    for (name, [x, height, depth]) in live {
        if name == PAPERIZE_MARK && *height > PUT_AWAY && (*x, *depth) != (0.0, 0.0) {
            // not on top of a block Paperize finds, that has its own icon
            let block = live.iter().any(|(name, at)| map.placed.get(name).is_some_and(|thing| thing.sort == "BLOCK_PEPALYZE") && (at[0] - x).hypot(at[2] - depth) < 40.0);
            if !block && drawn.insert((name.as_str(), *x as i32, *depth as i32)) {
                icons.push(MapIcon { x: *x, depth: *depth, height: *height, group: 2, kind: 7, ..Default::default() });
            }
            continue;
        }
        // a few enemies a room's script makes have only their type for a name
        let made = || ["kira_kuribo", "heiho_run"].iter().any(|start| name.starts_with(start)).then(|| Placed { sort: if name.starts_with("kira") { "KURIBO_KIRA" } else { "HEIHO" }.to_owned(), fights: true, flag: -1, at: [0.0; 3] });
        let Some(thing) = map.placed.get(name).cloned().or_else(made) else { continue };
        let Some((group, kind, name_shown)) = shown_as(&thing) else { continue };
        // some have a second model (a shadow, a part) under the same name
        if *height < PUT_AWAY || !drawn.insert((name.as_str(), *x as i32, *depth as i32)) {
            continue;
        }
        let block = thing.sort.starts_with("BLOCK_");
        let done = block && flagged(system, save, thing.flag);
        if done && thing.sort != "BLOCK_GOAL" {
            continue;
        }
        // blocks hang a jump over their floor
        let height = if block { height - 50.0 } else { *height };
        icons.push(MapIcon { x: *x, depth: *depth, height, group, kind, done, name: name_shown });
    }
    icons
}

/// the live things the placement file doesn't have, for the debug readout: made by the room's scripts, or Mario's own
pub fn unlisted(map: &RoomMap, live: &[(String, [f32; 3])]) -> Vec<String> {
    let mut names: Vec<String> = live
        .iter()
        .filter(|(name, place)| !map.placed.contains_key(name) && *name != map.room && *name != map.drawn && place[1] > PUT_AWAY && !["mario", "cap", "lucie", "name", PAPERIZE_MARK].contains(&name.as_str()))
        .map(|(name, _)| name.clone())
        .collect();
    names.sort();
    names.dedup();
    names
}

/// the icons a room starts w/, w/o a running game to look at (tests)
#[cfg(test)]
pub fn placed_icons(map: &RoomMap) -> Vec<MapIcon> {
    let mut icons = map.exits.clone();
    for thing in map.placed.values().filter(|thing| thing.at != [0.0; 3] && thing.at[1] > PUT_AWAY) {
        if let Some((group, kind, name)) = shown_as(thing) {
            icons.push(MapIcon { x: thing.at[0], depth: thing.at[2], height: thing.at[1], group, kind, done: false, name });
        }
    }
    icons
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rooms_things_are_read_by_their_kind() {
        // one room, w/ two objects (48 bytes each), its row led by 3 fields of kind 0x26
        let mut data = vec![0u8; 0x200];
        let mut put = |at: usize, bytes: &[u8]| data[at..at + bytes.len()].copy_from_slice(bytes);
        put(0x10, b"hei_0_00\0");
        put(0x20, b"save\0");
        put(0x28, b"BLOCK_SAVE\0");
        put(0x40, &0x0003_0026u32.to_le_bytes());
        put(0x44, &0x10u32.to_le_bytes());
        put(0x48, &0x80u32.to_le_bytes());
        put(0x4C, &2u32.to_le_bytes());
        for (at, x) in [(0x80usize, 5.0f32), (0xB0, 7.0)] {
            put(at, &0x20u32.to_le_bytes());
            put(at + 4, &0x28u32.to_le_bytes());
            put(at + 12, &x.to_le_bytes());
            put(at + 0x20, &(-1i32).to_le_bytes());
        }
        let rooms = placements(&data);
        let save = &rooms["hei_0_00"]["save"];
        assert_eq!((save.sort.as_str(), save.flag, save.at), ("BLOCK_SAVE", -1, [5.0, 0.0, 0.0]));
        assert_eq!(shown_as(save), Some((3, 0, String::new())));
    }

    #[test]
    fn floor_edges_leave_out_the_sides_triangles_share() {
        // a square of two triangles: its four sides, not the line across it
        let floor = [([[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]], 0.0), ([[10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], 2.0)];
        let pieces = bands(&floor);
        assert_eq!((pieces.len(), pieces[0].triangles.len(), pieces[0].edges.len()), (1, 2, 4));
        // a step up is a piece of its own
        assert_eq!(bands(&[floor[0], (floor[1].0, 100.0)]).len(), 2);
    }

    #[test]
    fn enemies_have_names() {
        let thing = |sort: &str, fights: bool| Placed { sort: sort.to_owned(), fights, flag: -1, at: [0.0; 3] };
        let name = |sort: &str, fights: bool| shown_as(&thing(sort, fights)).map(|(group, _, name)| (group, name));
        assert_eq!(name("KURIBOO", true), Some((0, "Goomba".to_owned())));
        assert_eq!(name("PATA_KURIBO_KIRA", true), Some((0, "Shiny Paragoomba".to_owned())));
        assert_eq!(name("KOOPA_JR_PEPA", false), None);
        assert_eq!(name("NPC_BUTTERFLY", false), None);
    }

    #[test]
    fn broken_files_give_no_floor() {
        assert!(floor_and_places(&[]).is_none());
        assert!(floor_and_places(&[0xFF; 64]).is_none());
        assert!(placements(&[0xFF; 64]).is_empty());
    }

    #[test]
    fn a_rooms_later_version_is_the_same_find() {
        let thing = |sort: &str, flag: i32| Placed { sort: sort.to_owned(), fights: false, flag, at: [0.0; 3] };
        let room = |name: &str, sort: &str, flag: i32| Room::from([(name.to_owned(), thing(sort, flag))]);
        let (now, later, heart, coin) = (room("goal", "BLOCK_GOAL", 2841), room("goal", "BLOCK_GOAL", 2844), room("HP_PLUS", "IC_HP_PLUS", 2801), room("coin", "IC_COIN", 10300));
        let found = finds_in([("w2_ise_05", &now), ("w2_ise_05_1", &later), ("w2_sab_05", &heart), ("w2_sab_01", &coin)].into_iter());
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!((found[0].room.as_str(), found[0].heart, found[0].flags.len()), ("w2_ise_05", false, 2));
        assert_eq!((found[1].room.as_str(), found[1].heart), ("w2_sab_05", true));
    }
}
