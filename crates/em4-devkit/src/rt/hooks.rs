//! The three places where the plugin listens or acts:
//!
//! * **Main loop.** The game loop calls its message pump once per frame (`call 0x73B390` at
//!   0x477C10). That one call is redirected to [`pump_hook`], which runs queued requests on
//!   the main thread and then calls the original pump.
//! * **Logger output.** Both logger classes send every finished line to their method at vtable
//!   offset 0x28. Those two vtable slots point to [`write_hook`], which copies the line and
//!   calls the original method.
//! * **CINT messages.** CINT reports error text through the callback registered with
//!   `G__set_errmsgcallback` (the engine's handler 0x748700, which logs `?(<process>): ...`
//!   and shows the "Script Error" box). [`errcb_hook`] is registered in its place and calls
//!   it; in test mode the box flag is set first, so the engine skips the box.

use super::game::PumpFn;
use super::{diag, jobs, mem, state};
use crate::cinterr::{Fragment, parse_engine_error_line};
use crate::engine;
use crate::logstore::Event;
use std::cell::RefCell;
use std::ffi::{CStr, c_char, c_void};
use std::sync::atomic::{AtomicUsize, Ordering};

static ORIG_PUMP: AtomicUsize = AtomicUsize::new(0);
static PREV_ERRCB: AtomicUsize = AtomicUsize::new(0);
static WARNED_LOGGER_VT: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// While the engine's error handler runs on this thread: the first log line it writes.
    static CAPTURE: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn guarded<T>(body: impl FnOnce() -> T) -> Option<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)).ok()
}

// ---------------------------------------------------------------------------------------
// main loop

extern "C" fn pump_hook() -> bool {
    let _ = guarded(jobs::tick);
    let orig = ORIG_PUMP.load(Ordering::Acquire);
    // SAFETY: `orig` is the verified engine pump `bool Pump()` (cdecl, no arguments); it is
    // set before the call site is redirected here.
    let f = unsafe { std::mem::transmute::<usize, PumpFn>(orig) };
    // SAFETY: calling the original exactly as the game loop would have.
    unsafe { f() != 0 }
}

/// Redirects the game loop's pump call. Runs once, on the main thread during start-up, before
/// the game loop runs.
pub fn install_main_loop(st: &state::State) -> Result<(), String> {
    let (site, pump) = st
        .game
        .pump_call
        .ok_or("main loop call site did not pass its check")?;
    ORIG_PUMP.store(pump, Ordering::Release);
    let hook = pump_hook as extern "C" fn() -> bool as usize;
    let expected = engine::call_bytes(site as u32, pump as u32);
    let new = engine::call_bytes(site as u32, hook as u32);
    mem::patch(site, &expected, &new)?;
    st.hooks.main_loop.store(true, Ordering::Release);
    Ok(())
}

// ---------------------------------------------------------------------------------------
// logger

/// Text of an engine string object (`c_str()` at vtable offset 0x94).
///
/// # Safety
/// `s` must be a live engine string object, as the logger passes to its write method.
unsafe fn engine_string(s: *mut c_void) -> Option<String> {
    if s.is_null() {
        return None;
    }
    // SAFETY: per the caller's contract `s` starts with the string class's vtable pointer.
    let vtable = unsafe { *(s as *const *const usize) };
    // SAFETY: slot 0x94 / 4 of that vtable is `const char* c_str()` (thiscall).
    let cstr_fn = unsafe {
        std::mem::transmute::<usize, unsafe extern "thiscall" fn(*mut c_void) -> *const c_char>(
            *vtable.add(engine::STRING_CSTR_SLOT as usize / 4),
        )
    };
    // SAFETY: calling the engine's own accessor on its own object.
    let p = unsafe { cstr_fn(s) };
    if p.is_null() {
        return None;
    }
    // SAFETY: the engine returns a NUL-terminated buffer owned by the string object.
    let bytes = unsafe { CStr::from_ptr(p) }.to_bytes();
    Some(crate::text::decode_cp1252(bytes))
}

fn original_write(this: *mut c_void) -> Option<usize> {
    let st = state::get()?;
    let vt = mem::read_u32(this as usize)? as usize;
    st.game
        .logger_vtables
        .iter()
        .find(|(v, _)| *v == vt)
        .map(|&(_, w)| w)
}

unsafe extern "thiscall" fn write_hook(this: *mut c_void, line: *mut c_void) {
    let _ = guarded(|| {
        let Some(st) = state::get() else { return };
        // SAFETY: `line` is the string the logger is about to write.
        let Some(text) = (unsafe { engine_string(line) }) else {
            return;
        };
        CAPTURE.with(|c| {
            if let Ok(mut slot) = c.try_borrow_mut() {
                if let Some(buf) = slot.as_mut() {
                    if buf.is_empty() {
                        buf.clone_from(&text);
                    }
                }
            }
        });
        let stored = st.store.push_line(text);
        st.write_event(&Event::Line(stored));
    });
    if let Some(orig) = original_write(this) {
        // SAFETY: the original method of this object's class, same signature.
        let f = unsafe {
            std::mem::transmute::<usize, unsafe extern "thiscall" fn(*mut c_void, *mut c_void)>(
                orig,
            )
        };
        // SAFETY: forwarding the call unchanged.
        unsafe { f(this, line) };
    }
}

