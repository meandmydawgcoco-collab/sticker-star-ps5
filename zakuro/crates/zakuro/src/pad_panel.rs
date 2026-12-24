//! the controller's own menu over the game, the left stick clicked opens it during gameplay:
//! a Cheats tab, codes tested on this game, and a Debug tab of test spots to save and go back to,
//! LB and RB go from one tab to the other, the d-pad moves, A picks, B or X closes


use gilrs::Button;
use zakuro_core::System;

/// Mario & Luigi: Dream Team Bros., Europe
pub const DREAM_TEAM_EU: u64 = 0x0004_0000_000D_9000;
/// Dream Team's modules where it's played, not set up: the two worlds, battles, minigames
const GAMEPLAY: &[&str] = &["FReal", "FDream", "BNormal", "HugeBattle", "MiniGame", "Puzzle", "Colosseum"];
/// and its battles, where the battle cheats work, out of them they'd write over the field's memory
const BATTLES: &[&str] = &["BNormal", "HugeBattle"];

/// a cheat this menu brings for a game
pub struct Known {
    pub name: &'static str,
    pub note: &'static str,
    pub battle_only: bool,
    pub code: &'static str,
}

/// Dream Team EU w/ its 1.1 update, the codes from the CTRPF-AR-CHEAT-CODES list (by its contributors),
/// each checked here writing where it should
const DREAM_TEAM_CHEATS: &[Known] = &[
    Known { name: "999,999 Coins", note: "Coins set to 999,999.", battle_only: false, code: "006E85EC 000F423F" },
    Known {
        name: "All Items x99",
        note: "Mushrooms, nuts, syrups and the rest at 99.",
        battle_only: false,
        code: "006E85F0 63636363\n006E85F4 63636363\n006E85F8 63636363\n006E85FC 63636363\n006E8600 00636363",
    },
    Known {
        name: "All Beans x99",
        note: "Every kind of bean at 99.",
        battle_only: false,
        code: "006E8603 63636363\n106E8607 00006363\n006E860D 63636363\n106E8611 00006363",
    },
    Known {
        name: "All Gear x99",
        note: "Rings and other protective gear at 99.",
        battle_only: false,
        code: "006E869E 63636363\n006E86A2 63636363\n006E86A6 63636363\n006E86AA 63636363\n006E86AE 63636363\n006E86B2 63636363\n006E86B6 00006363",
    },
    Known {
        name: "Mario Max Stats",
        note: "Mario's HP, BP and stats at 999.",
        battle_only: false,
        code: "006E841E 03E703E7\n006E8422 03E703E7\n006E8426 03E703E7\n006E842A 03E703E7",
    },
    Known {
        name: "Luigi Max Stats",
        note: "Luigi's HP, BP and stats at 999.",
        battle_only: false,
        code: "006E8506 03E703E7\n006E850A 03E703E7\n006E850E 03E703E7\n006E8512 03E703E7",
    },
    Known {
        name: "Infinite Mushrooms in Battle",
        note: "Battle items never run out. Works in battles only.",
        battle_only: true,
        code: "D3000000 148EB2A0\n50000000 00000000\n20000003 00000001\nD2000000 00000000",
    },
    Known {
        name: "Win Battles Instantly",
        note: "Enemies fall at once. Battles only, not the final boss.",
        battle_only: true,
        code: "D3000000 1485D110\nC0000000 00000064\n20000000 00000000\nDC000000 00000294\nD1000000 00000000\nD2000000 00000000",
    },
];

/// the cheats this menu brings for a game, the codes fit one version, so only w/ the update they're for
pub fn known(program_id: u64, updated: bool) -> &'static [Known] {
    if program_id == DREAM_TEAM_EU && updated { DREAM_TEAM_CHEATS } else { &[] }
}

/// puts the menu's cheats the game's cheat file doesn't have yet in its list, off, they're saved w/ it once one's turned on
pub fn add_known(system: &mut System) {
    let Some(program_id) = system.title.as_ref().map(|title| title.program_id()) else { return };
    for known in known(program_id, system.config.update.is_some()) {
        if !system.cheats.iter().any(|cheat| cheat.name == known.name) {
            let lines = known.code.lines().map(str::to_owned).collect();
            system.cheats.push(zakuro_core::cheats::Cheat::new(known.name, lines, vec![known.note.to_owned()]));
        }
    }
    // out of battle from the first frame
    let context = Context::of(system);
    gate(system, context);
}

/// what the game's doing, by its modules, for the menu and the battle cheats
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Context {
    pub gameplay: bool,
    pub battle: bool,
}

