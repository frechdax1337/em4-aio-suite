//! Minimal ASI loader for proxy mode: loads `*.asi` from `scripts` and
//! `plugins` beside the game and calls their `InitializeASI` export.
//!
//! This must NOT run under the loader lock (it calls `LoadLibrary` on
//! third-party code), so it is deferred to the first `DirectInput8Create`
//! call, which the game makes from ordinary code during input start-up.

use super::log;
use super::paths::wide;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

/// Plugin names that are this feature itself: the proxy embeds the widescreen
/// patch, so loading it a second time would only produce a refusal.
/// (`Emergency4.WidescreenFix.asi` is the upstream fix's file name.)
const OWN_NAMES: [&str; 2] = ["emergency4.widescreenfix.asi", "em4-widescreen.asi"];
const FOLDERS: [&str; 2] = ["scripts", "plugins"];

static LOADED: AtomicBool = AtomicBool::new(false);

/// Loads every plugin once per process.
pub fn load_plugins_once(game_dir: &Path) {
    if LOADED.swap(true, Ordering::AcqRel) {
        return;
    }
    for folder in FOLDERS {
        let dir = game_dir.join(folder);
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<_> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("asi")))
            .collect();
        // Deterministic order independent of the file system: case-insensitive by name.
        files.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
        for path in files {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if OWN_NAMES.contains(&name.as_str()) {
                log::line(format!(
                    "skipping {}: the widescreen fix is built into this loader.",
                    path.display()
                ));
                continue;
            }
            load_one(&path);
        }
    }
}

fn load_one(path: &Path) {
    let w = wide(path);
    // SAFETY: `w` is NUL-terminated. Loading a plugin runs its DllMain, which is the point.
    let module = unsafe { LoadLibraryW(w.as_ptr()) };
    if module.is_null() {
        // SAFETY: reads the calling thread's last-error value, set by the failed call above.
        let code = unsafe { GetLastError() };
        log::line(format!(
            "plugin {}: LoadLibrary failed (Windows error {code})",
            path.display()
        ));
        return;
    }
    // SAFETY: `module` is a valid module handle; the export name is NUL-terminated.
    let init = unsafe { GetProcAddress(module, c"InitializeASI".as_ptr() as *const u8) };
    match init {
        Some(f) => {
            log::line(format!(
                "plugin {}: loaded, calling InitializeASI",
                path.display()
            ));
            // SAFETY: by the ASI convention the export is `void InitializeASI(void)`.
            let f: unsafe extern "system" fn() = unsafe { std::mem::transmute(f) };
            unsafe { f() };
        }
        None => log::line(format!(
            "plugin {}: loaded (no InitializeASI export)",
            path.display()
        )),
    }
}
