//! recompiling a game w/ 3dsrecomp on a thread of its own while the rest carries on, w/ the code and the modules its mods change
//! one game recompiles at a time, the others wait their turn, since one already has the computer's cores and the memory it can spare

use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use recomp3ds::build::{self, Event};
use recomp3ds::compile::Compiler;

/// the compiler a recompile uses, one that's there, or Zig, downloaded first into this tools folder
#[derive(Debug, Clone, PartialEq)]
pub enum Toolchain {
    Ready(Compiler),
    Download(PathBuf),
}

/// a game to recompile, the file to read (the same game is in a folder twice sometimes) and its id,
/// which goes for either, since there's one library for both
#[derive(Debug, Clone, PartialEq)]
pub struct Wanted {
    pub program_id: u64,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stage {
    /// fetching the compiler, how much of it arrived, 0 to 1
    Downloading(f32),
    /// finding the code and writing it as C
    Generating,
    Compiling { done: usize, total: usize },
    /// linking the library and putting it where Zakuro finds it
    Installing,
    Done,
    Failed(String),
}

impl Stage {
    pub fn finished(&self) -> bool {
        matches!(self, Stage::Done | Stage::Failed(_))
    }

    /// how far along it is, 0 to 1, going by the part that takes longest
    pub fn fraction(&self) -> f32 {
        match self {
            Stage::Downloading(arrived) => *arrived,
            Stage::Generating => 0.05,
            Stage::Compiling { done, total } => 0.05 + 0.9 * *done as f32 / (*total).max(1) as f32,
            Stage::Installing => 0.95,
            Stage::Done | Stage::Failed(_) => 1.0,
        }
    }

    /// where an event of the build leaves it, none for one that changes nothing
    fn after(event: &Event) -> Option<Stage> {
        match event {
            Event::Generated { .. } => Some(Stage::Compiling { done: 0, total: 1 }),
            Event::Compiled { done, total } => Some(Stage::Compiling { done: *done, total: *total }),
            Event::Built { .. } | Event::Installed(_) => Some(Stage::Installing),
            Event::Note(_) => None,
        }
    }
}

struct State {
    stage: Stage,
    finished_at: Option<Instant>,
}

pub struct Job {
    pub program_id: u64,
    pub name: String,
    /// the user got told how it ended
    pub announced: bool,
    started: Instant,
    state: Arc<Mutex<State>>,
    cancel: Arc<AtomicBool>,
}

impl Job {
    /// starts recompiling the game at rom w/ toolchain's compiler, w/ what its mods in data_dir change
    /// the compilers run below normal priority, so a game can be played meanwhile
    pub fn start(rom: &Path, update: Option<&Path>, program_id: u64, name: &str, data_dir: Option<&Path>, toolchain: Toolchain) -> Job {
        let first = if matches!(toolchain, Toolchain::Download(_)) { Stage::Downloading(0.0) } else { Stage::Generating };
        let state = Arc::new(Mutex::new(State { stage: first, finished_at: None }));
        let cancel = Arc::new(AtomicBool::new(false));
        let (progress, stop, rom, update) = (state.clone(), cancel.clone(), rom.to_owned(), update.map(Path::to_owned));
        let (game, data_dir) = (name.to_owned(), data_dir.map(Path::to_owned));
        std::thread::spawn(move || {
            let events = |event: Event| {
                if let (Some(stage), Ok(mut state)) = (Stage::after(&event), progress.lock()) {
                    state.stage = stage;
                }
            };
            let compiler = match toolchain {
                Toolchain::Ready(compiler) => Ok(compiler),
                Toolchain::Download(tools) => {
                    let arrived = |fraction: f32| {
                        if let Ok(mut state) = progress.lock() {
                            state.stage = Stage::Downloading(fraction);
                        }
                    };
                    let downloaded = crate::zig::download(&tools, &arrived, &stop);
                    if let Ok(mut state) = progress.lock() {
                        state.stage = Stage::Generating;
                    }
                    downloaded
                }
            };
            // a bug on the way fails this game and the ones waiting get their turn, instead of this one never ending
            let result = compiler.and_then(|compiler| {
                let build = AssertUnwindSafe(|| recompile(&rom, update.as_deref(), program_id, &game, data_dir.as_deref(), compiler, &stop, &events));
                std::panic::catch_unwind(build).unwrap_or_else(|_| Err("Zakuro hit a bug recompiling it, please report it".to_owned()))
            });
            if let Ok(mut state) = progress.lock() {
                state.stage = match result {
                    Ok(_) => Stage::Done,
                    Err(_) if stop.load(Ordering::Relaxed) => Stage::Failed("cancelled".to_owned()),
                    Err(error) => Stage::Failed(error),
                };
                state.finished_at = Some(Instant::now());
            }
        });
        Job { program_id, name: name.to_owned(), announced: false, started: Instant::now(), state, cancel }
    }