/// Points both logger classes' write slot at [`write_hook`] (idempotent).
pub fn install_logger(st: &state::State) -> Result<(), String> {
    if st.game.logger_vtables.is_empty() {
        return Err("no logger vtable passed its check".into());
    }
    let hook = write_hook as unsafe extern "thiscall" fn(*mut c_void, *mut c_void) as usize as u32;
    for &(vt, orig) in &st.game.logger_vtables {
        let slot = vt + engine::LOGGER_WRITE_SLOT as usize;
        if mem::read_u32(slot) == Some(hook) {
            continue;
        }
        mem::patch_u32(slot, orig as u32, hook)?;
    }
    st.hooks.logger.store(true, Ordering::Release);
    Ok(())
}

/// Vtable of the object currently behind the global logger pointer, if readable.
pub fn live_logger_vtable(st: &state::State) -> Option<usize> {
    let obj = mem::read_u32(st.game.logger_ptr?)? as usize;
    if obj == 0 {
        return None;
    }
    mem::read_u32(obj).map(|v| v as usize)
}

/// Whether the live logger's class is one whose write slot we patched.
pub fn live_logger_hooked(st: &state::State) -> Option<bool> {
    let vt = live_logger_vtable(st)?;
    Some(st.game.logger_vtables.iter().any(|&(v, _)| v == vt))
}

/// Writes one diagnostic line when the game switches to a logger class we do not know, since
/// its lines would then bypass the capture.
pub fn watch_logger(st: &state::State) {
    let Some(vt) = live_logger_vtable(st) else {
        return;
    };
    if live_logger_hooked(st) == Some(false) && WARNED_LOGGER_VT.swap(vt, Ordering::AcqRel) != vt {
        diag::line(format!(
            "warning: live logger uses unknown vtable 0x{vt:08X}; its lines are not captured"
        ));
    }
}

// ---------------------------------------------------------------------------------------
// CINT messages

unsafe extern "C" fn errcb_hook(msg: *const c_char) {
    let st = state::get();
    let text = if msg.is_null() {
        String::new()
    } else {
        // SAFETY: CINT passes a NUL-terminated message buffer.
        crate::text::decode_cp1252(unsafe { CStr::from_ptr(msg) }.to_bytes())
    };
    if let Some(st) = st {
        if st.settings.suppress_error_box {
            set_nobox(st);
        }
    }
    CAPTURE.with(|c| {
        if let Ok(mut slot) = c.try_borrow_mut() {
            *slot = Some(String::new());
        }
    });
    let prev = PREV_ERRCB.load(Ordering::Acquire);
    if prev != 0 && prev != errcb_hook as unsafe extern "C" fn(*const c_char) as usize {
        // SAFETY: `prev` is the callback that was registered before us (the engine's handler),
        // same CINT signature `void (*)(char*)`.
        let f = unsafe { std::mem::transmute::<usize, unsafe extern "C" fn(*const c_char)>(prev) };
        // SAFETY: forwarding the call unchanged.
        unsafe { f(msg) };
    }
    let captured = CAPTURE.with(|c| c.try_borrow_mut().ok().and_then(|mut s| s.take()));
    let _ = guarded(|| {
        let Some(st) = st else { return };
        let process = captured
            .as_deref()
            .and_then(parse_engine_error_line)
            .map(|(p, _)| p);
        // SAFETY: exported CINT accessors without arguments returning static data.
        let last_error_file = st
            .game
            .lasterror_file
            .map(|f| unsafe { f() } as usize)
            .and_then(|p| mem::read_cstr(p, 1024));
        // SAFETY: as above.
        let last_error_line = st.game.lasterror_line.map(|f| unsafe { f() });
        let done = st.store.push_fragment(Fragment {
            text,
            process,
            last_error_file,
            last_error_line,
        });
        for e in done {
            diag::line(format!(
                "script error: {} ({}:{}) [{}]",
                e.message,
                e.file.as_deref().unwrap_or("?"),
                e.line.map_or_else(|| "?".to_string(), |l| l.to_string()),
                e.process.as_deref().unwrap_or("?")
            ));
            st.write_event(&Event::Error(e));
        }
    });
}

/// Registers [`errcb_hook`] with CINT, remembering the previous callback (idempotent; also
/// re-registers if someone replaced it).
pub fn ensure_errcb(st: &state::State) -> Result<(), String> {
    let (Some(var), Some(set)) = (st.game.errmsgcallback_var, st.game.set_errmsgcallback) else {
        return Err("G__set_errmsgcallback did not pass its check".into());
    };
    let hook = errcb_hook as unsafe extern "C" fn(*const c_char) as usize;
    let current = mem::read_u32(var).map(|v| v as usize).unwrap_or(0);
    if current == hook {
        return Ok(());
    }
    if current != 0 {
        PREV_ERRCB.store(current, Ordering::Release);
    }
    // SAFETY: CINT's own setter, which stores the pointer in `G__ErrMsgCallback`.
    unsafe { set(hook) };
    if !st.hooks.cint_errors.swap(true, Ordering::AcqRel) {
        diag::line(format!(
            "CINT message callback: 0x{hook:08X} (previous 0x{current:08X})"
        ));
    }
    Ok(())
}

/// Test mode: the engine's handler skips the "Script Error" box while the flag is non-zero.
pub fn set_nobox(st: &state::State) {
    if let Some(flag) = st.game.nobox_flag {
        // SAFETY: verified address of a dword in the game's writable data section.
        unsafe { std::ptr::write_volatile(flag as *mut u32, 1) };
    }
}
