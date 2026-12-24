//! Zakuro's frontend, a window showing the game library or a game w/ a menu over it,
//! plus the loop that drives the emulated console one frame at a time

#[cfg(target_os = "android")]
mod android;
mod audio;
mod camera;
mod device_gyro;
mod cli;
mod gamepad;
mod gui;
mod hud;
mod input;
mod library;
mod menus;
mod microphone;
mod present;
mod pro_controller;
mod recompile;
mod report;
mod settings;
mod pad_panel;
mod games;
mod qol;
mod smart_layout;
mod touch_pad;
mod zig;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::event::{ElementState, KeyEvent, MouseButton, Touch, TouchPhase, WindowEvent};
#[cfg(not(target_os = "android"))]
use winit::event_loop::EventLoop;
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

use zakuro_common::Screen;
use zakuro_core::{loader, Config, FrameOutcome, System};
use zakuro_gpu::{layout, GpuScreen, Overlay, PresentError, RendererKind, ScreenImage};

use gui::Gui;
use input::Keyboard;
use library::Library;
use menus::{Action, Menus};
use present::Backend;
use recompile::{Job, Stage, Toolchain, Wanted};
use settings::{CameraSource, MicrophoneSource, Renderer, Screens, Settings};

pub use zakuro_core::memory::Memory;
pub use zakuro_core::recompiled::Linked;

use crate::settings::Orientation;

/// what a program built on Zakuro shows over its game, worked out from the game's memory,
/// a line kept in a corner and a notice shown for a moment
/// a recompiled game can show what the game keeps hidden this way (its alignment, a timer) w/o drawing into the game's own screens
pub trait GameOverlay {
    /// called after each frame the game runs, w/ its memory
    fn frame(&mut self, memory: &mut Memory) -> OverlayText;
}

/// what a GameOverlay shows after a frame
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct OverlayText {
    /// a line in the bottom right corner while it's some
    pub corner: Option<String>,
    /// a notice at the top for a moment, like a save state's
    pub notice: Option<String>,
}

/// runs the emulator like the command line says, on recompiled code linked into the program when there's some
pub fn run(linked: Option<Linked>) {
    run_with(linked, None)
}

/// runs the emulator in an Android app, whose activity started this thread for it
#[cfg(target_os = "android")]
pub fn run_android(app: winit::platform::android::activity::AndroidApp) -> ! {
    android::start(app);
    run_with(None, None);
    // winit makes one event loop a process, the app's next start needs a new one
    std::process::exit(0);
}

/// runs the emulator like run does, w/ an overlay over the game
pub fn run_with(linked: Option<Linked>, overlay: Option<Box<dyn GameOverlay>>) {
    report::init();

    // zakuro --recompile <rom> [update]: recompiles the game w/ the update given or the one beside it, then exits
    // zakuro --title-id <rom>: prints the game's title id, then exits
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 3 && args[1] == "--title-id" {
        std::process::exit(match zakuro_fs::Title::load(Path::new(&args[2])) {
            Ok(title) => {
                println!("{:016X}", title.program_id());
                0
            }
            Err(error) => {
                eprintln!("zakuro: the game can't be read, {error}");
                1
            }
        });
    }
    // zakuro --romfs-dump <rom> <folder>: a dev tool, writes the game's own RomFS out to look into, never to share
    if args.len() == 4 && args[1] == "--romfs-dump" {
        fn walk(title: &zakuro_fs::Title, fs: &zakuro_fs::romfs::RomFs, dir: &zakuro_fs::romfs::DirEntry, out: &Path) -> std::io::Result<usize> {
            std::fs::create_dir_all(out)?;
            let mut count = 0;
            for (_, file) in fs.files(dir) {
                let data = title.read_romfs(&file, 0, file.data_size as usize).unwrap_or_default();
                std::fs::write(out.join(&file.name), data)?;
                count += 1;
            }
            for (_, sub) in fs.subdirs(dir) {
                count += walk(title, fs, &sub, &out.join(&sub.name))?;
            }
            Ok(count)
        }
        let dump = |rom: &Path, out: &Path| -> Result<usize, String> {
            let title = zakuro_fs::Title::load(rom).map_err(|e| e.to_string())?;
            let fs = title.romfs.clone().ok_or("no romfs")?;
            let root = fs.root().map_err(|e| e.to_string())?;
            walk(&title, &fs, &root, out).map_err(|e| e.to_string())
        };
        std::process::exit(match dump(Path::new(&args[2]), Path::new(&args[3])) {
            Ok(count) => {
                println!("{count} files");
                0
            }
            Err(error) => {
                eprintln!("{error}");
                1
            }
        });
    }
    // --recompile <game> [update] [--download-compiler], RecompLauncher's setup step
    if args.get(1).is_some_and(|arg| arg == "--recompile") {
        let download = args.iter().any(|arg| arg == "--download-compiler");
        let files: Vec<&String> = args[2..].iter().filter(|arg| !arg.starts_with("--")).collect();
        let Some(rom) = files.first() else {
            eprintln!("zakuro: --recompile needs the game's file");
            std::process::exit(2);
        };
        std::process::exit(match recompile::now(Path::new(rom.as_str()), files.get(1).map(|update| Path::new(update.as_str())), download) {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("zakuro: recompiling failed, {error}");
                1
            }
        });
    }

    // zakuro --recompile-for-android <game> <folder> [--download-compiler]: the game's phone file, for the Android app
    if args.len() >= 4 && args[1] == "--recompile-for-android" {
        let download = args.iter().any(|arg| arg == "--download-compiler");
        std::process::exit(match recompile::for_android(Path::new(&args[2]), Path::new(&args[3]), download) {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("zakuro: making the phone file failed, {error}");
                1
            }
        });
    }

    let options = match cli::parse() {
        Ok(options) => options,
        Err(message) => {
            eprintln!("zakuro: {message}");
            std::process::exit(2);
        }
    };
    let mut settings = Settings::load();
    // the console's own number, made the first time and kept, it tells this one apart from others over local wireless
    if settings.console_id == 0 {
        use std::hash::{BuildHasher, Hasher};
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_nanos()));
        settings.console_id = hasher.finish() | 1;
        settings.save();
    }

    // a phone's app has a games folder of its own, and starts w/ what suits a small screen and a phone's speed
    #[cfg(target_os = "android")]
    if settings.games.is_none() {
        settings.games = Some(android::games_dir());
        settings.layout = Screens::TallTop;
        settings.resolution = 2;
        settings.save();
    }

    let data_dir = options.data.clone().map(PathBuf::from).or_else(default_data_dir);
    if let Some(dir) = &data_dir {
        report::to_file(dir);
        bring_saves(dir);
    }

    let mut app = App {
        keyboard: Keyboard::new(settings.keys.clone()),
        gamepads: gamepad::Gamepads::new(settings.pad.clone()),
        scale: options.scale.unwrap_or(settings.scale).max(1),
        layout: settings.layout,
        orientation: settings.orientation,
        top_shape: settings.top_shape,
        options,
        active: settings.clone(),
        settings,
        linked,
        overlay,
        overlay_corner: None,
        library: Library::new(data_dir.clone()),
        data_dir,
        game: None,
        menus: {
            let mut menus = Menus::default();
            menus.slot = 1;
            menus
        },
        jobs: Vec::new(),
        waiting: Vec::new(),
        download_compiler: false,
        gui: None,
        backend: None,
        window: None,
        audio: None,
        mouse_down: false,
        speed: 1,
        fast_text: false,
        talking: false,
        remaster: None,
        finger: None,
        fingers: Vec::new(),
        touch_pad: touch_pad::TouchPad::default(),
        touch_places: None,
        pad_used: false,
        suspended: false,
        tilting_from: None,
        device_gyro: None,
        cursor: (0.0, 0.0),
        last_title_update: Instant::now(),
        next_frame: Instant::now(),
        skipped: 0,
        shown: 0,
        spent: Spent::default(),
        paused: false,
        fast_forward_key: false,
        fast_forwarding: false,
        focused: true,
        next_shown: Instant::now(),
        stop: false,
        camera: None,
        microphone: None,
        blowing: std::sync::Arc::default(),
        room_server: None,
        room: None,
        dlp_guest: None,
        dlp_own: None,
        wireless_reboot: None,
        maximized_before_full_screen: false,
        inset: false,
        smart: smart_layout::Smart::default(),
        smart_next: None,
        bottom_off: false,
        right_stick_down: None,
        album_peek: None,
        start_held: 0,
        start_tap: 0,
        start_fast: false,
        pad_panel: pad_panel::PadPanel::default(),
        menu_held: zakuro_core::services::hid::PadState::empty(),
        panel_said: None,
        left: Vec::new(),
        context: pad_panel::Context::default(),
        resize_after_full_screen: false,
    };

    if let Some(frames) = app.options.headless {
        app.start();
        if let Some(game) = &mut app.game {
            run_headless(&mut game.system, frames, app.data_dir.as_deref());
        }
        // ZAKURO_PANEL=1 prints the controller menu's tabs as the app would show them, after ZAKURO_PANEL_PRESS=tab:row:step,... (tab by name)
        if std::env::var_os("ZAKURO_PANEL").is_some() {
            app.start_remaster();
            let mut pictures = 0;
            for press in std::env::var("ZAKURO_PANEL_PRESS").unwrap_or_default().split(',').filter(|press| !press.is_empty()) {
                let parts: Vec<&str> = press.split(':').collect();
                let tab = app.panel_tabs().into_iter().find(|tab| tab.name().eq_ignore_ascii_case(parts[0])).expect("a tab's name");
                let (row, step): (usize, i32) = (parts[1].parse().expect("a row"), parts.get(2).map_or(0, |step| step.parse().expect("a step")));
                if app.pad_panel.tab != tab || !app.pad_panel.open {
                    app.pad_panel.show();
                    app.pad_panel.tab = tab;
                }
                app.pad_panel.row = row;
                // :no or :yes answers a question (yes w/ how many: yes3)
                let answer = parts.get(3).copied().unwrap_or("");
                // ZAKURO_PANEL_PICTURES=<folder>: what the menu looks like after each press
                let picture = |app: &mut App, name: String| {
                    if let Some(folder) = std::env::var_os("ZAKURO_PANEL_PICTURES") {
                        if let Some(shown) = app.panel_shown() {
                            menus::picture((1280, 720), &Path::new(&folder).join(name), |ctx| app.pad_panel.draw(ctx, &shown));
                        }
                    }
                };
                app.panel_press(if step == 0 { pad_panel::Press::Pick(tab, row) } else { pad_panel::Press::Change(tab, row, step) });
                let name: String = press.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
                pictures += 1;
                picture(&mut app, format!("{pictures:02}_{name}.png"));
                if let Some(confirm) = app.pad_panel.confirm.take() {
                    println!("press {press} asks: {} (up to {})", confirm.question, confirm.most);
                    if let Some(count) = answer.strip_prefix("yes") {
                        app.panel_press(pad_panel::Press::Confirmed(confirm.act, count.parse().unwrap_or(1)));
                    }
                }
                let said = app.panel_said.take().or(app.menus.toast.take().map(|toast| (toast.0, toast.1)));
                println!("press {press}: {}", said.map_or(String::new(), |said| said.0));
                println!("  now in: {:?}", app.pad_panel.pages);
                for (index, row) in app.panel_rows(tab).into_iter().enumerate() {
                    println!("    {index} {}{}", row.label, row.value.map(|value| format!(": {value}")).unwrap_or_default());
                }
            }
            for tab in app.panel_tabs() {
                println!("== {}", tab.name());
                for row in app.panel_rows(tab) {
                    println!("  {}{}", row.label, row.value.map(|value| format!(": {value}")).unwrap_or_default());
                }
            }
            app.remaster = None;
        }
        if let Some(game) = &mut app.game {
            if let Some(file) = app.options.state_save.clone() {
                // written beside it first, so a state cut short never replaces a whole one
                let partial = PathBuf::from(format!("{file}.new"));
                let saved = game.system.save_state().and_then(|bytes| {
                    std::fs::write(&partial, &bytes).and_then(|()| std::fs::rename(&partial, &file)).map_err(|error| error.to_string())
                });
                match saved {
                    Ok(()) => println!("zakuro: state saved"),
                    Err(error) => {
                        eprintln!("zakuro: state not saved, {error}");
                        std::process::exit(3);
                    }
                }
            }
        }
        return;
    }

    if let Some(folder) = app.settings.games.clone() {
        app.library.scan(&folder);
    }
    app.audio = if app.options.mute {
        None
    } else {
        audio::Audio::open(zakuro_core::AUDIO_SAMPLE_RATE).inspect_err(|error| log::warn!("no sound, {error}")).ok()
    };
    app.apply_volume();

    #[cfg(target_os = "android")]
    let event_loop = android::event_loop().expect("create an event loop");
    #[cfg(not(target_os = "android"))]
    let event_loop = EventLoop::new().expect("create an event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    if let Err(error) = event_loop.run_app(&mut app) {
        eprintln!("zakuro: {error}");
    }
}

/// opens a folder in the system's file manager
fn show_folder(folder: &Path) {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    match std::process::Command::new(program).arg(folder).spawn() {
        // waited for so it leaves nothing behind when it closes (no zombies here)
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(error) => log::warn!("showing {}: {error}", folder.display()),
    }
}

/// the system's place for a program's data
fn default_data_dir() -> Option<PathBuf> {
    #[cfg(target_os = "android")]
    let dir = Some(android::data_dir());
    #[cfg(not(target_os = "android"))]
    let dir = {
        let var = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
        let dir = if cfg!(windows) {
            var("APPDATA")
        } else if cfg!(target_os = "macos") {
            var("HOME").map(|home| home.join("Library/Application Support"))
        } else {
            var("XDG_DATA_HOME").or_else(|| var("HOME").map(|home| home.join(".local/share")))
        };
        dir.map(|dir| dir.join("zakuro"))
    };
    dir
}

/// how long ago a state was saved, like a person would say it
fn ago(time: std::time::SystemTime) -> String {
    let seconds = time.elapsed().map_or(0, |elapsed| elapsed.as_secs());
    match seconds {
        0..60 => "saved just now".into(),
        60..120 => "saved a minute ago".into(),
        120..3600 => format!("saved {} minutes ago", seconds / 60),
        3600..7200 => "saved an hour ago".into(),
        7200..86400 => format!("saved {} hours ago", seconds / 3600),
        86400..172800 => "saved yesterday".into(),
        _ => format!("saved {} days ago", seconds / 86400),
    }
}

/// saves Zakuro kept in the cwd b4 it had a place for them, copied there the first time, the old ones stay as they were
fn bring_saves(data: &Path) {
    let (old, new) = (Path::new("user"), data.join("user"));
    if new.exists() || !old.is_dir() {
        return;
    }
    // a copy cut short is left under another name, and tried again
    let partial = data.join("user.copying");
    let copied = std::fs::remove_dir_all(&partial)
        .or_else(|error| if error.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(error) })
        .and_then(|()| copy_dir(old, &partial))
        .and_then(|()| std::fs::rename(&partial, &new));
    match copied {
        Ok(()) => log::info!("copied the saves in ./user to {}, the old ones stay as they were", new.display()),
        Err(error) => log::warn!("could not copy the saves in ./user to {}, {error}", new.display()),
    }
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

/// builds a System w/ no title loaded and both screens filled w/ a solid color,
/// to check the presentation path (framebuffer config => guest memory => window) apart from any title's boot
/// logic, and that the GPU starts, a packed release gets tried w/ it
fn paint_test_pattern(config: Config) -> System {
    use zakuro_core::memory::{MemoryRegion, MemoryState, Permission};

    let mut system = System::new(config);
    if system.config.hardware_renderer {
        match system.gpu.enable_hardware_renderer(system.config.resolution, system.config.device.clone(), None) {
            Ok(name) => log::info!("the 3D draws on {name}"),
            Err(error) => log::warn!("the 3D can't draw on the GPU, {error}"),
        }
    }

    // ABGR in memory for format 0 (Rgba8), red = 00 00 00 FF?
    let paint = |system: &mut System, screen: Screen, rgba: [u8; 4]| {
        let width = screen.width();
        let height = screen.height();
        let stride = height * 4;
        let size = stride * width;

        let block = system
            .memory
            .phys
            .allocate(MemoryRegion::Base, size)
            .expect("allocate test pattern framebuffer");

        let vaddr = zakuro_core::services::gsp::physical_to_virtual(system, block.addr);
        system.memory.map(
            vaddr,
            block.addr,
            size,
            Permission::READ | Permission::WRITE,
            MemoryState::Shared,
        );

        let mut pixel = [0u8; 4];
        pixel[3] = rgba[0]; // r
        pixel[2] = rgba[1]; // g
        pixel[1] = rgba[2]; // b
        pixel[0] = rgba[3]; // a
        let mut data = Vec::with_capacity(size as usize);
        for _ in 0..(size / 4) {
            data.extend_from_slice(&pixel);
        }
        system.memory.write_physical(block.addr, &data);

        let index = match screen {
            Screen::Top => 0,
            Screen::Bottom => 1,
        };
        system.set_framebuffer(index, 0, block.addr, block.addr, stride, 0);
    };

    paint(&mut system, Screen::Top, [220, 40, 40, 255]); // red
    paint(&mut system, Screen::Bottom, [40, 90, 220, 255]); // blue
    system
}