impl Context {
    pub fn of(system: &System) -> Context {
        let Some(program_id) = system.title.as_ref().map(|title| title.program_id()) else { return Context::default() };
        if program_id != DREAM_TEAM_EU {
            // a game it doesn't know is gameplay all the time
            return Context { gameplay: true, battle: false };
        }
        let has = |names: &[&str]| system.cro.modules.iter().any(|module| names.contains(&module.name.as_str()));
        Context { gameplay: has(GAMEPLAY), battle: has(BATTLES) }
    }
}

/// holds the battle cheats back out of battle, called every frame
pub fn gate(system: &mut System, context: Context) {
    let Some(program_id) = system.title.as_ref().map(|title| title.program_id()) else { return };
    let known = known(program_id, system.config.update.is_some());
    for cheat in &mut system.cheats {
        if known.iter().any(|known| known.battle_only && known.name == cheat.name) {
            cheat.paused = !context.battle;
        }
    }
}

/// a word of the game's memory
fn word(system: &mut System, addr: u32) -> u32 {
    let mut bytes = [0u8; 4];
    system.memory.read_bytes(addr, &mut bytes);
    u32::from_le_bytes(bytes)
}

/// Dream Team's field system, FieldSystem::_Sys, the real or dream world's while one's loaded
const FIELD_SYSTEM: u32 = 0x006D_1648;
/// FieldSystem's virtual function that starts giant battle n, the one the field's events call
const START_GIANT_BATTLE_SLOT: u32 = 17;

/// starts one of Dream Team's giant battles from the field, the way the story's events do
pub fn start_giant_battle(system: &mut System, number: u32) -> Result<(), String> {
    if !Context::of(system).gameplay || Context::of(system).battle {
        return Err("Giant battles start from the field".to_owned());
    }
    let field = word(system, FIELD_SYSTEM);
    if field == 0 {
        return Err("The field isn't loaded".to_owned());
    }
    let table = word(system, field);
    let function = word(system, table + START_GIANT_BATTLE_SLOT * 4);
    system.call_guest(function, &[field, number], 200_000).map(|_| ())
}

/// a place in the game to jump to for testing, started the way the game's own scripts start it
pub struct TestSpot {
    pub name: &'static str,
    pub note: &'static str,
    pub kind: SpotKind,
}

pub enum SpotKind {
    /// FieldSystem's giant battle of this number
    GiantBattle(u32),
    /// a field map and the entrance to come in by
    Warp(u16, u16),
}

const GIANT: &str = "Starts it from the field, the way the story does.";
const REAL: &str = "Warps the field there. Works best while walking around, not in a cutscene.";
const DREAM: &str = "Warps into this dream world. Works best while walking around, not in a cutscene.";

/// each checked to load w/o a crash from the field, map 0x62 and the cutscene maps (area 0xFE) crash, so they're left out
const DREAM_TEAM_SPOTS: &[TestSpot] = &[
    TestSpot { name: "Giant battle: Torkscrew", note: GIANT, kind: SpotKind::GiantBattle(0) },
    TestSpot { name: "Giant battle: Earthwake", note: GIANT, kind: SpotKind::GiantBattle(1) },
    TestSpot { name: "Giant battle: beach", note: GIANT, kind: SpotKind::GiantBattle(2) },
    TestSpot { name: "Giant battle: Zeekeeper", note: GIANT, kind: SpotKind::GiantBattle(3) },
    TestSpot { name: "Giant battle: final (Bowser)", note: GIANT, kind: SpotKind::GiantBattle(4) },
    TestSpot { name: "Castle gardens", note: REAL, kind: SpotKind::Warp(0x5B, 0) },
    TestSpot { name: "Castle dungeon", note: REAL, kind: SpotKind::Warp(0x94, 0) },
    TestSpot { name: "Forest", note: REAL, kind: SpotKind::Warp(0x0B, 0) },
    TestSpot { name: "House inside", note: REAL, kind: SpotKind::Warp(0x40, 0) },
    TestSpot { name: "Crystal cave", note: REAL, kind: SpotKind::Warp(0x77, 0) },
    TestSpot { name: "Sea cave", note: REAL, kind: SpotKind::Warp(0x49, 0) },
    TestSpot { name: "Meadow cliffs", note: REAL, kind: SpotKind::Warp(0x18E, 0) },
    TestSpot { name: "Lava castle", note: REAL, kind: SpotKind::Warp(0x155, 0) },
    TestSpot { name: "Dream: castle", note: DREAM, kind: SpotKind::Warp(0xDB, 0) },
    TestSpot { name: "Dream: sky", note: DREAM, kind: SpotKind::Warp(0x2F, 0) },
    TestSpot { name: "Dream: desert", note: DREAM, kind: SpotKind::Warp(0xE9, 0) },
    TestSpot { name: "Dream: tile road", note: DREAM, kind: SpotKind::Warp(0x127, 0) },
    TestSpot { name: "Dream: snow", note: DREAM, kind: SpotKind::Warp(0x200, 0) },
    TestSpot { name: "Dream: beach", note: DREAM, kind: SpotKind::Warp(0x174, 0) },
    TestSpot { name: "Dream: lava", note: DREAM, kind: SpotKind::Warp(0x26B, 0) },
    TestSpot { name: "Dream: starry void", note: DREAM, kind: SpotKind::Warp(0xF8, 0) },
];