    /// a job at a stage, w/ no build behind it
    #[cfg(test)]
    pub fn at_stage(program_id: u64, stage: Stage) -> Job {
        let state = Arc::new(Mutex::new(State { stage, finished_at: None }));
        Job { program_id, name: String::new(), announced: false, started: Instant::now(), state, cancel: Arc::new(AtomicBool::new(false)) }
    }

    pub fn stage(&self) -> Stage {
        self.state.lock().map(|state| state.stage.clone()).unwrap_or(Stage::Failed("lost track".to_owned()))
    }

    /// how long it's run, or ran
    pub fn elapsed(&self) -> Duration {
        let finished = self.state.lock().ok().and_then(|state| state.finished_at);
        finished.unwrap_or_else(Instant::now) - self.started
    }

    /// stops it after the files being compiled, the C being written first if it's at that
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// recompiles the game at rom right here, w/ the update found beside it, for the command line
pub fn now(rom: &Path, given: Option<&Path>, download_compiler: bool) -> Result<(), String> {
    let program_id = zakuro_fs::Title::load(rom).map_err(|error| error.to_string())?.program_id();
    let beside = || crate::library::addons_beside(rom).and_then(|(update, _, _)| update).map(|update| update.path);
    let update = given.map(Path::to_owned).or_else(beside);
    println!("recompiling {program_id:016X}, update: {update:?}");
    // what it's built from, kept beside the library: the same again needs no new build (RecompLauncher runs this after every release)
    let size = |path: &Path| std::fs::metadata(path).map_or(0, |meta| meta.len());
    let from = format!("zakuro {}|game {}|update {}", env!("CARGO_PKG_VERSION"), size(rom), update.as_deref().map_or(0, size));
    let installed = zakuro_core::recompiled::place(program_id);
    let stamp = installed.as_ref().map(|dll| dll.with_extension("built-with"));
    if let (Some(dll), Some(stamp)) = (&installed, &stamp) {
        if dll.exists() && std::fs::read_to_string(stamp).is_ok_and(|was| was == from) {
            println!("progress 1 Already built");
            return Ok(());
        }
        // a build cut short never looks finished
        let _ = std::fs::remove_file(stamp);
    }
    println!("progress 0 Getting ready to build");
    let compiler = match recomp3ds::compile::check(None) {
        Ok(compiler) => compiler,
        Err(error) => zig(download_compiler).map_err(|why| format!("{error}, {why}"))?,
    };
    println!("progress 0.05 Turning the game's code into C");
    let events = said;
    let stop = AtomicBool::new(false);
    let path = recompile(rom, update.as_deref(), program_id, "game", None, compiler, &stop, &events)?;
    println!("installed {}", path.display());
    if let Some(stamp) = path.parent().map(|dir| dir.join(format!("{program_id:016X}.built-with"))) {
        let _ = std::fs::write(stamp, &from);
    }
    println!("progress 1 Done");
    Ok(())
}

/// Zig in Zakuro's tools folder, the one its window offers, downloaded only when asked (--download-compiler)
fn zig(download: bool) -> Result<Compiler, String> {
    let tools = crate::zig::tools_dir(crate::default_data_dir().as_deref()).ok_or("there's no folder to keep Zig in")?;
    match crate::zig::installed(&tools) {
        Some(compiler) => Ok(compiler),
        None if download => {
            let arrived = |fraction: f32| println!("progress {:.3} Downloading the Zig compiler", fraction * 0.05);
            crate::zig::download(&tools, &arrived, &AtomicBool::new(false))
        }
        None => Err("add --download-compiler to download Zig".to_owned()),
    }
}

/// the build's steps on the command line, the progress lines are what a launcher reads
fn said(event: Event) {
    if let Event::Compiled { done, total } = event {
        if done % 50 == 0 || done == total {
            println!("compiled {done}/{total}");
            let fraction = Stage::Compiling { done, total }.fraction();
            println!("progress {fraction:.3} Compiling the game's code ({done} of {total})");
        }
    } else {
        if matches!(event, Event::Built { .. }) {
            println!("progress 0.95 Linking");
        }
        println!("{event:?}");
    }
}

/// recompiles the game at rom for an Android phone, into a library in folder the app there takes in
/// it's Zig that makes it, or the compiler ZAKURO_ANDROID_CC names w/ its arguments, the NDK's clang say
pub fn for_android(rom: &Path, folder: &Path, download_compiler: bool) -> Result<(), String> {
    let program_id = zakuro_fs::Title::load(rom).map_err(|error| error.to_string())?.program_id();
    let update = crate::library::addons_beside(rom).and_then(|(update, _, _)| update).map(|update| update.path);
    println!("recompiling {program_id:016X} for Android, update: {update:?}");
    println!("progress 0 Getting ready to build");
    let compiler = match std::env::var("ZAKURO_ANDROID_CC").ok().filter(|named| !named.is_empty()) {
        Some(named) => {
            let words: Vec<&str> = named.split_whitespace().collect();
            Compiler::new(words[0], &words[1..])
        }
        None => crate::zig::for_android(zig(download_compiler)?),
    };
    println!("progress 0.05 Turning the game's code into C");
    std::fs::create_dir_all(folder).map_err(|error| format!("{} can't be made: {error}", folder.display()))?;
    let work = folder.join("phone file being made");
    let made = build_into(rom, update.as_deref(), program_id, &work, compiler);
    // the C is the game's own code and big, none of it stays
    let result = made.and_then(|library| {
        let to = folder.join(format!("{program_id:016X}.so"));
        let _ = std::fs::remove_file(&to);
        std::fs::rename(&library, &to).map_err(|error| format!("{} can't be written: {error}", to.display()))?;
        Ok(to)
    });
    let _ = std::fs::remove_dir_all(&work);
    println!("installed {}", result?.display());
    println!("progress 1 Done");
    Ok(())
}

/// builds the library in a folder of its own, leaving the one this computer uses alone
fn build_into(rom: &Path, update: Option<&Path>, program_id: u64, work: &Path, compiler: Compiler) -> Result<PathBuf, String> {
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work).map_err(|error| format!("{} can't be made: {error}", work.display()))?;
    let changes = Changes::read(rom, update, program_id, None);
    let files = |path: &str| changes.as_ref()?.module(path);
    let mut options = build::Options { dir: Some(work), compiler: Some(compiler), background: true, ..build::Options::default() };
    if let Some(changes) = &changes {
        options.mods = recomp3ds::Mods { code: changes.code.as_deref(), exheader: changes.exheader.as_deref(), romfs: Some(&files) };
    }
    build::build(rom, &options, &said)
}

/// recompiles the game at rom, its code and its modules the way its update and its mods in data_dir leave them when they change any
#[allow(clippy::too_many_arguments)]
fn recompile(
    rom: &Path,
    update: Option<&Path>,
    program_id: u64,
    name: &str,
    data_dir: Option<&Path>,
    compiler: Compiler,
    cancel: &AtomicBool,
    events: &(dyn Fn(Event) + Sync),
) -> Result<PathBuf, String> {
    let changes = Changes::read(rom, update, program_id, data_dir);
    let files = |path: &str| changes.as_ref()?.module(path);
    log::info!("recompiling {name} with {}", compiler.describe());
    let mut options = build::Options { cancel: Some(cancel), compiler: Some(compiler), background: true, ..build::Options::default() };
    if let Some(changes) = &changes {
        log::info!(
            "recompiling {name} with its update or mods, which change {}. the library replaces one made without them, and should they go, the functions they changed run in the interpreter",
            changes.describe()
        );
        options.mods = recomp3ds::Mods { code: changes.code.as_deref(), exheader: changes.exheader.as_deref(), romfs: Some(&files) };
    }
    build::build(rom, &options, events)
}

/// what a game's mods change in what gets recompiled
struct Changes {
    /// the code, decompressed, when they change it
    code: Option<Vec<u8>>,
    /// the game's modules and static.crs they replace or patch, by their paths in the RomFS, w/ their bytes
    modules: Vec<(String, Vec<u8>)>,
    /// the exheader they give, it says where the code's segments lie
    exheader: Option<Vec<u8>>,
}

impl Changes {
    /// what the update at update and the mods in data_dir change for the game at rom, none when they leave its code and its modules alone
    fn read(rom: &Path, update: Option<&Path>, program_id: u64, data_dir: Option<&Path>) -> Option<Changes> {
        let modded = data_dir.is_some_and(|data_dir| zakuro_core::mods::present(data_dir, program_id));
        if !modded && update.is_none() {
            return None;
        }
        let mut title = zakuro_fs::Title::load(rom).inspect_err(|error| log::warn!("mods: {}: {error}", rom.display())).ok()?;
        let updated = update.is_some_and(|update| zakuro_core::loader::attach_update(&mut title, update));
        // the mods' exheader, or the update's, it says where its code's segments are
        let exheader = data_dir
            .and_then(|data_dir| zakuro_core::mods::exheader(&title, data_dir))
            .map(|(bytes, _)| bytes)
            .or_else(|| updated.then(|| title.exheader_bytes().to_vec()));
        zakuro_core::mods::lay(&mut title, data_dir);
        let code = match zakuro_core::mods::code(&title, data_dir) {
            Ok((code, modded)) => (modded || updated).then_some(code),
            Err(error) => {
                log::warn!("mods: the game's code can't be read: {error}");
                None
            }
        };
        // 3dsrecomp reads the modules the game has, the update's version of one, and the mods' over either,
        // one either adds is left to the interpreter
        let mut modules = match (title.update(), &title.romfs) {
            (Some(update), Some(game)) => update_modules(&update.title, game),
            _ => Vec::new(),
        };
        if let (Some(layered), Some(game)) = (&title.layered, &title.romfs) {
            for (path, bytes) in layered.modded_files(|path| is_module(path) && game.lookup(path).is_ok()) {
                modules.retain(|(at, _)| !at.eq_ignore_ascii_case(&path));
                modules.push((path, bytes));
            }
        }
        (code.is_some() || !modules.is_empty()).then_some(Changes { code, modules, exheader })
    }

