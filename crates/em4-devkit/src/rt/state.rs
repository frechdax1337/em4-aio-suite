//! The plugin's single global state, created once when the plugin switches on.

use super::game::Game;
use crate::config::Settings;
use crate::logstore::{Event, LogStore};
use serde_json::json;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64};
use std::sync::{Mutex, OnceLock};

pub struct State {
    pub settings: Settings,
    /// Folder of the plugin file (`<game>\scripts`).
    pub dir: PathBuf,
    /// The plugin's working folder (`<game>\scripts\em4-devkit`).
    pub work: PathBuf,
    pub store: LogStore,
    pub game: Game,
    events: Mutex<Option<BufWriter<File>>>,
    /// Game loop iterations seen by the main-thread hook.
    pub frames: AtomicU64,
    pub main_thread: AtomicU32,
    pub hooks: Hooks,
}

/// Which hooks are live.
#[derive(Default)]
pub struct Hooks {
    pub main_loop: AtomicBool,
    pub logger: AtomicBool,
    pub cint_errors: AtomicBool,
}

static STATE: OnceLock<State> = OnceLock::new();

pub fn get() -> Option<&'static State> {
    STATE.get()
}

pub fn init(settings: Settings, dir: PathBuf, game: Game) -> Option<&'static State> {
    let work = dir.join("em4-devkit");
    let _ = std::fs::create_dir_all(work.join("run"));
    let events = File::create(work.join("events.jsonl"))
        .ok()
        .map(BufWriter::new);
    let state = State {
        settings,
        dir,
        work,
        store: LogStore::new(),
        game,
        events: Mutex::new(events),
        frames: AtomicU64::new(0),
        main_thread: AtomicU32::new(0),
        hooks: Hooks::default(),
    };
    STATE.set(state).ok()?;
    STATE.get()
}

impl State {
    /// Appends one event to `events.jsonl` and flushes, so the file is complete after a crash.
    pub fn write_event(&self, event: &Event) {
        let value = match event {
            Event::Line(l) => json!({"event": "log", "line": l}),
            Event::Error(e) => json!({"event": "script_error", "error": e}),
        };
        if let Ok(mut guard) = self.events.lock() {
            if let Some(w) = guard.as_mut() {
                let _ = writeln!(w, "{value}");
                let _ = w.flush();
            }
        }
    }
}