fn run_headless(system: &mut System, frames: u64, data_dir: Option<&Path>) {
    // for trying widescreen in a test: ZAKURO_ASPECT=<top width / height>, as the window sets it
    if let Some(aspect) = std::env::var("ZAKURO_ASPECT").ok().and_then(|text| text.parse::<f32>().ok()) {
        zakuro_gpu::widescreen::set_aspect(aspect);
    }
    pad_panel::add_known(system);
    let mut spot: Option<Result<Vec<u8>, String>> = None;
    let mut exported = String::new();
    let start = Instant::now();
    let mut outcome = FrameOutcome::Completed;
    let mut ran = 0;
    // ZAKURO_DUMP=dir writes both screens as PNGs every ZAKURO_DUMP_EVERY frames (300), and the modules loaded
    let dump = std::env::var_os("ZAKURO_DUMP").map(PathBuf::from);
    let every: u64 = std::env::var("ZAKURO_DUMP_EVERY").ok().and_then(|n| n.parse().ok()).unwrap_or(300);
    if let Some(dir) = &dump {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut modules_before = String::new();
    // ZAKURO_SMART=1 tells what the smart layout would show, and the dumps get a picture of it
    let smart_on = std::env::var_os("ZAKURO_SMART").is_some();
    let mut smart = smart_layout::Smart::default();
    let script = std::env::var_os("ZAKURO_SCRIPT").map(|path| headless_script(Path::new(&path))).unwrap_or_default();
    // ZAKURO_READS=1 prints the RomFS files the game reads, the first frame it reads each, w/ ZAKURO_READS=all every time it comes back to one
    let reads_mode = std::env::var("ZAKURO_READS").ok();
    let romfs_map = reads_mode.as_ref().and_then(|_| system.title.as_ref().map(qol::romfs_map::RomfsMap::new));
    let mut read_before: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut read_last: Vec<String> = Vec::new();
    // ZAKURO_QOL=1 runs the game's remaster (games/*.rs) as the app does, printing what it does;
    // ZAKURO_QOL_SET=key=value,... sets its options first, ZAKURO_QOL_MUSIC=frame:STRM_BGM_NAME,... makes up music the game starts
    let (time_remaster, mut remaster_time) = (std::env::var_os("ZAKURO_QOL_TIME").is_some(), (0.0f64, 0.0f64));
    let mut remaster = std::env::var_os("ZAKURO_QOL")
        .and_then(|_| games::profile(system.title.as_ref()?.program_id()))
        .map(|profile| qol::remaster::Remaster::new(profile, system, data_dir));
    // ZAKURO_QOL_LIST=file writes the game's achievement list for RecompLauncher's List Builder
    if let (Some(remaster), Some(file)) = (&remaster, std::env::var_os("ZAKURO_QOL_LIST")) {
        let profile = remaster.profile;
        let json = qol::achievements::Tracker::events_list_json(profile.achievements, profile.launcher_id, "3ds", &format!(">={}", profile.version));
        println!("achievement list to {}: {:?}", PathBuf::from(&file).display(), std::fs::write(&file, json));
    }
    if let (Some(remaster), Ok(sets)) = (&mut remaster, std::env::var("ZAKURO_QOL_SET")) {
        for set in sets.split(',').filter(|set| !set.is_empty()) {
            let (key, value) = set.split_once('=').expect("ZAKURO_QOL_SET is key=value,...");
            remaster.options.set(key, value.parse().expect("a whole number"));
        }
    }
    let fake_music: Vec<(u64, String)> = std::env::var("ZAKURO_QOL_MUSIC")
        .ok()
        .map(|list| list.split(',').filter_map(|at| at.split_once(':')).map(|(frame, name)| (frame.parse().expect("a frame"), name.to_owned())).collect())
        .unwrap_or_default();
    // ZAKURO_FAST_TEXT=1 presses A while people talk on the field, as the menu's fast text does
    let fast_text = std::env::var_os("ZAKURO_FAST_TEXT").is_some();
    let mut talking = false;
    for _ in 0..frames {
        let mut input = zakuro_core::services::hid::InputState::default();
        if fast_text {
            if ran % 3 == 0 {
                talking = match remaster.as_ref().and_then(|remaster| remaster.profile.talking) {
                    Some(talking) => talking(&system.read_screen(zakuro_common::Screen::Top)),
                    None => smart_layout::talking(&system.read_screen(zakuro_common::Screen::Bottom)),
                };
            }
            let context = pad_panel::Context::of(system);
            let in_battle = remaster.as_ref().is_some_and(|remaster| remaster.facts.battle != 0);
            if talking && context.gameplay && !context.battle && !in_battle && (ran + 1) % 8 < 2 {
                input.buttons |= zakuro_core::services::hid::PadState::A;
            }
        }
        for step in script.iter().filter(|step| ran >= step.0 && ran < step.0 + step.1) {
            input.buttons |= step.2;
            if step.3.is_some() {
                input.touch = step.3;
            }
            input.circle_x += step.4 .0;
            input.circle_y += step.4 .1;
        }
        if let Some(remaster) = remaster.as_mut() {
            (remaster.profile.input)(remaster, &mut input);
        }
        system.set_input(input);
        outcome = system.run_frame();
        // ZAKURO_RAW_AUDIO=file keeps what the game played, 16-bit stereo, to listen to or compare
        if let Some(path) = std::env::var_os("ZAKURO_RAW_AUDIO") {
            use std::io::Write;
            let sound = system.take_audio();
            if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
                let bytes: Vec<u8> = sound.iter().flat_map(|[left, right]| left.to_le_bytes().into_iter().chain(right.to_le_bytes())).collect();
                let _ = file.write_all(&bytes);
            }
        }
        ran += 1;
        if let Some(remaster) = &mut remaster {
            // a made-up piece plays till the next one starts, read every 26 frames as the game does
            if let Some((at, name)) = fake_music.iter().rev().find(|(at, _)| *at <= ran) {
                if (ran - at) % 26 == 0 && !name.is_empty() && name != "-" {
                    remaster.injected.push(format!("/sound/stream/{name}.bcstm"));
                }
            }
            let started = std::time::Instant::now();
            remaster.frame(system, ran);
            // ZAKURO_QOL_TIME=1: how long all of it takes
            if time_remaster {
                let took = started.elapsed().as_secs_f64() * 1000.0;
                remaster_time = (remaster_time.0 + took, if ran > 120 { remaster_time.1.max(took) } else { 0.0 });
                if ran % 600 == 0 {
                    println!("frame {ran}: all of the remaster {:.3} ms a frame, worst {:.2}", remaster_time.0 / 600.0, remaster_time.1);
                    remaster_time = (0.0, 0.0);
                }
            }
            let facts = &remaster.facts;
            if facts.music_started.is_some() || facts.won || facts.battle_left || facts.battle_done || facts.battle_started != 0 {
                println!(
                    "frame {ran}: qol music {} battle {}{}{}{}{}{}",
                    facts.music,
                    facts.battle,
                    if facts.battle_started != 0 { ", started" } else { "" },
                    if facts.won { if facts.won_boss { ", won a boss" } else { ", won" } } else { "" },
                    if facts.battle_left { ", left" } else { "" },
                    if facts.battle_done { ", done" } else { "" },
                    if facts.in_game { "" } else { ", not in a game" }
                );
            }
            for request in std::mem::take(&mut remaster.requests) {
                match request {
                    qol::remaster::Request::Toast(text) => println!("frame {ran}: qol toast: {text}"),
                    // headless runs stop there: the next run starts from the new save
                    qol::remaster::Request::Restart(text) => println!("frame {ran}: qol restart: {text}"),
                    qol::remaster::Request::Splash(png) => println!("frame {ran}: qol splash ({} bytes)", png.len()),
                    qol::remaster::Request::Rumble(strong, weak, ms) => println!("frame {ran}: qol rumble {strong} {weak} {ms}ms"),
                    qol::remaster::Request::Textures => println!("frame {ran}: qol texture pack again"),
                    qol::remaster::Request::Cue => println!("frame {ran}: qol cue"),
                    qol::remaster::Request::EnemyHp(enemies) => {
                        if let Ok(folder) = std::env::var("ZAKURO_MAP_DUMP") {
                            menus::enemy_hp_picture(&enemies, (1280, 720), &Path::new(&folder).join(format!("{ran:06}_hp.png")));
                        }
                        let shown: Vec<String> = enemies.iter().map(|enemy| format!("{}{}/{}", if enemy.picked { "*" } else { "" }, enemy.hp, enemy.max)).collect();
                        println!("frame {ran}: qol enemy hp {}", shown.join(" "));
                    }
                    qol::remaster::Request::MinimapDebug(lines) => {
                        if let Some(lines) = lines {
                            println!("frame {ran}: qol minimap debug: {}", lines.join(" | "));
                        }
                    }
                    qol::remaster::Request::Minimap(map) => {
                        // ZAKURO_MAP_DUMP=folder: the map as a picture, every ZAKURO_DUMP_EVERY frames
                        if let (Ok(folder), Some(map)) = (std::env::var("ZAKURO_MAP_DUMP"), &map) {
                            let every = std::env::var("ZAKURO_DUMP_EVERY").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(60).max(1);
                            if ran % every == 0 {
                                let _ = std::fs::create_dir_all(&folder);
                                menus::minimap_picture(map, false, (1280, 720), &std::path::Path::new(&folder).join(format!("{ran:06}_map.png")));
                            }
                        }
                        if ran % 60 == 0 {
                            // ZAKURO_MAP_ENEMIES=1: who's in the room to fight, and where
                            if let (Some(_), Some(map)) = (std::env::var_os("ZAKURO_MAP_ENEMIES"), &map) {
                                let enemies: Vec<String> = map.icons.iter().filter(|icon| icon.group == 0).map(|icon| format!("{}@{:.0},{:.0},{:.0}", icon.name.replace(' ', "_"), icon.x, icon.height, icon.depth)).collect();
                                println!("frame {ran}: enemies {}", enemies.join(" "));
                            }
                            match map {
                                Some(map) => println!("frame {ran}: qol minimap {} {} points, mario {:.0} {:.0}, {} floor pieces, {} icons", map.room, map.trail.len(), map.mario[0], map.mario[1], map.floor.len(), map.icons.len()),
                                None => println!("frame {ran}: qol minimap hidden"),
                            }
                        }
                    }
                    qol::remaster::Request::SaveState { path, label, .. } => {
                        let saved = system.save_state().and_then(|bytes| {
                            std::fs::create_dir_all(path.parent().expect("a folder")).map_err(|error| error.to_string())?;
                            std::fs::write(&path, bytes).map_err(|error| error.to_string())
                        });
                        println!("frame {ran}: qol save state {label} to {} {:?}", path.display(), saved);
                    }
                }
            }
        }
        if let Some(map) = &romfs_map {
            let names = map.take(&mut system.services.fs.romfs_reads);
            let all = reads_mode.as_deref() == Some("all");
            if reads_mode.as_deref() == Some("every") && !names.is_empty() {
                println!("frame {ran}: read {}", names.join(" "));
            }
            let new: Vec<&String> = names.iter().filter(|name| if all { !read_last.contains(name) } else { !read_before.contains(*name) }).collect();
            if !new.is_empty() {
                println!("frame {ran}: reads {}", new.iter().map(|name| name.as_str()).collect::<Vec<_>>().join(" "));
            }
            read_before.extend(names.iter().cloned());
            if !names.is_empty() {
                read_last = names;
            }
        }
        let context = pad_panel::Context::of(system);
        pad_panel::gate(system, context);
        // ZAKURO_EXPORTS=file writes every loaded module's exported symbols, when the modules change
        let names: String = system.cro.modules.iter().map(|module| module.name.as_str()).collect::<Vec<_>>().join(",");
        if names != exported {
            exported = names;
            if let Ok(file) = std::env::var("ZAKURO_EXPORTS") {
                use std::io::Write as _;
                if let Ok(mut out) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
                    let _ = writeln!(out, "# frame {ran}");
                    let mut all: Vec<(String, u32, String)> = Vec::new();
                    for module in &system.cro.modules {
                        all.extend(module.exports.iter().map(|(name, &addr)| (module.name.clone(), addr, name.clone())));
                    }
                    all.sort_by_key(|entry| entry.1);
                    for (module, addr, name) in all {
                        let _ = writeln!(out, "{addr:08X} {module} {name}");
                    }
                }
            }
        }
        // ZAKURO_MEMDUMP=frame:addr:len:file;... writes memory to files at given frames, a frame of 0 means every ZAKURO_DUMP_EVERY
        // ZAKURO_QOL_ENTRANCE=<frame>: "Stuck? Back to the room's entrance" picked then
        if let (Some(remaster), Some(_)) = (&mut remaster, std::env::var("ZAKURO_QOL_ENTRANCE").ok().filter(|at| at.parse() == Ok(ran))) {
            let said = (remaster.profile.ask)(remaster, system, qol::remaster::Ask::Entrance);
            println!("frame {ran}: entrance: {said}");
        }
        if let Ok(dumps) = std::env::var("ZAKURO_MEMDUMP") {
            for spec in dumps.split(';') {
                let parts: Vec<&str> = spec.split(':').collect();
                let [at, addr, len, file] = parts[..] else { continue };
                let (Ok(at), Ok(addr), Ok(len)) = (at.parse::<u64>(), u32::from_str_radix(addr, 16), u32::from_str_radix(len, 16)) else { continue };
                if at == ran || (at == 0 && ran % every == 0) {
                    let mut raw = vec![0u8; len as usize];
                    system.memory.read_bytes(addr, &mut raw);
                    let file = if at == 0 { file.replace("{}", &format!("{ran:06}")) } else { file.to_owned() };
                    let _ = std::fs::write(&file, &raw);
                }
            }
        }
        // ZAKURO_SAVE_STATE=frame:file saves a state, ZAKURO_LOAD_STATE=file starts from one at the first frame
        if let Some((at, file)) = std::env::var("ZAKURO_SAVE_STATE").ok().and_then(|v| {
            let (a, b) = v.split_once(':')?;
            Some((a.parse::<u64>().ok()?, b.to_owned()))
        }) {
            if ran == at {
                match system.save_state() {
                    Ok(bytes) => {
                        let _ = std::fs::write(&file, bytes);
                        println!("frame {ran}: state saved to {file}");
                    }
                    Err(error) => println!("frame {ran}: state not saved, {error}"),
                }
            }
        }
        if ran == 1 {
            if let Ok(file) = std::env::var("ZAKURO_LOAD_STATE") {
                match std::fs::read(&file).map_err(|e| e.to_string()).and_then(|bytes| system.load_state(&bytes).map_err(|e| e.to_string())) {
                    Ok(()) => println!("frame {ran}: state loaded from {file}"),
                    Err(error) => println!("frame {ran}: state not loaded, {error}"),
                }
            }
        }
        // ZAKURO_POKE=frame@addr>off:hexbytes;... writes bytes, addr chains like ZAKURO_PEEK's
        if let Ok(pokes) = std::env::var("ZAKURO_POKE") {
            for poke in pokes.split(';') {
                let Some((at, rest)) = poke.split_once('@') else { continue };
                let Some((chain, bytes)) = rest.split_once(':') else { continue };
                if at.parse::<u64>().ok() != Some(ran) {
                    continue;
                }
                let mut steps = chain.split('>');
                let Ok(mut addr) = u32::from_str_radix(steps.next().unwrap_or(""), 16) else { continue };
                for step in steps {
                    let mut word = [0u8; 4];
                    system.memory.read_bytes(addr, &mut word);
                    addr = u32::from_le_bytes(word).wrapping_add(u32::from_str_radix(step, 16).unwrap_or(0));
                }
                let data: Vec<u8> = (0..bytes.len() / 2).filter_map(|i| u8::from_str_radix(&bytes[i * 2..i * 2 + 2], 16).ok()).collect();
                system.memory.write_bytes(addr, &data);
                println!("frame {ran}: poked {} bytes at {addr:08X}", data.len());
            }
        }
        // ZAKURO_VCALL=frame:slot:arg:arg:arg calls a FieldSystem virtual function
        if let Ok(spec) = std::env::var("ZAKURO_VCALL") {
            let parts: Vec<u32> = spec.split(':').filter_map(|part| u32::from_str_radix(part.trim_start_matches("0x"), 16).ok()).collect();
            if parts.len() >= 2 && u64::from(parts[0]) == ran {
                println!("frame {ran}: field slot {} {:X?}: {:X?}", parts[1], &parts[2..], pad_panel::call_field(system, parts[1], &parts[2..]));
            }
        }
        // ZAKURO_SPOT=frame:index jumps to a test spot the way the menu does
        if let Some((at, index)) = std::env::var("ZAKURO_SPOT").ok().and_then(|v| {
            let (a, b) = v.split_once(':')?;
            Some((a.parse::<u64>().ok()?, b.parse::<usize>().ok()?))
        }) {
            if ran == at {
                let id = system.title.as_ref().map_or(0, |title| title.program_id());
                if let Some(spot) = pad_panel::test_spots(id).get(index) {
                    println!("frame {ran}: test spot {}: {:?}", spot.name, pad_panel::go(system, spot));
                }
            }
        }
        // ZAKURO_GIANT=frame:number starts a giant battle from the field
        if let Some((at, number)) = std::env::var("ZAKURO_GIANT").ok().and_then(|v| {
            let (a, b) = v.split_once(':')?;
            Some((a.parse::<u64>().ok()?, b.parse::<u32>().ok()?))
        }) {
            if ran == at {
                println!("frame {ran}: giant battle {number}: {:?}", pad_panel::start_giant_battle(system, number));
            }
        }
        // ZAKURO_SPOT_TEST=save,load saves a test spot at one frame and goes back to it at the other
        if let Some((save_at, load_at)) = std::env::var("ZAKURO_SPOT_TEST").ok().and_then(|test| {
            let (a, b) = test.split_once(',')?;
            Some((a.parse::<u64>().ok()?, b.parse::<u64>().ok()?))
        }) {
            if ran == save_at {
                spot = Some(system.save_state());
                println!("frame {ran}: spot saved at {} ({})", pad_panel::place(system), if spot.as_ref().is_some_and(Result::is_ok) { "ok" } else { "FAILED" });
            }
            if ran == load_at {
                match spot.take() {
                    Some(Ok(bytes)) => match system.load_state(&bytes) {
                        Ok(()) => println!("frame {ran}: went back to the spot, now at {}", pad_panel::place(system)),
                        Err(error) => println!("frame {ran}: going back FAILED, {error}"),
                    },
                    other => println!("frame {ran}: no spot to go back to {:?}", other.map(|r| r.map(|b| b.len()))),
                }
            }
        }
        let modules = system.cro.modules.iter().map(|module| module.name.as_str()).collect::<Vec<_>>().join(",");
        if modules != modules_before {
            println!("frame {ran}: modules [{modules}]");
            modules_before = modules;
        }
        if smart_on && ran % 6 == 0 {
            let names: Vec<&str> = modules_before.split(',').collect();
            let bottom = system.read_screen(zakuro_common::Screen::Bottom);
            if let Some(view) = smart.update(smart_layout::decide(&names, &bottom, 240.0 * 16.0 / 9.0, false, false)) {
                println!("frame {ran}: smart layout: {}", view.name);
            }
        }
        if let (Some(dir), Some(view)) = (dump.as_ref().filter(|_| ran % every == 0 && smart_on), smart.shown) {
            // the top screen at 16:9 w/ the piece over it, like the window shows it
            let (top, bottom) = (system.read_screen(zakuro_common::Screen::Top), system.read_screen(zakuro_common::Screen::Bottom));
            let (width, height) = (427u32, 240u32);
            let mut shown = vec![0u8; (width * height * 4) as usize];
            for y in 0..height {
                for x in 0..width {
                    let (u, v) = ((x as f32 + 0.5) / width as f32, (y as f32 + 0.5) / height as f32);
                    let mut pixel = { let at = (((v * 240.0) as usize) * 400 + (u * 400.0) as usize) * 4; [top[at], top[at + 1], top[at + 2]] };
                    if let (zakuro_gpu::ScreenLayout::TopWithPiece, Some(piece)) = (view.layout, view.piece) {
                        let [tx, ty, tw, th] = piece.to;
                        if u >= tx && u < tx + tw && v >= ty && v < ty + th {
                            let (bu, bv) = (piece.from[0] + (u - tx) / tw * piece.from[2], piece.from[1] + (v - ty) / th * piece.from[3]);
                            let at = (((bv * 240.0) as usize).min(239) * 320 + ((bu * 320.0) as usize).min(319)) * 4;
                            pixel = [bottom[at], bottom[at + 1], bottom[at + 2]];
                        }
                    }
                    let at = ((y * width + x) * 4) as usize;
                    shown[at..at + 4].copy_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
                }
            }
            let path = dir.join(format!("{ran:06}_view.png"));
            let _ = image::save_buffer(&path, &shown, width, height, image::ExtendedColorType::Rgba8);
        }
        // ZAKURO_PEEK=addr:bytes,... prints memory every ZAKURO_DUMP_EVERY frames
        if let Some(peek) = std::env::var("ZAKURO_PEEK").ok().filter(|_| ran % every == 0) {
            let mut line = format!("frame {ran}: peek");
            for spot in peek.split(',') {
                let (addr, len) = spot.split_once(':').unwrap_or((spot, "4"));
                // a>b>c follows pointers: the word at a, plus b, the word there, plus c
                let mut steps = addr.split('>');
                let Ok(mut at) = u32::from_str_radix(steps.next().unwrap_or("").trim_start_matches("0x"), 16) else { continue };
                for step in steps {
                    let mut word = [0u8; 4];
                    system.memory.read_bytes(at, &mut word);
                    at = u32::from_le_bytes(word).wrapping_add(u32::from_str_radix(step, 16).unwrap_or(0));
                }
                let (Ok(addr), Ok(len)) = (Ok::<u32, ()>(at), len.parse::<u32>()) else { continue };
                let mut raw = vec![0u8; len as usize];
                system.memory.read_bytes(addr, &mut raw);
                let bytes: Vec<String> = raw.iter().map(|byte| format!("{byte:02X}")).collect();
                line += &format!(" {addr:08X}=[{}]", bytes.join(" "));
            }
            println!("{line}");
        }
        if let Some(dir) = dump.as_ref().filter(|_| ran % every == 0) {
            for (screen, name) in [(zakuro_common::Screen::Top, "top"), (zakuro_common::Screen::Bottom, "bottom")] {
                let pixels = system.read_screen(screen);
                let path = dir.join(format!("{ran:06}_{name}.png"));
                if let Err(error) = image::save_buffer(&path, &pixels, screen.width(), screen.height(), image::ExtendedColorType::Rgba8) {
                    eprintln!("could not write {}, {error}", path.display());
                }
            }
        }
        if outcome != FrameOutcome::Completed {
            break;
        }
    }
    if let Some(remaster) = &mut remaster {
        remaster.keep();
    }
    let elapsed = start.elapsed();
    println!("{outcome:?} after {ran} frames in {elapsed:.2?}");
    println!(
        "{:.1} MIPS, {}",
        system.cpu.cycles as f64 / elapsed.as_secs_f64() / 1e6,
        system.status_line()
    );
    if !system.fatal_errors.is_empty() {
        println!("fatal errors: {}", system.fatal_errors.join("; "));
    }
    for (thread, pc, hits) in system.hot_spots(10) {
        println!("  hot {thread:<8} 0x{pc:08X} {hits}");
    }
}

/// a headless run's inputs, a line each: <frame> <frames held> <what>, what being buttons joined by +
/// (A B X Y L R START SELECT UP DOWN LEFT RIGHT), "touch <x> <y>" or "stick <x> <y>", # starts a comment
/// "repeat <every> <times>" after a line repeats it
fn headless_script(path: &Path) -> Vec<(u64, u64, zakuro_core::services::hid::PadState, Option<(u16, u16)>, (f32, f32))> {
    use zakuro_core::services::hid::PadState;
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| panic!("the script {} can't be read, {error}", path.display()));
    let mut steps = Vec::new();
    for line in text.lines() {
        let words: Vec<&str> = line.split('#').next().unwrap_or("").split_whitespace().collect();
        if words.is_empty() {
            continue;
        }
        if words[0] == "repeat" {
            let (every, times): (u64, u64) = (words[1].parse().unwrap(), words[2].parse().unwrap());
            let last = *steps.last().expect("repeat after a step");
            for n in 1..=times {
                let mut step: (u64, u64, PadState, Option<(u16, u16)>, (f32, f32)) = last;
                step.0 += every * n;
                steps.push(step);
            }
            continue;
        }
        let (frame, held): (u64, u64) = (words[0].parse().expect("a frame"), words[1].parse().expect("frames held"));
        let mut step = (frame, held, PadState::empty(), None, (0.0, 0.0));
        match words[2] {
            "touch" => step.3 = Some((words[3].parse().unwrap(), words[4].parse().unwrap())),
            "stick" => step.4 = (words[3].parse().unwrap(), words[4].parse().unwrap()),
            buttons => {
                for button in buttons.split('+') {
                    step.2 |= PadState::from_name(&button.to_uppercase()).unwrap_or_else(|| panic!("no button {button}"));
                }
            }
        }
        steps.push(step);
    }
    steps
}

/// a game being played
struct Running {
    system: System,
    path: PathBuf,
    name: String,
    /// the inputs written down, ZAKURO_RECORD=file, for playing the run back
    recorder: Option<zakuro_core::replay::Recorder>,
    /// the inputs a recording wrote down, ZAKURO_REPLAY=file,
    /// played back in place of the keyboard's and the controllers', and the frames run
    replay: Option<zakuro_core::replay::Replay>,
    frame: u64,
    /// frames run since counting_since, for the frame rate
    frames: u32,
    counting_since: Instant,
    fps: f32,
}

impl Running {
    fn new(system: System, path: PathBuf, name: String) -> Running {
        Running {
            system,
            path,
            name,
            recorder: None,
            replay: None,
            frame: 0,
            frames: 0,
            counting_since: Instant::now(),
            fps: 0.0,
        }
    }

    fn count_frame(&mut self) {
        self.frames += 1;
        let elapsed = self.counting_since.elapsed();
        if elapsed >= Duration::from_millis(500) {
            self.fps = self.frames as f32 / elapsed.as_secs_f32();
            self.frames = 0;
            self.counting_since = Instant::now();
        }
    }
}

/// how long the album shows after a tap or SELECT, when the remaster hides it while exploring
const ALBUM_PEEK: Duration = Duration::from_secs(4);
/// START held this many frames (a third of a second) is the remaster's speed-up, a shorter press goes to the game
const START_HOLD: u32 = 20;
/// for this many frames
const START_TAP: u32 = 6;