    /// the bytes the mods put in place of the module at path
    fn module(&self, path: &str) -> Option<Vec<u8>> {
        self.modules.iter().find(|(at, _)| at.eq_ignore_ascii_case(path)).map(|(_, bytes)| bytes.clone())
    }

    /// what they change, the code and the modules by path
    fn describe(&self) -> String {
        let code = self.code.as_ref().map(|_| "the code");
        code.into_iter().chain(self.modules.iter().map(|(path, _)| path.as_str())).collect::<Vec<_>>().join(", ")
    }
}

/// the modules of the game an update has a version of, by their paths, w/ that version's bytes,
/// w/ the mods over the update when there are any
fn update_modules(update: &zakuro_fs::Title, game: &zakuro_fs::RomFs) -> Vec<(String, Vec<u8>)> {
    let Some(romfs) = &update.romfs else { return Vec::new() };
    let modded: Vec<(String, Vec<u8>)> = update.layered.as_ref().map(|layered| layered.modded_files(is_module)).unwrap_or_default();
    let mut modules = Vec::new();
    let Ok(root) = romfs.root() else { return modules };
    let mut pending = vec![(String::new(), root)];
    while let Some((path, dir)) = pending.pop() {
        for (_, file) in romfs.files(&dir) {
            let path = if path.is_empty() { file.name.clone() } else { format!("{path}/{}", file.name) };
            if !is_module(&path) || game.lookup(&path).is_err() {
                continue;
            }
            let bytes = match modded.iter().find(|(at, _)| at.eq_ignore_ascii_case(&path)) {
                Some((_, bytes)) => Some(bytes.clone()),
                None => update.read_romfs(&file, 0, file.data_size as usize).map(<[u8]>::to_vec),
            };
            modules.extend(bytes.map(|bytes| (path, bytes)));
        }
        for (_, child) in romfs.subdirs(&dir) {
            pending.push((if path.is_empty() { child.name.clone() } else { format!("{path}/{}", child.name) }, child));
        }
    }
    modules
}

/// is the RomFS file at path code 3dsrecomp reads, a CRO module or the static module that describes the executable
fn is_module(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    path.ends_with(".cro") || path == "static.crs"
}

#[cfg(test)]
mod tests {
    use super::*;
    use zakuro_fs::romfs_build::{self, BuildFile};

