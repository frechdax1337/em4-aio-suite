//! Start-up sequence shared by both modes: log, INI, recognise, plan, apply.
//!
//! Timing (see the README): `start` runs at `DLL_PROCESS_ATTACH` of the proxy
//! (or from `InitializeASI`). If the engine code is not recognisable yet
//! because a wrapper still has to unpack it, the work is deferred to the
//! first C-runtime start-up call (see [`super::trigger`]), which still runs
//! before the engine's static initialisers.

use super::paths::{Mode, Paths};
use super::{display, hooks, log, memory::LiveModule, snapshot, trigger};
use crate::config::{self, Config};
use crate::error::{Error, Kind, Result};
use crate::image::Image;
use crate::plan::{GATEWAY_SLOT, HookTargets, Plan, Settings};
use crate::recognize::{SETTER_COUNT, is_emergency4_host, recognize};
use crate::txn;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN, GetModuleHandleExW,
};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_READWRITE, VirtualAlloc,
    VirtualFree, VirtualProtect,
};
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentProcess};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Patched,
    /// Recognition or application refused; the game is untouched.
    Refused,
    /// The code section is still wrapped; try again later.
    StillPacked,
}

static STARTED: AtomicBool = AtomicBool::new(false);
static CONFIG: Mutex<Option<Config>> = Mutex::new(None);

/// Whether the host process is Emergency 4. Decided once at start, from the
/// main module's import table (see [`is_emergency4_host`]); the proxy loader
/// only runs plugins for such a host.
static HOST_IS_EM4: AtomicBool = AtomicBool::new(false);

pub fn host_is_emergency4() -> bool {
    HOST_IS_EM4.load(Ordering::Acquire)
}

/// Runs the whole sequence once per process.
///
/// Nothing observable happens (no log, no directory, no mutex, no hook)
/// until it is certain this copy will act: host identified, INI valid and
/// enabled (an invalid INI is the one exception: the user must be told),
/// and no other copy already owns the process.
pub fn start(paths: &Paths) {
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let image = match snapshot::main_module() {
        Ok(image) if is_emergency4_host(&image) => image,
        _ => return, // not our game: stay completely silent
    };
    HOST_IS_EM4.store(true, Ordering::Release);
    let config = match read_config(paths) {
        Ok(c) if !c.enabled => return, // switched off: touch nothing
        other => other,
    };
    if another_instance_owns_the_process() {
        return; // the other copy logs; do not truncate its file
    }
    log::open(&paths.log);
    log::line(format!(
        "em4-asi {VERSION} ({}) loaded from {}",
        if paths.mode == Mode::Proxy {
            "proxy mode"
        } else {
            "ASI mode"
        },
        paths.module.display()
    ));
    let config = match config {
        Ok(c) => c,
        Err(e) => {
            log::line(format!("Initialization stopped: {e}"));
            return;
        }
    };
    log::line(format!("settings read from {}", paths.ini.display()));
    if let Ok(mut slot) = CONFIG.lock() {
        *slot = Some(config);
    }
    if try_patch(&image) == Outcome::StillPacked {
        // The wrapper unpacks later and our hooks will be called into: keep
        // this DLL mapped before any shim can point at it.
        let armed = match pin_this_module() {
            Ok(()) => trigger::arm(&image),
            Err(e) => {
                log::line(format!("Initialization stopped: {e}"));
                0
            }
        };
        if armed == 0 {
            log::line(
                "Engine code is not available yet and no start-up hook point was found; nothing patched.",
            );
        } else {
            log::line(format!(
                "Engine code is still wrapped; waiting for the unpacked image ({armed} start-up hook(s))."
            ));
        }
    }
}

/// Second attempt, after the first C-runtime call following the unpacker.
pub fn retry_after_unpack() -> Outcome {
    match snapshot::main_module() {
        Ok(image) => try_patch(&image),
        Err(e) => {
            log::line(format!("Initialization stopped: {e}"));
            Outcome::Refused
        }
    }
}

fn another_instance_owns_the_process() -> bool {
    let name: Vec<u16> = format!("Local\\em4-aio-widescreen-{}\0", std::process::id())
        .encode_utf16()
        .collect();
    // SAFETY: `name` is NUL-terminated; the handle is intentionally kept for the process lifetime.
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        handle.is_null() || GetLastError() == ERROR_ALREADY_EXISTS
    }
}

