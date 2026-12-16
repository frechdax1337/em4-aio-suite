//! `dinput8.dll` forwarding exports.
//!
//! The real library is loaded lazily from the *system* directory (SysWOW64 for
//! this 32-bit process) the first time any forwarder runs. Forwarders return
//! `E_FAIL` if the real DLL or the export cannot be found.

use super::paths::wide;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

const E_FAIL: i32 = 0x8000_4005_u32 as i32;

static REAL: AtomicUsize = AtomicUsize::new(0);

fn system_dinput8() -> Option<PathBuf> {
    let mut buf = [0u16; 1024];
    // SAFETY: buffer pointer and length describe a valid writable buffer.
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..n])).join("dinput8.dll"))
}

fn real_module() -> usize {
    let cached = REAL.load(Ordering::Acquire);
    if cached != 0 {
        return cached;
    }
    let Some(path) = system_dinput8() else {
        return 0;
    };
    let w = wide(&path);
    // SAFETY: `w` is NUL-terminated. Absolute path, so we never load ourselves.
    let module = unsafe { LoadLibraryW(w.as_ptr()) } as usize;
    if module != 0 {
        REAL.store(module, Ordering::Release);
    }
    module
}

fn real_export(name: &std::ffi::CStr) -> Option<usize> {
    let module = real_module();
    if module == 0 {
        return None;
    }
    // SAFETY: `module` is a valid handle; `name` is NUL-terminated.
    unsafe { GetProcAddress(module as *mut c_void, name.as_ptr() as *const u8) }.map(|f| f as usize)
}

/// Directory of the game (where the proxy sits), for the plugin loader.
pub fn forward_direct_input8_create(
    a: *mut c_void,
    b: u32,
    c: *const c_void,
    d: *mut *mut c_void,
    e: *mut c_void,
) -> i32 {
    match real_export(c"DirectInput8Create") {
        Some(f) => {
            // SAFETY: the real export has exactly this signature (stdcall, 5 arguments).
            let f: unsafe extern "system" fn(
                *mut c_void,
                u32,
                *const c_void,
                *mut *mut c_void,
                *mut c_void,
            ) -> i32 = unsafe { std::mem::transmute(f) };
            unsafe { f(a, b, c, d, e) }
        }
        None => E_FAIL,
    }
}

pub fn forward_no_args(name: &std::ffi::CStr) -> i32 {
    match real_export(name) {
        Some(f) => {
            // SAFETY: DllCanUnloadNow / DllRegisterServer / DllUnregisterServer take no arguments.
            let f: unsafe extern "system" fn() -> i32 = unsafe { std::mem::transmute(f) };
            unsafe { f() }
        }
        None => E_FAIL,
    }
}

pub fn forward_get_class_object(a: *const c_void, b: *const c_void, c: *mut *mut c_void) -> i32 {
    match real_export(c"DllGetClassObject") {
        Some(f) => {
            // SAFETY: standard COM `DllGetClassObject(REFCLSID, REFIID, LPVOID*)`.
            let f: unsafe extern "system" fn(
                *const c_void,
                *const c_void,
                *mut *mut c_void,
            ) -> i32 = unsafe { std::mem::transmute(f) };
            unsafe { f(a, b, c) }
        }
        None => E_FAIL,
    }
}

pub fn forward_get_df_joystick() -> *const c_void {
    match real_export(c"GetdfDIJoystick") {
        Some(f) => {
            // SAFETY: `GetdfDIJoystick()` returns a pointer to a static data format.
            let f: unsafe extern "system" fn() -> *const c_void = unsafe { std::mem::transmute(f) };
            unsafe { f() }
        }
        None => std::ptr::null(),
    }
}