/// the test spots of a game, the jumps fit one version, so only w/ the update
pub fn test_spots(program_id: u64) -> &'static [TestSpot] {
    if program_id == DREAM_TEAM_EU { DREAM_TEAM_SPOTS } else { &[] }
}

/// jumps to a test spot
pub fn go(system: &mut System, spot: &TestSpot) -> Result<(), String> {
    if system.config.update.is_none() {
        return Err("Test spots need the game's 1.1 update".to_owned());
    }
    match spot.kind {
        SpotKind::GiantBattle(number) => start_giant_battle(system, number),
        SpotKind::Warp(map, entrance) => warp(system, map, entrance),
    }
}

/// where FieldMainBase, at FieldSystem + 0xBC, keeps the map it's asked to go to: a request kind (odd ones go to a map,
/// 9 is the story's, 1 what's used here),
/// the map, the entrance, and at + 0xC a -2 the game's own map changes write
const MAP_REQUEST: u32 = 0x13D40;

/// sends the field to a map, the way a door or a story event does, the field loads it itself
pub fn warp(system: &mut System, map: u16, entrance: u16) -> Result<(), String> {
    let context = Context::of(system);
    if !context.gameplay || context.battle {
        return Err("Warps work from the field".to_owned());
    }
    let field = word(system, FIELD_SYSTEM);
    if field == 0 {
        return Err("The field isn't loaded".to_owned());
    }
    let main = word(system, field + 0xBC);
    if main == 0 {
        return Err("The field isn't loaded".to_owned());
    }
    system.memory.write_bytes(main + MAP_REQUEST, &1u16.to_le_bytes());
    let mut target = map.to_le_bytes().to_vec();
    target.extend_from_slice(&entrance.to_le_bytes());
    system.memory.write_bytes(main + MAP_REQUEST + 4, &target);
    system.memory.write_bytes(main + MAP_REQUEST + 0xC, &(-2i32).to_le_bytes());
    Ok(())
}

/// calls FieldSystem's virtual function of this slot w/ these args, a dev tool for finding what each does
pub fn call_field(system: &mut System, slot: u32, args: &[u32]) -> Result<u32, String> {
    let field = word(system, FIELD_SYSTEM);
    if field == 0 {
        return Err("The field isn't loaded".to_owned());
    }
    let table = word(system, field);
    let function = word(system, table + slot * 4);
    let mut all = vec![field];
    all.extend_from_slice(args);
    system.call_guest(function, &all, 200_000)
}

/// a name for where the game is/// a name for where the game is, for the debug tab and a spot's label
pub fn place(system: &System) -> String {
    let names: Vec<&str> = system.cro.modules.iter().map(|module| module.name.as_str()).filter(|name| !name.starts_with('|')).collect();
    let friendly = |name: &str| match name {
        "FReal" => "Real world",
        "FDream" => "Dream world",
        "BNormal" => "Battle",
        "HugeBattle" => "Giant battle",
        "MiniGame" => "Minigame",
        "Puzzle" => "Puzzle",
        "Colosseum" => "Colosseum",
        "Menu" => "Menu",
        "Shop" => "Shop",
        "Save" => "Saving",
        "Load" => "Loading",
        "Title" => "Title screen",
        "StaffRoll" => "Credits",
        _ => "",
    };
    let known: Vec<String> = names.iter().map(|name| match friendly(name) {
        "" => (*name).to_owned(),
        friendly => friendly.to_owned(),
    }).collect();
    if known.is_empty() { "Starting up".to_owned() } else { known.join(" + ") }
}

/// the menu's tabs, LB and RB go round them
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    /// a game w/ a remaster profile: its options, the game as it shipped one press away
    Remaster,
    #[default]
    Cheats,
    /// achievements and statistics
    Progress,
    /// the game's own hints: what a boss or a spot needs and where it is
    Journal,
    Display,
    TestSpots,
    SaveStates,
}

impl Tab {
    /// the tabs of a game w/o a remaster profile
    pub const ALL: [Tab; 4] = [Tab::Cheats, Tab::Display, Tab::TestSpots, Tab::SaveStates];
    /// and of one with
    pub const REMASTER: [Tab; 6] = [Tab::Remaster, Tab::Cheats, Tab::Progress, Tab::Journal, Tab::Display, Tab::SaveStates];

