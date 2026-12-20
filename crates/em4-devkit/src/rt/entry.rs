//! DLL entry points.
//!
//! `DllMain` only remembers the module handle. All work starts in `InitializeASI`, which the
//! suite's `dinput8.dll` proxy calls on the game's main thread while the game initialises its
//! input (outside the loader lock, before mods load their scripts). Unless the plugin is
//! switched on (see [`crate::config`]) it returns at once and touches nothing: no log, no
//! folder, no hooks.

use super::{diag, game::Game, hooks, pipe, state};
use crate::config;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN, GetModuleFileNameW,
    GetModuleHandleExW,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

static MODULE: AtomicUsize = AtomicUsize::new(0);
static STARTED: AtomicBool = AtomicBool::new(false);
const DLL_PROCESS_ATTACH: u32 = 1;

#[unsafe(no_mangle)]
pub extern "system" fn DllMain(module: HMODULE, reason: u32, _reserved: *mut c_void) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        MODULE.store(module as usize, Ordering::Release);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn InitializeASI() {
    let _ = std::panic::catch_unwind(start);
}

fn module_path() -> Option<PathBuf> {
    let module = MODULE.load(Ordering::Acquire);
    if module == 0 {
        return None;
    }
    let mut buf = vec![0u16; 32768];
    // SAFETY: valid module handle and a writable buffer of the stated length.
    let n = unsafe { GetModuleFileNameW(module as HMODULE, buf.as_mut_ptr(), buf.len() as u32) }
        as usize;
    (n > 0 && n < buf.len()).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..n])))
}

/// Keeps the DLL loaded for the life of the process: hooks point into it.
fn pin() {
    let mut h: HMODULE = std::ptr::null_mut();
    // SAFETY: the address is a function of this DLL; the out-pointer is valid.
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
            start as fn() as *const u16,
            &mut h,
        )
    };
}

fn start() {
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let Some(path) = module_path() else { return };
    let Some(dir) = path.parent().map(PathBuf::from) else {
        return;
    };
    let ini = std::fs::read_to_string(dir.join("em4-devkit.ini")).ok();
    let settings = config::resolve(ini.as_deref(), |k| std::env::var(k).ok());
    if !settings.enabled {
        return;
    }
    let game = Game::resolve();
    if game.console_execute.is_none() && game.calc.is_none() {
        // Not Em4.exe 1.3f (or not Emergency 4 at all): stay silent.
        return;
    }
    pin();
    diag::open(&dir.join("em4-devkit.log"));
    diag::line(format!(
        "em4-devkit {} (protocol {}) in process {}",
        env!("CARGO_PKG_VERSION"),
        crate::protocol::PROTOCOL_VERSION,
        std::process::id()
    ));
    diag::line(format!(
        "settings: suppress error box = {}, run prefix = {}",
        settings.suppress_error_box,
        settings.run_prefix.as_deref().unwrap_or("(probe)")
    ));
    diag::line(format!("checks:\n{}", game.report()));
    let Some(st) = state::init(settings, dir, game) else {
        diag::line("state already initialised");
        return;
    };
    // SAFETY: plain query of the calling thread's id.
    st.main_thread
        .store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
    pipe::clear_run_folders(st);

    for (name, result) in [
        ("logger", hooks::install_logger(st)),
        ("CINT message callback", hooks::ensure_errcb(st)),
        ("main loop", hooks::install_main_loop(st)),
    ] {
        match result {
            Ok(()) => diag::line(format!("hook {name}: on")),
            Err(e) => diag::line(format!("hook {name}: OFF ({e})")),
        }
    }
    if st.settings.suppress_error_box {
        hooks::set_nobox(st);
        diag::line("test mode: script error box suppressed");
    }
    pipe::start();
    diag::line("ready");
}
