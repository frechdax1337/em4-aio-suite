//! Deferred start for wrapped executables.
//!
//! The Steam release stores its code encrypted; the wrapper decrypts it when
//! the entry point runs, i.e. *after* every DLL (including this proxy) has
//! attached and *before* the C runtime start-up code runs the static
//! initialisers that construct the CVars. If the code is not recognisable
//! yet, the plugin routes a few early C-runtime imports of the main module
//! through shims. The first call that arrives (main thread, loader lock
//! released) restores the original imports, retries the patch, and forwards.
//!
//! Only IAT slots of `msvcr*.dll` functions the CRT start-up calls in this
//! order are used: `__set_app_type`, `__getmainargs`, `_initterm`.

use super::{bootstrap, log};
use crate::image::Image;
use crate::txn::MemoryWriter;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const NAMES: [&str; 3] = ["__set_app_type", "__getmainargs", "_initterm"];
/// A wrapper that is still decrypting is retried a few times, then abandoned.
const MAX_ATTEMPTS: usize = 6;

struct Slot {
    address: usize,
    original: usize,
    /// What this plugin wrote into the slot; only a slot still holding it is restored.
    shim: usize,
}

static SLOTS: Mutex<Vec<Slot>> = Mutex::new(Vec::new());
static ORIGINAL: [AtomicUsize; 3] = [
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
];
static ATTEMPTS: AtomicUsize = AtomicUsize::new(0);
static DONE: AtomicBool = AtomicBool::new(false);

/// Reroutes the CRT start-up imports. Returns how many were hooked.
pub fn arm(image: &Image) -> usize {
    let shims = [
        shim_set_app_type as *const () as usize,
        shim_getmainargs as *const () as usize,
        shim_initterm as *const () as usize,
    ];
    let mut armed = 0;
    let Ok(mut slots) = SLOTS.lock() else {
        return 0;
    };
    for (i, name) in NAMES.iter().enumerate() {
        let found = image.imports().find(|(_, imp)| {
            imp.name == *name && imp.dll.to_ascii_lowercase().starts_with("msvcr")
        });
        let Some((slot, _)) = found else { continue };
        let mut module = super::memory::LiveModule::new(image.base() as usize);
        let rva = slot - image.base();
        let Ok(current) = module.read(rva, 4) else {
            continue;
        };
        let original =
            u32::from_le_bytes([current[0], current[1], current[2], current[3]]) as usize;
        if original == 0 || module.unprotect(&[(rva, 4)]).is_err() {
            continue;
        }
        ORIGINAL[i].store(original, Ordering::Release);
        let wrote = module.write(rva, &(shims[i] as u32).to_le_bytes()).is_ok();
        let _ = module.flush();
        let _ = module.restore();
        if wrote {
            slots.push(Slot {
                address: slot as usize,
                original,
                shim: shims[i],
            });
            armed += 1;
        }
    }
    armed
}

/// Puts the original imports back, but only into slots that still hold our
/// shim: if another module hooked the import after us, its pointer (which may
/// chain to our shim) must not be overwritten. A shim left in such a chain is
/// harmless: after `DONE` it only forwards, and the module is pinned.
fn disarm() {
    let Ok(mut slots) = SLOTS.lock() else { return };
    let base = super::snapshot::main_module_base();
    let mut module = super::memory::LiveModule::new(base);
    for slot in slots.drain(..) {
        let rva = (slot.address - base) as u32;
        let current = module
            .read(rva, 4)
            .ok()
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        if current != Some(slot.shim as u32) {
            log::line(format!(
                "import slot {:#010x} was changed by someone else; left as is.",
                slot.address
            ));
            continue;
        }
        if module.unprotect(&[(rva, 4)]).is_ok() {
            let _ = module.write(rva, &(slot.original as u32).to_le_bytes());
            let _ = module.restore();
        }
    }
}

/// Called by every shim before it forwards. The first call that finds the
/// code unpacked finishes the job; later calls do nothing.
fn fired(which: &str) {
    if DONE.load(Ordering::Acquire) {
        return;
    }
    let attempt = ATTEMPTS.fetch_add(1, Ordering::AcqRel) + 1;
    log::line(format!("deferred start via {which} (attempt {attempt})"));
    match bootstrap::retry_after_unpack() {
        bootstrap::Outcome::StillPacked if attempt < MAX_ATTEMPTS => {}
        _ => {
            DONE.store(true, Ordering::Release);
            disarm();
        }
    }
}

unsafe extern "C" fn shim_set_app_type(kind: i32) {
    fired("__set_app_type");
    // SAFETY: slot 0 holds the original `__set_app_type` (cdecl, one int argument).
    let original: unsafe extern "C" fn(i32) =
        unsafe { std::mem::transmute(ORIGINAL[0].load(Ordering::Acquire)) };
    unsafe { original(kind) }
}

unsafe extern "C" fn shim_getmainargs(
    a: *mut i32,
    b: *mut usize,
    c: *mut usize,
    d: i32,
    e: *mut u8,
) -> i32 {
    fired("__getmainargs");
    // SAFETY: slot 1 holds the original `__getmainargs` (cdecl, five arguments).
    let original: unsafe extern "C" fn(*mut i32, *mut usize, *mut usize, i32, *mut u8) -> i32 =
        unsafe { std::mem::transmute(ORIGINAL[1].load(Ordering::Acquire)) };
    unsafe { original(a, b, c, d, e) }
}

unsafe extern "C" fn shim_initterm(begin: usize, end: usize) {
    fired("_initterm");
    // SAFETY: slot 2 holds the original `_initterm` (cdecl, two pointers).
    let original: unsafe extern "C" fn(usize, usize) =
        unsafe { std::mem::transmute(ORIGINAL[2].load(Ordering::Acquire)) };
    unsafe { original(begin, end) }
}
