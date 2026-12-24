//! Zakuro on Android: where its files go, and what only the app's activity (PlayActivity.java) can do or tell, the
//! system's file picker, fingers, controllers, the Back button and the vibration
//!
//! The saves, settings, mods and the log are in the app's own folder on the shared storage, which a computer sees over
//! USB; recompiled code is in its private one, the only place Android runs a program's code from.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use gilrs::Button;
use jni::objects::{JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jfloat, jint};
use jni::{JNIEnv, JavaVM};
use winit::event::TouchPhase;
use winit::platform::android::activity::AndroidApp;

use crate::pro_controller::Report;

static APP: OnceLock<AndroidApp> = OnceLock::new();

/// what a file's picked for
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum For {
    /// a game, copied into the games folder
    Game = 0,
    /// a game's code recompiled on a computer, copied to where Zakuro loads it from
    Code = 1,
    /// a picture for the library or the cameras
    Background = 2,
    Camera = 3,
}

#[derive(Debug, Clone)]
pub enum Event {
    Touch(TouchPhase, u64, [f32; 2]),
    Back,
    /// a file being copied in, how much of it so far
    Copying(f32),
    Picked(For, PathBuf),
    /// nothing came of it, w/ why unless the player changed their mind
    NotPicked(Option<String>),
}

#[derive(Default)]
struct State {
    events: VecDeque<Event>,
    pad: Report,
    /// a controller was used since the last look
    pad_used: bool,
}

static STATE: Mutex<State> = Mutex::new(State { events: VecDeque::new(), pad: Report { buttons: Vec::new(), left: [0.0; 2], right: [0.0; 2] }, pad_used: false });

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// the app's folder on the shared storage, or its private one on a device w/o any
fn shared() -> PathBuf {
    let app = APP.get().expect("the app started");
    app.external_data_path().or_else(|| app.internal_data_path()).unwrap_or_else(|| PathBuf::from("/data/local/tmp"))
}

/// Zakuro's own folder: saves, backups, mods, settings and zakuro.log
pub fn data_dir() -> PathBuf {
    shared().join("zakuro")
}

pub fn games_dir() -> PathBuf {
    shared().join("games")
}

/// keeps the app, and points what looks for the system's folders by their usual names on Linux at the app's
pub fn start(app: AndroidApp) {
    let private = app.internal_data_path().unwrap_or_else(|| PathBuf::from("/data/local/tmp"));
    let _ = APP.set(app);
    let shared = shared();
    let _ = std::fs::create_dir_all(data_dir());
    let _ = std::fs::create_dir_all(games_dir());
    // safe bc nothing else runs yet
    unsafe {
        std::env::set_var("HOME", &private);
        // the recompiled code, see recomp_abi::library_dir
        std::env::set_var("XDG_DATA_HOME", &private);
        std::env::set_var("XDG_CACHE_HOME", private.join("cache"));
        std::env::set_var("XDG_CONFIG_HOME", &shared);
        std::env::set_var("TMPDIR", private.join("cache"));
        // zakuro-env.txt in its folder: the variables Zakuro reads on a computer, NAME=value a line, for testing
        if let Ok(text) = std::fs::read_to_string(data_dir().join("zakuro-env.txt")) {
            for (name, value) in text.lines().filter_map(|line| line.trim().split_once('=')).filter(|(name, _)| !name.is_empty() && !name.starts_with('#')) {
                std::env::set_var(name, value);
            }
        }
    }
    let _ = std::fs::create_dir_all(private.join("cache"));
    let _ = std::fs::create_dir_all(private.join("3dsrecomp"));
}

pub fn event_loop() -> Result<winit::event_loop::EventLoop<()>, winit::error::EventLoopError> {
    use winit::platform::android::EventLoopBuilderExtAndroid;
    winit::event_loop::EventLoop::builder().with_android_app(APP.get().expect("the app started").clone()).build()
}

/// calls one of the activity's methods
fn activity(call: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<()>) {
    let Some(app) = APP.get() else { return };
    // safe bc both are the app's, which is there as long as the program
    let done = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }.and_then(|vm| {
        let mut env = vm.attach_current_thread()?;
        let object = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
        let done = call(&mut env, &object);
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
        done
    });
    if let Err(error) = done {
        log::warn!("the activity: {error}");
    }
}

/// opens the system's file picker, the file picked is copied to a folder, under its own name or the one given
pub fn pick(what: For, folder: &Path, name: &str) {
    let (folder, name) = (folder.display().to_string(), name.to_owned());
    activity(|env, object| {
        let (folder, name) = (env.new_string(folder)?, env.new_string(name)?);
        env.call_method(object, "pick", "(ILjava/lang/String;Ljava/lang/String;)V", &[JValue::Int(what as jint), (&folder).into(), (&name).into()]).map(|_| ())
    });
}

pub fn buzz(ms: u32) {
    activity(|env, object| env.call_method(object, "buzz", "(I)V", &[JValue::Int(ms as jint)]).map(|_| ()));
}

/// leaves the app like its Home button would, it stays as it is
pub fn leave() {
    activity(|env, object| env.call_method(object, "moveTaskToBack", "(Z)Z", &[JValue::Bool(1)]).map(|_| ()));
}

