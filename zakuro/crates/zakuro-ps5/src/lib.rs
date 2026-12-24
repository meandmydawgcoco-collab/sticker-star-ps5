//! the PS5 app's Rust half. entry.c calls zakuro_ps5_main, which runs the core's PS5 runner w/ the remaster added:
//! the same game logic as the desktop app (its games and qol modules, shared by path), and the DualSense's own
//! features answering it (rumble, the light bar, the adaptive triggers)

#[path = "../../zakuro/src/qol/mod.rs"]
#[allow(dead_code)]
mod qol;
#[path = "../../zakuro/src/games/mod.rs"]
#[allow(dead_code)]
mod games;

#[path = "../../zakuro/src/smart_layout.rs"]
#[allow(dead_code)]
mod smart_layout;
#[path = "../../zakuro/src/hud.rs"]
#[allow(dead_code)]
mod hud;
mod menu;
mod settings;

use std::ffi::{c_char, c_int};
use std::path::Path;
use std::time::{Duration, Instant};

use zakuro_core::ps5::{Effects, Extras, Trigger};
use zakuro_core::services::hid::InputState;
use zakuro_core::System;
use zakuro_gpu::{Overlay, ScreenLayout, ScreenOrientation};

use qol::remaster::{Remaster, Request};

/// the game, its update, its PS5 file and the data folder, from entry.c's main
///
/// # Safety
/// game and data_dir are C strings, update and code C strings or null
#[no_mangle]
pub unsafe extern "C" fn zakuro_ps5_main(game: *const c_char, update: *const c_char, code: *const c_char, data_dir: *const c_char) -> c_int {
    let mut extras = Remastered::default();
    // test builds only (built w/ ZAKURO_TEST_AUTOPLAY): w/ a folder called test-data in the data folder, that's the
    // data folder instead, so a playtest has its own saves and settings and never opens the player's
    let test_dir = option_env!("ZAKURO_TEST_AUTOPLAY").and_then(|_| {
        let dir = Path::new(unsafe { std::ffi::CStr::from_ptr(data_dir) }.to_str().ok()?).join("test-data");
        dir.is_dir().then(|| std::ffi::CString::new(dir.to_str()?).ok()).flatten()
    });
    let data_dir = test_dir.as_ref().map_or(data_dir, |dir| dir.as_ptr());
    unsafe { zakuro_ps5::main_with(game, update, code, data_dir, &mut extras) }
}

mod zakuro_ps5 {
    pub use zakuro_core::ps5::main_with;
}