    #[test]
    fn the_build_moves_the_stage_along() {
        let generated = Event::Generated { files: 279, bytes: 1, overrides: 0 };
        assert_eq!(Stage::after(&generated), Some(Stage::Compiling { done: 0, total: 1 }));
        assert_eq!(Stage::after(&Event::Compiled { done: 140, total: 279 }), Some(Stage::Compiling { done: 140, total: 279 }));
        assert_eq!(Stage::after(&Event::Installed("/x".into())), Some(Stage::Installing));
        assert_eq!(Stage::after(&Event::Note("hm".to_owned())), None);
        assert!(Stage::Compiling { done: 140, total: 279 }.fraction() > 0.5);
    }

    /// the id of the game the tests make, no real game has it
    const PROGRAM_ID: u64 = 0x0004_0000_0FF3_DE00;

    fn put(out: &mut [u8], at: usize, bytes: &[u8]) {
        out[at..at + bytes.len()].copy_from_slice(bytes);
    }

    /// writes a decrypted .cxi to a file named after test, its code all text and its RomFS holding files
    fn rom(test: &str, code: &[u8], files: &[(&str, &[u8])]) -> PathBuf {
        // the NCCH header (never encrypted), the exheader after it, and the ExeFS at 0x600 w/ .code its only file
        let mut out = vec![0; 0x800];
        put(&mut out, 0x100, b"NCCH");
        put(&mut out, 0x118, &PROGRAM_ID.to_le_bytes());
        out[0x18F] = 0x04;
        put(&mut out, 0x1A0, &3u32.to_le_bytes());
        put(&mut out, 0x210, &[0x0010_0000, 1, code.len() as u32].map(u32::to_le_bytes).concat());
        put(&mut out, 0x600, b".code");
        put(&mut out, 0x60C, &(code.len() as u32).to_le_bytes());
        out.extend_from_slice(code);
        // the RomFS, an IVFC header w/o hashes and level 3 right after
        let files: Vec<_> = files.iter().map(|(path, data)| BuildFile { path: path.to_string(), data: data.to_vec() }).collect();
        let at = out.len().next_multiple_of(0x200);
        out.resize(at + 0x60, 0);
        put(&mut out, at, b"IVFC");
        put(&mut out, at + 0x04, &0x0001_0000u32.to_le_bytes());
        out[at + 0x4C] = 4;
        out.extend(romfs_build::build(&files));
        let size = (out.len() - at).div_ceil(0x200) as u32;
        put(&mut out, 0x1B0, &((at / 0x200) as u32).to_le_bytes());
        put(&mut out, 0x1B4, &size.to_le_bytes());
        let path = std::env::temp_dir().join(format!("zakuro-recompile-{}-{test}.cxi", std::process::id()));
        std::fs::write(&path, out).unwrap();
        path
    }