/// what happened since the last call, up to the lift of a finger that came down in it: each press lasts a frame at least
pub fn events() -> Vec<Event> {
    let mut state = state();
    let mut taken = Vec::new();
    let mut down = false;
    while let Some(event) = state.events.front() {
        match event {
            Event::Touch(TouchPhase::Started, ..) => down = true,
            Event::Touch(TouchPhase::Ended | TouchPhase::Cancelled, ..) if down => break,
            _ => {}
        }
        taken.extend(state.events.pop_front());
    }
    taken
}

/// the controllers, as one
pub fn pad() -> Report {
    state().pad.clone()
}

pub fn take_pad_used() -> bool {
    std::mem::take(&mut state().pad_used)
}

/// the games' own code for this kind of phone, the only kind that loads here
pub fn is_our_code(path: &Path) -> bool {
    let mut head = [0u8; 20];
    let read = std::fs::File::open(path).and_then(|mut file| std::io::Read::read_exact(&mut file, &mut head)).is_ok();
    // ELF, and its machine: 183 is arm64, 62 is x86-64
    let machine = if cfg!(target_arch = "aarch64") { 183 } else { 62 };
    read && head.starts_with(b"\x7FELF") && u16::from_le_bytes([head[18], head[19]]) == machine
}

fn button(code: jint) -> Option<Button> {
    Some(match code {
        96 => Button::South,
        97 => Button::East,
        99 => Button::West,
        100 => Button::North,
        102 => Button::LeftTrigger,
        103 => Button::RightTrigger,
        104 => Button::LeftTrigger2,
        105 => Button::RightTrigger2,
        106 => Button::LeftThumb,
        107 => Button::RightThumb,
        108 => Button::Start,
        109 => Button::Select,
        110 => Button::Mode,
        19 => Button::DPadUp,
        20 => Button::DPadDown,
        21 => Button::DPadLeft,
        22 => Button::DPadRight,
        _ => return None,
    })
}

fn hold(pad: &mut Report, button: Button, down: bool) {
    pad.buttons.retain(|held| *held != button);
    if down {
        pad.buttons.push(button);
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_stickerstarpc_PlayActivity_touch(_: JNIEnv, _: JClass, phase: jint, id: jint, x: jfloat, y: jfloat) {
    let phase = match phase {
        0 => TouchPhase::Started,
        1 => TouchPhase::Moved,
        2 => TouchPhase::Ended,
        _ => TouchPhase::Cancelled,
    };
    let mut state = state();
    // only where a finger is now matters, not each step on the way
    if let (TouchPhase::Moved, Some(Event::Touch(TouchPhase::Moved, last, at))) = (phase, state.events.back_mut()) {
        if *last == id as u64 {
            *at = [x, y];
            return;
        }
    }
    state.events.push_back(Event::Touch(phase, id as u64, [x, y]));
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_stickerstarpc_PlayActivity_key(_: JNIEnv, _: JClass, code: jint, down: jboolean) -> jboolean {
    let mut state = state();
    if code == 4 {
        if down != 0 {
            state.events.push_back(Event::Back);
        }
        return 1;
    }
    let Some(button) = button(code) else { return 0 };
    hold(&mut state.pad, button, down != 0);
    state.pad_used = true;
    1
}

/// a controller's sticks, its d-pad and triggers when they're axes, up positive
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
extern "system" fn Java_io_github_stickerstarpc_PlayActivity_axes(_: JNIEnv, _: JClass, lx: jfloat, ly: jfloat, rx: jfloat, ry: jfloat, hat_x: jfloat, hat_y: jfloat, left: jfloat, right: jfloat) {
    let mut state = state();
    state.pad.left = [lx, ly];
    state.pad.right = [rx, ry];
    for (button, down) in [
        (Button::DPadLeft, hat_x < -0.5),
        (Button::DPadRight, hat_x > 0.5),
        (Button::DPadUp, hat_y > 0.5),
        (Button::DPadDown, hat_y < -0.5),
        (Button::LeftTrigger2, left > 0.4),
        (Button::RightTrigger2, right > 0.4),
    ] {
        hold(&mut state.pad, button, down);
    }
    if lx.hypot(ly).max(rx.hypot(ry)) > 0.4 || !state.pad.buttons.is_empty() {
        state.pad_used = true;
    }
}

/// how a pick is going: copied so far (below 1), done w/ its path, or failed w/ why (none when it was only called off)
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_stickerstarpc_PlayActivity_picked(mut env: JNIEnv, _: JClass, what: jint, fraction: jfloat, path: JString, error: JString) {
    let what = match what {
        0 => For::Game,
        1 => For::Code,
        2 => For::Background,
        _ => For::Camera,
    };
    let mut text = |string: &JString| if string.is_null() { None } else { env.get_string(string).ok().map(String::from) };
    let event = match (text(&path), text(&error)) {
        (Some(path), _) => Event::Picked(what, path.into()),
        (None, error) if fraction < 0.0 => Event::NotPicked(error),
        _ => Event::Copying(fraction),
    };
    state().events.push_back(event);
}