    pub fn name(self) -> &'static str {
        match self {
            Tab::Remaster => "Remaster",
            Tab::Progress => "Progress",
            Tab::Journal => "Journal",
            Tab::Cheats => "Cheats",
            Tab::Display => "Display",
            Tab::TestSpots => "Test spots",
            Tab::SaveStates => "Save states",
        }
    }
}

/// a page inside a tab, opened from a row and left w/ B
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// one of the profile's groups of options
    Section(usize),
    /// the stickers to give: the families, one of them, and the ready-made sets
    Gifts,
    Family(usize),
    Sets,
    /// the levels to warp to: the worlds, and one of them
    Worlds,
    World(u8),
    /// what's still to be found, level by level
    Left,
    Statistics,
    Achievements,
    /// one of the journal's headings
    Journal(usize),
    /// the buttons drawn on a touch screen
    Touch,
}

/// what a row does when it's picked, for a game w/ a remaster (the others' rows go by their place in the tab)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Act {
    /// by its place in the tab
    #[default]
    Place,
    /// nothing, it's there to read
    Read,
    Open(Page),
    Style,
    /// the profile's option, or its cheat
    Option(usize),
    Cheat(usize),
    CheatsOff,
    /// one of the game's cheat file
    FileCheat(usize),
    GameSpeed,
    FastText,
    RetryBoss,
    Textures,
    FileMods,
    BackUp,
    Give(u16, &'static str),
    GiveSet(usize),
    Heal,
    Entrance,
    Warp(usize),
    Resolution,
    SaveSlot,
    LoadSlot(u8),
    LoadAutosave,
    /// a setting of the touch controls
    Touch(usize),
}

/// what a finger can tap in the menu
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tap {
    Row(usize),
    /// a row's value, down or up
    Step(usize, i32),
    Tab(Tab),
    /// to the page this one was opened from, or out of the menu
    Back,
    Close,
    /// the question's answers, and its count
    Yes,
    No,
    More(i32),
    /// anywhere else in it
    Nothing,
    /// next to it
    Outside,
}

/// a question before something's done that can't be taken back, or that's given: A does it, B doesn't
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirm {
    pub act: Act,
    pub question: String,
    /// how many, changed w/ left and right, and the most; 0 when it isn't a thing to count
    pub count: u32,
    pub most: u32,
}

/// one line of a tab: what it is, its value when it has one (d-pad left and right change it), and a note shown when it's picked
#[derive(Debug, Clone, Default)]
pub struct Row {
    pub label: String,
    pub value: Option<String>,
    pub note: String,
    pub act: Act,
}

impl Row {
    pub fn new(label: impl Into<String>, value: Option<String>, note: impl Into<String>) -> Row {
        Row { label: label.into(), value, note: note.into(), act: Act::Place }
    }

    pub fn does(self, act: Act) -> Row {
        Row { act, ..self }
    }

    /// a row that opens a page
    pub fn opens(label: impl Into<String>, page: Page, note: impl Into<String>) -> Row {
        Row::new(label, None, note).does(Act::Open(page))
    }

    /// does left or right change it (else they do nothing on it, and no arrows are drawn)
    fn changes(&self) -> bool {
        self.value.is_some()
            && matches!(
                self.act,
                Act::Place | Act::Style | Act::Option(_) | Act::Cheat(_) | Act::FileCheat(_) | Act::GameSpeed | Act::FastText | Act::Textures | Act::FileMods | Act::Resolution | Act::SaveSlot | Act::Touch(_)
            )
    }
}

/// what a press asks of the app: A on a row, or d-pad left or right on it
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Pick(Tab, usize),
    Change(Tab, usize, i32),
    /// the question was answered yes, for this many
    Confirmed(Act, u32),
    Close,
}

#[derive(Debug, Default)]
pub struct PadPanel {
    pub open: bool,
    pub tab: Tab,
    pub row: usize,
    /// the pages opened in this tab, each w/ its name and the row to go back to
    pub pages: Vec<(Page, String, usize)>,
    pub confirm: Option<Confirm>,
    /// is it fingers using it, which get bigger rows and things to tap instead of buttons' names
    pub touch: bool,
    /// how far a finger dragged the list since it was drawn last
    pub dragged: std::cell::Cell<f32>,
    /// the direction held down, when it was first, and when it next counts as another press
    held: Option<(Button, std::time::Instant)>,
    /// where everything was drawn last, for fingers
    spots: std::cell::RefCell<Vec<(egui::Rect, Tap)>>,
}

/// what the menu shows, taken from the app each frame: each tab's rows, and where the game is
pub struct Shown {
    pub rows: Vec<Row>,
    pub place: String,
    /// a word on what just happened, under the rows
    pub said: Option<String>,
    pub tabs: Vec<Tab>,
    /// the game's name in the title, drawn on paper like the game's own menus, for a game w/ a remaster
    pub title: Option<String>,
}