/// a frame of the remaster's START, down or not: what the game gets, and whether a short press just ended.
/// held counts the frames it's been down, tap the frames of a press still to give the game
fn hold_start(held: &mut u32, tap: &mut u32, down: bool) -> (bool, bool) {
    let mut tapped = false;
    if down {
        *held += 1;
    } else if *held > 0 {
        if *held < START_HOLD {
            *tap = START_TAP;
            tapped = true;
        }
        *held = 0;
    }
    let pressed = *tap > 0;
    *tap = tap.saturating_sub(1);
    (pressed, tapped)
}

struct App {
    options: cli::Options,
    /// the settings as the user left them, those get saved
    settings: Settings,
    /// the settings in force, what the running game has of its own over the general ones, which is all there is w/o a game
    active: Settings,
    /// the computer's own gyroscope, opened the first time a game wants it
    device_gyro: Option<device_gyro::DeviceGyro>,
    linked: Option<Linked>,
    /// what the program built on Zakuro shows over the game, and the line it keeps in the corner now
    overlay: Option<Box<dyn GameOverlay>>,
    overlay_corner: Option<String>,
    data_dir: Option<PathBuf>,
    game: Option<Running>,
    library: Library,
    menus: Menus,
    jobs: Vec<Job>,
    /// the games waiting for their turn to recompile, the next one first
    waiting: Vec<Wanted>,
    /// the player said yes to downloading a compiler for the next recompile
    download_compiler: bool,
    gui: Option<Gui>,
    // backend must be declared (and so dropped) b4 window, Rust drops struct fields in declaration order,
    // and the GL surface's Drop calls eglDestroySurface,
    // which on Wayland does a protocol round trip against the window's wl_surface
    backend: Option<Backend>,
    window: Option<Window>,
    keyboard: Keyboard,
    gamepads: gamepad::Gamepads,
    audio: Option<audio::Audio>,
    /// the window's size, times the console's
    scale: u32,
    /// how the screens are arranged
    layout: Screens,
    orientation: Orientation,
    /// how wide the top screen shows
    top_shape: settings::TopShape,
    /// the left button is down, and where the pointer is, in window pixels
    mouse_down: bool,
    /// the game's speed picked in the controller's menu, 1, 2 or 4 times
    speed: u32,
    /// presses A for the player and hurries along while people talk on the field
    fast_text: bool,
    /// someone talking, as the bottom screen last looked
    talking: bool,
    /// the running game's remaster (games/*.rs), for a game that has one
    remaster: Option<qol::remaster::Remaster>,
    /// the finger touching the screen, a touch screen's own id for it
    finger: Option<u64>,
    /// what each finger that's down does, from where it came down
    fingers: Vec<(u64, Finger)>,
    /// the buttons drawn on a touch screen, and where they are while they show
    touch_pad: touch_pad::TouchPad,
    touch_places: Option<touch_pad::Places>,
    /// a controller was used after the last touch, which hides them
    pad_used: bool,
    /// an Android app that isn't in front: nothing runs or shows
    suspended: bool,
    /// where the pointer was when the right button went down, it tilts the console while held
    tilting_from: Option<(f32, f32)>,
    cursor: (f32, f32),
    last_title_update: Instant,
    /// when the next frame is due
    /// frames run to a schedule instead of one after another,
    /// so a slow one gets made up by the ones after it and the sound (made as the console runs) keeps up
    next_frame: Instant,
    /// frames in a row not shown while catching up
    skipped: u32,
    /// frames shown since the title was last updated
    shown: u32,
    /// how long emulating and showing frames took since the title was last updated, for the frame rate's log
    spent: Spent,
    /// stopped w/ F1, w/o the menu
    paused: bool,
    /// Tab is held down, for fast forward
    fast_forward_key: bool,
    /// whether the window is in front, for --focus-pad
    focused: bool,
    /// the game runs as fast as it can, its sound left out
    fast_forwarding: bool,
    /// when fast forward shows its next frame, on a grid at the console's frame rate
    next_shown: Instant,
    stop: bool,
    /// what the running game's cameras were given to see, to give them another only when the settings change it
    camera: Option<(CameraSource, Option<PathBuf>)>,
    /// what the running game's mic was given to hear, same way
    microphone: Option<MicrophoneSource>,
    /// set while the blowing key is held, the mic hears it
    blowing: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// the room this program holds open, and the one it's in
    room_server: Option<zakuro_core::room::Server>,
    room: Option<zakuro_core::room::Connection>,
    /// Download Play as a guest, while in a room w/ no game running
    dlp_guest: Option<zakuro_core::download_play::Guest>,
    /// the player's own copy of the child joined for, played instead of one sent
    dlp_own: Option<PathBuf>,
    /// the network the next game joins as it starts, the host's of a Download Play child
    wireless_reboot: Option<[u8; 16]>,
    /// the window was maximized when it went full screen, leaving full screen brings that back
    maximized_before_full_screen: bool,
    /// the bottom screen shown small over the top one's corner, the right stick's click turning it on and off
    inset: bool,
    /// the smart layout's view, and one to put to use after the frame
    smart: smart_layout::Smart,
    smart_next: Option<smart_layout::View>,
    /// the smart layout's bottom screen turned off, by holding the right stick in, and when it went down
    bottom_off: bool,
    right_stick_down: Option<Instant>,
    /// the remaster's album while exploring, shown till then after a tap or SELECT
    album_peek: Option<Instant>,
    /// the remaster's START: frames it's been held (kept from the game), a short press given to the game after,
    /// and held long enough, 4 times the speed
    start_held: u32,
    start_tap: u32,
    start_fast: bool,
    /// the controller's menu, the left stick clicked opens it: cheats, and test spots
    pad_panel: pad_panel::PadPanel,
    /// the buttons held since the controller's menu closed
    menu_held: zakuro_core::services::hid::PadState,
    /// what the controller's menu just did, and when
    panel_said: Option<(String, Instant)>,
    /// the page of what's still to find, counted when it's opened
    left: Vec<qol::remaster::Left>,
    /// what the game's doing, by its modules, updated every few frames
    context: pad_panel::Context,
    /// the layout or the scale changed while the window was full screen, which kept its size,
    /// so leaving full screen fits the window to them
    resize_after_full_screen: bool,
}

/// how long each step of the loop took, its mean and its longest
#[derive(Default)]
struct Spent {
    emulating: Times,
    showing: Times,
}

#[derive(Default)]
struct Times {
    total: Duration,
    longest: Duration,
    count: u32,
}

impl Times {
    fn add(&mut self, time: Duration) {
        self.total += time;
        self.longest = self.longest.max(time);
        self.count += 1;
    }
}

impl std::fmt::Display for Times {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mean = self.total.as_secs_f64() * 1e3 / self.count.max(1) as f64;
        write!(f, "{mean:.1} ms, at most {:.1}", self.longest.as_secs_f64() * 1e3)
    }
}

/// one 3DS frame, about 16.71 ms
const FRAME_TIME: Duration =
    Duration::from_nanos(zakuro_core::CYCLES_PER_FRAME * 1_000_000_000 / zakuro_core::kernel::thread::CPU_CLOCK_HZ);
/// how far behind the schedule may fall b4 it starts over instead of running fast to catch up, after a pause say
const CATCH_UP_LIMIT: Duration = Duration::from_millis(200);
/// frames that may go unshown in a row while catching up
const MAX_SKIPPED: u32 = 4;

/// does a frame go unshown, the game running behind the schedule w/ a presenter that waits for the display,
/// and fewer than MAX_SKIPPED unshown b4 it
fn skips_showing(playing: bool, behind: bool, waits: bool, skipped: u32) -> bool {
    playing && behind && waits && skipped < MAX_SKIPPED
}

/// what the player is told when the 3D can't be drawn on the GPU
#[cfg(target_os = "android")]
const GPU_FALLBACK: &str = "This phone's graphics chip or its driver can't draw the game's 3D, so the processor draws it, much slower. \
A system update may bring a newer driver. zakuro.log says what's missing: please report it with your phone's model.";
#[cfg(not(target_os = "android"))]
const GPU_FALLBACK: &str = "The 3D can't be drawn on the GPU, as Vulkan isn't working on this computer, so it's drawn in software. \
Games run much slower that way, and texture packs are left out. Updating the graphics driver usually fixes it; the log says \
what went wrong. To draw in software without this message, turn off \"Draw the 3D on the GPU\" in Settings, Graphics.";

/// what a finger on a touch screen does
#[derive(Debug, Clone, Copy, PartialEq)]
enum Finger {
    /// holds a button or the circle pad
    Pad,
    /// in the controller's menu, where it came down, how far down it dragged the selection so far and whether it did
    Panel { start: (f32, f32), from: f32, dragged: bool },
    /// the bottom screen or the menus
    Rest,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if std::mem::take(&mut self.suspended) {
            event_loop.set_control_flow(ControlFlow::Poll);
            self.next_frame = Instant::now();
        }
        if let (Some(window), Some(backend)) = (&self.window, &mut self.backend) {
            // an Android app back in front has its window again, w/ a new surface
            if cfg!(target_os = "android") {
                if let Err(error) = backend.resume(window) {
                    log::error!("the window's surface didn't come back, {error}");
                    event_loop.exit();
                }
            }
            return;
        }

        let size = self.window_size();
        let mut attributes = Window::default_attributes().with_title("Zakuro").with_inner_size(size);
        if let Some((x, y)) = self.options.at {
            attributes = attributes.with_position(winit::dpi::PhysicalPosition::new(x, y));
        }
        let renderer = self.options.renderer.unwrap_or(match self.settings.renderer {
            Renderer::Vulkan => RendererKind::Vulkan,
            Renderer::OpenGl => RendererKind::OpenGl,
        });

        let backend = Backend::create(event_loop, attributes.clone(), renderer).or_else(|error| {
            if renderer != RendererKind::Vulkan {
                return Err(error);
            }
            // a machine w/o a working Vulkan driver still gets a window
            log::warn!("could not start the Vulkan backend, {error}, presenting with OpenGL instead");
            Backend::create(event_loop, attributes, RendererKind::OpenGl)
        });
        match backend {
            Ok((window, mut backend)) => {
                log::info!("presenting with the {} backend", backend.name());
                backend.set_layout(self.screens());
                backend.set_orientation(self.orientation.screen_orientation());
                backend.set_top_width(self.active.top_shape.width());
                backend.set_scaling(self.active.filter.screens(), self.active.integer_scale);
                backend.set_stereo(self.active.stereo());
                self.gui = Some(Gui::new(&window));
                self.window = Some(window);
                self.backend = Some(backend);
                if self.options.fullscreen {
                    self.toggle_fullscreen();
                }
                // the game the command line names starts on the device the presenter may lend the renderer, once there's one
                self.start();
            }
            Err(error) => {
                eprintln!("zakuro: could not start the {renderer:?} backend: {error}");
                event_loop.exit();
            }
        }
    }

    /// an Android app that's left loses its window, and waits till it's back
    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        if !cfg!(target_os = "android") {
            return;
        }
        log::info!("the app isn't in front anymore, the game waits");
        self.suspended = true;
        self.fingers.clear();
        self.touch_pad.release();
        self.finger = None;
        self.mouse_down = false;
        self.keyboard.release();
        self.keyboard.touch(None);
        if let Some(audio) = &self.audio {
            audio.hold();
        }
        if !self.backend.as_mut().is_some_and(Backend::suspend) {
            // made again w/ the window
            self.gui = None;
            self.backend = None;
            self.window = None;
        }
        event_loop.set_control_flow(ControlFlow::Wait);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let WindowEvent::Touch(Touch { phase, location, id, .. }) = event {
            return self.finger_event(phase, id, (location.x as f32, location.y as f32));
        }
        // Tab is fast forward while a game runs, not a key for moving the UI's focus around
        let (tab, repeat) = match &event {
            WindowEvent::KeyboardInput { event, .. } => (event.physical_key == PhysicalKey::Code(KeyCode::Tab), event.repeat),
            _ => (false, false),
        };
        let in_game = self.game.as_ref().is_some_and(|game| game.system.keyboard_request().is_none())
            && !self.menus.over_game();
        // a Tab held down keeps repeating over a message too
        let withheld = tab && (in_game || (repeat && self.game.is_some()));
        let consumed = match (&mut self.gui, &self.window) {
            (Some(gui), Some(window)) if !withheld => gui.event(window, &event),
            _ => false,
        };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            // keys let go while another window has the keyboard never come
            WindowEvent::Focused(true) => self.focused = true,
            WindowEvent::Focused(false) => {
                self.focused = false;
                self.fast_forward_key = false;
                self.blow(false);
                self.keyboard.release();
            }
            WindowEvent::Resized(size) => {
                if let Some(backend) = &mut self.backend {
                    backend.resize(size.width, size.height);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => self.key(event, consumed),
            WindowEvent::MouseInput { state, button, .. } => {
                if button == MouseButton::Left {
                    self.mouse_down = state == ElementState::Pressed && !self.pointer_taken(consumed);
                    if self.mouse_down {
                        self.peek_album();
                    }
                    self.touch();
                }
                if button == MouseButton::Right {
                    let pressed = state == ElementState::Pressed && !self.pointer_taken(consumed);
                    self.tilting_from = pressed.then_some(self.cursor);
                    self.tilt();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x as f32, position.y as f32);
                self.touch();
                self.tilt();
            }
            WindowEvent::RedrawRequested => self.step(event_loop),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(window) = self.window.as_ref().filter(|_| !self.suspended) {
            window.request_redraw();
        }
    }
}

/// the fingers, and what else an Android app's told
impl App {
    /// do the buttons on the touch screen show at all now, if not for a menu over them
    fn touch_shown(&self) -> bool {
        match self.settings.touch.show {
            touch_pad::Show::On => true,
            touch_pad::Show::Off => false,
            touch_pad::Show::Auto => cfg!(target_os = "android") && !self.pad_used,
        }
    }

    /// where they go this frame, and the part of the window that leaves the screens
    fn place_touch_pad(&mut self) {
        let Some(window) = &self.window else { return };
        let size = window.inner_size();
        let (width, height) = (size.width.max(1) as f32, size.height.max(1) as f32);
        let upright = self.upright();
        zakuro_gpu::set_area(if upright { [0.0, 0.0, 1.0, touch_pad::upright_part(width, height)] } else { [0.0, 0.0, 1.0, 1.0] });
        let screens = self.screens();
        if self.layout == Screens::TallTop && self.view().is_none() {
            if let Some(backend) = &mut self.backend {
                // it depends on how the phone's held
                backend.set_layout(screens);
            }
        }
        let typing = self.game.as_ref().is_some_and(|game| game.system.keyboard_request().is_some());
        let touched = self.touch_shown();
        self.pad_panel.touch = touched;
        if !touched {
            self.menus.minimap_edge = None;
        }
        if !touched || self.game.is_none() || self.menus.over_game() || self.pad_panel.open || typing || self.menus.message.is_some() {
            if self.touch_places.take().is_some() {
                self.touch_pad.release();
                self.fingers.retain(|(_, finger)| *finger != Finger::Pad);
            }
            return;
        }
        let (top, bottom) = layout(size.width, size.height, screens, self.shown_orientation().screen_orientation(), self.shown_top_width(), self.active.integer_scale);
        let map = self.remaster.as_ref().is_some_and(|remaster| remaster.profile.remaster.iter().any(|choice| choice.key == "minimap"));
        self.menus.minimap_edge = top.filter(|_| !upright).map(|top| (top.x + top.width) / width);
        self.touch_places = Some(touch_pad::Places::new(width, height, bottom, &self.settings.touch, map));
    }

    /// is the window a phone's held upright, w/ the touch controls under the screens
    fn upright(&self) -> bool {
        let upright = self.window.as_ref().is_some_and(|window| window.inner_size().height > window.inner_size().width);
        upright && self.touch_shown() && self.game.is_some()
    }

    /// a finger came down, moved or left: the controls have it, the controller's menu, or else it's a pointer,
    /// which touches the bottom screen like the left button does, the first one down counts
    fn finger_event(&mut self, phase: TouchPhase, id: u64, position: (f32, f32)) {
        let place = self.fingers.iter().position(|(finger, _)| *finger == id);
        let finger = match (phase, place) {
            (TouchPhase::Started, place) => {
                if let Some(place) = place {
                    self.fingers.remove(place);
                }
                self.pad_used = false;
                let panel = self.pad_panel.open && !self.menus.over_game();
                let mut finger = if panel { Finger::Panel { start: position, from: position.1, dragged: false } } else { Finger::Rest };
                if let (false, Some(places)) = (panel, &self.touch_places) {
                    match self.touch_pad.event(phase, id, [position.0, position.1], places, &self.settings.touch) {
                        touch_pad::Took::No => {}
                        touch_pad::Took::Yes => finger = Finger::Pad,
                        touch_pad::Took::Pressed(control) => {
                            finger = Finger::Pad;
                            self.control_pressed(control);
                        }
                    }
                }
                self.fingers.push((id, finger));
                finger
            }
            (_, Some(place)) => self.fingers[place].1,
            // it came down before a menu opened or closed
            (_, None) => return,
        };
        let lifted = matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled);
        if lifted {
            self.fingers.retain(|(finger, _)| *finger != id);
        }
        match finger {
            Finger::Pad if phase == TouchPhase::Started => {}
            Finger::Pad => {
                if let Some(places) = &self.touch_places {
                    if let touch_pad::Took::Pressed(control) = self.touch_pad.event(phase, id, [position.0, position.1], places, &self.settings.touch) {
                        self.control_pressed(control);
                    }
                }
            }
            Finger::Panel { start, from, dragged } => {
                let points = self.gui.as_ref().map_or(1.0, |gui| gui.ctx.pixels_per_point());
                let still = (position.0 - start.0).hypot(position.1 - start.1) < 10.0 * points;
                let dragged = dragged || !still;
                if dragged && self.pad_panel.confirm.is_none() {
                    self.pad_panel.dragged.set(self.pad_panel.dragged.get() + (position.1 - from) / points);
                    if let Some((_, finger)) = self.fingers.iter_mut().find(|(finger, _)| *finger == id) {
                        *finger = Finger::Panel { start, from: position.1, dragged };
                    }
                }
                if phase == TouchPhase::Ended && !dragged {
                    self.tap_panel(position);
                }
            }
            Finger::Rest => {
                let event = WindowEvent::Touch(Touch {
                    device_id: winit::event::DeviceId::dummy(),
                    phase,
                    location: winit::dpi::PhysicalPosition::new(f64::from(position.0), f64::from(position.1)),
                    force: None,
                    id,
                });
                let consumed = match (&mut self.gui, &self.window) {
                    (Some(gui), Some(window)) => gui.event(window, &event),
                    _ => false,
                };
                match phase {
                    TouchPhase::Started if self.finger.is_none() => {
                        self.finger = Some(id);
                        self.cursor = position;
                        self.mouse_down = !self.pointer_taken(consumed);
                        if self.mouse_down {
                            self.peek_album();
                        }
                        self.touch();
                    }
                    TouchPhase::Moved if self.finger == Some(id) => {
                        self.cursor = position;
                        self.touch();
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled if self.finger == Some(id) => {
                        self.finger = None;
                        self.cursor = position;
                        self.mouse_down = false;
                        self.touch();
                    }
                    _ => {}
                }
            }
        }
    }

    /// what of the controller's menu is at a point of the window
    fn panel_tap(&self, (x, y): (f32, f32)) -> pad_panel::Tap {
        let points = self.gui.as_ref().map_or(1.0, |gui| gui.ctx.pixels_per_point());
        self.pad_panel.tap(egui::pos2(x / points, y / points))
    }

    /// a tap in the controller's menu: a row is picked, a tab opened, a question answered
    fn tap_panel(&mut self, position: (f32, f32)) {
        use gilrs::Button;
        use pad_panel::Tap;
        match self.panel_tap(position) {
            Tap::Row(row) => {
                self.pad_panel.row = row;
                self.panel_button(Button::South);
            }
            Tap::Step(row, step) => {
                self.pad_panel.row = row;
                self.panel_button(if step > 0 { Button::DPadRight } else { Button::DPadLeft });
            }
            Tap::Tab(tab) => self.pad_panel.open_tab(tab),
            Tap::Back => self.panel_button(Button::East),
            Tap::Close | Tap::Outside => self.pad_panel.open = false,
            Tap::Yes => self.panel_button(Button::South),
            Tap::No => self.panel_button(Button::East),
            Tap::More(step) => self.panel_button(if step > 0 { Button::DPadRight } else { Button::DPadLeft }),
            Tap::Nothing => {}
        }
    }

    /// a controller's button for its menu
    fn panel_button(&mut self, button: gilrs::Button) {
        let (rows, tabs) = (self.panel_rows(self.pad_panel.tab).len(), self.panel_tabs());
        if let Some(press) = self.pad_panel.button(button, rows, &tabs) {
            self.panel_press(press);
        }
    }

    /// one of the touch controls was pressed: the game sees its buttons held, the rest happens here
    fn control_pressed(&mut self, control: touch_pad::Control) {
        use gilrs::Button;
        use touch_pad::Control;
        use zakuro_core::services::hid::PadState;
        #[cfg(target_os = "android")]
        if self.settings.touch.buzz {
            android::buzz(12);
        }
        match control {
            Control::Menu if self.pad_panel.open => self.pad_panel.open = false,
            // before the game's going, its own menu (reset, the library, settings) is what there is
            Control::Menu if !self.context.gameplay => self.menus.menu_open = true,
            Control::Menu => self.open_panel(),
            Control::Map => self.toggle_map(),
            Control::Button(button, _) if self.pad_panel.open => {
                let button = [
                    (PadState::A, Button::South),
                    (PadState::B, Button::East),
                    (PadState::L, Button::LeftTrigger),
                    (PadState::R, Button::RightTrigger),
                    (PadState::START, Button::Start),
                ]
                .into_iter()
                .find_map(|(console, own)| (console == button).then_some(own));
                if let Some(button) = button {
                    self.panel_button(button);
                }
            }
            _ => {}
        }
    }

    fn open_panel(&mut self) {
        self.pad_panel.show();
        let tabs = self.panel_tabs();
        if !tabs.contains(&self.pad_panel.tab) {
            self.pad_panel.tab = tabs[0];
        }
        self.keyboard.release();
    }