#[derive(Default)]
struct Remastered {
    /// for the log (test builds): when the last 600 frames began, the last frame, the longest one and the slow ones
    timing: Option<(Instant, Instant, f32, u32)>,
    remaster: Option<Remaster>,
    menu: Option<menu::Menu>,
    /// the frame the block cue's trigger shake ends at
    cue_until: u64,
    /// the smart layout's view, and the screens' arrangement to send the presenter when it changed
    smart: smart_layout::Smart,
    smart_on: bool,
    view: Option<(ScreenLayout, ScreenOrientation, f32)>,
    /// the album (the bottom screen) shows while exploring till then, after the touchpad's touched
    peek_until: Option<Instant>,
    /// the album (Triangle, the 3DS X) or Paperize (Square, the 3DS Y) opened while exploring: the bottom screen
    /// shows as a panel till it's closed (B, X again, a battle) or nothing's pressed for a while
    album_open: Option<Instant>,
    /// it was the album (X) that opened it, so X again closes it; in Paperize X opens the album and it stays up
    album_by_x: bool,
    /// the game's buttons last frame, to catch a press as it starts
    last_buttons: zakuro_core::services::hid::PadState,
    /// the right stick was flicked and not let back yet
    flicked: bool,
    /// for testing over Remote Play, whose delay is too long to block by hand: w/ a file called autoblock in the
    /// data folder, A is pressed for a few frames on each block cue
    autoblock: bool,
    auto_press: u32,
    /// the texture pack's folder, opened again w/o what the remaster leaves out when it asks
    pack_dir: Option<std::path::PathBuf>,
    /// for playtesting over Remote Play: w/ a file called autofight in the data folder, Mario's put on the nearest
    /// enemy on the mini map every 10 seconds out of battle, and A's pressed every 4 seconds in battle (a sticker)
    autofight: bool,
    fight_put: u32,
    fight_at: [f32; 3],
    fight_next: u64,
    frame_now: u64,
    /// which way the album's cursor goes (right, or left), turned when the last try didn't set Mario off
    fight_left: bool,
    fight_went: bool,
    /// Show FPS's count, and the settings' Screens as last put on screen
    fps_count: u32,
    fps_since: Option<Instant>,
    manual_shown: u8,
    /// for playtesting w/o Remote Play: w/ a file called shots in the data folder (test builds only), both screens
    /// are saved as PNGs to its shots folder every 5 seconds, the newest 60 kept, to fetch over the network
    shots: Option<std::path::PathBuf>,
    shot_count: u64,
    /// for playtesting w/o Remote Play (test builds only): a file called press put in the data folder is read a few
    /// times a second, then deleted, and its lines pressed from that moment, like the PC's ZAKURO_SCRIPT:
    /// `<frames from now> <frames held> <buttons a+b|touch x y|stick x y>` and `repeat <every> <times>`
    press_dir: Option<std::path::PathBuf>,
    press_steps: Vec<PressStep>,
    press_checked: u64,
    /// the last press file's text and when: the same text again soon after is that file not yet gone, not a new one
    press_last: (String, u64),
}

type PressStep = (u64, u64, zakuro_core::services::hid::PadState, Option<(u16, u16)>, (f32, f32));

/// a press file's lines as steps from frame start on; a line that can't be read is left out, and said in the log
fn press_steps(text: &str, start: u64) -> Vec<PressStep> {
    use zakuro_core::services::hid::PadState;
    let mut steps: Vec<PressStep> = Vec::new();
    for line in text.lines() {
        let words: Vec<&str> = line.split('#').next().unwrap_or("").split_whitespace().collect();
        let step = || -> Option<Vec<PressStep>> {
            if words.first() == Some(&"repeat") {
                let (every, times): (u64, u64) = (words.get(1)?.parse().ok()?, words.get(2)?.parse().ok()?);
                let last = *steps.last()?;
                return Some((1..=times.min(10_000)).map(|n| (last.0 + every * n, last.1, last.2, last.3, last.4)).collect());
            }
            let (at, held): (u64, u64) = (words.first()?.parse().ok()?, words.get(1)?.parse().ok()?);
            let mut step: PressStep = (start + at, held, PadState::empty(), None, (0.0, 0.0));
            match *words.get(2)? {
                "touch" => step.3 = Some((words.get(3)?.parse().ok()?, words.get(4)?.parse().ok()?)),
                "stick" => step.4 = (words.get(3)?.parse().ok()?, words.get(4)?.parse().ok()?),
                buttons => {
                    for button in buttons.split('+') {
                        step.2 |= PadState::from_name(&button.to_uppercase())?;
                    }
                }
            }
            Some(vec![step])
        };
        match step() {
            Some(more) => steps.extend(more),
            None if words.is_empty() => {}
            None => log::warn!("test: press line not understood: {line}"),
        }
    }
    steps
}

/// the top screen's width w/ the one-screen layout: 16:9, the TV's shape
const WIDE: f32 = 240.0 * 16.0 / 9.0;
/// how long the album stays up after a touch while exploring
const ALBUM_PEEK: Duration = Duration::from_secs(4);
/// how long the album or Paperize stays up w/ nothing pressed
const ALBUM_OPEN: Duration = Duration::from_secs(20);