impl PadPanel {
    pub fn show(&mut self) {
        self.open = true;
        self.row = 0;
        self.pages.clear();
        self.confirm = None;
    }

    /// how high a row is
    fn row_height(&self) -> f32 {
        if self.touch { 34.0 } else { 24.0 }
    }

    /// what's at a point, as drawn last, a question's answers before what's behind it
    pub fn tap(&self, at: egui::Pos2) -> Tap {
        self.spots.borrow().iter().rev().find(|(rect, _)| rect.contains(at)).map_or(Tap::Outside, |(_, tap)| *tap)
    }

    /// a tab tapped
    pub fn open_tab(&mut self, tab: Tab) {
        self.turn(tab);
    }

    /// the page open in the tab, none on its first one
    pub fn page(&self) -> Option<Page> {
        self.pages.last().map(|(page, _, _)| *page)
    }

    pub fn enter(&mut self, page: Page, name: String) {
        self.pages.push((page, name, self.row));
        self.row = 0;
    }

    fn turn(&mut self, tab: Tab) {
        self.tab = tab;
        self.row = 0;
        self.pages.clear();
    }

    /// a button pressed while it's open, rows is how many rows the open tab (or its open page) has
    pub fn button(&mut self, button: Button, rows: usize, all: &[Tab]) -> Option<Press> {
        // a question's answered first
        if let Some(confirm) = &mut self.confirm {
            match button {
                Button::South => {
                    let press = Press::Confirmed(confirm.act, confirm.count.max(1));
                    self.confirm = None;
                    return Some(press);
                }
                Button::East | Button::West | Button::Start => self.confirm = None,
                Button::DPadLeft | Button::DPadDown if confirm.most > 1 => confirm.count = if confirm.count <= 1 { confirm.most } else { confirm.count - 1 },
                Button::DPadRight | Button::DPadUp if confirm.most > 1 => confirm.count = confirm.count % confirm.most + 1,
                _ => {}
            }
            return None;
        }
        // a page can have fewer rows than it did (a save state gone)
        if rows > 0 && self.row >= rows {
            self.row = rows - 1;
        }
        let tabs = all.len().max(1);
        let at = all.iter().position(|&tab| tab == self.tab).unwrap_or(0);
        match button {
            Button::RightTrigger => self.turn(all.get((at + 1) % tabs).copied().unwrap_or_default()),
            Button::LeftTrigger => self.turn(all.get((at + tabs - 1) % tabs).copied().unwrap_or_default()),
            Button::DPadUp if rows > 0 => self.row = (self.row + rows - 1) % rows,
            Button::DPadDown if rows > 0 => self.row = (self.row + 1) % rows,
            Button::DPadLeft if self.row < rows => return Some(Press::Change(self.tab, self.row, -1)),
            Button::DPadRight if self.row < rows => return Some(Press::Change(self.tab, self.row, 1)),
            Button::South if self.row < rows => return Some(Press::Pick(self.tab, self.row)),
            Button::East | Button::West if !self.pages.is_empty() => {
                if let Some((_, _, row)) = self.pages.pop() {
                    self.row = row;
                }
            }
            Button::East | Button::West | Button::Start => {
                self.open = false;
                return Some(Press::Close);
            }
            _ => {}
        }
        None
    }

    /// up or down held: another press every so often after a moment, so a long list is quick to go through; the left
    /// stick counts as them too. Called each frame w/ the direction held: the d-pad's (its first press comes from the
    /// controller itself) or the stick's
    pub fn hold(&mut self, held: Option<(Button, bool)>, now: std::time::Instant) -> Option<Button> {
        const FIRST: std::time::Duration = std::time::Duration::from_millis(380);
        const NEXT: std::time::Duration = std::time::Duration::from_millis(75);
        let Some((button, stick)) = held.filter(|_| self.open) else {
            self.held = None;
            return None;
        };
        match &mut self.held {
            Some((before, next)) if *before == button => {
                // left and right change a value: only one at a time
                (now >= *next && matches!(button, Button::DPadUp | Button::DPadDown)).then(|| {
                    *next = now + NEXT;
                    button
                })
            }
            _ => {
                self.held = Some((button, now + FIRST));
                stick.then_some(button)
            }
        }
    }