    /// shows or hides the mini map, when the game has one
    fn toggle_map(&mut self) {
        let Some(remaster) = self.remaster.as_mut().filter(|remaster| remaster.profile.remaster.iter().any(|choice| choice.key == "minimap")) else { return };
        let on = remaster.value("minimap") == 0;
        remaster.options.set("minimap", i64::from(on));
        remaster.options.save();
        self.menus.toast = Some((format!("Mini map {}", if on { "on" } else { "off" }), Instant::now()));
    }

    /// what the app's activity said since the last frame
    #[cfg(target_os = "android")]
    fn android_events(&mut self) {
        use android::{Event, For};
        if android::take_pad_used() {
            self.pad_used = true;
        }
        for event in android::events() {
            match event {
                Event::Touch(phase, id, [x, y]) => self.finger_event(phase, id, (x, y)),
                Event::Back => self.back(),
                Event::Copying(part) => self.menus.message = Some(format!("Copying the file… {:.0}%", part * 100.0)),
                Event::NotPicked(error) => self.menus.message = error,
                Event::Picked(For::Game, _) => {
                    self.menus.message = None;
                    self.settings.games = Some(android::games_dir());
                    self.settings.save();
                    self.library.scan(&android::games_dir());
                }
                Event::Picked(For::Code, path) => {
                    self.menus.message = Some(match self.take_code(&path) {
                        Ok(name) => format!("{name} is set up and runs at full speed now."),
                        Err(error) => {
                            let _ = std::fs::remove_file(&path);
                            error
                        }
                    })
                }
                Event::Picked(For::Background, path) => {
                    self.menus.message = None;
                    self.settings.background = Some(path);
                    self.settings.save();
                }
                Event::Picked(For::Camera, path) => {
                    self.menus.message = None;
                    self.settings.camera = CameraSource::Picture;
                    self.settings.camera_picture = Some(path);
                    self.apply_settings();
                }
            }
        }
    }

    /// puts a game's recompiled code where it's loaded from, and says which game's it is
    #[cfg(target_os = "android")]
    fn take_code(&mut self, path: &Path) -> Result<String, String> {
        if !android::is_our_code(path) {
            return Err("That isn't a phone file. Make one from your game on a computer (the guide is in the project's README), it ends in .so.".to_owned());
        }
        // it's named after its game
        let named = path.file_stem().and_then(|name| u64::from_str_radix(name.to_str()?.get(..16)?, 16).ok());
        let known = |id: &u64| self.library.games.iter().any(|game| game.program_id == *id);
        let id = match (named.filter(known), &self.library.games[..]) {
            (Some(id), _) => id,
            (None, [only]) if named.is_none() => only.program_id,
            (None, []) => return Err("Add your game first, then its phone file.".to_owned()),
            _ => return Err("That phone file is for another game, or its name was changed. It should start with the game's number, like 00040000000A5F00.so.".to_owned()),
        };
        let name = self.library.games.iter().find(|game| game.program_id == id).map_or_else(|| "The game".to_owned(), |game| game.name.clone());
        let to = zakuro_core::recompiled::place(id).ok_or("There's no folder for it on this phone.")?;
        std::fs::rename(path, &to).map_err(|error| format!("It can't be put in its place: {error}"))?;
        self.library.recompiled(id);
        log::info!("the code for {id:016X} is in {}", to.display());
        Ok(name)
    }

    /// Android's Back button: a step back in what's open, the game's menu when nothing is
    #[cfg(target_os = "android")]
    fn back(&mut self) {
        if self.menus.message.take().is_some() {
            return;
        }
        if self.menus.settings_open || self.menus.game_settings.is_some() {
            self.menus.settings_open = false;
            self.menus.game_settings = None;
        } else if self.menus.multiplayer_open || self.menus.cheats_open {
            self.menus.multiplayer_open = false;
            self.menus.cheats_open = false;
        } else if self.pad_panel.open {
            self.panel_button(gilrs::Button::East);
        } else if self.game.is_some() {
            self.menus.menu_open = !self.menus.menu_open;
            self.keyboard.release();
        } else {
            android::leave();
        }
    }
}

impl App {
    /// the id of the running game, none w/o one or w/ the test pattern
    fn program_id(&self) -> Option<u64> {
        Some(self.game.as_ref()?.system.title.as_ref()?.program_id())
    }

    /// the console's settings for a game, from the command line and the settings it plays w/
    fn config(&self, settings: &Settings) -> Config {
        let interpret = self.options.interpreter || !settings.recompiled;
        Config {
            new3ds: self.options.new3ds,
            data_dir: self.data_dir.clone(),
            language: settings.language.code(),
            recompiled: self.options.recompiled.clone().filter(|_| !interpret).map(Into::into),
            linked: self.linked.filter(|_| !interpret),
            find_recompiled: !interpret,
            hardware_renderer: self.options.hardware_rasterizer.unwrap_or(settings.hardware_rasterizer),
            texture_packs: settings.texture_packs,
            romfs_mods: settings.romfs_mods,
            interpolate: settings.frame_interpolation,
            enhancements: settings
                .enhancements
                .iter()
                .filter_map(|(id, names)| Some((u64::from_str_radix(id, 16).ok()?, names.clone())))
                .collect(),
            resolution: settings.resolution,
            device: self.backend.as_ref().and_then(Backend::shared_device),
            username: self.nickname(),
            console_id: settings.console_id,
            slider_3d: settings.slider_3d(),
            ..Config::default()
        }
    }

    /// starts what the command line asks for, the test pattern or a game
    fn start(&mut self) {
        if self.options.test_pattern {
            // the test pattern has no CPU program to run, paused keeps just presenting what's there
            let system = paint_test_pattern(self.config(&self.settings));
            self.game = Some(Running::new(system, PathBuf::new(), "test pattern".to_owned()));
            self.paused = true;
        } else if let Some(rom) = self.options.rom.clone() {
            if let Err(error) = self.play(Path::new(&rom)) {
                eprintln!("zakuro: {error}");
                std::process::exit(1);
            }
            if let (Some(file), Some(game)) = (self.options.state_load.clone(), &mut self.game) {
                // a state that doesn't load leaves the game booting as usual
                match std::fs::read(&file).map_err(|error| error.to_string()).and_then(|bytes| game.system.load_state(&bytes)) {
                    Ok(()) => println!("zakuro: state loaded"),
                    Err(error) => println!("zakuro: state not loaded, {error}"),
                }
            }
        }
        if self.options.profile {
            if let Some(game) = &mut self.game {
                game.system.enable_profiler();
            }
        }
    }

    /// starts the game at path in place of any other, w/ what it has of its own in the settings
    fn play(&mut self, path: &Path) -> Result<(), String> {
        // the old game and what it holds on the GPU go first, its sound too, and the overlay's line about it
        self.remaster = None;
        self.menus.minimap = None;
        self.menus.minimap_debug = None;
        self.game = None;
        self.overlay_corner = None;
        if let Some(audio) = &self.audio {
            audio.clear();
        }
        // a Download Play guest goes with the game
        self.dlp_guest = None;
        // one from the command line isn't in the library (or not yet),
        // and a Download Play child listed apart from its game is there w/ no id
        let known = self.library.games.iter().find(|game| game.path == path && game.problem.is_none()).map(|game| game.program_id);
        let program_id = known.or_else(|| Some(zakuro_fs::Title::load(path).ok()?.program_id()));
        self.active = self.settings.for_game(program_id);
        self.apply_widescreen();
        // the smart layout starts over w/ each game
        self.smart = smart_layout::Smart::default();
        self.smart_next = None;
        self.pad_panel = pad_panel::PadPanel::default();
        self.context = pad_panel::Context::default();
        zakuro_gpu::set_bottom_piece(None);
        zakuro_gpu::set_backdrop(false);
        let started = self.start_game(path);
        if started.is_ok() {
            self.start_remaster();
        }
        if started.is_err() {
            self.active = self.settings.clone();
            self.apply_widescreen();
        }
        self.apply_layout();
        started
    }