/// A missing INI means defaults; any other read problem is an error (applying
/// defaults silently could put the game in fullscreen at the wrong size).
fn read_config(paths: &Paths) -> Result<Config> {
    match std::fs::read(&paths.ini) {
        Ok(bytes) => Config::parse(&config::decode_text(&bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(Error::config(format!(
            "cannot read {}: {e}",
            paths.ini.display()
        ))),
    }
}

fn current_config() -> Option<Config> {
    CONFIG.lock().ok().and_then(|c| c.clone())
}

/// Recognise, plan and apply. Never panics; every failure is logged and leaves
/// the game untouched.
fn try_patch(image: &Image) -> Outcome {
    let Some(config) = current_config() else {
        return Outcome::Refused;
    };
    match patch(image, &config) {
        Ok(()) => Outcome::Patched,
        Err(e) if e.kind == Kind::NotRecognised && image.code_looks_packed() => {
            log::line("engine code not recognisable yet (encrypted/packed).");
            Outcome::StillPacked
        }
        Err(e) => {
            log::line(format!("Initialization stopped: {e}"));
            log::line("No game memory was changed.");
            Outcome::Refused
        }
    }
}

fn patch(image: &Image, config: &Config) -> Result<()> {
    let layout = recognize(image)?;
    log::line("engine recognised:");
    layout
        .describe(image)
        .lines()
        .for_each(|l| log::line(format!("  {l}")));
    if image.base() != image.preferred_base() {
        log::line(format!(
            "note: module relocated ({:#010x} instead of {:#010x}); operands were already fixed up by the loader.",
            image.base(),
            image.preferred_base()
        ));
    }

    let (width, height) = config.resolve_resolution(display::desktop_resolution)?;
    let settings = Settings {
        width,
        height,
        windowed: config.windowed,
        keep_ui_aspect: config.keep_ui_aspect,
        base_fov: config.base_fov,
    };

    let block = allocate_gateway_block()?;
    let result = (|| {
        let targets = HookTargets {
            entries: hooks::entry_points(),
            gateway_va: block as u32,
        };
        let plan = Plan::build(image, &layout, &settings, &targets)?;
        plan.summary().lines().for_each(log::line);
        seal_gateways(block, &plan.gateways)?;
        pin_this_module()?;
        hooks::install(plan.enforcement.clone(), block);
        let mut module = LiveModule::new(image.base() as usize);
        let applied = txn::apply(&plan, &mut module)?;
        if let Some(w) = &applied.warning {
            log::line(format!("warning: {w}"));
        }
        hooks::enforce_constructed(&plan.enforcement);
        log::line(format!(
            "Applied: {}x{}; windowed={}; centered UI={}; focal source={}; {} writes ({} bytes), {} CVar hooks.",
            settings.width,
            settings.height,
            settings.windowed,
            settings.keep_ui_aspect,
            if settings.base_fov > 0 {
                "INI BaseFOV"
            } else {
                "game configuration"
            },
            applied.writes,
            applied.bytes,
            SETTER_COUNT
        ));
        log::line(
            "The plugin does not write the game executable or configuration. Restart the game after editing the INI.",
        );
        Ok(())
    })();
    if result.is_err() && !hooks::is_installed() {
        // SAFETY: nothing references the block yet (no detour was written).
        unsafe { VirtualFree(block as *mut _, 0, MEM_RELEASE) };
    }
    result
}

fn allocate_gateway_block() -> Result<usize> {
    // SAFETY: plain allocation of a fresh private page.
    let block = unsafe {
        VirtualAlloc(
            std::ptr::null(),
            4096,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        )
    } as usize;
    if block == 0 {
        Err(Error::memory("cannot allocate the CVar gateway block"))
    } else {
        Ok(block)
    }
}

/// Copies the gateways in and makes the page executable / read-only before any detour exists.
fn seal_gateways(block: usize, code: &[u8]) -> Result<()> {
    debug_assert!(code.len() <= SETTER_COUNT * GATEWAY_SLOT);
    // SAFETY: the block is a private 4096-byte allocation and `code` is shorter than that.
    unsafe {
        std::ptr::copy_nonoverlapping(code.as_ptr(), block as *mut u8, code.len());
        let mut old = 0u32;
        if VirtualProtect(block as *const _, 4096, PAGE_EXECUTE_READ, &mut old) == 0 {
            return Err(Error::memory("cannot make the gateway block executable"));
        }
        FlushInstructionCache(GetCurrentProcess(), block as *const _, 4096);
    }
    Ok(())
}

/// Keeps this DLL mapped: the game will permanently branch into it.
fn pin_this_module() -> Result<()> {
    let mut pinned = std::ptr::null_mut();
    // SAFETY: the address belongs to this module; PIN makes the reference permanent.
    let ok = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
            pin_this_module as *const () as *const u16,
            &mut pinned,
        )
    };
    if ok == 0 {
        Err(Error::memory("cannot pin the plugin module"))
    } else {
        Ok(())
    }
}
