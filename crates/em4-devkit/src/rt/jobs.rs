//! Requests that must run on the game's main thread (console, CINT, Vision).
//!
//! CINT is not thread-safe, so the pipe threads never call into the engine. They queue a job
//! and wait; [`tick`] runs from the main loop hook once per frame, like a console line the
//! player types. A nested game loop (e.g. a loading screen inside a console command) does not
//! run jobs again until the outer job has finished.

use super::{cint, hooks, mem, state};
use crate::logstore::Event;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::ffi::{CString, c_void};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub enum Job {
    Exec(String),
    Eval(String),
    Screenshot { path: PathBuf, jpg: bool },
    ApiDump(PathBuf),
    Freeplay(u8),
    Quit,
}

struct Pending {
    job: Job,
    reply: SyncSender<Result<Value, String>>,
    cancelled: Arc<AtomicBool>,
}

static QUEUE: Mutex<VecDeque<Pending>> = Mutex::new(VecDeque::new());
static IN_TICK: AtomicBool = AtomicBool::new(false);
/// Jobs run per frame at most (the rest waits for the next frame).
const PER_FRAME: usize = 8;

/// Queues `job` and waits for its result.
pub fn submit(job: Job, timeout: Duration) -> Result<Value, String> {
    let st = state::get().ok_or("plugin not initialised")?;
    if !st.hooks.main_loop.load(Ordering::Acquire) {
        return Err("main loop hook is not installed; see scripts\\em4-devkit.log".into());
    }
    let (tx, rx) = sync_channel(1);
    let cancelled = Arc::new(AtomicBool::new(false));
    QUEUE
        .lock()
        .map_err(|_| "job queue poisoned")?
        .push_back(Pending {
            job,
            reply: tx,
            cancelled: Arc::clone(&cancelled),
        });
    match rx.recv_timeout(timeout) {
        Ok(result) => result,
        Err(_) => {
            cancelled.store(true, Ordering::Release);
            Err(format!(
                "the game's main loop did not run the request within {} ms (loading, paused in a \
                 modal dialog, or hung)",
                timeout.as_millis()
            ))
        }
    }
}

/// Called by the main loop hook once per frame.
pub fn tick() {
    let Some(st) = state::get() else { return };
    st.frames.fetch_add(1, Ordering::Relaxed);
    if IN_TICK.swap(true, Ordering::AcqRel) {
        return;
    }
    let _ = hooks::ensure_errcb(st);
    hooks::watch_logger(st);
    if st.settings.suppress_error_box {
        hooks::set_nobox(st);
    }
    for _ in 0..PER_FRAME {
        let next = QUEUE.lock().ok().and_then(|mut q| q.pop_front());
        let Some(p) = next else { break };
        if p.cancelled.load(Ordering::Acquire) {
            continue;
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(st, p.job)))
            .unwrap_or_else(|_| Err("internal error while running the request".into()));
        let _ = p.reply.try_send(result);
    }
    IN_TICK.store(false, Ordering::Release);
}

fn run(st: &state::State, job: Job) -> Result<Value, String> {
    match job {
        Job::Exec(line) => exec(st, &line),
        Job::Eval(expr) => eval(st, &expr),
        Job::Screenshot { path, jpg } => screenshot(st, &path, jpg),
        Job::ApiDump(path) => cint::api_dump(&path),
        Job::Freeplay(map) => {
            let addr = st
                .game
                .map_byte
                .ok_or("free-play map byte did not pass its check")?;
            // SAFETY: verified address of a byte in the game's writable data section; the
            // menu writes the same byte when the player picks a map.
            unsafe { std::ptr::write_volatile(addr as *mut u8, map) };
            let mut v = exec(st, "freeplay")?;
            v["map_byte"] = json!(map);
            Ok(v)
        }
        Job::Quit => exec(st, "quit"),
    }
}

fn c_string(text: &str) -> CString {
    // `encode_cp1252` drops NUL bytes, so this cannot fail.
    CString::new(crate::text::encode_cp1252(text)).unwrap_or_default()
}

/// Closes a script error report that ended without position, and writes it out.
fn flush_errors(st: &state::State) {
    if let Some(e) = st.store.flush_errors() {
        st.write_event(&Event::Error(e));
    }
}

fn exec(st: &state::State, line: &str) -> Result<Value, String> {
    let (Some(instance), Some(execute)) = (st.game.console_instance, st.game.console_execute)
    else {
        return Err("console functions did not pass their check".into());
    };
    let c = c_string(line);
    let before = st.store.last_seq();
    // SAFETY: verified `Console::Instance()`; returns the singleton, creating it if needed.
    let console = unsafe { instance() };
    if console.is_null() {
        return Err("Console::Instance() returned null".into());
    }
    // SAFETY: verified `bool Console::Execute(const char*)` on the console object, main thread.
    let ok = unsafe { execute(console, c.as_ptr()) } != 0;
    flush_errors(st);
    Ok(json!({
        "result": ok,
        "since": before,
        "log": st.store.lines_since(before, 2000),
        "errors": st.store.errors_since(before),
    }))
}

fn eval(st: &state::State, expr: &str) -> Result<Value, String> {
    let calc = st.game.calc.ok_or("G__calc is not available")?;
    let c = c_string(expr);
    let before = st.store.last_seq();
    let mut raw = crate::gvalue::Raw::default();
    // SAFETY: `G__calc` writes one 32-byte G__value through the hidden result pointer.
    let ret = unsafe { calc(&mut raw, c.as_ptr()) };
    let value = if ret.is_null() || std::ptr::eq(ret, &raw) {
        raw
    } else {
        // SAFETY: a non-null result pointer from G__calc points at a G__value.
        unsafe { *ret }
    };
    flush_errors(st);
    Ok(json!({
        "value": crate::gvalue::decode(&value, |a| mem::read_cstr(a as usize, 65_536)),
        "log": st.store.lines_since(before, 2000),
        "errors": st.store.errors_since(before),
    }))
}

fn screenshot(st: &state::State, path: &std::path::Path, jpg: bool) -> Result<Value, String> {
    let (save, game) = st
        .game
        .screenshot
        .ok_or("vision71 SaveScreenShot is not available")?;
    let c = c_string(&path.to_string_lossy());
    // SAFETY: `VisGame_cl::SaveScreenShot(const char* name, int jpg)` on `Vision::Game`, main
    // thread (the GL context is current there). It reads the front buffer.
    let result = unsafe { save(game as *mut c_void, c.as_ptr(), i32::from(jpg)) };
    let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if bytes == 0 {
        return Err(format!(
            "SaveScreenShot returned {result} but {} was not written",
            path.display()
        ));
    }
    Ok(json!({ "path": path, "bytes": bytes, "result": result }))
}