    /// loads the game at path, the settings in force are for it
    fn start_game(&mut self, path: &Path) -> Result<(), String> {
        let mut config = self.config(&self.active);
        config.wireless_reboot = self.wireless_reboot.take();
        // the update, DLC and Download Play child found w/ the game in the library
        if let Some(game) = self.library.games.iter().find(|game| game.path == path) {
            config.update = game.update.as_ref().map(|update| update.path.clone());
            config.dlc = game.dlc.iter().map(|dlc| dlc.path.clone()).collect();
            config.dlp_child = game.dlp_child.as_ref().map(|child| child.path.clone());
        } else if let Some((update, dlc, dlp_child)) = library::addons_beside(path) {
            // one from the command line starts b4 the library's scan is in, or isn't in its folder, what's next to it goes w/ it
            config.update = update.map(|update| update.path);
            config.dlc = dlc.into_iter().map(|dlc| dlc.path).collect();
            config.dlp_child = dlp_child.map(|child| child.path);
        }
        // an update named on the command line, wherever it is
        if let Some(update) = &self.options.update {
            config.update = Some(PathBuf::from(update));
        }
        // a recording starts the clock at a known time, for playing it back
        let record = std::env::var_os("ZAKURO_RECORD").map(PathBuf::from);
        let clock = zakuro_core::memory::config::host_clock();
        if record.is_some() {
            config.clock = Some(clock);
        }
        // and plays back from the clock it was made at
        let replay = match std::env::var_os("ZAKURO_REPLAY").map(PathBuf::from) {
            Some(file) => {
                let replay = zakuro_core::replay::Replay::open(&file).map_err(|error| format!("could not read {}, {error}", file.display()))?;
                log::info!("playing back the inputs in {}", file.display());
                config.clock = Some(replay.clock());
                Some(replay)
            }
            None => None,
        };
        let system = loader::load(path, config).map_err(|error| format!("could not open {}, {error}", path.display()))?;
        let outdated = system.recompiled.as_ref().is_some_and(|code| code.outdated());
        // the settings ask for the 3D on the GPU but Vulkan didn't start, only the log said so while the game ran slow
        let in_software = system.config.hardware_renderer && !system.gpu.draws_on_gpu();
        let name = self
            .library
            .games
            .iter()
            .find(|game| game.path == path)
            .map(|game| game.name.clone())
            .or_else(|| Some(library::Smdh::parse(system.title.as_ref()?.exefs_file("icon")?)?.name).filter(|name| !name.is_empty()))
            .or_else(|| path.file_stem().map(|stem| stem.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let mut system = system;
        pad_panel::add_known(&mut system);
        let mut game = Running::new(system, path.to_owned(), name);
        game.replay = replay;
        if let Some(record) = record {
            match zakuro_core::replay::Recorder::create(&record, clock) {
                Ok(recorder) => {
                    log::info!("recording the inputs to {}", record.display());
                    game.recorder = Some(recorder);
                }
                Err(error) => log::warn!("could not record to {}, {error}", record.display()),
            }
        }
        // both can be true, and the GPU's is what explains a slow game
        let notes: Vec<String> = [
            in_software.then(|| GPU_FALLBACK.to_owned()),
            outdated.then(|| {
                format!(
                    "{} was recompiled by an older version of Zakuro. Recompile it again from the library to get the newest improvements.",
                    game.name
                )
            }),
        ]
        .into_iter()
        .flatten()
        .collect();
        if !notes.is_empty() {
            self.menus.message = Some(notes.join("\n\n"));
        }
        self.game = Some(game);
        // the new game's cameras see what the settings say, and it plays in the room the player's in
        self.camera = None;
        self.apply_camera();
        self.microphone = None;
        self.apply_microphone();
        self.link_room();
        // nothing left open holds the game back
        self.menus.menu_open = false;
        self.menus.settings_open = false;
        self.menus.game_settings = None;
        self.keyboard.release();
        self.paused = false;
        self.next_frame = Instant::now();
        Ok(())
    }

    fn back_to_library(&mut self) {
        self.remaster = None;
        self.menus.minimap = None;
        self.menus.minimap_debug = None;
        self.game = None;
        self.overlay_corner = None;
        if let Some(room) = &self.room {
            room.playing("");
        }
        if let Some(audio) = &self.audio {
            audio.clear();
        }
        self.menus.menu_open = false;
        self.keyboard.release();
        // what the game had of its own goes w/ it
        self.active = self.settings.clone();
        self.apply_widescreen();
        self.apply_layout();
    }

    /// arranges the screens another way, for the running game alone when it has an arrangement of its own
    fn set_layout(&mut self, layout: Screens) {
        let own = self.program_id().and_then(|id| self.settings.per_game.get_mut(&settings::game_key(id)));
        match own.filter(|own| own.layout.is_some()) {
            Some(own) => own.layout = Some(layout),
            None => self.settings.layout = layout,
        }
        self.settings.save();
        self.active = self.settings.for_game(self.program_id());
        self.apply_widescreen();
        self.apply_layout();
    }

    fn key(&mut self, event: KeyEvent, consumed: bool) {
        let pressed = event.state == ElementState::Pressed;
        let PhysicalKey::Code(code) = event.physical_key else { return };
        // Escape leaves a controller binding waiting for a button as it was
        if pressed && code == KeyCode::Escape && self.menus.rebinding_pad.take().is_some() {
            return;
        }
        // a binding waiting for a key takes it, Escape leaves it as it was
        if let (true, Some(index)) = (pressed, self.menus.rebinding) {
            self.menus.rebinding = None;
            if code != KeyCode::Escape {
                if let Some((_, key)) = self.settings.keys.all_mut().into_iter().nth(index) {
                    *key = code;
                }
                self.apply_settings();
            }
            return;
        }
        if code == KeyCode::Tab && !event.repeat && !self.settings.keys.binds(KeyCode::Tab) {
            // fast forward while it's held
            self.fast_forward_key = pressed && self.game.is_some();
        }
        // the controller's menu from the keyboard: F2 opens it, arrows move and change, Enter picks, Q and E change tabs, Esc or F2 closes
        if pressed && self.pad_panel.open && !self.menus.over_game() {
            let button = match code {
                KeyCode::ArrowUp => Some(gilrs::Button::DPadUp),
                KeyCode::ArrowDown => Some(gilrs::Button::DPadDown),
                KeyCode::ArrowLeft => Some(gilrs::Button::DPadLeft),
                KeyCode::ArrowRight => Some(gilrs::Button::DPadRight),
                // once a press: held down, Enter would answer the question it asks
                _ if event.repeat => None,
                KeyCode::Enter | KeyCode::Space => Some(gilrs::Button::South),
                KeyCode::KeyQ | KeyCode::PageUp => Some(gilrs::Button::LeftTrigger),
                KeyCode::KeyE | KeyCode::PageDown => Some(gilrs::Button::RightTrigger),
                KeyCode::Escape | KeyCode::Backspace => Some(gilrs::Button::East),
                KeyCode::F2 => Some(gilrs::Button::Start),
                _ => None,
            };
            if let Some(button) = button {
                self.panel_button(button);
            }
            return;
        }
        // the mini map: M shows or hides it, N its icon list (when the keys aren't bound to the game)
        if pressed && !event.repeat && matches!(code, KeyCode::KeyM | KeyCode::KeyN) && self.game.is_some() && !self.menus.over_game() && !self.settings.keys.binds(code) {
            if let Some(remaster) = self.remaster.as_mut().filter(|remaster| remaster.profile.remaster.iter().any(|choice| choice.key == "minimap")) {
                if code == KeyCode::KeyM {
                    self.toggle_map();
                } else {
                    self.menus.minimap_legend = !self.menus.minimap_legend;
                    if self.menus.minimap_legend && remaster.value("minimap") == 0 {
                        self.menus.toast = Some(("The mini map is off: M turns it on".to_owned(), Instant::now()));
                    }
                }
                return;
            }
        }
        if pressed && !event.repeat && code == KeyCode::F2 && self.game.is_some() && !self.menus.over_game() && !self.settings.keys.binds(KeyCode::F2) {
            self.open_panel();
            return;
        }
        if pressed && !event.repeat {
            match code {
                KeyCode::Escape if self.game.is_some() => {
                    self.menus.menu_open = !self.menus.menu_open;
                    self.keyboard.release();
                    return;
                }
                KeyCode::F1 => {
                    self.paused = !self.paused;
                    log::info!("{}", if self.paused { "paused" } else { "resumed" });
                }
                KeyCode::F9 => self.set_layout(self.active.layout.next()),
                KeyCode::F10 if self.active.layout.other_screen() != self.active.layout => self.set_layout(self.active.layout.other_screen()),
                KeyCode::F11 => self.toggle_fullscreen(),
                KeyCode::F5 if self.game.is_some() => self.save_state(),
                KeyCode::F8 if self.game.is_some() => self.load_state(),
                KeyCode::F7 if self.game.is_some() => {
                    let name = zakuro_core::services::hid::cycle_gyroscope_signs();
                    log::info!("{name}");
                }
                _ => {}
            }
        }
        let to_game = self.game.is_some()
            && !self.menus.over_game()
            && !consumed
            && !self.gui.as_ref().is_some_and(Gui::wants_keyboard);
        // blowing into the mic while M is held
        if code == KeyCode::KeyM && !event.repeat && !self.settings.keys.binds(KeyCode::KeyM) && (to_game || !pressed) {
            self.blow(pressed);
        }
        // letting go always gets thru, so no button stays held
        if to_game || !pressed {
            self.keyboard.key(event.physical_key, pressed);
        }
    }

    /// takes in the controllers' buttons, a binding waiting for one takes it, and Home opens and closes the menu over the game
    fn poll_gamepads(&mut self) {
        // the smart layout's right stick: a click shows both screens, holding it in half a second turns the bottom one off or on
        if let Some(down) = self.right_stick_down {
            let held = self.gamepads.holding(gilrs::Button::RightThumb);
            if held && down.elapsed() >= Duration::from_millis(500) {
                self.right_stick_down = None;
                self.bottom_off = !self.bottom_off;
                self.menus.toast = Some((format!("Bottom screen {}", if self.bottom_off { "off" } else { "on" }), Instant::now()));
                log::info!("the smart layout's bottom screen is {}", if self.bottom_off { "off" } else { "on" });
            } else if !held {
                self.right_stick_down = None;
                self.inset = !self.inset;
                self.menus.toast = Some((if self.inset { "Both screens" } else { "Screens follow the game" }.to_owned(), Instant::now()));
            }
        }
        for button in self.gamepads.poll() {
            // the left stick clicked opens the controller's menu during gameplay, and closes it
            // (X held did, but the game holds X for Paperize)
            if button == gilrs::Button::LeftThumb && self.game.is_some() && self.menus.rebinding_pad.is_none() && !self.menus.over_game() {
                if self.pad_panel.open {
                    self.pad_panel.open = false;
                } else if self.context.gameplay {
                    self.open_panel();
                } else {
                    self.menus.toast = Some(("Cheats open during gameplay".to_owned(), Instant::now()));
                }
                continue;
            }
            if self.pad_panel.open && self.menus.rebinding_pad.is_none() && button != gilrs::Button::Mode {
                self.panel_button(button);
                continue;
            }
            if let Some(index) = self.menus.rebinding_pad.take() {
                if let Some((_, bound)) = self.settings.pad.all_mut().into_iter().nth(index) {
                    *bound = button;
                }
                self.apply_settings();
            } else if button == gilrs::Button::RightThumb && self.game.is_some() && self.active.smart_layout {
                // a click or a hold, told apart when it's let go or held long enough
                self.right_stick_down = Some(Instant::now());
            } else if button == gilrs::Button::RightThumb && self.game.is_some() && self.layout == Screens::TopOnly {
                self.inset = !self.inset;
                log::info!("the bottom screen's corner picture is {}", if self.inset { "on" } else { "off" });
                let screens = self.screens();
                if let Some(backend) = &mut self.backend {
                    backend.set_layout(screens);
                }
            } else if button == gilrs::Button::Mode && self.game.is_some() {
                self.menus.menu_open = !self.menus.menu_open;
                self.keyboard.release();
            }
        }
    }

    /// how the screens are arranged now, the top screen alone getting the bottom one in its corner when that's on
    fn screens(&self) -> zakuro_gpu::ScreenLayout {
        if let Some(view) = self.view() {
            view.layout
        } else if self.inset && self.layout == Screens::TopOnly {
            zakuro_gpu::ScreenLayout::TopWithInset
        } else if self.layout == Screens::TallTop && self.upright() {
            // there's no room beside the bottom screen to keep free
            zakuro_gpu::ScreenLayout::Stacked
        } else {
            self.layout.screens()
        }
    }

    /// is the pointer busy w/ something other than the game
    fn pointer_taken(&self, consumed: bool) -> bool {
        consumed || self.game.is_none() || self.menus.menu_open || self.gui.as_ref().is_some_and(Gui::wants_pointer)
    }

    /// touches the bottom screen while the button is down over it
    fn touch(&mut self) {
        let Some(window) = &self.window else { return };
        let size = window.inner_size();
        let orientation = self.shown_orientation();
        let (_, bottom) = layout(size.width, size.height, self.screens(), orientation.screen_orientation(), self.shown_top_width(), self.active.integer_scale);
        // a piece of the bottom screen touches where it came from
        let piece = (self.screens() == zakuro_gpu::ScreenLayout::TopWithPiece).then(zakuro_gpu::bottom_piece).flatten();
        // w/ the top screen alone there's nothing to touch
        let Some(bottom) = bottom else {
            self.keyboard.touch(None);
            return;
        };
        let x = self.cursor.0 - bottom.x;
        let y = self.cursor.1 - bottom.y;
        let inside = x >= 0.0 && y >= 0.0 && x < bottom.width && y < bottom.height;
        self.keyboard.touch((self.mouse_down && inside).then(|| {
            let (u, v) = (x / bottom.width, y / bottom.height);
            let (u, v) = match orientation {
                Orientation::North => (u, v),
                Orientation::East => (v, 1.0 - u),
                Orientation::South => (1.0 - u, 1.0 - v),
                Orientation::West => (1.0 - v, u),
            };
            let (u, v) = match piece {
                Some(piece) => (piece.from[0] + u * piece.from[2], piece.from[1] + v * piece.from[3]),
                None => (u, v),
            };
            (((u * 320.0) as u16).min(319), ((v * 240.0) as u16).min(239))
        }));
    }

    /// tilts the console while the right button's held, toward where the pointer went and by how far,
    /// like Citra's motion emulation, which titles were tried w/, letting go stands it upright again
    fn tilt(&mut self) {
        // radians a pixel, and the furthest it goes, a quarter turn
        const PER_PIXEL: f32 = 0.01;
        let tilt = match (self.tilting_from, &self.window) {
            (Some((x, y)), Some(window)) => {
                let scale = window.scale_factor() as f32;
                let (dx, dy) = ((self.cursor.0 - x) / scale, (self.cursor.1 - y) / scale);
                let distance = dx.hypot(dy);
                let angle = (distance * PER_PIXEL).min(std::f32::consts::FRAC_PI_2);
                if distance > 0.0 { [dx / distance * angle, dy / distance * angle] } else { [0.0; 2] }
            }
            _ => [0.0; 2],
        };
        self.keyboard.tilt(tilt);
    }

    fn toggle_fullscreen(&mut self) {
        if let Some(window) = &self.window {
            let full = window.fullscreen().is_some();
            if !full {
                self.maximized_before_full_screen = window.is_maximized();
                self.resize_after_full_screen = false;
            }
            window.set_fullscreen((!full).then_some(Fullscreen::Borderless(None)));
            // the layout may have changed meanwhile, full screen kept the window's size thru it
            // a window maximized b4 comes back maximized, resizing it would take it out of that
            if full && self.resize_after_full_screen && !self.maximized_before_full_screen {
                let _ = window.request_inner_size(self.window_size());
            }
        }
    }

    fn apply_volume(&self) {
        if let Some(audio) = &self.audio {
            audio.set_volume(if self.settings.mute { 0.0 } else { self.settings.volume });
        }
    }

    /// saves the settings and puts to use what can change right away
    fn apply_settings(&mut self) {
        self.settings.save();
        self.active = self.settings.for_game(self.program_id());
        self.apply_widescreen();
        if let Some(game) = &mut self.game {
            if game.system.gpu.interpolates() != self.active.frame_interpolation {
                let on = game.system.set_interpolation(self.active.frame_interpolation);
                log::info!("frame interpolation {}", if on { "on" } else { "off" });
            }
            // games read the 3D slider every frame
            let slider = self.active.slider_3d();
            if game.system.config.slider_3d != slider {
                game.system.set_slider_3d(slider);
            }
        }
        self.apply_camera();
        self.apply_microphone();
        self.keyboard.set_keys(self.settings.keys.clone());
        self.gamepads.set_buttons(self.settings.pad.clone());
        self.apply_volume();
        self.apply_layout();
    }

    /// gives the running game's cameras what the settings say they see, when it isn't what they have
    fn apply_camera(&mut self) {
        let wanted = (self.settings.camera, self.settings.camera_picture.clone());
        let Some(game) = &mut self.game else { return };
        if self.camera.as_ref() == Some(&wanted) {
            return;
        }
        game.system.camera = match &wanted {
            (CameraSource::Webcam, _) => Some(Box::new(camera::Webcam::default())),
            (CameraSource::Picture, Some(path)) => match camera::picture(path) {
                Ok(picture) => {
                    log::info!("the cameras see {}", path.display());
                    Some(Box::new(picture))
                }
                Err(error) => {
                    self.menus.message = Some(error);
                    None
                }
            },
            _ => None,
        };
        self.camera = Some(wanted);
    }

    /// gives the running game's mic what the settings say it hears, when it isn't what it has
    fn apply_microphone(&mut self) {
        let wanted = self.settings.microphone;
        let Some(game) = &mut self.game else { return };
        if self.microphone == Some(wanted) {
            return;
        }
        let device = wanted == MicrophoneSource::Computer;
        let mut microphone = microphone::HostMicrophone::new(device, self.blowing.clone());
        // a game already listening goes on listening to the new one
        if game.system.services.mic.is_sampling() {
            zakuro_core::microphone::Microphone::sampling(&mut microphone, true);
        }
        game.system.microphone = Some(Box::new(microphone));
        self.microphone = Some(wanted);
    }

    /// starts or stops blowing into the mic
    fn blow(&mut self, on: bool) {
        if self.blowing.swap(on, std::sync::atomic::Ordering::Relaxed) != on {
            log::debug!("{} into the microphone", if on { "blowing" } else { "no longer blowing" });
        }
    }

    /// the game's 3D drawn as wide as the top screen's shown, when that's wider than the console's and it's wanted
    fn apply_widescreen(&self) {
        let aspect = if self.active.widescreen_3d { self.active.top_shape.width() / 240.0 } else { 0.0 };
        zakuro_gpu::widescreen::set_aspect(aspect);
    }

    /// puts the screens' arrangement and the window scale to use, sizing the window to them
    fn apply_layout(&mut self) {
        if let Some(backend) = &mut self.backend {
            backend.set_top_width(self.active.top_shape.width());
            backend.set_scaling(self.active.filter.screens(), self.active.integer_scale);
            backend.set_stereo(self.active.stereo());
        }
        let scale = if self.options.scale.is_none() { self.active.scale.max(1) } else { self.scale };
        if scale != self.scale || self.active.layout != self.layout || self.active.orientation != self.orientation || self.active.top_shape != self.top_shape {
            self.scale = scale;
            self.layout = self.active.layout;
            self.orientation = self.active.orientation;
            self.top_shape = self.active.top_shape;
            let screens = self.screens();
            if let Some(backend) = &mut self.backend {
                backend.set_layout(screens);
                backend.set_orientation(self.orientation.screen_orientation());
            }
            // a full screen or maximized window keeps its size, resizing it would take it out of that, full screen fits it on leaving
            match &self.window {
                Some(window) if window.fullscreen().is_some() => self.resize_after_full_screen = true,
                Some(window) if !window.is_maximized() => {
                    let _ = window.request_inner_size(self.window_size());
                }
                _ => {}
            }
        }
    }

    /// the window size that fits the screens at the chosen scale
    fn window_size(&self) -> winit::dpi::Size {
        let (width, height) = self.layout.screens().size(self.top_shape.width());
        let (width, height) = match self.orientation.screen_orientation().is_portrait() {
            true => (height, width),
            false => (width, height)
        };
        // scaled by whole numbers, a desktop scaled by 125% say would leave a border,
        // so the window gets whole multiples of the screens' pixels
        if let (true, Some(window)) = (self.active.integer_scale, &self.window) {
            let times = (self.scale as f64 * window.scale_factor()).round().max(1.0) as u32;
            return winit::dpi::PhysicalSize::new(width * times, height * times).into();
        }
        winit::dpi::LogicalSize::new(width * self.scale, height * self.scale).into()
    }

    /// what to recompile w/, the computer's C compiler, or the Zig Zakuro downloaded,
    /// or else Zig downloaded first when the player said yes to it
    /// w/ none of those there's none, it asks whether to download Zig for games, or says what's missing
    fn toolchain(&mut self, games: &[Wanted]) -> Option<Toolchain> {
        let tools = zig::tools_dir(self.data_dir.as_deref());
        let error = match recomp3ds::compile::check(None) {
            Ok(compiler) => return Some(Toolchain::Ready(compiler)),
            Err(error) => error,
        };
        if let Some(compiler) = tools.as_deref().and_then(zig::installed) {
            return Some(Toolchain::Ready(compiler));
        }
        match tools {
            Some(tools) if self.download_compiler && zig::download_size().is_some() && zig::can_download() => return Some(Toolchain::Download(tools)),
            Some(_) if zig::download_size().is_some() && zig::can_download() => self.menus.compiler_offer = Some(games.to_vec()),
            Some(_) if zig::download_size().is_some() => {
                self.menus.message = Some(format!("Recompiling needs a C compiler, gcc or clang, or curl or wget for Zakuro to download one: {error}."));
            }
            _ => self.menus.message = Some(format!("Recompiling needs a C compiler: {error}.")),
        }
        None
    }

    /// puts games in line to recompile after the ones already there, each getting its turn once the one b4 it is done
    /// download says the player agreed to download a compiler if there's none
    fn recompile(&mut self, games: Vec<Wanted>, download: bool) {
        self.download_compiler = download;
        if self.toolchain(&games).is_none() {
            return;
        }
        for game in games {
            let running = self.jobs.iter().any(|job| job.program_id == game.program_id && !job.stage().finished());
            if !running && !self.waiting.iter().any(|waiting| waiting.program_id == game.program_id) {
                self.waiting.push(game);
            }
        }
        self.next_recompile();
    }

    /// starts the game next in line, when none is recompiling
    fn next_recompile(&mut self) {
        if self.waiting.is_empty() || self.jobs.iter().any(|job| !job.stage().finished()) {
            return;
        }
        // a compiler can have stopped being there (its download failed or got cancelled), and it asks again for the ones left
        let Some(toolchain) = self.toolchain(&self.waiting.clone()) else {
            self.waiting.clear();
            return;
        };
        self.download_compiler = false;
        let wanted = self.waiting.remove(0);
        self.jobs.retain(|job| job.program_id != wanted.program_id);
        // a scan may have taken it out of the library meanwhile
        if let Some(game) = self.library.games.iter().find(|game| game.path == wanted.path) {
            let update = game.update.as_ref().map(|update| update.path.as_path());
            self.jobs.push(Job::start(&game.path, update, game.program_id, &game.name, self.data_dir.as_deref(), toolchain));
        }
    }

    /// tells about recompiles as they finish, and starts the next
    fn poll_jobs(&mut self) {
        let mut finished = Vec::new();
        for job in &mut self.jobs {
            if !job.announced && job.stage().finished() {
                job.announced = true;
                finished.push((job.program_id, job.name.clone(), job.stage()));
            }
        }
        for (program_id, name, stage) in finished {
            match stage {
                Stage::Done => {
                    self.library.recompiled(program_id);
                    // a game told to run on the interpreter stays on it
                    let playing = self.game.as_ref().is_some_and(|game| {
                        game.system.config.find_recompiled && game.system.title.as_ref().is_some_and(|title| title.program_id() == program_id)
                    });
                    let installed = zakuro_core::recompiled::installed(program_id);
                    if let (true, Some(game), Some(path)) = (playing, self.game.as_mut(), installed) {
                        // from here on the game runs on the new code, no reset needed
                        match zakuro_core::loader::swap_recompiled(&mut game.system, &path) {
                            Ok(()) => self.menus.message = Some(format!("{name} is recompiled, and it runs on the new code now.")),
                            Err(error) => {
                                log::warn!("could not switch {name} to its new code, {error}");
                                self.menus.message = Some(format!("{name} is recompiled. Reset it from the menu, Esc, to run it on the new code."));
                            }
                        }
                    }
                }
                // others can fail b4 anyone reads this, in a long line
                Stage::Failed(error) if error != "cancelled" => {
                    let failed = format!("Recompiling {name} failed, {error}");
                    self.menus.message = Some(self.menus.message.take().map_or(failed.clone(), |earlier| format!("{earlier}\n\n{failed}")));
                }
                _ => {}
            }
        }
        self.next_recompile();
    }

    fn act(&mut self, action: Action, event_loop: &ActiveEventLoop) {
        match action {
            Action::Play(path) => {
                if let Err(error) = self.play(&path) {
                    self.menus.message = Some(error);
                }
            }
            Action::Recompile(games) => self.recompile(games, false),
            Action::DownloadCompiler(games) => self.recompile(games, true),
            Action::Mods(program_id) => {
                if let Some(data_dir) = &self.data_dir {
                    let folder = zakuro_core::mods::dir(data_dir, program_id);
                    let made = std::fs::create_dir_all(folder.join("romfs")).and_then(|()| std::fs::create_dir_all(folder.join("textures")));
                    match made {
                        Ok(()) if cfg!(target_os = "android") => {
                            self.menus.message = Some(format!(
                                "The mods folder is made. In the phone's Files app, open Play Sticker Star in its side menu, then mods, {program_id:016X}: files that replace the game's go in romfs, a texture pack in textures. Over USB it's {}.",
                                folder.display()
                            ));
                        }
                        Ok(()) => show_folder(&folder),
                        Err(error) => self.menus.message = Some(format!("The mods folder can't be made: {error}")),
                    }
                }
            }
            Action::CancelRecompile(program_id) => {
                self.waiting.retain(|waiting| waiting.program_id != program_id);
                for job in self.jobs.iter().filter(|job| job.program_id == program_id) {
                    job.cancel();
                }
            }
            Action::CancelWaiting => self.waiting.clear(),
            #[cfg(target_os = "android")]
            Action::ChooseFolder => android::pick(android::For::Game, &android::games_dir(), ""),
            #[cfg(target_os = "android")]
            Action::AddCode => {
                if let Some(folder) = zakuro_core::recompiled::place(0).and_then(|path| Some(path.parent()?.join("incoming"))) {
                    android::pick(android::For::Code, &folder, "");
                }
            }
            #[cfg(target_os = "android")]
            Action::ChooseCameraPicture => android::pick(android::For::Camera, &android::data_dir(), "camera-picture"),
            #[cfg(target_os = "android")]
            Action::ChooseBackground => android::pick(android::For::Background, &android::data_dir(), "library-picture"),
            #[cfg(not(target_os = "android"))]
            Action::AddCode => {}
            #[cfg(not(target_os = "android"))]
            Action::ChooseFolder => {
                if let Some(folder) = rfd::FileDialog::new().set_title("Where your games are").pick_folder() {
                    self.settings.games = Some(folder.clone());
                    self.settings.save();
                    self.library.scan(&folder);
                }
            }
            Action::SaveState => self.save_state(),
            Action::LoadState => self.load_state(),
            Action::HostRoom => self.host_room(),
            Action::JoinRoom => {
                let address = self.settings.room_address.clone();
                self.join_room(&address);
            }
            Action::LeaveRoom => self.leave_room(),
            Action::DlpJoin(index) => self.join_download_play(index),
            Action::DlpLeave => {
                if let Some(guest) = &mut self.dlp_guest {
                    guest.leave();
                }
                self.dlp_own = None;
            }
            #[cfg(not(target_os = "android"))]
            Action::ChooseCameraPicture => {
                let picked = rfd::FileDialog::new()
                    .set_title("A picture for the cameras")
                    .add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "bmp"])
                    .pick_file();
                if let Some(file) = picked {
                    self.settings.camera = CameraSource::Picture;
                    self.settings.camera_picture = Some(file);
                    self.apply_settings();
                }
            }
            #[cfg(not(target_os = "android"))]
            Action::ChooseBackground => {
                let picked = rfd::FileDialog::new()
                    .set_title("A picture for the library")
                    .add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "bmp"])
                    .pick_file();
                if let Some(file) = picked {
                    self.settings.background = Some(file);
                    self.settings.save();
                }
            }
            Action::Rescan => {
                if let Some(folder) = self.settings.games.clone() {
                    self.library.scan(&folder);
                }
            }
            Action::Resume => {
                self.menus.menu_open = false;
                self.keyboard.release();
            }
            Action::Reset => {
                if let Some(path) = self.game.as_ref().map(|game| game.path.clone()) {
                    if let Err(error) = self.play(&path) {
                        self.menus.message = Some(error);
                    }
                }
            }
            Action::Library => self.back_to_library(),
            Action::Fullscreen => self.toggle_fullscreen(),
            Action::CopyReport => {
                if let (Some(game), Some(gui)) = (&self.game, &self.gui) {
                    gui.ctx.copy_text(report::text(&game.name, &game.system));
                    self.menus.message = Some("The game's details and the end of the log are copied. Paste them in your report and fill in what happens.".into());
                }
            }
            Action::Cheat(index, on) => {
                let Some(game) = &mut self.game else { return };
                let program_id = game.system.title.as_ref().map_or(0, |title| title.program_id());
                let Some(cheat) = game.system.cheats.get_mut(index) else { return };
                cheat.enabled = on;
                log::info!("{} {} {}", if cheat.builtin { "enhancement" } else { "cheat" }, cheat.name, if on { "on" } else { "off" });
                if cheat.builtin {
                    // an enhancement stays on for the game in the settings
                    let names = self.settings.enhancements.entry(format!("{program_id:016X}")).or_default();
                    names.retain(|name| *name != cheat.name);
                    if on {
                        names.push(cheat.name.clone());
                    }
                    self.settings.save();
                } else {
                    self.save_cheats();
                }
            }
            Action::AddCheat(name, code) => {
                let lines: Vec<String> = code.lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_owned).collect();
                if lines.iter().any(|line| !zakuro_core::cheats::is_code(line)) {
                    self.menus.message = Some("Some of those lines aren't codes like 00000000 00000000, the cheat skips them.".into());
                }
                if let Some(game) = &mut self.game {
                    let name = match name.trim() {
                        "" => format!("Cheat {}", game.system.cheats.len() + 1),
                        name => name.to_owned(),
                    };
                    let mut cheat = zakuro_core::cheats::Cheat::new(&name, lines, Vec::new());
                    cheat.enabled = true;
                    game.system.cheats.push(cheat);
                }
                self.save_cheats();
            }
            Action::ReloadCheats => {
                if let (Some(path), Some(game)) = (self.cheats_path(), &mut self.game) {
                    let enhancements: Vec<_> = game.system.cheats.drain(..).filter(|cheat| cheat.builtin).collect();
                    game.system.cheats = zakuro_core::cheats::load(&path);
                    game.system.cheats.extend(enhancements);
                }
            }
            Action::CheatsFolder => {
                if let Some(folder) = self.cheats_path().and_then(|path| path.parent().map(Path::to_owned)) {
                    match std::fs::create_dir_all(&folder) {
                        Ok(()) => show_folder(&folder),
                        Err(error) => self.menus.message = Some(format!("The cheats folder can't be made: {error}")),
                    }
                }
            }
            Action::Quit => event_loop.exit(),
            Action::Settings => self.apply_settings(),
            Action::Keyboard(text, button) => {
                if let Some(game) = &mut self.game {
                    game.system.answer_keyboard(&text, button);
                }
            }
        }
    }

    fn step(&mut self, event_loop: &ActiveEventLoop) {
        if self.stop {
            event_loop.exit();
            return;
        }
        let now = Instant::now();
        if now > self.next_frame + CATCH_UP_LIMIT {
            self.next_frame = now;
        }
        self.library.poll();
        self.poll_jobs();
        #[cfg(target_os = "android")]
        self.android_events();
        self.poll_gamepads();
        self.place_touch_pad();
        self.panel_hold();
        // a room that went away takes the game's local wireless w/ it
        if self.room.as_ref().is_some_and(|room| !room.open()) {
            self.leave_room();
            self.menus.message = Some("The room closed, or the connection to it was lost.".into());
        }
        self.download_play();

        // a game waiting on its keyboard waits for the user, not running
        let typing = self.game.as_ref().is_some_and(|game| game.system.keyboard_request().is_some());
        // the controller's menu open, when the remaster's asked to wait for it
        self.menus.under_panel = self.pad_panel.open;
        if self.pad_panel.open {
            self.menu_held = zakuro_core::services::hid::PadState::all();
        }
        let waiting = self.pad_panel.open && self.remaster.as_ref().is_some_and(|remaster| remaster.on("menu_pause"));
        let playing = self.game.is_some() && !self.paused && !self.menus.over_game() && !typing && !waiting;
        // Tab or a controller's right trigger when no console button is on it. the right stick's click shows the bottom screen's corner picture
        let free = |button: gilrs::Button| self.settings.pad.map().iter().all(|&(_, bound)| bound != button);
        let trigger = [gilrs::Button::RightTrigger2].into_iter().find(|&button| free(button));
        let pad = self.focused || !self.options.focus_pad;
        let held = self.fast_forward_key || (pad && trigger.is_some_and(|trigger| self.gamepads.holding(trigger)));
        // fast text hurries thru the talking at 4 times
        let hurry = self.fast_text && self.talking && self.context.gameplay && !self.context.battle;
        let speed = if hurry || self.start_fast { self.speed.max(4) } else { self.speed };
        // the remaster's battle speed, battles only
        let speed = match &self.remaster {
            Some(remaster) if remaster.facts.battle != 0 => speed.max([1, 2, 4][remaster.value("battle_speed").clamp(0, 2) as usize]),
            _ => speed,
        };
        // the remaster's slow motion, battles only: always, or while the left trigger is held
        let slow = playing
            && !held
            && match &self.remaster {
                Some(remaster) if remaster.facts.battle != 0 => match remaster.value("slowmo") {
                    // Sticker Star has no use for ZL, so it's read even when it's mapped
                    1 => self.touch_pad.buttons().contains(zakuro_core::services::hid::PadState::ZL) || (pad && self.gamepads.holding(gilrs::Button::LeftTrigger2)),
                    2 => true,
                    _ => false,
                },
                _ => false,
            };
        let fast = playing && !slow && (held || speed > 1);
        if fast {
            // the output waits out fast forward instead of running dry
            if let Some(audio) = &self.audio {
                audio.hold();
            }
        }
        if fast != self.fast_forwarding {
            self.fast_forwarding = fast;
            if !fast {
                // back at the console's pace, w/ no sound piled up
                if let Some(audio) = &self.audio {
                    audio.clear();
                }
                self.next_frame = Instant::now();
            }
        }
        if playing {
            let start = Instant::now();
            self.emulate();
            self.spent.emulating.add(start.elapsed());
        } else if let Some(audio) = &self.audio {
            // the sound stops w/ the game, which isn't falling behind
            audio.hold();
        }

        self.next_frame += FRAME_TIME;
        if slow {
            // half speed: a frame every 2 frames' time
            self.next_frame += FRAME_TIME;
        }
        if fast {
            self.next_frame = match if held { self.options.fast_forward } else { Some(speed) } {
                // n frames in one frame's time, never more than a frame behind
                Some(times) => (self.next_frame - FRAME_TIME + FRAME_TIME / times).max(Instant::now() - FRAME_TIME),
                // nothing to wait for
                None => Instant::now(),
            };
        }
        // behind the schedule, showing the frame would wait on the display, so it goes unshown, a few at most
        // a presenter that doesn't wait (mailbox mode) shows them all, a game that couldn't keep up showed a fifth of its frames
        // fast forward shows them at the console's frame rate, waiting on the display for no more
        let behind = Instant::now() > self.next_frame;
        let waits = self.backend.as_ref().is_some_and(Backend::waits_for_display);
        let unshown = if fast { Instant::now() < self.next_shown } else { skips_showing(playing, behind, waits, self.skipped) };
        if unshown {
            self.skipped += 1;
        } else {
            self.skipped = 0;
            let start = Instant::now();
            self.present(event_loop);
            // the next one a frame later, or right away after falling behind, at the console's rate on average
            self.next_shown = (self.next_shown + FRAME_TIME).max(Instant::now() - FRAME_TIME);
            self.spent.showing.add(start.elapsed());
            self.shown += 1;
        }

        if self.last_title_update.elapsed() >= Duration::from_millis(500) {
            let shown = self.shown as f32 / self.last_title_update.elapsed().as_secs_f32();
            self.shown = 0;
            self.last_title_update = Instant::now();
            if let Some(game) = &self.game {
                let Spent { emulating, showing } = std::mem::take(&mut self.spent);
                log::debug!(
                    target: "zakuro::fps",
                    "{:.1} frames emulated and {shown:.1} shown a second, emulating took {emulating}, showing {showing}",
                    game.fps
                );
            }
            if let Some(window) = &self.window {
                let title = match &self.game {
                    Some(game) => format!(
                        "Zakuro - {} - {} | {} [F7]",
                        game.name,
                        game.system.status_line(),
                        zakuro_core::services::hid::gyroscope_signs_name()
                    ),
                    None => "Zakuro".to_owned(),
                };
                window.set_title(&title);
            }
            let underruns = self.audio.as_ref().map_or(0, |audio| audio.take_underruns());
            if underruns > 0 && playing {
                log::warn!("the sound ran dry {underruns} times, the emulation is falling behind");
            }
        }

        let now = Instant::now();
        if now < self.next_frame {
            std::thread::sleep(self.next_frame - now);
        }
    }

    /// runs one frame of the game
    fn emulate(&mut self) {
        self.emulate_frame();
        self.remaster_requests();
        if let Some(view) = self.smart_next.take() {
            self.apply_view(view);
        }
    }

    /// the smart layout's view when it's on and has one
    fn view(&self) -> Option<smart_layout::View> {
        if self.active.smart_layout && self.game.is_some() { self.smart.shown } else { None }
    }

    fn shown_orientation(&self) -> Orientation {
        self.view().map_or(self.orientation, |view| view.orientation)
    }

    fn shown_top_width(&self) -> f32 {
        match self.view() {
            Some(view) if !view.wide => zakuro_gpu::backend::TOP_WIDTH,
            _ => self.top_shape.width(),
        }
    }

    /// shows the screens like the smart layout's view says
    fn apply_view(&mut self, view: smart_layout::View) {
        log::info!("smart layout: {}", view.name);
        zakuro_gpu::set_bottom_piece(view.piece);
        zakuro_gpu::set_backdrop(view.backdrop);
        let width = if view.wide { self.active.top_shape.width() } else { zakuro_gpu::backend::TOP_WIDTH };
        let aspect = if view.wide && self.active.widescreen_3d { self.active.top_shape.width() / 240.0 } else { 0.0 };
        zakuro_gpu::widescreen::set_aspect(aspect);
        if let Some(backend) = &mut self.backend {
            backend.set_layout(view.layout);
            backend.set_orientation(view.orientation.screen_orientation());
            backend.set_top_width(width);
        }
    }

    fn emulate_frame(&mut self) {
        let Some(game) = &mut self.game else { return };
        let mut input = match &mut game.replay {
            Some(replay) => replay.input(game.frame),
            // with --focus-pad, a window in front of the game keeps the controller
            None if self.options.focus_pad && !self.focused => self.keyboard.state(),
            // the controller drives the cheats menu while it's open, not the game
            None if self.pad_panel.open => self.keyboard.state(),
            None => {
                // what was held to close the menu stays out of the game till it's let go
                let keys = self.keyboard.state();
                let mut state = self.gamepads.apply(keys.clone());
                if let Some(places) = &self.touch_places {
                    state.buttons |= self.touch_pad.buttons();
                    let [x, y] = self.touch_pad.stick(places, &self.settings.touch);
                    if x != 0.0 || y != 0.0 {
                        (state.circle_x, state.circle_y) = (x, y);
                    }
                }
                self.menu_held &= state.buttons;
                state.buttons.remove(self.menu_held);
                state
            }
        };
        game.frame += 1;
        // the remaster's START: held, the game runs 4 times as fast and doesn't see it; let go soon, it's pressed
        let start_speed = game.replay.is_none() && self.remaster.as_ref().is_some_and(|remaster| remaster.value("start_speed") == 1);
        let mut peek = input.buttons.contains(zakuro_core::services::hid::PadState::SELECT);
        if start_speed {
            use zakuro_core::services::hid::PadState;
            let (pressed, tapped) = hold_start(&mut self.start_held, &mut self.start_tap, input.buttons.contains(PadState::START));
            input.buttons.set(PadState::START, pressed);
            peek |= tapped;
            self.start_fast = self.start_held >= START_HOLD;
        } else {
            self.start_fast = false;
        }
        // while the album's up, using it keeps it up: the album's own buttons, or a finger on it
        let using = {
            use zakuro_core::services::hid::PadState;
            let album_keys = PadState::X | PadState::Y | PadState::L | PadState::R | PadState::UP | PadState::DOWN | PadState::LEFT | PadState::RIGHT;
            input.buttons.intersects(album_keys) || input.touch.is_some()
        };
        if peek || (using && self.album_peek.is_some_and(|until| Instant::now() < until)) {
            self.album_peek = Some(Instant::now() + ALBUM_PEEK);
        }
        App::minimap_stick(&mut self.remaster, &mut self.menus, self.pad_panel.open, input.c_stick_x, input.c_stick_y);
        if self.active.invert_stick_x {
            input.c_stick_x = -input.c_stick_x;
        }
        if self.active.invert_stick_y {
            input.c_stick_y = -input.c_stick_y;
        }
        let device_turn = if self.active.device_gyro {
            let gyro = self.device_gyro.get_or_insert_with(device_gyro::DeviceGyro::open);
            let [right, up] = gyro.take_turn().map(|rate| rate * self.active.device_gyro_sensitivity);
            let flip = |value: f32, invert: bool| if invert { -value } else { value };
            [flip(right, self.active.invert_gyro_x), flip(up, self.active.invert_gyro_y)]
        } else {
            [0.0; 2]
        };
        if let Ok(mut aim) = zakuro_core::services::hid::AIM.lock() {
            *aim = zakuro_core::services::hid::Aim { stick_speed: self.active.stick_aim_speed, device_turn };
        }
        if let Some(recorder) = &mut game.recorder {
            recorder.record(input);
        }
        // fast text presses A for a couple of frames out of every 8 while people talk on the field
        if self.fast_text && self.talking && self.context.gameplay && !self.context.battle && game.frame % 8 < 2 {
            input.buttons |= zakuro_core::services::hid::PadState::A;
        }
        if let Some(remaster) = &mut self.remaster {
            (remaster.profile.input)(remaster, &mut input);
        }
        game.system.set_input(input);
        let outcome = game.system.run_frame();
        // every frame, so a battle cheat never runs a frame into the field after a battle
        self.context = pad_panel::Context::of(&game.system);
        pad_panel::gate(&mut game.system, self.context);
        if let Some(remaster) = &mut self.remaster {
            remaster.frame(&mut game.system, game.frame);
            // battles told by the game's music, fast text keeps out of them
            self.context.battle |= remaster.facts.battle != 0;
        }
        let talking_top = self.remaster.as_ref().and_then(|remaster| remaster.profile.talking);
        if self.fast_text && game.frame % 3 == 0 {
            self.talking = match talking_top {
                Some(talking) => talking(&game.system.read_screen(zakuro_common::Screen::Top)),
                None => smart_layout::talking(&game.system.read_screen(zakuro_common::Screen::Bottom)),
            };
        } else if !self.fast_text {
            self.talking = false;
        }
        if self.active.smart_layout && game.frame % 6 == 0 {
            let modules: Vec<String> = game.system.cro.modules.iter().map(|module| module.name.clone()).collect();
            let modules: Vec<&str> = modules.iter().map(String::as_str).collect();
            let bottom = game.system.read_screen(zakuro_common::Screen::Bottom);
            let mut view = smart_layout::decide(&modules, &bottom, self.active.top_shape.width(), self.inset, self.bottom_off);
            // the remaster's one screen: in battle the album sits as a panel along the top screen's bottom edge
            if let Some(remaster) = &self.remaster {
                if remaster.value("hud") == 1 && remaster.facts.battle != 0 && !self.inset && !self.bottom_off && view.name != "subtitles over the top screen" {
                    // while Mario attacks, the top screen alone
                    view = if remaster.scratch.get("mario_attacking") == Some(&1) { smart_layout::top_alone() } else { smart_layout::battle_panel(self.active.top_shape.width()) };
                }
                // and while exploring, the album only for a few seconds after a tap or SELECT
                let peeking = self.album_peek.is_some_and(|until| Instant::now() < until);
                // the title and the file select (the title's music plays over both): both screens, to pick a file
                let title = remaster.facts.music.contains("TITLE");
                if remaster.value("hud") == 1 && title && !self.bottom_off {
                    view = smart_layout::both_screens();
                } else if remaster.value("hud") == 1 && remaster.value("album_peek") == 1 && remaster.facts.battle == 0 && view.name == smart_layout::CORNER_NAME && !peeking {
                    view = smart_layout::top_alone();
                }
            }
            if let Some(view) = self.smart.update(view) {
                self.smart_next = Some(view);
            }
        }
        // the overlay reads the game the program was built on, not another one its library opened
        let ours = self.linked.as_ref().is_none_or(|linked| game.system.title.as_ref().is_some_and(|title| title.program_id() == linked.program_id()));
        if let Some(overlay) = self.overlay.as_mut().filter(|_| ours) {
            let text = overlay.frame(&mut game.system.memory);
            self.overlay_corner = text.corner;
            if let Some(notice) = text.notice {
                self.menus.toast = Some((notice, Instant::now()));
            }
        }
        game.count_frame();
        let sound = game.system.take_audio();
        // fast forward plays no sound, there's too much of it too soon
        if let (Some(audio), false) = (&self.audio, self.fast_forwarding) {
            audio.push(&sound);
        }
        match outcome {
            FrameOutcome::Completed => {}
            FrameOutcome::Exited => {
                log::info!("the title exited");
                self.back_to_library();
            }
            FrameOutcome::Faulted => {
                log::error!("the title stopped on a fault");
                let errors = game.system.fatal_errors.join("; ");
                if !errors.is_empty() {
                    log::error!("{errors}");
                }
                let message = format!("The game stopped on a fault. {errors}");
                self.menus.report = Some((message.clone(), report::text(&game.name, &game.system)));
                self.menus.message = Some(message);
                self.back_to_library();
            }
        }
    }

    /// the name the player goes by, the console's too
    fn nickname(&self) -> String {
        match self.settings.nickname.trim() {
            "" => "Player".into(),
            name => name.chars().take(10).collect(),
        }
    }

    /// gives the running game the room the player's in, and tells the room the game
    fn link_room(&mut self) {
        let Some(game) = &mut self.game else { return };
        game.system.room = self.room.as_ref().map(|room| room.link());
        if let Some(room) = &self.room {
            room.playing(&game.name);
        }
    }

    /// opens a room on the port chosen, and joins it
    fn host_room(&mut self) {
        let name = match self.settings.room_name.trim() {
            "" => format!("{}'s room", self.nickname()),
            name => name.to_owned(),
        };
        let password = self.menus.room_password.clone();
        match zakuro_core::room::Server::start(self.settings.room_port, &name, &password, 16) {
            Ok(server) => {
                let address = format!("127.0.0.1:{}", server.port());
                self.room_server = Some(server);
                self.join_room(&address);
                if self.room.is_none() {
                    self.room_server = None;
                }
            }
            Err(error) => self.menus.message = Some(format!("The room could not be opened on port {}, {error}", self.settings.room_port)),
        }
    }

    /// joins the room at address
    fn join_room(&mut self, address: &str) {
        let password = self.menus.room_password.clone();
        match zakuro_core::room::Connection::join(address.trim(), &self.nickname(), &password) {
            Ok(room) => {
                self.room = Some(room);
                self.link_room();
            }
            Err(error) => self.menus.message = Some(format!("Could not join the room, {error}.")),
        }
    }

    /// leaves the room, and closes it when it's this program's
    fn leave_room(&mut self) {
        self.dlp_guest = None;
        self.room = None;
        self.room_server = None;
        if let Some(game) = &mut self.game {
            game.system.room = None;
        }
    }

    /// Download Play as a guest, hears the offers in the room while no game runs and starts the child once the host's game begins
    fn download_play(&mut self) {
        let Some(room) = self.room.as_ref().filter(|_| self.game.is_none()) else {
            self.dlp_guest = None;
            return;
        };
        let guest = self.dlp_guest.get_or_insert_with(|| zakuro_core::download_play::Guest::new(room.link()));
        guest.poll();
        match guest.end() {
            Some(zakuro_core::download_play::Phase::Begun { child, reboot }) => {
                let own = self.dlp_own.take();
                let path = match child {
                    Some(child) => self.keep_child(&child),
                    None => own.ok_or_else(|| "the game to download went missing".to_owned()),
                };
                let started = path.and_then(|path| {
                    self.wireless_reboot = Some(reboot);
                    self.play(&path)
                });
                if let Err(error) = started {
                    self.wireless_reboot = None;
                    self.menus.message = Some(format!("Download Play could not start the game, {error}."));
                }
            }
            Some(zakuro_core::download_play::Phase::Failed(why)) => {
                self.dlp_own = None;
                self.menus.message = Some(format!("Download Play stopped, {why}."));
            }
            _ => {}
        }
    }

    /// takes part in the Download Play offer at index, w/ the player's own copy of the child when the folder has one
    fn join_download_play(&mut self, index: usize) {
        let node = zakuro_core::download_play::node(self.settings.console_id, &self.nickname());
        let Some(guest) = &mut self.dlp_guest else { return };
        let Some(heard) = guest.offers().get(index) else { return };
        let (host, child) = (heard.host, heard.offer.child);
        self.dlp_own = self.library.children.iter().find(|own| own.title_id == child).map(|own| own.path.clone());
        guest.join(host, node, self.dlp_own.is_some());
    }

    /// keeps a child the host sent, for it to run from
    fn keep_child(&self, child: &[u8]) -> Result<PathBuf, String> {
        let cia = zakuro_fs::Cia::read(child).map_err(|_| "the host sent something that isn't a game".to_owned())?;
        let folder = self.data_dir.clone().unwrap_or_else(std::env::temp_dir).join("dlp");
        let path = folder.join(format!("{:016X}.cia", cia.title_id));
        std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&path, child)).map_err(|error| error.to_string())?;
        Ok(path)
    }

    /// the file of a slot of the running game's save states
    fn state_path(&self, slot: u8) -> Option<PathBuf> {
        let program_id = self.game.as_ref()?.system.title.as_ref()?.program_id();
        Some(self.data_dir.as_ref()?.join("states").join(format!("{program_id:016X}")).join(format!("{slot}.state")))
    }

    /// saves the running game's state to the slot chosen
    fn save_state(&mut self) {
        let slot = self.menus.slot;
        let Some(path) = self.state_path(slot) else { return };
        self.save_state_to(path, format!("slot {slot}"));
    }

    /// saves the running game's state to a file, named in what's told the player
    fn save_state_to(&mut self, path: PathBuf, slot: String) {
        let Some(game) = &mut self.game else { return };
        let started = Instant::now();
        let saved = game.system.save_state().and_then(|bytes| {
            let parent = path.parent().expect("a state's file is in a folder");
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            // written beside it first, so a state cut short never replaces a whole one
            let partial = path.with_extension("state.new");
            std::fs::write(&partial, &bytes).and_then(|()| std::fs::rename(&partial, &path)).map_err(|error| error.to_string())
        });
        match saved {
            Ok(()) => {
                let place = pad_panel::place(&game.system);
                let _ = std::fs::write(path.with_extension("txt"), place);
                log::info!("saved the state to {} in {:?}", path.display(), started.elapsed());
                self.menus.toast = Some((format!("Saved to slot {slot}"), Instant::now()));
            }
            Err(error) => self.menus.message = Some(format!("The state could not be saved, {error}")),
        }
        // the time it took isn't the game's to make up
        self.next_frame = Instant::now();
    }

    /// loads the running game's state from the slot chosen
    fn load_state(&mut self) {
        let slot = self.menus.slot;
        let Some(path) = self.state_path(slot) else { return };
        self.load_state_from(path, format!("Slot {slot}"));
    }

    /// loads the running game's state from a file, named in what's told the player
    fn load_state_from(&mut self, path: PathBuf, slot: String) {
        let Some(game) = &mut self.game else { return };
        let loaded = std::fs::read(&path)
            .map_err(|error| match error.kind() {
                std::io::ErrorKind::NotFound => format!("{slot} has no state saved."),
                _ => format!("The state could not be read, {error}"),
            })
            .and_then(|bytes| game.system.load_state(&bytes).map_err(|error| format!("The state could not be loaded, {error}.")));
        match loaded {
            Ok(()) => {
                log::info!("loaded the state from {}", path.display());
                if let Some(remaster) = &mut self.remaster {
                    remaster.state_loaded();
                }
                self.menus.toast = Some((format!("Loaded {}", slot.to_lowercase()), Instant::now()));
                self.menus.menu_open = false;
                // the overlay's line was about the memory b4, the next frame gives the one about the state
                self.overlay_corner = None;
                if let Some(audio) = &self.audio {
                    audio.clear();
                }
            }
            Err(error) => self.menus.message = Some(error),
        }
        self.next_frame = Instant::now();
    }

    /// the cheats the controller's menu lists, the player's, by their place in the game's list
    fn panel_cheats(&self) -> Vec<usize> {
        let Some(game) = &self.game else { return Vec::new() };
        game.system.cheats.iter().enumerate().filter(|(_, cheat)| !cheat.builtin).map(|(index, _)| index).collect()
    }

    /// the save state taken right b4 a jump to a test spot
    fn back_path(&self) -> Option<PathBuf> {
        Some(self.state_path(0)?.with_file_name("before-test-spot.state"))
    }

    /// the running game's own settings, made when it has none yet, the display tab changes them
    fn own_settings(&mut self) -> Option<&mut settings::GameSettings> {
        let id = self.program_id()?;
        Some(self.settings.per_game.entry(settings::game_key(id)).or_default())
    }

    /// the running game's remaster, for the game that has one (games/*.rs), w/ the fast text it was left w/
    fn start_remaster(&mut self) {
        let Some(game) = &self.game else { return };
        let Some(profile) = game.system.title.as_ref().and_then(|title| games::profile(title.program_id())) else { return };
        let remaster = qol::remaster::Remaster::new(profile, &game.system, self.data_dir.as_deref());
        self.fast_text = remaster.options.get("fast_text", 0) != 0;
        self.speed = [1, 2, 4][remaster.options.get("game_speed", 0).clamp(0, 2) as usize];
        self.remaster = Some(remaster);
        self.pad_panel.tab = pad_panel::Tab::Remaster;
    }

    /// does what the remaster asked for this frame
    /// the game's texture pack, w/o what the remaster leaves out
    fn texture_pack(&self, data_dir: &std::path::Path, id: u64) -> Option<zakuro_gpu::pack::Pack> {
        let left_out = self.remaster.as_ref().map_or(&[][..], |remaster| (remaster.profile.textures_left_out)(remaster));
        zakuro_gpu::pack::Pack::open_without(&zakuro_core::mods::textures(data_dir, id), left_out)
    }

    /// the album shown a few seconds, when the remaster hides it while exploring
    fn peek_album(&mut self) {
        if self.game.is_some() {
            self.album_peek = Some(Instant::now() + ALBUM_PEEK);
        }
    }

    /// the mini map from the right stick (the C stick, which games for the first 3DS never read), flicked one way
    /// and let back: up shows or hides the map, down its icon list, left and right zoom out and in
    fn minimap_stick(remaster: &mut Option<qol::remaster::Remaster>, menus: &mut menus::Menus, panel_open: bool, x: f32, y: f32) {
        static FLICKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let Some(remaster) = remaster.as_mut().filter(|remaster| remaster.profile.remaster.iter().any(|choice| choice.key == "minimap")) else { return };
        if x.hypot(y) < 0.3 {
            FLICKED.store(false, std::sync::atomic::Ordering::Relaxed);
            return;
        }
        if x.abs().max(y.abs()) < 0.75 || FLICKED.swap(true, std::sync::atomic::Ordering::Relaxed) || menus.over_game() || panel_open {
            return;
        }
        let on = remaster.value("minimap") != 0;
        let toast = if y.abs() > x.abs() && y > 0.0 {
            remaster.options.set("minimap", i64::from(!on));
            format!("Mini map {}", if on { "off" } else { "on" })
        } else if !on {
            "The mini map is off: right stick up turns it on".to_owned()
        } else if y.abs() > x.abs() {
            menus.minimap_legend = !menus.minimap_legend;
            return;
        } else {
            let zoom = (remaster.value("map_zoom") + if x > 0.0 { 1 } else { -1 }).clamp(0, 3);
            remaster.options.set("map_zoom", zoom);
            ["Mini map: whole room", "Mini map: 2x", "Mini map: 3x", "Mini map: 4x"][zoom as usize].to_owned()
        };
        remaster.options.save();
        menus.toast = Some((toast, Instant::now()));
    }

    fn remaster_requests(&mut self) {
        // ZAKURO_LOAD_STATE=file in a window too: the state's loaded once, a couple of seconds in (for tests)
        static WINDOW_STATE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if let Some(file) = std::env::var_os("ZAKURO_LOAD_STATE") {
            if self.remaster.as_ref().is_some_and(|remaster| remaster.frame > 120) && !WINDOW_STATE.swap(true, std::sync::atomic::Ordering::Relaxed) {
                self.load_state_from(PathBuf::from(file), "The test state".to_owned());
            }
        }
        let Some(remaster) = &mut self.remaster else { return };
        // ZAKURO_SPLASH_TEST=1 pops the block pictures up every couple of seconds, to see how they look
        if std::env::var_os("ZAKURO_SPLASH_TEST").is_some() && remaster.frame % 120 == 0 && remaster.frame > 0 {
            let picture = if remaster.frame % 240 == 0 { games::sticker_star::COUNTERED } else { games::sticker_star::BLOCKED };
            remaster.requests.push(qol::remaster::Request::Splash(picture));
            remaster.requests.push(qol::remaster::Request::Rumble(40000, 30000, 200));
        }
        // what was clicked in the mini map's icon list, kept like the menu's own changes
        let changes = std::mem::take(&mut self.menus.minimap_changes);
        if !changes.is_empty() {
            for (key, value) in changes {
                remaster.options.set(key, value);
            }
            remaster.options.save();
        }
        let requests = std::mem::take(&mut remaster.requests);
        for request in requests {
            match request {
                qol::remaster::Request::Toast(text) => {
                    log::info!("remaster: {text}");
                    self.menus.toast = Some((text, Instant::now()));
                }
                qol::remaster::Request::Splash(png) => self.menus.splash = Some((png, Instant::now())),
                qol::remaster::Request::Cue => self.menus.cue = Some(Instant::now()),
                qol::remaster::Request::Minimap(map) => self.menus.minimap = map,
                qol::remaster::Request::MinimapDebug(lines) => self.menus.minimap_debug = lines,
                qol::remaster::Request::EnemyHp(enemies) => self.menus.enemy_hp = enemies,
                qol::remaster::Request::Rumble(strong, weak, ms) => {
                    #[cfg(target_os = "android")]
                    if self.settings.touch.buzz && !self.pad_used {
                        android::buzz(ms);
                    }
                    self.gamepads.rumble(strong, weak, ms)
                }
                qol::remaster::Request::Textures => {
                    let (Some(data_dir), Some(id)) = (self.data_dir.clone(), self.program_id()) else { continue };
                    if !self.active.texture_packs {
                        continue;
                    }
                    let pack = self.texture_pack(&data_dir, id);
                    if let Some(game) = &mut self.game {
                        game.system.gpu.set_texture_pack(pack.map(std::sync::Arc::new));
                    }
                }
                qol::remaster::Request::Restart(text) => {
                    let Some(path) = self.game.as_ref().map(|game| game.path.clone()) else { continue };
                    if let Err(error) = self.play(&path) {
                        log::error!("restarting the game: {error}");
                    }
                    self.menus.toast = Some((text, Instant::now()));
                    return;
                }
                qol::remaster::Request::SaveState { path, label, quiet } => {
                    let before = self.menus.toast.clone();
                    self.save_state_to(path, label.clone());
                    self.menus.toast = if quiet { before } else { Some((format!("{label} saved"), Instant::now())) };
                }
            }
        }
    }

    /// up or down held (or the left stick pushed) while the controller's menu's open: more presses of it
    fn panel_hold(&mut self) {
        use gilrs::Button;
        if !self.pad_panel.open {
            return;
        }
        let dpad = [Button::DPadUp, Button::DPadDown, Button::DPadLeft, Button::DPadRight].into_iter().find(|&button| self.gamepads.holding(button));
        let stick = self.gamepads.apply(zakuro_core::services::hid::InputState::default());
        let thumb = self.touch_places.as_ref().map_or([0.0; 2], |places| self.touch_pad.stick(places, &self.settings.touch));
        let (x, y) = if thumb == [0.0; 2] { (stick.circle_x, stick.circle_y) } else { (thumb[0], thumb[1]) };
        let pushed = if y.abs() > 0.6 && y.abs() >= x.abs() {
            Some(if y > 0.0 { Button::DPadUp } else { Button::DPadDown })
        } else if x.abs() > 0.6 {
            Some(if x > 0.0 { Button::DPadRight } else { Button::DPadLeft })
        } else {
            None
        };
        let held = dpad.map(|button| (button, false)).or(pushed.map(|button| (button, true)));
        if let Some(button) = self.pad_panel.hold(held, Instant::now()) {
            let (rows, tabs) = (self.panel_rows(self.pad_panel.tab).len(), self.panel_tabs());
            if let Some(press) = self.pad_panel.button(button, rows, &tabs) {
                self.panel_press(press);
            }
        }
    }

    /// the tabs of the controller's menu, a game w/ a remaster has its own
    fn panel_tabs(&self) -> Vec<pad_panel::Tab> {
        if self.remaster.is_some() { pad_panel::Tab::REMASTER.to_vec() } else { pad_panel::Tab::ALL.to_vec() }
    }

    /// the mods folder's parts for the running game: is there a texture pack, are there files over the game's
    fn mods_present(&self) -> (bool, bool) {
        let (Some(data_dir), Some(id)) = (&self.data_dir, self.program_id()) else { return (false, false) };
        let full = |dir: PathBuf| std::fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_some());
        (full(zakuro_core::mods::textures(data_dir, id)), full(zakuro_core::mods::dir(data_dir, id).join("romfs")))
    }

    /// an option's row
    fn option_row(remaster: &qol::remaster::Remaster, index: usize) -> pad_panel::Row {
        let choice = &remaster.profile.remaster[index];
        pad_panel::Row::new(choice.label, Some(choice.shown(&remaster.options)), choice.note).does(pad_panel::Act::Option(index))
    }

    /// the rows of the open tab, or of the page open in it
    fn panel_rows(&self, tab: pad_panel::Tab) -> Vec<pad_panel::Row> {
        let Some(game) = &self.game else { return Vec::new() };
        let Some(remaster) = &self.remaster else { return self.panel_rows_plain(tab) };
        let page = if tab == self.pad_panel.tab { self.pad_panel.page() } else { None };
        self.remaster_rows(game, remaster, tab, page)
    }

    /// the menu of a game w/ a remaster: each tab's first page, and the pages inside them
    fn remaster_rows(&self, game: &Running, remaster: &qol::remaster::Remaster, tab: pad_panel::Tab, page: Option<pad_panel::Page>) -> Vec<pad_panel::Row> {
        use pad_panel::{Act, Page, Row, Tab};
        let profile = remaster.profile;
        let on = |yes: bool| Some(if yes { "On" } else { "Off" }.to_owned());
        let when = |path: Option<PathBuf>| path.and_then(|path| std::fs::metadata(path).ok()?.modified().ok()).map(ago).unwrap_or_else(|| "none yet".to_owned());
        let retry = || Row::new("Retry boss", Some(when(remaster.boss_path())), "Goes back to the start of the last boss battle. Needs Boss checkpoint on before the battle.").does(Act::RetryBoss);
        let back_up = || Row::new("Back up saves now", None, "Copies the game's own save files into the backups folder.").does(Act::BackUp);
        match (tab, page) {
            (Tab::Remaster, None) => {
                let mut rows = vec![Row::new(
                    "Style",
                    Some(remaster.style().to_owned()),
                    "Remaster turns on the recommended settings. Original game turns every change off: the game exactly as it shipped.",
                )
                .does(Act::Style)];
                rows.extend(profile.sections.iter().enumerate().map(|(index, section)| Row::opens(section.title, Page::Section(index), section.note)));
                rows.push(Row::new("Game speed", Some(format!("{}x", self.speed)), "Everything runs faster, sound off while it does.").does(Act::GameSpeed));
                rows.push(Row::new("Fast text", on(self.fast_text), "Presses A for you and runs at 4x while a speech box is up. Picks the first answer in questions.").does(Act::FastText));
                rows.push(Row::new("Stuck? Back to the room's entrance", None, "Puts Mario back where he came into this room, if he's stuck or fell somewhere he can't leave.").does(Act::Entrance));
                rows
            }
            (_, Some(Page::Section(index))) => {
                let Some(section) = profile.sections.get(index) else { return Vec::new() };
                let mut rows: Vec<Row> = section.keys.iter().filter_map(|key| profile.remaster.iter().position(|choice| choice.key == *key)).map(|index| Self::option_row(remaster, index)).collect();
                // what goes w/ a page but isn't an option of its own
                if section.keys.contains(&"boss_checkpoint") {
                    rows.push(retry());
                }
                if section.keys.contains(&"backups") {
                    rows.push(back_up());
                }
                if section.keys.contains(&"mod_icons") {
                    let (textures, files) = self.mods_present();
                    let none = |present: bool, value: Option<String>| if present { value } else { Some("none installed".to_owned()) };
                    rows.insert(0, Row::new("Texture pack", none(textures, on(self.active.texture_packs)), "The texture pack in the game's mods folder (textures). Changes at once.").does(Act::Textures));
                    rows.insert(1, Row::new("Game file mods", none(files, on(self.active.romfs_mods)), "The files in the game's mods folder (romfs), like a music or text mod. From the next start.").does(Act::FileMods));
                }
                rows
            }
            (Tab::Cheats, None) => {
                let mut rows: Vec<Row> = profile
                    .cheats
                    .iter()
                    .enumerate()
                    .map(|(index, choice)| Row::new(choice.label, Some(choice.shown(&remaster.options)), format!("{} No achievements while a cheat is on.", choice.note)).does(Act::Cheat(index)))
                    .collect();
                if !profile.gifts.is_empty() {
                    rows.push(Row::opens("Give a sticker", Page::Gifts, "Pick a kind, then a sticker. You're asked before each one, and can choose how many. It goes in your album wherever it fits."));
                    rows.push(Row::new("Heal now", None, "HP full, once.").does(Act::Heal));
                }
                if !profile.warps.is_empty() {
                    rows.push(Row::opens("Warp to a level", Page::Worlds, "Your progress is written to the save file you're playing as standing on that level, and the game starts again. Your saves are backed up first."));
                }
                rows.push(Row::new("Turn all cheats off", None, "The game's numbers stay where the cheats left them.").does(Act::CheatsOff));
                rows.extend(self.panel_cheats().into_iter().map(|index| (index, &game.system.cheats[index])).map(|(index, cheat)| Row::new(cheat.name.clone(), on(cheat.enabled), cheat.notes.join(" ")).does(Act::FileCheat(index))));
                rows
            }
            (_, Some(Page::Gifts)) => {
                let mut rows = vec![Row::opens("Ready-made sets", Page::Sets, "A handful of stickers in one go.")];
                rows.extend(profile.gifts.iter().enumerate().map(|(index, (name, items))| Row::opens(*name, Page::Family(index), format!("{} to pick from.", items.len()))));
                rows
            }
            (_, Some(Page::Sets)) => profile.gift_sets.iter().enumerate().map(|(index, (name, what, _))| Row::new(*name, None, *what).does(Act::GiveSet(index))).collect(),
            (_, Some(Page::Family(index))) => profile
                .gifts
                .get(index)
                .map(|(_, items)| items.iter().map(|&(id, name)| Row::new(name, None, "A asks first, then gives it. Works while exploring, not in a battle.").does(Act::Give(id, name))).collect())
                .unwrap_or_default(),
            (_, Some(Page::Worlds)) => {
                let mut worlds: Vec<u8> = profile.warps.iter().map(|warp| world_of(warp.2)).collect();
                worlds.dedup();
                worlds
                    .into_iter()
                    .map(|world| match world {
                        0 => Row::opens("Towns", Page::World(0), "Decalburg and Surfshine Harbour."),
                        _ => Row::opens(format!("World {world}"), Page::World(world), "Pick a level: you're asked before anything happens."),
                    })
                    .collect()
            }
            (_, Some(Page::World(world))) => profile
                .warps
                .iter()
                .enumerate()
                .filter(|(_, warp)| world_of(warp.2) == world)
                .map(|(index, warp)| Row::new(warp.2, None, "The game starts again: pick the file it names, Continue, and press A on the level.").does(Act::Warp(index)))
                .collect(),
            (Tab::Progress, None) => {
                let (got, all) = remaster.tracker.count();
                let (points, most) = remaster.tracker.points();
                vec![
                    Row::opens("What's left to find", Page::Left, "Every level's Comet Pieces and HP-Up Hearts, counted from your save. Spoilers!"),
                    Row::opens(format!("Achievements: {got} of {all}, {points}/{most} points"), Page::Achievements, "Also in RecompLauncher when it starts the game. None are earned while a cheat is on."),
                    Row::opens("Statistics", Page::Statistics, "Battles, blocks, coins, play time."),
                ]
            }
            (_, Some(Page::Left)) => self
                .left
                .iter()
                .map(|left| Row::new(left.place.clone(), Some(format!("{} of {}{}", left.found, left.all, if left.found >= left.all { "  done" } else { "" })), left.note.clone()).does(Act::Read))
                .collect(),
            (_, Some(Page::Statistics)) => profile
                .stats
                .iter()
                .map(|(key, label)| {
                    let value = remaster.stats.get(key, 0);
                    Row::new(*label, Some(if *key == "seconds" { format!("{}h {:02}m", value / 3600, value / 60 % 60) } else { value.to_string() }), "").does(Act::Read)
                })
                .collect(),
            (_, Some(Page::Achievements)) => remaster
                .tracker
                .list()
                .iter()
                .map(|achievement| {
                    let earned = remaster.tracker.has(achievement.event);
                    let note = if achievement.bonus { format!("{} Bonus.", achievement.description) } else { achievement.description.to_owned() };
                    Row::new(achievement.title, Some(if earned { "Earned".to_owned() } else { format!("{} points", achievement.points) }), note).does(Act::Read)
                })
                .collect(),
            (Tab::Journal, None) => profile.journal.iter().enumerate().filter(|(_, entry)| entry.1.is_empty()).map(|(index, (title, _, note))| Row::opens(*title, Page::Journal(index), *note)).collect(),
            (_, Some(Page::Journal(index))) => {
                profile.journal.iter().skip(index + 1).take_while(|entry| !entry.1.is_empty()).map(|(title, answer, note)| Row::new(*title, Some((*answer).to_owned()), *note).does(Act::Read)).collect()
            }
            (_, Some(Page::Touch)) => self
                .settings
                .touch
                .rows()
                .into_iter()
                .enumerate()
                .map(|(index, (label, value, note))| Row::new(label, Some(value), note).does(Act::Touch(index)))
                .collect(),
            (Tab::Display, _) => {
                let mut rows = self.panel_rows_plain(tab);
                rows.push(Row::opens("Touch controls", Page::Touch, "The buttons and the circle pad drawn on a touch screen: when they show, how big and how solid."));
                rows.push(
                    Row::new(
                        "3D sharpness",
                        Some(format!("{}x", self.active.resolution)),
                        "How many times the console's resolution the 3D is drawn at. Lower is faster and saves battery: try 2x or 3x if the game slows down. From the next start.",
                    )
                    .does(Act::Resolution),
                );
                rows
            }
            (Tab::SaveStates, _) => {
                let mut rows = vec![
                    Row::new("Save here", Some(format!("slot {}", self.menus.slot)), "Left and right pick the slot, A saves. It asks first when the slot's taken.").does(Act::SaveSlot),
                    Row::new("Load newest autosave", Some(when(remaster.newest_autosave())), "How often it autosaves is in Remaster, Saves and new game.").does(Act::LoadAutosave),
                    retry(),
                ];
                for slot in 1..=9u8 {
                    let about = self.state_path(slot).and_then(|path| {
                        let when = std::fs::metadata(&path).ok()?.modified().ok().map(ago)?;
                        let place = std::fs::read_to_string(path.with_extension("txt")).unwrap_or_default();
                        Some(if place.is_empty() { when } else { format!("{place}, {when}") })
                    });
                    rows.push(Row::new(format!("Load slot {slot}"), Some(about.unwrap_or_else(|| "empty".to_owned())), "It asks first: what you've done since is lost unless you saved.").does(Act::LoadSlot(slot)));
                }
                rows
            }
            _ => Vec::new(),
        }
    }

    fn panel_rows_plain(&self, tab: pad_panel::Tab) -> Vec<pad_panel::Row> {
        use pad_panel::{Row, Tab};
        let on = |yes: bool| Some(if yes { "On" } else { "Off" }.to_owned());
        let Some(game) = &self.game else { return Vec::new() };
        match tab {
            Tab::Remaster | Tab::Progress | Tab::Journal => Vec::new(),
            Tab::Cheats => [
                Row::new("Game speed", Some(format!("{}x", self.speed)), "Everything runs faster, sound off while it does. Left and right change it."),
                Row::new("Fast text", on(self.fast_text), "Presses A for you and runs at 4x while people talk or subtitles show. Picks the first answer in questions."),
            ]
            .into_iter()
            .chain(self
                .panel_cheats()
                .into_iter()
                .map(|index| &game.system.cheats[index])
                .map(|cheat| {
                    let state = match (cheat.enabled, cheat.paused) {
                        (true, true) => "On, next battle",
                        (true, false) => "On",
                        _ => "Off",
                    };
                    Row::new(cheat.name.clone(), Some(state.to_owned()), cheat.notes.join(" "))
                }))
                .collect(),
            Tab::Display => vec![
                Row::new("Smart layout", on(self.active.smart_layout), "Screens follow the game: map, subtitles, battles, giant battles."),
                Row::new("Layout", Some(self.active.layout.name().to_owned()), "Used when the smart layout is off."),
                Row::new("Top screen shape", Some(self.active.top_shape.name().to_owned()), "16:9 fills a wide screen."),
                Row::new("Widescreen 3D", on(self.active.widescreen_3d), "The game's 3D drawn wide instead of stretched."),
                Row::new("Bottom screen", on(!self.bottom_off), "Off hides it in the smart layout. Same as holding the right stick."),
                Row::new("Both screens", on(self.inset), "Side by side in the smart layout. Same as clicking the right stick."),
                Row::new("Show FPS", on(self.settings.show_fps), ""),
            ],
            Tab::TestSpots => {
                let id = self.program_id().unwrap_or(0);
                let spots = pad_panel::test_spots(id);
                if spots.is_empty() {
                    return Vec::new();
                }
                let back = self.back_path().and_then(|path| std::fs::metadata(path).ok()?.modified().ok()).map(ago);
                let mut rows = vec![Row::new("Back to before the last jump", Some(back.unwrap_or_else(|| "none yet".to_owned())), "Every jump saves the moment before it first.")];
                rows.extend(spots.iter().map(|spot| Row::new(spot.name, None, spot.note)));
                rows
            }
            Tab::SaveStates => {
                let mut rows = vec![Row::new("Save here", Some(format!("slot {}", self.menus.slot)), "D-pad left and right pick the slot, A saves.")];
                for slot in 1..=9u8 {
                    let about = self.state_path(slot).and_then(|path| {
                        let when = std::fs::metadata(&path).ok()?.modified().ok().map(ago)?;
                        let place = std::fs::read_to_string(path.with_extension("txt")).unwrap_or_default();
                        Some(if place.is_empty() { when } else { format!("{place}, {when}") })
                    });
                    rows.push(Row::new(format!("Load slot {slot}"), Some(about.unwrap_or_else(|| "empty".to_owned())), ""));
                }
                rows
            }
        }
    }

    /// a row picked (step 0), or changed by step: what can't be taken back, or is given, is asked about first
    fn pick_row(&mut self, act: pad_panel::Act, label: String, step: i32) {
        use pad_panel::{Act, Confirm, Page};
        let there = |path: Option<PathBuf>| path.is_some_and(|path| path.is_file());
        let ask = |question: String, most: u32| Some(Confirm { act, question, count: 1, most });
        let confirm = match act {
            _ if step != 0 => None,
            Act::Give(_, name) => ask(format!("Give yourself {name}?"), 10),
            Act::GiveSet(_) => ask(format!("Give yourself the {label}?"), 0),
            Act::Warp(_) => ask(format!("Warp to {label}? The game starts again. Your saves are backed up first."), 0),
            Act::RetryBoss if there(self.remaster.as_ref().and_then(|remaster| remaster.boss_path())) => ask("Go back to the start of the last boss battle?".to_owned(), 0),
            Act::LoadAutosave if there(self.remaster.as_ref().and_then(|remaster| remaster.newest_autosave())) => ask("Load the newest autosave? What you've done since is lost.".to_owned(), 0),
            Act::LoadSlot(slot) if there(self.state_path(slot)) => ask(format!("Load slot {slot}? What you've done since is lost."), 0),
            Act::SaveSlot if there(self.state_path(self.menus.slot)) => ask(format!("Save over slot {}?", self.menus.slot), 0),
            _ => None,
        };
        if confirm.is_some() {
            self.pad_panel.confirm = confirm;
            return;
        }
        if let (Act::Open(page), 0) = (act, step) {
            if page == Page::Left {
                if let (Some(remaster), Some(game)) = (&self.remaster, &mut self.game) {
                    self.left = (remaster.profile.left)(remaster, &mut game.system);
                }
            }
            // "Achievements: 3 of 16..." is just Achievements up there
            let name = label.split(':').next().unwrap_or_default().to_owned();
            self.pad_panel.enter(page, name);
            self.panel_said = None;
            return;
        }
        self.act_now(act, step, 1);
    }

    /// asks the game's profile for something once, and what it said to it
    fn ask_once(&mut self, ask: qol::remaster::Ask) -> Option<String> {
        let (Some(remaster), Some(game)) = (&mut self.remaster, &mut self.game) else { return None };
        Some((remaster.profile.ask)(remaster, &mut game.system, ask))
    }

    /// does it, w/o asking (it's been asked, or needs no asking)
    fn act_now(&mut self, act: pad_panel::Act, step: i32, count: u32) {
        use pad_panel::Act;
        use qol::remaster::Ask;
        let Some(remaster) = &mut self.remaster else { return };
        let profile = remaster.profile;
        let mut said = None;
        match act {
            Act::Style => {
                remaster.next_style();
                said = Some(format!("Style: {}", remaster.style()));
            }
            Act::Option(index) | Act::Cheat(index) => {
                let choice = &if matches!(act, Act::Option(_)) { profile.remaster } else { profile.cheats }[index];
                choice.step(&mut remaster.options, step);
                remaster.options.save();
                said = Some(format!("{}: {}", choice.label, choice.shown(&remaster.options)));
            }
            Act::Touch(index) => {
                self.settings.touch.change(index, step);
                self.settings.save();
            }
            Act::CheatsOff if step == 0 => {
                remaster.cheats_off();
                let cheats = self.panel_cheats();
                if let Some(game) = &mut self.game {
                    cheats.iter().for_each(|&index| game.system.cheats[index].enabled = false);
                }
                if !cheats.is_empty() {
                    self.save_cheats();
                }
                said = Some("All cheats off".to_owned());
            }
            Act::FileCheat(index) => {
                let Some(game) = &mut self.game else { return };
                let cheat = &mut game.system.cheats[index];
                cheat.enabled = !cheat.enabled;
                said = Some(format!("{} {}", cheat.name, if cheat.enabled { "on" } else { "off" }));
                self.save_cheats();
            }
            Act::GameSpeed => {
                const SPEEDS: [u32; 3] = [1, 2, 4];
                let at = SPEEDS.iter().position(|&speed| speed == self.speed).unwrap_or(0);
                let next = ((at as i32 + if step == 0 { 1 } else { step }).rem_euclid(3)) as usize;
                self.speed = SPEEDS[next];
                remaster.options.set("game_speed", next as i64);
                remaster.options.save();
                said = Some(format!("Game speed {}x", self.speed));
            }
            Act::FastText => {
                self.fast_text = !self.fast_text;
                remaster.options.set("fast_text", i64::from(self.fast_text));
                remaster.options.save();
                said = Some(format!("Fast text {}", if self.fast_text { "on" } else { "off" }));
            }
            Act::RetryBoss if step == 0 => match remaster.boss_path().filter(|path| path.is_file()) {
                Some(path) => {
                    self.load_state_from(path, "The boss checkpoint".to_owned());
                    self.pad_panel.open = false;
                }
                None => said = Some("No boss checkpoint yet".to_owned()),
            },
            Act::Textures => {
                let packs = self.mods_present().0;
                let (Some(data_dir), Some(id)) = (self.data_dir.clone(), self.program_id()) else { return };
                if !packs {
                    said = Some(format!("No texture pack in {}", zakuro_core::mods::textures(&data_dir, id).display()));
                } else {
                    let on = !self.active.texture_packs;
                    if let Some(own) = self.own_settings() {
                        own.texture_packs = Some(on);
                    }
                    self.active.texture_packs = on;
                    self.settings.save();
                    let pack = on.then(|| self.texture_pack(&data_dir, id)).flatten();
                    if let Some(game) = &mut self.game {
                        game.system.gpu.set_texture_pack(pack.map(std::sync::Arc::new));
                    }
                    said = Some(format!("Texture pack {}", if on { "on" } else { "off" }));
                }
            }
            Act::FileMods => {
                if !self.mods_present().1 {
                    said = Some("No game file mods installed".to_owned());
                } else {
                    let on = !self.active.romfs_mods;
                    if let Some(own) = self.own_settings() {
                        own.romfs_mods = Some(on);
                    }
                    self.active.romfs_mods = on;
                    self.settings.save();
                    said = Some(format!("Game file mods {} from the next start", if on { "on" } else { "off" }));
                }
            }
            Act::BackUp if step == 0 => {
                said = Some(match remaster.back_up_saves() {
                    Ok(Some(_)) => "Saves backed up".to_owned(),
                    Ok(None) => "No saves to back up yet".to_owned(),
                    Err(error) => format!("The saves weren't backed up, {error}"),
                });
            }
            Act::Give(id, name) if step == 0 => said = self.ask_once(Ask::Give(id, name, count)),
            Act::GiveSet(index) if step == 0 => said = self.ask_once(Ask::GiveSet(index)),
            Act::Heal if step == 0 => said = self.ask_once(Ask::Heal),
            Act::Entrance if step == 0 => {
                said = self.ask_once(Ask::Entrance);
                // it's done over the next frames, which a paused game doesn't run
                self.pad_panel.open = false;
            }
            Act::Warp(index) if step == 0 => {
                said = self.ask_once(Ask::Warp(index));
                self.pad_panel.open = false;
                // the new start
                self.remaster_requests();
            }
            Act::Resolution => {
                let now = (self.active.resolution as i32 - 1 + if step == 0 { 1 } else { step }).rem_euclid(8) as u32 + 1;
                if let Some(own) = self.own_settings() {
                    own.resolution = Some(now);
                }
                self.active.resolution = now;
                self.settings.save();
                said = Some(format!("3D sharpness {now}x from the next start"));
            }
            // says so itself, or why it couldn't
            Act::SaveSlot if step == 0 => {
                self.save_state();
                said = self.menus.toast.as_ref().map(|toast| toast.0.clone());
            }
            Act::SaveSlot => self.menus.slot = ((self.menus.slot as i32 - 1 + step).rem_euclid(9) + 1) as u8,
            Act::LoadSlot(slot) if step == 0 => {
                if self.state_path(slot).is_some_and(|path| path.is_file()) {
                    self.menus.slot = slot;
                    self.load_state();
                    self.pad_panel.open = false;
                } else {
                    said = Some(format!("Slot {slot} is empty"));
                }
            }
            Act::LoadAutosave if step == 0 => match remaster.newest_autosave() {
                Some(path) => {
                    self.load_state_from(path, "The newest autosave".to_owned());
                    self.pad_panel.open = false;
                }
                None => said = Some("No autosave yet".to_owned()),
            },
            _ => {}
        }
        if let Some(text) = said {
            log::info!("menu: {text}");
            // said in the menu while it's open, over the game once it's closed
            if self.pad_panel.open {
                self.panel_said = Some((text, Instant::now()));
            } else {
                self.menus.toast = Some((text, Instant::now()));
            }
        }
    }

    /// does what the controller's menu was asked
    fn panel_press(&mut self, press: pad_panel::Press) {
        use pad_panel::{Press, Tab};
        let (tab, row, step) = match press {
            Press::Close => return,
            Press::Pick(tab, row) => (tab, row, 0),
            Press::Change(tab, row, step) => (tab, row, step),
            Press::Confirmed(act, count) => return self.act_now(act, 0, count),
        };
        if self.remaster.is_some() {
            if let Some(picked) = self.panel_rows(tab).into_iter().nth(row).filter(|row| row.act != pad_panel::Act::Place) {
                return self.pick_row(picked.act, picked.label, step);
            }
        }
        let cycle = |at: usize, count: usize| ((at as i32 + if step == 0 { 1 } else { step }).rem_euclid(count as i32)) as usize;
        match tab {
            Tab::Remaster | Tab::Progress | Tab::Journal => {}
            Tab::Cheats if row == 0 => {
                const SPEEDS: [u32; 3] = [1, 2, 4];
                let at = SPEEDS.iter().position(|&speed| speed == self.speed).unwrap_or(0);
                self.speed = SPEEDS[cycle(at, SPEEDS.len())];
                self.menus.toast = Some((format!("Game speed {}x", self.speed), Instant::now()));
            }
            Tab::Cheats if row == 1 => {
                self.fast_text = !self.fast_text;
                self.menus.toast = Some((format!("Fast text {}", if self.fast_text { "on" } else { "off" }), Instant::now()));
            }
            Tab::Cheats => {
                let Some(&index) = self.panel_cheats().get(row - 2) else { return };
                let Some(game) = &mut self.game else { return };
                let cheat = &mut game.system.cheats[index];
                cheat.enabled = !cheat.enabled;
                let text = format!("{} {}", cheat.name, if cheat.enabled { "on" } else { "off" });
                log::info!("cheat {text}");
                self.menus.toast = Some((text, Instant::now()));
                self.save_cheats();
            }
            Tab::Display => {
                match row {
                    0 => {
                        let smart = !self.active.smart_layout;
                        if let Some(own) = self.own_settings() {
                            own.smart_layout = Some(smart);
                        }
                        // back to the plain layout, or the smart one starting over
                        self.smart = smart_layout::Smart::default();
                        self.smart_next = None;
                        zakuro_gpu::set_bottom_piece(None);
                        zakuro_gpu::set_backdrop(false);
                    }
                    1 => {
                        let all = Screens::ALL;
                        let at = all.iter().position(|&layout| layout == self.active.layout).unwrap_or(0);
                        let layout = all[cycle(at, all.len())];
                        if let Some(own) = self.own_settings() {
                            own.layout = Some(layout);
                        }
                    }
                    2 => {
                        let all = settings::TopShape::ALL;
                        let at = all.iter().position(|&shape| shape == self.active.top_shape).unwrap_or(0);
                        let shape = all[cycle(at, all.len())];
                        if let Some(own) = self.own_settings() {
                            own.top_shape = Some(shape);
                        }
                        self.smart_next = None;
                    }
                    3 => self.settings.widescreen_3d = !self.settings.widescreen_3d,
                    4 => self.bottom_off = !self.bottom_off,
                    5 => self.inset = !self.inset,
                    6 => self.settings.show_fps = !self.settings.show_fps,
                    _ => return,
                }
                self.apply_settings();
                // the smart layout's view drawn again w/ what changed
                if self.active.smart_layout {
                    if let Some(view) = self.smart.shown {
                        self.apply_view(view);
                    }
                } else {
                    zakuro_gpu::set_bottom_piece(None);
                    zakuro_gpu::set_backdrop(false);
                    let screens = self.screens();
                    let orientation = self.orientation.screen_orientation();
                    let width = self.active.top_shape.width();
                    if let Some(backend) = &mut self.backend {
                        backend.set_layout(screens);
                        backend.set_orientation(orientation);
                        backend.set_top_width(width);
                    }
                }
            }
            Tab::TestSpots => {
                if step != 0 {
                    return;
                }
                if row == 0 {
                    let Some(path) = self.back_path() else { return };
                    self.load_state_from(path, "The moment before the last jump".to_owned());
                    self.pad_panel.open = false;
                    return;
                }
                let id = self.program_id().unwrap_or(0);
                let Some(spot) = pad_panel::test_spots(id).get(row - 1) else { return };
                // the moment b4, to come back to if the spot goes wrong
                if let Some(path) = self.back_path() {
                    self.save_state_to(path, "the moment before the jump".to_owned());
                }
                let Some(game) = &mut self.game else { return };
                let text = match pad_panel::go(&mut game.system, spot) {
                    Ok(()) => {
                        self.pad_panel.open = false;
                        format!("Going to {}", spot.name)
                    }
                    Err(error) => error,
                };
                log::info!("test spot {}: {text}", spot.name);
                self.menus.toast = Some((text, Instant::now()));
            }
            Tab::SaveStates => match (row, step) {
                (0, 0) => {
                    self.save_state();
                }
                (0, step) => self.menus.slot = ((self.menus.slot as i32 - 1 + step).rem_euclid(9) + 1) as u8,
                (slot, 0) => {
                    self.menus.slot = slot as u8;
                    self.load_state();
                    self.pad_panel.open = false;
                }
                _ => {}
            },
        }
    }

    /// what the controller's menu shows now
    fn panel_shown(&self) -> Option<pad_panel::Shown> {
        let game = self.game.as_ref().filter(|_| self.pad_panel.open)?;
        let place = match &self.remaster {
            Some(remaster) => remaster.facts_place.clone(),
            None => pad_panel::place(&game.system),
        };
        let title = self.remaster.as_ref().map(|remaster| format!("{} · Remaster", remaster.profile.name));
        let said = self.panel_said.as_ref().filter(|(_, at)| at.elapsed() < Duration::from_secs(4)).map(|(text, _)| text.clone());
        Some(pad_panel::Shown { rows: self.panel_rows(self.pad_panel.tab), place, said, tabs: self.panel_tabs(), title })
    }

    /// the file of the running game's cheats
    fn cheats_path(&self) -> Option<PathBuf> {
        let program_id = self.game.as_ref()?.system.title.as_ref()?.program_id();
        Some(zakuro_core::cheats::path(self.data_dir.as_ref()?, program_id))
    }

    /// writes the running game's cheats to their file
    fn save_cheats(&mut self) {
        let (Some(path), Some(game)) = (self.cheats_path(), &self.game) else { return };
        if let Err(error) = zakuro_core::cheats::save(&path, &game.system.cheats) {
            self.menus.message = Some(format!("The cheats can't be saved: {error}"));
        }
    }

    /// the menus, and the actions they asked for, done
    fn interface(&mut self, event_loop: &ActiveEventLoop) -> Overlay {
        // when the chosen slot was saved to, while the menu shows it
        let saved = self
            .menus
            .menu_open
            .then(|| self.state_path(self.menus.slot))
            .flatten()
            .and_then(|path| std::fs::metadata(path).ok()?.modified().ok())
            .map(ago);
        let program_id = self.program_id();
        let panel = self.panel_shown();
        let (Some(gui), Some(window)) = (&mut self.gui, &self.window) else { return Overlay::default() };
        let show_fps = self.settings.show_fps;
        let game = self.game.as_ref().map(|game| (game.name.clone(), game.fps, game.system.recompiled.is_some()));
        let fast = self.fast_forwarding;
        let keyboard = self.game.as_ref().and_then(|game| game.system.keyboard_request().cloned());
        let room = self.room.as_ref().filter(|_| self.menus.multiplayer_open).map(|connection| {
            let members = connection.members();
            menus::RoomView {
                name: connection.room().to_owned(),
                download_play: self.dlp_guest.as_ref().map(|guest| download_play_view(guest, &members, &self.library)),
                members: members.into_iter().map(|member| (member.nickname, member.game)).collect(),
                port: self.room_server.as_ref().map(|server| server.port()),
            }
        });
        let cheats = self.game.as_ref().filter(|_| self.menus.cheats_open).map(|game| {
            game.system.cheats.iter().map(|cheat| (cheat.name.clone(), cheat.enabled, cheat.notes.join("\n"), cheat.builtin)).collect::<Vec<_>>()
        });
        let corner = self.overlay_corner.clone().filter(|_| game.is_some());
        let pad_panel = &self.pad_panel;
        let (touch_pad, touch_places) = (&self.touch_pad, &self.touch_places);
        let (menus, library, settings, jobs, waiting) = (&mut self.menus, &self.library, &mut self.settings, &self.jobs, &self.waiting);
        let mut actions = Vec::new();
        let overlay = gui.frame(window, |ui| {
            match &game {
                Some((name, fps, recompiled)) => {
                    actions.extend(menus.game(ui, name, program_id, show_fps.then_some(*fps), *recompiled, fast, jobs, waiting.len(), saved.as_deref()));
                    if let Some(text) = &corner {
                        menus::corner(ui.ctx(), text);
                    }
                }
                None => if cfg!(target_os = "android") {
                    actions.extend(menus.phone_library(ui, library, settings));
                } else {
                    actions.extend(menus.library(ui, library, settings, jobs, waiting));
                },
            }
            let own = program_id.is_some_and(|id| settings.has_own(id));
            actions.extend(menus.settings(ui.ctx(), settings, own));
            actions.extend(menus.game_settings(ui.ctx(), settings));
            if menus.multiplayer_open {
                actions.extend(menus.multiplayer(ui.ctx(), settings, room.as_ref()));
            }
            if let Some(cheats) = &cheats {
                actions.extend(menus.cheats(ui.ctx(), cheats));
            }
            if let Some(request) = &keyboard {
                actions.extend(menus.keyboard(ui.ctx(), request));
            }
            if let Some(shown) = &panel {
                pad_panel.draw(ui.ctx(), shown);
            }
            if let Some(places) = touch_places {
                touch_pad.draw(ui.ctx(), places, &settings.touch);
            }
            actions.extend(menus.compiler_offer(ui.ctx()));
            menus.message(ui.ctx());
        });
        self.library.changed = false;
        for action in actions {
            self.act(action, event_loop);
        }
        overlay
    }

    fn present(&mut self, event_loop: &ActiveEventLoop) {
        let overlay = self.interface(event_loop);
        let blank = |screen: Screen| ((std::sync::Arc::new(Vec::new()), screen.width(), screen.height()), None);
        // the right eye's picture only while the 3D shows
        let stereo = self.active.stereo != settings::Stereo3d::Off;
        let (top, bottom, right) = match &mut self.game {
            Some(game) => (
                shown(&mut game.system, Screen::Top),
                shown(&mut game.system, Screen::Bottom),
                stereo.then(|| shown_right(&mut game.system)).flatten(),
            ),
            None => (blank(Screen::Top), blank(Screen::Bottom), None),
        };
        let right = right.unwrap_or_else(|| blank(Screen::Top));
        let Some(backend) = &mut self.backend else { return };
        let (((top, top_width, top_height), top_gpu), ((bottom, bottom_width, bottom_height), bottom_gpu)) = (top, bottom);
        let ((right, right_width, right_height), right_gpu) = right;
        let result = backend.present(
            ScreenImage { width: top_width, height: top_height, pixels: &top, gpu: top_gpu },
            ScreenImage { width: bottom_width, height: bottom_height, pixels: &bottom, gpu: bottom_gpu },
            ScreenImage { width: right_width, height: right_height, pixels: &right, gpu: right_gpu },
            &overlay,
        );
        match result {
            Ok(()) | Err(PresentError::OutOfDate) => {}
            Err(error) => {
                log::error!("presentation failed: {error}");
                event_loop.exit();
            }
        }
    }
}

