//! the channel to RecompLauncher for Recomp Achievements (github.com/elripalda/RecompAchievements, docs/SPEC.md, version 1):
//! the launcher starts the game w/ RL_SESSION naming a pipe, each side sends one JSON object a line
//! this is an "events" recomp: Zakuro's own code decides an achievement is earned and fires its event name,
//! the launcher's list maps names to achievements and does the toast, the saving and the Ranked checks
//! started w/o the launcher it does nothing, but for RL_ACH_TEST=1, which writes what it would send to rl_achievements_test.log

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

/// what the launcher told us
#[derive(Debug, Default, Clone)]
pub struct Heard {
    /// the launcher shows the toasts, ours stay hidden
    pub quiet: bool,
}

pub struct LauncherLink {
    session: Option<String>,
    game: String,
    version: String,
    pipe: Option<std::fs::File>,
    from_launcher: Option<Receiver<String>>,
    /// lines that matter, kept till they're sent, oldest first
    waiting: VecDeque<String>,
    last_try: Option<Instant>,
    test_log: Option<std::fs::File>,
    pub heard: Heard,
    last_presence: Option<(String, Instant)>,
}

/// a JSON string, quoted and escaped
fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl LauncherLink {
    /// game is the recomp's RecompLauncher id, version its own
    pub fn new(game: &str, version: &str) -> LauncherLink {
        let session = std::env::var("RL_SESSION").ok().filter(|session| !session.is_empty());
        let test_log = (session.is_none() && std::env::var("RL_ACH_TEST").is_ok_and(|value| value == "1"))
            .then(|| std::env::var("RL_ACH_TEST_LOG").unwrap_or_else(|_| "rl_achievements_test.log".to_owned()))
            .and_then(|path| std::fs::OpenOptions::new().create(true).append(true).open(path).ok());
        LauncherLink {
            session,
            game: game.to_owned(),
            version: version.to_owned(),
            pipe: None,
            from_launcher: None,
            waiting: VecDeque::new(),
            last_try: None,
            test_log,
            heard: Heard::default(),
            last_presence: None,
        }
    }

    /// started by RecompLauncher
    pub fn active(&self) -> bool {
        self.session.is_some()
    }

    fn connect(&mut self) {
        let Some(session) = &self.session else { return };
        if self.pipe.is_some() || self.last_try.is_some_and(|at| at.elapsed() < Duration::from_secs(2)) {
            return;
        }
        self.last_try = Some(Instant::now());
        let Ok(pipe) = std::fs::OpenOptions::new().read(true).write(true).open(session) else { return };
        let Ok(reader) = pipe.try_clone() else { return };
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(reader).lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        self.pipe = Some(pipe);
        self.from_launcher = Some(receive);
        log::info!("recomp achievements: connected to RecompLauncher");
        let hello = format!(
            "{{\"t\":\"hello\",\"sdk\":\"zakuro-qol 1\",\"console\":\"3ds\",\"memory\":0,\"game\":{},\"version\":{}}}",
            quote(&self.game),
            quote(&self.version)
        );
        self.write_now(&hello);
    }

    fn write_now(&mut self, line: &str) -> bool {
        let Some(pipe) = &mut self.pipe else { return false };
        if pipe.write_all(format!("{line}\n").as_bytes()).and_then(|()| pipe.flush()).is_ok() {
            true
        } else {
            log::info!("recomp achievements: the launcher went away, looking for it again");
            self.pipe = None;
            self.from_launcher = None;
            false
        }
    }

    /// a line that matters: sent now, or kept till it can be
    fn send(&mut self, line: String) {
        if let Some(log) = &mut self.test_log {
            let _ = writeln!(log, "{line}");
        }
        if self.session.is_some() {
            self.waiting.push_back(line);
            self.flush();
        }
    }

    fn flush(&mut self) {
        self.connect();
        while let Some(line) = self.waiting.front().cloned() {
            if !self.write_now(&line) {
                break;
            }
            self.waiting.pop_front();
        }
    }

    /// once a frame: hears the launcher, finds it again if it went away
    pub fn frame(&mut self) {
        if self.session.is_none() {
            return;
        }
        self.flush();
        let mut gone = false;
        if let Some(receive) = &self.from_launcher {
            loop {
                match receive.try_recv() {
                    Ok(line) => {
                        if line.contains("\"t\":\"quiet\"") || line.contains("\"t\": \"quiet\"") {
                            self.heard.quiet = true;
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        gone = true;
                        break;
                    }
                }
            }
        }
        if gone {
            self.pipe = None;
            self.from_launcher = None;
        }
    }

    /// an achievement's event, earned now, or already had (earlier) when it came w/ a loaded save
    pub fn event(&mut self, name: &str, frame: u64, earlier: bool) {
        let earlier = if earlier { ",\"earlier\":true" } else { "" };
        self.send(format!("{{\"t\":\"event\",\"name\":{},\"frame\":{frame}{earlier}}}", quote(name)));
    }

    pub fn save_loaded(&mut self, frame: u64) {
        self.send(format!("{{\"t\":\"save_loaded\",\"frame\":{frame}}}"));
    }

    /// unlocks from now on can't count as Ranked: a cheat or a save state was used
    pub fn casual(&mut self, reason: &str) {
        self.send(format!("{{\"t\":\"casual\",\"reason\":{}}}", quote(reason)));
    }

    /// what the player's doing, sent when it changes, at most every 5 seconds
    pub fn presence(&mut self, text: &str) {
        if self.session.is_none() || self.pipe.is_none() {
            return;
        }
        if self.last_presence.as_ref().is_some_and(|(said, at)| said == text || at.elapsed() < Duration::from_secs(5)) {
            return;
        }
        self.last_presence = Some((text.to_owned(), Instant::now()));
        let line = format!("{{\"t\":\"presence\",\"text\":{}}}", quote(text));
        self.write_now(&line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_strings_are_escaped() {
        assert_eq!(quote("a \"b\"\\\n"), "\"a \\\"b\\\"\\\\\\n\"");
    }

    #[test]
    fn without_the_launcher_it_does_nothing() {
        let mut link = LauncherLink { session: None, ..LauncherLink::new("x", "1") };
        link.event("beat_final_boss", 10, false);
        link.frame();
        assert!(!link.active());
        assert!(link.waiting.is_empty());
    }
}