impl Extras for Remastered {
    fn start(&mut self, system: &mut System, data_dir: &Path) {
        let Some(program_id) = system.title.as_ref().map(|title| title.program_id()) else { return };
        // the test helpers that press A on each cue and walk Mario into fights are in test builds only (built w/
        // ZAKURO_TEST_AUTOPLAY set): a player's app never plays for them, whatever files its folder has
        let tests = option_env!("ZAKURO_TEST_AUTOPLAY").is_some();
        self.autoblock = tests && data_dir.join("autoblock").exists();
        self.pack_dir = Some(zakuro_core::mods::textures(data_dir, program_id));
        self.autofight = tests && data_dir.join("autofight").exists();
        if tests && data_dir.join("shots").is_file() {
            let dir = data_dir.join("shot-pictures");
            let _ = std::fs::create_dir_all(&dir);
            log::info!("test: shots on, both screens saved to {} every 5 seconds", dir.display());
            self.shots = Some(dir);
        }
        if tests {
            self.press_dir = Some(data_dir.to_owned());
        }
        if self.autofight {
            log::info!("test: autofight on, Mario's put on enemies and A's pressed in battle");
        }
        if self.autoblock {
            log::info!("test: autoblock on, A is pressed on each block cue");
        }
        self.remaster = games::profile(program_id).map(|profile| Remaster::new(profile, system, Some(data_dir)));
        match &self.remaster {
            Some(remaster) => log::info!("remaster: {} {}", remaster.profile.name, remaster.profile.version),
            None => log::info!("remaster: none for {program_id:016X}, the game plays as it always did"),
        }
    }