/// what the multiplayer window shows of Download Play, the offers in the room and where the guest is
fn download_play_view(guest: &zakuro_core::download_play::Guest, members: &[zakuro_core::room::Member], library: &Library) -> menus::DlpView {
    use zakuro_core::download_play::Phase;
    let offers = guest
        .offers()
        .iter()
        .map(|heard| {
            let offer = &heard.offer;
            let smdh = library::Smdh::parse(&offer.smdh);
            let own = library.children.iter().any(|own| own.title_id == offer.child);
            let blocked = if offer.guests >= offer.most {
                Some("The host's game takes no more guests.".to_owned())
            } else if !offer.sends_child && !own {
                Some(
                    "The game to download is encrypted on the card, so either player needs a decrypted copy of it: \
                     decrypt the .cia in the card's Download Play partition with GodMode9 and put it in the games folder."
                        .to_owned(),
                )
            } else {
                None
            };
            menus::OfferView {
                child: offer.child,
                title: smdh.as_ref().map(|smdh| smdh.name.clone()).filter(|name| !name.is_empty()).unwrap_or_else(|| format!("{:016X}", offer.child)),
                host: members.iter().find(|member| member.mac == heard.host).map(|member| member.nickname.clone()).unwrap_or_default(),
                icon: smdh.map(|smdh| smdh.icon),
                guests: offer.guests,
                most: offer.most,
                blocked,
            }
        })
        .collect();
    let doing = guest.phase().map(|phase| match phase {
        Phase::Asking => ("Asking the host to join.".to_owned(), None),
        Phase::Waiting => ("Joined. The game downloads once the host starts it.".to_owned(), None),
        Phase::Receiving { got, total } => ("Downloading the game.".to_owned(), Some(*got as f32 / (*total).max(1) as f32)),
        Phase::Ready => ("Ready. Waiting for the host to start the game.".to_owned(), None),
        Phase::Begun { .. } => ("Starting the game.".to_owned(), None),
        Phase::Failed(why) => (why.clone(), None),
    });
    menus::DlpView { offers, doing }
}