    fn write(path: &Path, data: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, data).unwrap();
    }

    /// what a mod does to the code and to the game's modules is what gets recompiled, and a mod of other files changes nothing recompiled
    #[test]
    fn the_code_and_the_modules_a_mod_changes_are_found() {
        let files: [(&str, &[u8]); 4] = [("static.crs", b"crs"), ("cro/Battle.cro", b"battle"), ("cro/Field.cro", b"field"), ("a.bin", b"a")];
        let rom = rom("found", &[0; 8], &files);
        let data_dir = std::env::temp_dir().join(format!("zakuro-recompile-{}-found", std::process::id()));
        let mods = zakuro_core::mods::dir(&data_dir, PROGRAM_ID);
        assert!(Changes::read(&rom, None, PROGRAM_ID, Some(&data_dir)).is_none());
        write(&mods.join("romfs/a.bin"), b"b");
        write(&mods.join("romfs/cro/Extra.cro"), b"extra");
        assert!(Changes::read(&rom, None, PROGRAM_ID, Some(&data_dir)).is_none(), "neither the code nor the game's modules changed");

        let ips = |data: &[u8]| [&b"PATCH"[..], &[0, 0, 0, 0, data.len() as u8], data, b"EOF"].concat();
        write(&mods.join("exefs/code.ips"), &ips(&[0xAA]));
        write(&mods.join("romfs/cro/battle.cro"), b"modded battle");
        write(&mods.join("romfs_ext/static.crs.ips"), &ips(b"C"));
        let changes = Changes::read(&rom, None, PROGRAM_ID, Some(&data_dir)).unwrap();
        assert_eq!(changes.code.as_deref(), Some(&[0xAA, 0, 0, 0, 0, 0, 0, 0][..]));
        assert_eq!(changes.module("cro/Battle.cro").as_deref(), Some(&b"modded battle"[..]));
        assert_eq!(changes.module("static.crs").as_deref(), Some(&b"Crs"[..]));
        assert_eq!(changes.module("cro/Field.cro"), None);
        assert_eq!(changes.module("cro/Extra.cro"), None);
        let mut described: Vec<String> = changes.describe().split(", ").map(str::to_owned).collect();
        described.sort();
        assert_eq!(described, ["cro/Battle.cro", "static.crs", "the code"]);

        std::fs::remove_dir_all(data_dir).unwrap();
        std::fs::remove_file(rom).unwrap();
    }