    fn input(&mut self, _system: &mut System, buttons: u32, input: &mut InputState) {
        if let Some(dir) = &self.press_dir {
            let now = self.frame_now;
            if now >= self.press_checked + 20 || now < self.press_checked {
                self.press_checked = now;
                let path = dir.join("press");
                if let Ok(text) = std::fs::read_to_string(&path) {
                    let _ = std::fs::remove_file(&path);
                    if self.press_last.0 != text || now >= self.press_last.1 + 180 {
                        self.press_steps = press_steps(&text, now + 2);
                        log::info!("test: press file read at frame {now}, {} steps", self.press_steps.len());
                        self.press_last = (text, now);
                    }
                }
            }
            for &(at, held, pressed, touch, stick) in &self.press_steps {
                if now >= at && now < at + held {
                    input.buttons |= pressed;
                    if touch.is_some() {
                        input.touch = touch;
                    }
                    if stick != (0.0, 0.0) {
                        (input.circle_x, input.circle_y) = stick;
                    }
                }
            }
        }
        let Some(remaster) = self.remaster.as_mut() else { return };
        let menu = self.menu.get_or_insert_with(menu::Menu::new);
        if menu.input(remaster, buttons) {
            // the menu has the controller: the game gets nothing pressed
            *input = InputState::default();
            return;
        }
        // the album while exploring: a touch on the touchpad (the bottom screen) brings it up for a few seconds, using it keeps it up
        {
            use zakuro_core::services::hid::PadState;
            let album_keys = PadState::X | PadState::Y | PadState::L | PadState::R | PadState::UP | PadState::DOWN | PadState::LEFT | PadState::RIGHT;
            let peeking = self.peek_until.is_some_and(|until| Instant::now() < until);
            // as on the PC: a tap, or START (Options) / SELECT, shows it
            if input.touch.is_some() || input.buttons.intersects(PadState::START | PadState::SELECT)
                || (peeking && input.buttons.intersects(album_keys)) {
                self.peek_until = Some(Instant::now() + ALBUM_PEEK);
            }
            let pressed = input.buttons & !self.last_buttons;
            self.last_buttons = input.buttons;
            if remaster.facts.battle != 0 || pressed.contains(PadState::B) {
                self.album_open = None;
            } else if pressed.contains(PadState::X) && self.album_open.is_some() && self.album_by_x {
                // X again closes the album
                self.album_open = None;
            } else if pressed.intersects(PadState::X | PadState::Y) && self.album_open.is_none() {
                self.album_by_x = pressed.contains(PadState::X);
                self.album_open = Some(Instant::now() + ALBUM_OPEN);
            } else if self.album_open.is_some() && (input.buttons.intersects(album_keys | PadState::A) || input.touch.is_some()) {
                // picking stickers keeps it up (walking off doesn't)
                self.album_open = Some(Instant::now() + ALBUM_OPEN);
            }
            if self.album_open.is_some_and(|until| Instant::now() >= until) {
                self.album_open = None;
            }
        }
        // autofight's sticker: A every 4 seconds in battle, not near a cue
        // (the album's cursor moved on first, off the spot of the sticker just used, then A for the sticker and A
        // again for All set?)
        // not while an enemy's set off on an attack: a press just before the block spoils it
        let enemy_coming = (0..8).any(|n| remaster.scratch.contains_key(format!("cue_e{n}_since").as_str()));
        if self.autofight && remaster.facts.battle != 0 && self.frame_now > self.cue_until + 60 && !enemy_coming {
            if self.frame_now % 240 == 0 {
                if !self.fight_went {
                    self.fight_left = !self.fight_left;
                }
                self.fight_went = false;
            }
            if remaster.scratch.get("mario_attacking") == Some(&1) {
                self.fight_went = true;
            }
            let way = if self.fight_left { zakuro_core::services::hid::PadState::LEFT } else { zakuro_core::services::hid::PadState::RIGHT };
            // on the PS5 the d-pad's cursor doesn't pick one (A alone does nothing there): a tap on the album's
            // spots in turn, so a spot emptied by the last sticker is passed over next time, then A for All set?
            const SPOTS: [(u16, u16); 6] = [(150, 120), (190, 120), (230, 120), (110, 160), (150, 160), (190, 160)];
            let spot = SPOTS[(self.frame_now / 240) as usize % SPOTS.len()];
            match self.frame_now % 240 {
                // (the d-pad turns the album's page on the PS5's panel: left alone)
                0..=2 => {
                    let _ = way;
                }
                20..=29 => input.touch = Some(spot),
                60..=62 | 100..=102 => input.buttons |= zakuro_core::services::hid::PadState::A,
                _ => {}
            }
        }
        if self.auto_press > 0 {
            self.auto_press -= 1;
            input.buttons |= zakuro_core::services::hid::PadState::A;
        }
        minimap_stick(remaster, menu, &mut self.flicked, input.c_stick_x, input.c_stick_y);
        (remaster.profile.input)(remaster, input);
    }

    fn view(&mut self) -> Option<(ScreenLayout, ScreenOrientation, f32)> {
        self.view.take()
    }

    fn paused(&self) -> bool {
        self.menu.as_ref().is_some_and(|menu| menu.open)
    }

    fn overlay(&mut self, width: u32, height: u32) -> Option<Overlay> {
        self.menu.as_mut()?.overlay(self.remaster.as_ref(), width, height)
    }