/// a screen as the presenter takes it, straight from the GPU when it shares the renderer's device and the GPU drew
/// what the screen shows, otherwise its pixels
fn shown(system: &mut System, screen: Screen) -> (zakuro_core::Screen, Option<GpuScreen>) {
    if let Some(gpu) = system.gpu_screen(screen) {
        let scale = system.gpu.scale();
        return ((std::sync::Arc::new(Vec::new()), screen.width() * scale, screen.height() * scale), Some(gpu));
    }
    (system.read_screen_scaled(screen), None)
}

/// the top screen's picture for the right eye, like shown gives the screens, when the game draws in 3D
fn shown_right(system: &mut System) -> Option<(zakuro_core::Screen, Option<GpuScreen>)> {
    if let Some(gpu) = system.gpu_right_eye() {
        let scale = system.gpu.scale();
        return Some(((std::sync::Arc::new(Vec::new()), Screen::Top.width() * scale, Screen::Top.height() * scale), Some(gpu)));
    }
    system.read_right_eye_scaled().map(|screen| (screen, None))
}

/// keeps the renderer kind referenced even when a backend feature is off
const _: RendererKind = RendererKind::Software;

/// the world a level's name starts w/ ("W3-2 The Bafflewood"), 0 for a town
fn world_of(name: &str) -> u8 {
    name.strip_prefix('W').and_then(|rest| rest.split('-').next()?.parse().ok()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a frame only goes unshown while the game runs behind w/ a presenter that waits for the display, a few in a row at most
    #[test]
    fn frames_go_unshown_only_when_showing_would_wait() {
        assert!(skips_showing(true, true, true, 0));
        assert!(skips_showing(true, true, true, MAX_SKIPPED - 1));
        assert!(!skips_showing(true, true, true, MAX_SKIPPED), "a few in a row at most");
        assert!(!skips_showing(true, true, false, 0), "mailbox shows every frame");
        assert!(!skips_showing(true, false, true, 0), "on time");
        assert!(!skips_showing(false, true, true, 0), "paused");
    }
}

#[cfg(test)]
mod start_tests {
    use super::*;

    /// a short START press reaches the game once let go, a long one never does and is the speed-up meanwhile
    #[test]
    fn start_held_speeds_up_and_a_short_press_still_counts() {
        let (mut held, mut tap) = (0, 0);
        let mut run = |downs: &[bool]| downs.iter().map(|&down| hold_start(&mut held, &mut tap, down)).collect::<Vec<_>>();
        let short = run(&[true, true, true, false, false, false, false, false, false, false, false]);
        assert!(short[..3].iter().all(|&(pressed, _)| !pressed));
        assert_eq!(short[3], (true, true));
        assert_eq!(short.iter().filter(|(pressed, _)| *pressed).count(), START_TAP as usize);
        let long: Vec<bool> = std::iter::repeat_n(true, 40).chain(std::iter::repeat_n(false, 10)).collect();
        let out = run(&long);
        assert!(out.iter().all(|&(pressed, tapped)| !pressed && !tapped));
    }
}
