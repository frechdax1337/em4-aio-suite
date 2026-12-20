//! The plugin's own log, `scripts\em4-devkit.log` (truncated at start). Failing to log never
//! affects the game.

use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;

static LOG: Mutex<Option<File>> = Mutex::new(None);

pub fn open(path: &Path) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut guard) = LOG.lock() {
        *guard = File::create(path).ok();
    }
}

/// Appends one line, unbuffered so the last line survives a crash.
pub fn line(message: impl AsRef<str>) {
    if let Ok(mut guard) = LOG.lock() {
        if let Some(file) = guard.as_mut() {
            let _ = writeln!(file, "{}", message.as_ref());
        }
    }
}