    fn frame(&mut self, system: &mut System, frame: u64, effects: &mut Effects) {
        if let Some(dir) = self.shots.as_ref().filter(|_| frame % 300 == 0) {
            let n = self.shot_count;
            self.shot_count += 1;
            for (screen, name) in [(zakuro_common::Screen::Top, "top"), (zakuro_common::Screen::Bottom, "bottom")] {
                let pixels = system.read_screen(screen);
                let path = dir.join(format!("{n:05}_{name}.png"));
                if let Err(error) = image::save_buffer(&path, &pixels, screen.width(), screen.height(), image::ExtendedColorType::Rgba8) {
                    log::warn!("test: could not save {}: {error}", path.display());
                }
                if n >= 60 {
                    let _ = std::fs::remove_file(dir.join(format!("{:05}_{name}.png", n - 60)));
                }
            }
            log::info!("test: shot {n} at frame {frame}");
        }
        let Some(remaster) = self.remaster.as_mut() else { return };
        let hp_before = remaster.scratch.get("battle_hp").copied();
        remaster.frame(system, frame);
        if self.autoblock {
            let hp = remaster.scratch.get("battle_hp").copied();
            if let (Some(before), Some(now)) = (hp_before, hp) {
                if now < before {
                    let get = |key: &str| remaster.scratch.get(key).copied().unwrap_or(-1);
                    log::info!(
                        "test: hit at remaster frame {} (HP {before} to {now}), A pressed at {}, the press before at {}",
                        remaster.frame,
                        get("a_pressed"),
                        get("a_pressed_before")
                    );
                }
            }
        }
        for request in std::mem::take(&mut remaster.requests) {
            match request {
                Request::Rumble(strong, weak, ms) => effects.rumble = Some(((strong >> 8) as u8, (weak >> 8) as u8, ms)),
                // the block's cue: the triggers shake under the fingers and the controller ticks, w/ the shine on screen
                Request::Cue => {
                    if self.autoblock {
                        log::info!("test: block cue at remaster frame {}, pressing A", remaster.frame);
                        self.auto_press = 3;
                    }
                    self.menu.get_or_insert_with(menu::Menu::new).cue = Some(Instant::now());
                    self.cue_until = frame + 20;
                    effects.triggers = Some(Trigger::Vibration { position: 0, amplitude: 8, frequency: 40 });
                    effects.rumble.get_or_insert((0, 90, 60));
                }
                Request::Toast(text) => {
                    log::info!("remaster: {text}");
                    self.menu.get_or_insert_with(menu::Menu::new).toast(text);
                }
                Request::Splash(png) => {
                    log::info!("remaster: {} picture", if png.as_ptr() == games::sticker_star::COUNTERED.as_ptr() { "Countered" } else { "Blocked" });
                    self.menu.get_or_insert_with(menu::Menu::new).splash = Some((png, Instant::now()));
                }
                Request::EnemyHp(enemies) if enemies.is_empty() => self.menu.get_or_insert_with(menu::Menu::new).enemy_hp = enemies,
                Request::EnemyHp(enemies) => {
                    let menu = self.menu.get_or_insert_with(menu::Menu::new);
                    let said: Vec<String> = enemies.iter().map(|enemy| format!("{}/{}", enemy.hp, enemy.max)).collect();
                    let before: Vec<String> = menu.enemy_hp.iter().map(|enemy| format!("{}/{}", enemy.hp, enemy.max)).collect();
                    if said != before {
                        log::info!("enemy HP: {}", said.join(" "));
                    }
                    menu.enemy_hp = enemies;
                }
                Request::Minimap(map) => self.menu.get_or_insert_with(menu::Menu::new).minimap = map,
                // the texture pack again, w/o what the remaster leaves out (the sticker pictures, what clashes w/ a mod pack)
                Request::Textures => {
                    if let Some(dir) = &self.pack_dir {
                        let left_out = (remaster.profile.textures_left_out)(remaster);
                        let pack = zakuro_gpu::pack::Pack::open_without(dir, left_out);
                        system.gpu.set_texture_pack(pack.map(std::sync::Arc::new));
                    }
                }
                Request::Restart(text) => log::info!("remaster: the game started over, {text}"),
                _ => {}
            }
        }
        let battle = remaster.facts.battle;
        self.frame_now = frame;
        if self.autofight {
            if battle != 0 {
                self.fight_next = frame + 600;
                self.fight_put = 0;
            } else if frame >= self.fight_next {
                self.fight_next = frame + 600;
                let map = self.menu.as_ref().and_then(|menu| menu.minimap.as_ref());
                if let Some(map) = map {
                    let (mx, mz) = (map.mario[0], map.mario[1]);
                    let nearest = map.icons.iter().filter(|icon| icon.group == 0 && !icon.done).min_by(|a, b| {
                        let d = |i: &&qol::remaster::MapIcon| (i.x - mx).hypot(i.depth - mz);
                        d(a).total_cmp(&d(b))
                    });
                    if let Some(icon) = nearest {
                        log::info!("test: autofight puts Mario on {} in {}", icon.name, map.room);
                        self.fight_at = [icon.x, icon.height, icon.depth];
                        self.fight_put = 3;
                    }
                }
            }
            if self.fight_put > 0 {
                self.fight_put -= 1;
                games::sticker_star::put_mario(system, self.fight_at);
            }
        }
        // frames a second for Show FPS, counted over a second
        self.fps_count += 1;
        let since = self.fps_since.get_or_insert_with(Instant::now).elapsed().as_secs_f32();
        if since >= 1.0 {
            self.menu.get_or_insert_with(menu::Menu::new).fps = Some(self.fps_count as f32 / since);
            self.fps_count = 0;
            self.fps_since = Some(Instant::now());
        }
        // the settings menu's Screens: one picked by hand, or Smart (the remaster's one-screen layout)
        let manual = zakuro_core::ps5::app("layout");
        if manual != 0 && manual != self.manual_shown {
            let layout = [ScreenLayout::Stacked, ScreenLayout::SideBySide, ScreenLayout::TopOnly, ScreenLayout::LargeTop][usize::from(manual - 1).min(3)];
            log::info!("screens: {layout:?}, picked in the settings");
            self.smart = smart_layout::Smart::default();
            zakuro_gpu::set_bottom_piece(None);
            zakuro_gpu::set_backdrop(false);
            zakuro_gpu::widescreen::set_aspect(0.0);
            self.view = Some((layout, ScreenOrientation::default(), zakuro_gpu::backend::TOP_WIDTH));
            self.smart_on = false;
        }
        if manual == 0 && self.manual_shown != 0 {
            // back to Smart: the console's screens till the smart layout picks again
            self.view = Some((ScreenLayout::default(), ScreenOrientation::default(), zakuro_gpu::backend::TOP_WIDTH));
        }
        self.manual_shown = manual;
        // the screens laid out by what the game shows, w/ the one-screen layout on; off, the console's two screens
        if frame % 6 == 0 && manual == 0 {
            let on = remaster.value("hud") == 1;
            if on {
                let peeking = self.peek_until.is_some_and(|until| Instant::now() < until);
                if let Some(view) = self.smart.update(smart_view(remaster, system, peeking, self.album_open.is_some())) {
                    log::info!("smart layout: {}", view.name);
                    zakuro_gpu::set_bottom_piece(view.piece);
                    zakuro_gpu::set_backdrop(view.backdrop);
                    zakuro_gpu::widescreen::set_aspect(if view.wide { WIDE / 240.0 } else { 0.0 });
                    let width = if view.wide { WIDE } else { zakuro_gpu::backend::TOP_WIDTH };
                    self.view = Some((view.layout, view.orientation.screen_orientation(), width));
                }
            } else if self.smart_on {
                log::info!("smart layout: off, the console's screens");
                self.smart = smart_layout::Smart::default();
                zakuro_gpu::set_bottom_piece(None);
                zakuro_gpu::set_backdrop(false);
                zakuro_gpu::widescreen::set_aspect(0.0);
                self.view = Some((ScreenLayout::default(), ScreenOrientation::default(), zakuro_gpu::backend::TOP_WIDTH));
            }
            self.smart_on = on;
        }
        if frame >= self.cue_until && effects.triggers.is_none() {
            // a battle's triggers push back a little, the field's are free
            effects.triggers = Some(match battle {
                0 => Trigger::Off,
                _ => Trigger::Feedback { position: 2, strength: 3 },
            });
        }
        if option_env!("ZAKURO_TEST_AUTOPLAY").is_some() {
            let now = Instant::now();
            let (since, last, longest, slow) = self.timing.get_or_insert((now, now, 0.0, 0));
            let took = (now - *last).as_secs_f32() * 1000.0;
            *last = now;
            *longest = longest.max(took);
            *slow += u32::from(took > 34.0);
            if frame % 600 == 0 {
                let seconds = (now - *since).as_secs_f32();
                log::info!("timing: 600 frames in {seconds:.2} s, {:.1} fps, longest {longest:.0} ms, {slow} over 34 ms, battle {battle}", 600.0 / seconds);
                self.timing = Some((now, now, 0.0, 0));
            }
        }
        // the light bar: Sticker Star's gold on the field, red in a battle, purple against a boss
        effects.light = Some(match battle {
            0 => [255, 170, 20],
            1 => [255, 40, 30],
            _ => [170, 40, 255],
        });
    }
}