    /// draws it over the game, in the middle
    pub fn draw(&self, ctx: &egui::Context, shown: &Shown) {
        use egui::{Align, Color32, Layout, RichText, Vec2};
        let mut spots = self.spots.borrow_mut();
        spots.clear();
        if !self.open {
            return;
        }
        let paper = shown.title.is_some();
        // a game w/ a remaster gets paper and ink like its own menus: cream paper, brown ink, red for what's picked
        let accent = if paper { Color32::from_rgb(200, 40, 30) } else { Color32::from_rgb(255, 200, 60) };
        let ink = Color32::from_rgb(70, 45, 25);
        let (soft, stripe, note_back) = if paper {
            (Color32::from_rgb(135, 105, 75), Color32::from_rgb(255, 214, 130), Color32::from_rgb(236, 219, 174))
        } else {
            (Color32::from_gray(160), Color32::from_gray(70), Color32::from_gray(40))
        };
        let screen = ctx.content_rect();
        // the same size on every page, so nothing jumps about; smaller on a small window
        let (touch, tall) = (self.touch, self.row_height());
        let beside = if touch { 48.0 } else { 60.0 };
        let wide = (screen.width() - beside).clamp(if touch { 240.0 } else { 320.0 }, 620.0);
        // a phone on its side has little height, the note gives some up
        let note = if touch && screen.height() < 500.0 { 36.0 } else { 66.0 };
        let list = if touch { (screen.height() - 224.0 - note).clamp(70.0, 480.0) } else { (screen.height() - 300.0).clamp(120.0, 330.0) };
        let mut inside = Vec::new();
        let panel = egui::Area::new(egui::Id::new("pad panel")).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO).interactable(false).show(ctx, |ui| {
            let frame = if paper {
                egui::Frame::popup(ui.style())
                    .fill(Color32::from_rgb(246, 233, 196))
                    .stroke(egui::Stroke::new(3.0, Color32::from_rgb(255, 255, 255)))
                    .shadow(egui::epaint::Shadow { offset: [6, 8], blur: 0, spread: 0, color: Color32::from_black_alpha(90) })
                    .corner_radius(10.0)
            } else {
                egui::Frame::popup(ui.style())
            };
            frame.inner_margin(14.0).show(ui, |ui| {
                if paper {
                    ui.visuals_mut().override_text_color = Some(ink);
                }
                ui.set_width(wide);
                if touch {
                    ui.horizontal(|ui| {
                        let close = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let close = ui.label(RichText::new("X").size(22.0).strong().color(accent)).rect;
                            let title = shown.title.as_deref().unwrap_or("Menu");
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(RichText::new(title).size(18.0).strong().color(accent)).truncate()));
                            close
                        });
                        inside.push((close.inner.expand(16.0), Tap::Close));
                    });
                } else if let Some(title) = &shown.title {
                    ui.label(RichText::new(title).size(20.0).strong().color(accent));
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(if touch { 16.0 } else { 10.0 }, if touch { 12.0 } else { 4.0 });
                    if !touch {
                        ui.label(RichText::new("LB").color(soft));
                    }
                    for &tab in &shown.tabs {
                        let text = RichText::new(tab.name()).size(17.0);
                        let response = ui.label(if tab == self.tab { text.strong().color(accent).underline() } else { text.color(soft) });
                        inside.push((response.rect.expand2(Vec2::new(5.0, 8.0)), Tap::Tab(tab)));
                    }
                    if !touch {
                        ui.label(RichText::new("RB").color(soft));
                    }
                });
                ui.separator();
                // where this page is, when it's inside another
                if !self.pages.is_empty() {
                    let names: Vec<&str> = std::iter::once(self.tab.name()).chain(self.pages.iter().map(|(_, name, _)| name.as_str())).collect();
                    let names = names.join("  >  ");
                    if touch {
                        let back = ui.add(egui::Label::new(RichText::new(format!("<  Back    {names}")).size(16.0).strong().color(accent)).truncate());
                        inside.push((back.rect.expand2(Vec2::new(8.0, 10.0)), Tap::Back));
                    } else {
                        ui.label(RichText::new(names).size(14.0).strong().color(soft));
                    }
                }
                if shown.rows.is_empty() {
                    ui.label("Nothing here yet.");
                }
                let picked = self.row.min(shown.rows.len().saturating_sub(1));
                // each page keeps its own place in the list
                egui::ScrollArea::vertical().id_salt((self.tab.name(), self.pages.len(), self.pages.last().map(|page| page.1.clone()))).max_height(list).min_scrolled_height(list).auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    if touch {
                        ui.scroll_with_delta_animation(Vec2::new(0.0, self.dragged.take()), egui::style::ScrollAnimation::none());
                    }
                    for (index, row) in shown.rows.iter().enumerate() {
                        let selected = index == picked;
                        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), tall), egui::Sense::hover());
                        let shown = rect.intersect(ui.clip_rect());
                        if shown.height() > 6.0 {
                            inside.push((shown, Tap::Row(index)));
                        }
                        if selected {
                            ui.painter().rect_filled(rect, 5.0, stripe);
                            if !touch {
                                response.scroll_to_me(None);
                            }
                        }
                        let color = if selected { accent } else if paper { ink } else { Color32::from_gray(220) };
                        let mut line = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(8.0, 0.0))).layout(Layout::right_to_left(Align::Center)));
                        let value = match (&row.value, row.act) {
                            (_, Act::Open(_)) => Some(">".to_owned()),
                            (Some(value), _) if (selected || touch) && row.changes() => Some(format!("<  {value}  >")),
                            (value, _) => value.clone(),
                        };
                        if let Some(value) = value {
                            // a long one leaves room for what it's the value of
                            let text = egui::Label::new(RichText::new(value).size(15.0).color(color)).truncate();
                            let most = line.available_width() * 0.62;
                            let there = line.scope(|ui| {
                                ui.set_max_width(most);
                                ui.add(text).rect
                            }).inner;
                            if touch && row.changes() {
                                // its arrows, each w/ half of it and some room around
                                let (top, bottom) = (rect.top().max(shown.top()), rect.bottom().min(shown.bottom()));
                                let half = |from: f32, to: f32| egui::Rect::from_min_max(egui::pos2(from, top), egui::pos2(to, bottom));
                                inside.push((half(there.left() - 14.0, there.center().x), Tap::Step(index, -1)));
                                inside.push((half(there.center().x, rect.right()), Tap::Step(index, 1)));
                            }
                        }
                        line.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let label = RichText::new(&row.label).size(16.0).color(color);
                            ui.add(egui::Label::new(if selected { label.strong() } else { label }).truncate());
                        });
                    }
                });
                ui.add_space(4.0);
                // the picked row's note, always in the same place
                egui::Frame::new().fill(note_back).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.set_height(note);
                    ui.label(RichText::new(shown.rows.get(picked).map_or("", |row| row.note.as_str())).size(13.5));
                });
                ui.add_space(2.0);
                ui.label(RichText::new(shown.said.clone().unwrap_or_else(|| format!("Now: {}", shown.place))).size(13.0).color(if shown.said.is_some() { accent } else { soft }));
                let back = if self.pages.is_empty() { "close" } else { "back" };
                if touch {
                    return;
                }
                ui.label(RichText::new(format!("D-pad or stick: move    Left / right: change    A: pick    B: {back}    LB / RB: tabs    (keys: arrows, Enter, Esc, Q / E)")).size(11.5).color(soft));
            });
        });
        spots.push((panel.response.rect, Tap::Nothing));
        spots.append(&mut inside);
        let Some(confirm) = &self.confirm else { return };
        let question = egui::Area::new(egui::Id::new("pad panel question")).order(egui::Order::Foreground).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO).interactable(false).show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(if paper { Color32::from_rgb(255, 250, 235) } else { Color32::from_gray(30) })
                .stroke(egui::Stroke::new(3.0, accent))
                .shadow(egui::epaint::Shadow { offset: [5, 7], blur: 0, spread: 0, color: Color32::from_black_alpha(120) })
                .corner_radius(10.0)
                .inner_margin(18.0)
                .show(ui, |ui| {
                    if paper {
                        ui.visuals_mut().override_text_color = Some(ink);
                    }
                    ui.set_width(if touch { wide * 0.8 } else { wide * 0.62 });
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(&confirm.question).size(18.0).strong().color(if paper { ink } else { Color32::WHITE }));
                        if confirm.most > 1 {
                            ui.add_space(6.0);
                            ui.label(RichText::new(format!("<   {}   >", confirm.count)).size(22.0).strong().color(accent));
                            ui.label(RichText::new(if touch { "tap the arrows: how many" } else { "left / right: how many" }).size(12.0).color(soft));
                        }
                        ui.add_space(8.0);
                        ui.label(RichText::new(if touch { "Yes               No" } else { "A: yes          B: no" }).size(16.0).strong().color(accent));
                    });
                });
        });
        // a finger answers it on its halves, and changes the count on its upper ones
        let rect = question.response.rect;
        let (across, down) = (rect.center().x, rect.center().y + rect.height() * 0.08);
        spots.push((egui::Rect::EVERYTHING, Tap::Nothing));
        spots.push((egui::Rect::from_min_max(egui::pos2(rect.left(), down), egui::pos2(across, rect.bottom())), Tap::Yes));
        spots.push((egui::Rect::from_min_max(egui::pos2(across, down), rect.max), Tap::No));
        if confirm.most > 1 {
            spots.push((egui::Rect::from_min_max(rect.min, egui::pos2(across, down)), Tap::More(-1)));
            spots.push((egui::Rect::from_min_max(egui::pos2(across, rect.top()), egui::pos2(rect.right(), down)), Tap::More(1)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_and_rows() {
        let mut panel = PadPanel::default();
        panel.show();
        assert_eq!(panel.button(Button::DPadUp, 3, &Tab::ALL), None);
        assert_eq!(panel.row, 2, "up from the top goes round to the bottom");
        assert_eq!(panel.button(Button::South, 3, &Tab::ALL), Some(Press::Pick(Tab::Cheats, 2)));
        panel.button(Button::LeftTrigger, 3, &Tab::ALL);
        assert_eq!((panel.tab, panel.row), (Tab::SaveStates, 0), "LB from the first tab goes round to the last");
        panel.button(Button::RightTrigger, 3, &Tab::ALL);
        panel.button(Button::RightTrigger, 3, &Tab::ALL);
        assert_eq!(panel.tab, Tab::Display);
        assert_eq!(panel.button(Button::DPadRight, 3, &Tab::ALL), Some(Press::Change(Tab::Display, 0, 1)));
        assert_eq!(panel.button(Button::South, 0, &Tab::ALL), None, "a tab w/o rows has nothing to pick");
        assert_eq!(panel.button(Button::East, 3, &Tab::ALL), Some(Press::Close));
        assert!(!panel.open);
        // a game w/ a remaster has its own tabs, its first is the Remaster one
        panel.show();
        panel.tab = Tab::Remaster;
        panel.button(Button::LeftTrigger, 3, &Tab::REMASTER);
        assert_eq!(panel.tab, Tab::SaveStates);
        panel.button(Button::RightTrigger, 3, &Tab::REMASTER);
        panel.button(Button::RightTrigger, 3, &Tab::REMASTER);
        panel.button(Button::RightTrigger, 3, &Tab::REMASTER);
        assert_eq!(panel.tab, Tab::Progress);
    }

    #[test]
    fn pages_and_questions() {
        let mut panel = PadPanel::default();
        panel.show();
        panel.tab = Tab::Cheats;
        panel.row = 4;
        panel.enter(Page::Gifts, "Give a sticker".to_owned());
        assert_eq!((panel.page(), panel.row), (Some(Page::Gifts), 0));
        panel.row = 2;
        panel.enter(Page::Family(2), "Flowers".to_owned());
        // B goes back a page at a time, to the row it was on, and closes only from the first
        assert_eq!(panel.button(Button::East, 6, &Tab::REMASTER), None);
        assert_eq!((panel.page(), panel.row, panel.open), (Some(Page::Gifts), 2, true));
        panel.button(Button::East, 8, &Tab::REMASTER);
        assert_eq!((panel.page(), panel.row), (None, 4));
        // a question: nothing happens till A, left and right are how many, B is no
        let question = Confirm { act: Act::Give(0x63, "Fire Flower"), question: "Give?".to_owned(), count: 1, most: 10 };
        panel.confirm = Some(question.clone());
        assert_eq!(panel.button(Button::DPadRight, 5, &Tab::REMASTER), None);
        assert_eq!(panel.button(Button::DPadRight, 5, &Tab::REMASTER), None);
        assert_eq!(panel.button(Button::South, 5, &Tab::REMASTER), Some(Press::Confirmed(Act::Give(0x63, "Fire Flower"), 3)));
        assert_eq!(panel.confirm, None);
        panel.confirm = Some(question);
        assert_eq!(panel.button(Button::East, 5, &Tab::REMASTER), None);
        assert!(panel.confirm.is_none() && panel.open, "no closes the question, not the menu");
        // another tab starts on its first page
        panel.enter(Page::Worlds, "Warp".to_owned());
        panel.button(Button::RightTrigger, 5, &Tab::REMASTER);
        assert!(panel.pages.is_empty());
    }

    #[test]
    fn holding_a_direction_repeats() {
        let mut panel = PadPanel::default();
        panel.show();
        let start = std::time::Instant::now();
        let after = |ms: u64| start + std::time::Duration::from_millis(ms);
        assert_eq!(panel.hold(Some((Button::DPadDown, false)), after(0)), None, "the d-pad's first press is the controller's own");
        assert_eq!(panel.hold(Some((Button::DPadDown, false)), after(100)), None);
        assert_eq!(panel.hold(Some((Button::DPadDown, false)), after(400)), Some(Button::DPadDown));
        assert_eq!(panel.hold(Some((Button::DPadDown, false)), after(410)), None);
        assert_eq!(panel.hold(None, after(420)), None);
        assert_eq!(panel.hold(Some((Button::DPadRight, true)), after(430)), Some(Button::DPadRight), "the stick's counts at once");
        assert_eq!(panel.hold(Some((Button::DPadRight, true)), after(2000)), None, "a value changes once a push");
    }

    #[test]
    fn codes_parse() {
        for known in DREAM_TEAM_CHEATS {
            assert!(known.code.lines().all(zakuro_core::cheats::is_code), "{}", known.name);
        }
    }
}