    /// a mod's exheader.bin replaces the game's when it's the game's own w/ its code made longer,
    /// and goes to 3dsrecomp, one that looks like another game's, or still encrypted, gets left out
    #[test]
    fn a_mods_exheader_is_taken_when_it_is_the_games() {
        let rom = rom("exheader", &[0; 8], &[]);
        let data_dir = std::env::temp_dir().join(format!("zakuro-recompile-{}-exheader", std::process::id()));
        let mods = zakuro_core::mods::dir(&data_dir, PROGRAM_ID);
        let mut exheader = vec![0; 0x800];
        put(&mut exheader, 0x10, &[0x0010_0000, 1, 12].map(u32::to_le_bytes).concat());
        write(&mods.join("exheader.bin"), &exheader);
        write(&mods.join("code.bin"), &[0xAA; 12]);
        let laid = || {
            let mut title = zakuro_fs::Title::load(&rom).unwrap();
            zakuro_core::mods::lay(&mut title, Some(&data_dir));
            title.exheader.text.size
        };
        assert_eq!(laid(), 12);
        let changes = Changes::read(&rom, None, PROGRAM_ID, Some(&data_dir)).unwrap();
        assert_eq!(changes.exheader.as_deref().map(<[u8]>::len), Some(0x400));
        assert_eq!(changes.code.as_deref(), Some(&[0xAA; 12][..]));

        put(&mut exheader, 0x10, &0x0020_0000u32.to_le_bytes());
        write(&mods.join("exheader.bin"), &exheader);
        assert_eq!(laid(), 8, "another game's exheader is left out");
        assert!(Changes::read(&rom, None, PROGRAM_ID, Some(&data_dir)).unwrap().exheader.is_none());

        std::fs::remove_dir_all(data_dir).unwrap();
        std::fs::remove_file(rom).unwrap();
    }