/// the smart layout's view for now, the way the desktop app picks it w/ the remaster's one-screen layout
fn smart_view(remaster: &Remaster, system: &mut System, peeking: bool, album_open: bool) -> smart_layout::View {
    let modules: Vec<String> = system.cro.modules.iter().map(|module| module.name.clone()).collect();
    let modules: Vec<&str> = modules.iter().map(String::as_str).collect();
    let bottom = system.read_screen(zakuro_common::Screen::Bottom);
    let mut view = smart_layout::decide(&modules, &bottom, WIDE, false, false);
    // in battle the album sits as a panel along the top, and while Mario attacks the top screen's alone
    if remaster.facts.battle != 0 && view.name != "subtitles over the top screen" {
        view = if remaster.scratch.get("mario_attacking") == Some(&1) { smart_layout::top_alone() } else { smart_layout::battle_panel(WIDE) };
    }
    // the title and the file select: both screens, to pick a file
    if remaster.facts.music.contains("TITLE") {
        view = smart_layout::both_screens();
    } else if album_open && remaster.facts.battle == 0 && view.name != "subtitles over the top screen" {
        // the album or Paperize, opened while exploring: their bottom screen as a panel, big enough to pick stickers
        view = smart_layout::battle_panel(WIDE);
    } else if remaster.value("album_peek") == 1 && remaster.facts.battle == 0 && view.name == smart_layout::CORNER_NAME && !peeking {
        view = smart_layout::top_alone();
    }
    view
}

