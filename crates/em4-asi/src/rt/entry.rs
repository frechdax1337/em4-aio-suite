//! DLL entry point and exports.
//!
//! * `DllMain` (attach): remembers the module, disables thread notifications
//!   and, in proxy mode, starts the widescreen patch. Under the loader lock it
//!   only does memory scans, `VirtualProtect`, file I/O through kernel32 and a
//!   display-mode query; it never calls `LoadLibrary`.
//! * `InitializeASI`: the ASI-mode entry (and a harmless no-op in proxy mode).
//! * `DirectInput8Create` & co.: forwarders; the first `DirectInput8Create`
//!   also loads third-party `*.asi` plugins (proxy mode only).

use super::paths::{Mode, Paths};
use super::{bootstrap, loader, proxy};
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::DisableThreadLibraryCalls;

static MODULE: AtomicUsize = AtomicUsize::new(0);
const DLL_PROCESS_ATTACH: u32 = 1;

fn paths() -> Option<Paths> {
    let module = MODULE.load(Ordering::Acquire);
    (module != 0)
        .then(|| Paths::for_module(module as HMODULE))
        .flatten()
}

/// Runs `body`, containing any panic: nothing may unwind into the loader or the game.
fn guarded(body: impl FnOnce()) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(body));
}

#[unsafe(no_mangle)]
pub extern "system" fn DllMain(module: HMODULE, reason: u32, _reserved: *mut c_void) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        MODULE.store(module as usize, Ordering::Release);
        // SAFETY: `module` is this DLL's own handle.
        unsafe { DisableThreadLibraryCalls(module) };
        guarded(|| {
            if let Some(p) = paths() {
                if p.mode == Mode::Proxy {
                    bootstrap::start(&p);
                }
            }
        });
    }
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn InitializeASI() {
    guarded(|| {
        if let Some(p) = paths() {
            bootstrap::start(&p);
        }
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn DirectInput8Create(
    a: *mut c_void,
    b: u32,
    c: *const c_void,
    d: *mut *mut c_void,
    e: *mut c_void,
) -> i32 {
    guarded(|| {
        if let Some(p) = paths() {
            if p.mode == Mode::Proxy && bootstrap::host_is_emergency4() {
                loader::load_plugins_once(&p.dir);
            }
        }
    });
    proxy::forward_direct_input8_create(a, b, c, d, e)
}

#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> i32 {
    proxy::forward_no_args(c"DllCanUnloadNow")
}

#[unsafe(no_mangle)]
pub extern "system" fn DllGetClassObject(
    a: *const c_void,
    b: *const c_void,
    c: *mut *mut c_void,
) -> i32 {
    proxy::forward_get_class_object(a, b, c)
}

#[unsafe(no_mangle)]
pub extern "system" fn DllRegisterServer() -> i32 {
    proxy::forward_no_args(c"DllRegisterServer")
}

#[unsafe(no_mangle)]
pub extern "system" fn DllUnregisterServer() -> i32 {
    proxy::forward_no_args(c"DllUnregisterServer")
}

#[unsafe(no_mangle)]
pub extern "system" fn GetdfDIJoystick() -> *const c_void {
    proxy::forward_get_df_joystick()
}