    /// a made-up game's phone file is an arm64 library that asks only for what Android has, made w/ Zig like a player's
    /// not run by itself since it downloads Zig: cargo test -- --ignored phone_file
    #[test]
    #[ignore = "downloads Zig"]
    fn a_phone_file_needs_only_what_phones_have() {
        // mov, add, ldr, adds, then vmov, vcvt, vadd, vsqrt and vabs of a float, vsqrt and vabs of a double, clz, rev, bx lr
        let words = [
            0xE3A0_0005u32, 0xE080_1000, 0xE591_2000, 0xE093_4005, 0xEE00_0A10, 0xEEB8_0AC0, 0xEE30_0A00, 0xEEB1_0AC0, 0xEEB0_0AC0,
            0xEEB1_0BC0, 0xEEB0_0BC0, 0xE16F_3F14, 0xE6BF_3F33, 0xE12F_FF1E,
        ];
        let mut code: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        code.resize(0x1000, 0);
        let rom = rom("phone-file", &code, &[]);
        let folder = rom.parent().unwrap().join("phone");
        for_android(&rom, &folder, true).unwrap();
        let made = std::fs::read_dir(&folder).unwrap().flatten().map(|entry| entry.path()).find(|path| path.extension().is_some_and(|end| end == "so")).unwrap();
        println!("made {}", made.display());
        let bytes = std::fs::read(&made).unwrap();
        let half = |at: usize| u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap());
        let long = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap()) as usize;
        assert_eq!(&bytes[..5], b"\x7fELF\x02");
        // a shared library for arm64
        assert_eq!((half(16), half(18)), (3, 183));
        // the functions and libraries it asks the phone for
        let (table, each, count) = (long(40), usize::from(half(58)), usize::from(half(60)));
        let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        // each section's kind, place, size, and the section its names are in
        let sections: Vec<(u32, usize, usize, usize)> =
            (0..count).map(|i| table + i * each).map(|at| (word(at + 4), long(at + 24), long(at + 32), word(at + 40) as usize)).collect();
        let name = |names: usize, at: usize| -> String {
            let start = sections[names].1 + at;
            bytes[start..].iter().take_while(|byte| **byte != 0).map(|byte| *byte as char).collect()
        };
        const DYNAMIC: u32 = 6;
        const SYMBOLS: u32 = 11;
        let (_, at, size, names) = *sections.iter().find(|section| section.0 == SYMBOLS).unwrap();
        let functions: Vec<String> = (1..size / 24).map(|i| at + i * 24).filter(|at| half(at + 6) == 0).map(|at| name(names, word(at) as usize)).collect();
        let phones_have = ["memcpy", "memset", "memmove", "sqrt", "sqrtf", "fabs", "__cxa_finalize", "__cxa_atexit", "__register_atfork"];
        assert!(functions.iter().all(|function| phones_have.contains(&function.as_str())), "it asks for {functions:?}");
        let (_, at, size, names) = *sections.iter().find(|section| section.0 == DYNAMIC).unwrap();
        let libraries: Vec<String> = (0..size / 16).map(|i| at + i * 16).filter(|at| long(*at) == 1).map(|at| name(names, long(at + 8))).collect();
        assert!(libraries.iter().all(|library| library == "libc.so" || library == "libdl.so"), "it asks for {libraries:?}");
        println!("it asks for {functions:?} of {libraries:?}");
    }

    #[test]
    fn modules_are_cro_files_and_static_crs() {
        assert!(is_module("cro/Battle.cro") && is_module("Battle.CRO") && is_module("static.crs"));
        assert!(!is_module("cro/static.crs") && !is_module("cro/Battle.crr") && !is_module("a.bin"));
    }
}