/// the mini map from the right stick, flicked one way and let back: up shows or hides the map, down its icon
/// list, left and right zoom out and in (the desktop app's, the 3DS game never reads that stick)
fn minimap_stick(remaster: &mut Remaster, menu: &mut menu::Menu, flicked: &mut bool, x: f32, y: f32) {
    if !remaster.profile.remaster.iter().any(|choice| choice.key == "minimap") {
        return;
    }
    if x.hypot(y) < 0.3 {
        *flicked = false;
        return;
    }
    if x.abs().max(y.abs()) < 0.75 || std::mem::replace(flicked, true) {
        return;
    }
    let on = remaster.value("minimap") != 0;
    let toast = if y.abs() > x.abs() && y > 0.0 {
        remaster.options.set("minimap", i64::from(!on));
        format!("Mini map {}", if on { "off" } else { "on" })
    } else if !on {
        "The mini map is off: right stick up turns it on".to_owned()
    } else if y.abs() > x.abs() {
        menu.legend = !menu.legend;
        return;
    } else {
        let zoom = (remaster.value("map_zoom") + if x > 0.0 { 1 } else { -1 }).clamp(0, 3);
        remaster.options.set("map_zoom", zoom);
        ["Mini map: whole room", "Mini map: 2x", "Mini map: 3x", "Mini map: 4x"][zoom as usize].to_owned()
    };
    remaster.options.save();
    menu.toast(toast);
}
