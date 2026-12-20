//! Named pipe server: one listener thread, one thread per connected client. Requests that
//! touch the engine go through the main-thread queue ([`super::jobs`]); log queries and
//! waiting are answered here.

use super::jobs::{self, Job};
use super::{diag, hooks, state};
use crate::protocol::{
    Command, DEFAULT_JOB_TIMEOUT_MS, PIPE_NAME, PROTOCOL_VERSION, Request, Response,
};
use crate::scripts;
use serde_json::{Value, json};
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::{FromRawHandle, RawHandle};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, GetShortPathNameW, PIPE_ACCESS_DUPLEX,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_WAIT,
};

const MAX_INSTANCES: u32 = 8;
static COUNTER: AtomicU64 = AtomicU64::new(1);
/// The engine URL prefix of the run folder once known (set explicitly or found by the probe).
static RUN_FOLDER: Mutex<Option<RunFolder>> = Mutex::new(None);

/// Where staged scripts go on disk and the engine URL prefix under which `run` finds them.
#[derive(Clone)]
struct RunFolder {
    dir: PathBuf,
    prefix: String,
}
/// Starting a free-play game loads the whole map; allow for slow machines.
const FREEPLAY_TIMEOUT: Duration = Duration::from_secs(900);

pub fn start() {
    let spawned = std::thread::Builder::new()
        .name("em4-devkit-pipe".into())
        .spawn(listen);
    if let Err(e) = spawned {
        diag::line(format!("pipe: cannot start listener thread: {e}"));
    }
}

fn listen() {
    let name: Vec<u16> = PIPE_NAME.encode_utf16().chain(Some(0)).collect();
    let mut first = true;
    loop {
        let open_mode = PIPE_ACCESS_DUPLEX
            | if first {
                FILE_FLAG_FIRST_PIPE_INSTANCE
            } else {
                0
            };
        // SAFETY: `name` is NUL-terminated; default security (local system, administrators
        // and the owner get full access); remote clients are rejected.
        let handle = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                open_mode,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                MAX_INSTANCES,
                64 * 1024,
                64 * 1024,
                0,
                std::ptr::null(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            // SAFETY: reads this thread's last error.
            let err = unsafe { GetLastError() };
            diag::line(format!(
                "pipe: CreateNamedPipe failed (Windows error {err})"
            ));
            if first {
                diag::line("pipe: another process owns the pipe name; not serving");
                return;
            }
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        if first {
            diag::line(format!("pipe: listening on {PIPE_NAME}"));
        }
        first = false;
        // SAFETY: valid pipe handle; blocks until a client connects.
        let connected = unsafe { ConnectNamedPipe(handle, std::ptr::null_mut()) } != 0
            || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
        if !connected {
            // SAFETY: closing the handle we created.
            unsafe { CloseHandle(handle) };
            continue;
        }
        // SAFETY: the handle is a connected pipe instance that we own; `File` closes it.
        let file = unsafe { File::from_raw_handle(handle as RawHandle) };
        let _ = std::thread::Builder::new()
            .name("em4-devkit-client".into())
            .spawn(move || serve(file));
    }
}

fn serve(file: File) {
    let Ok(read_half) = file.try_clone() else {
        return;
    };
    let reader = BufReader::new(read_half);
    let mut writer = file;
    for line in reader.lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Request>(&line) {
            Ok(req) => {
                let id = req.id;
                std::panic::catch_unwind(|| handle(req))
                    .unwrap_or_else(|_| Response::failure(id, "internal error"))
            }
            Err(e) => Response::failure(0, format!("bad request: {e}")),
        };
        let Ok(text) = serde_json::to_string(&response) else {
            break;
        };
        if writeln!(writer, "{text}")
            .and_then(|()| writer.flush())
            .is_err()
        {
            break;
        }
    }
}

fn reply(id: u64, r: Result<Value, String>) -> Response {
    match r {
        Ok(v) => Response::success(id, v),
        Err(e) => Response::failure(id, e),
    }
}

fn job_timeout() -> Duration {
    Duration::from_millis(DEFAULT_JOB_TIMEOUT_MS)
}

fn handle(req: Request) -> Response {
    let id = req.id;
    let Some(st) = state::get() else {
        return Response::failure(id, "plugin not initialised");
    };
    match req.command {
        Command::Ping => Response::success(id, ping(st)),
        Command::Exec { line, timeout_ms } => reply(
            id,
            jobs::submit(Job::Exec(line), Duration::from_millis(timeout_ms)),
        ),
        Command::Eval { expr } => reply(id, jobs::submit(Job::Eval(expr), job_timeout())),
        Command::RunScript { path, timeout_ms } => {
            reply(id, run_script(st, &path, Duration::from_millis(timeout_ms)))
        }
        Command::Log { since, max } => Response::success(
            id,
            json!({ "lines": st.store.lines_since(since, max), "last_seq": st.store.last_seq() }),
        ),
        Command::WaitLog {
            pattern,
            since,
            timeout_ms,
        } => {
            let since = since.unwrap_or_else(|| st.store.last_seq());
            match st
                .store
                .wait_for(&pattern, since, Duration::from_millis(timeout_ms))
            {
                Some(line) => Response::success(id, json!({ "line": line })),
                None => Response::failure(
                    id,
                    format!("no log line containing {pattern:?} within {timeout_ms} ms"),
                ),
            }
        }
        Command::Errors { since } => Response::success(
            id,
            json!({ "errors": st.store.errors_since(since), "last_seq": st.store.last_seq() }),
        ),
        Command::Screenshot { path, jpg } => {
            let path = PathBuf::from(path);
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            reply(
                id,
                jobs::submit(Job::Screenshot { path, jpg }, job_timeout()),
            )
        }
        Command::ApiDump { path } => reply(
            id,
            jobs::submit(Job::ApiDump(PathBuf::from(path)), Duration::from_secs(300)),
        ),
        Command::DumpObjects {
            path,
            commands,
            timeout_ms,
        } => reply(
            id,
            dump_objects(
                st,
                Path::new(&path),
                &commands,
                Duration::from_millis(timeout_ms),
            ),
        ),
        Command::Freeplay { map } => reply(
            id,
            jobs::submit(Job::Freeplay(map.byte()), FREEPLAY_TIMEOUT),
        ),
        Command::Quit => reply(id, jobs::submit(Job::Quit, job_timeout())),
    }
}

fn ping(st: &state::State) -> Value {
    json!({
        "plugin": "em4-devkit",
        "version": env!("CARGO_PKG_VERSION"),
        "protocol": PROTOCOL_VERSION,
        "pid": std::process::id(),
        "frames": st.frames.load(Ordering::Relaxed),
        "last_seq": st.store.last_seq(),
        "test_mode": st.settings.suppress_error_box,
        "run_prefix": RUN_FOLDER.lock().ok().and_then(|g| g.as_ref().map(|f| f.prefix.clone())),
        "run_dir": RUN_FOLDER.lock().ok().and_then(|g| g.as_ref().map(|f| f.dir.clone())),
        "plugin_dir": st.dir,
        "work_dir": st.work,
        "hooks": {
            "main_loop": st.hooks.main_loop.load(Ordering::Relaxed),
            "logger": st.hooks.logger.load(Ordering::Relaxed),
            "cint_errors": st.hooks.cint_errors.load(Ordering::Relaxed),
            "live_logger_vtable": hooks::live_logger_vtable(st).map(|v| format!("0x{v:08X}")),
            "live_logger_hooked": hooks::live_logger_hooked(st),
        },
        "checks": st.game.checks.iter().map(|(n, ok, d)| json!({"name": n, "ok": ok, "detail": d})).collect::<Vec<_>>(),
    })
}

/// `mod:...` and `base:...` are engine URLs; `C:\...` and relative paths are files.
fn is_engine_url(path: &str) -> bool {
    match path.find(':') {
        Some(i) if i >= 2 => path[..i].chars().all(|c| c.is_ascii_alphabetic()),
        _ => false,
    }
}

/// Copies a script file into the run folder (own sub-folder per run, original file name, so
/// CINT reports the name the author knows) and returns its engine URL.
fn stage_script(st: &state::State, src: &Path) -> Result<String, String> {
    if !src.is_file() {
        return Err(format!("{}: no such file", src.display()));
    }
    let name = src
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or("script path has no file name")?;
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
    {
        return Err(format!(
            "{name:?}: use only letters, digits, '.', '_' and '-' in script file names"
        ));
    }
    let folder = run_folder(st)?;
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let sub = format!("r{n}");
    let dir = folder.dir.join(&sub);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    std::fs::copy(src, dir.join(&name)).map_err(|e| format!("copy {}: {e}", src.display()))?;
    Ok(format!("{}{sub}/{name}", folder.prefix))
}

/// The run folder: `scripts\em4-devkit\run\` with the configured prefix, or the first
/// candidate for which a probe script actually runs (its marker shows up in the log). The
/// candidates are `scripts\em4-devkit\run\` and, in case the console cuts the path at a
/// space, `%TEMP%\em4-devkit-run\`, each as absolute path and in 8.3 form.
fn run_folder(st: &state::State) -> Result<RunFolder, String> {
    let mut known = RUN_FOLDER.lock().map_err(|_| "run folder lock poisoned")?;
    if let Some(f) = known.as_ref() {
        return Ok(f.clone());
    }
    let game_run = st.work.join("run");
    if let Some(prefix) = st.settings.run_prefix.clone() {
        let f = RunFolder {
            dir: game_run,
            prefix,
        };
        *known = Some(f.clone());
        return Ok(f);
    }
    let mut tried = Vec::new();
    for dir in run_folder_candidates(st) {
        if let Some(prefix) = probe_folder(st, &dir, &mut tried)? {
            let f = RunFolder { dir, prefix };
            *known = Some(f.clone());
            return Ok(f);
        }
    }
    Err(format!(
        "the console command `run` reaches none of {tried:?}; set RunPrefix in \
         scripts\\em4-devkit.ini (see em4-devkit.log)"
    ))
}

/// The folders a run folder may live in, in probe order.
fn run_folder_candidates(st: &state::State) -> [PathBuf; 2] {
    [
        st.work.join("run"),
        std::env::temp_dir().join("em4-devkit-run"),
    ]
}

/// Removes scripts staged by an earlier game session.
pub fn clear_run_folders(st: &state::State) {
    for dir in run_folder_candidates(st) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Tries the URL forms of `run_dir` with a probe script; returns the first that works.
fn probe_folder(
    st: &state::State,
    run_dir: &Path,
    tried: &mut Vec<String>,
) -> Result<Option<String>, String> {
    let probe_dir = run_dir.join("probe");
    std::fs::create_dir_all(&probe_dir).map_err(|e| format!("{}: {e}", probe_dir.display()))?;
    let short = short_path(run_dir);
    for prefix in crate::config::run_prefix_candidates(&run_dir.to_string_lossy(), short.as_deref())
    {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let token = scripts::token(n, u64::from(std::process::id()));
        let file = probe_dir.join("devkit_probe.script");
        std::fs::write(&file, scripts::probe_script(&token))
            .map_err(|e| format!("{}: {e}", file.display()))?;
        let since = st.store.last_seq();
        let exec = jobs::submit(
            Job::Exec(format!("run {prefix}probe/devkit_probe.script")),
            job_timeout(),
        );
        let marker = format!("{}{token}", scripts::PROBE);
        let hit = exec.is_ok()
            && st
                .store
                .wait_for(&marker, since, Duration::from_secs(3))
                .is_some();
        diag::line(format!(
            "run folder probe {prefix}: {}",
            if hit { "works" } else { "no" }
        ));
        if hit {
            let _ = std::fs::remove_dir_all(&probe_dir);
            return Ok(Some(prefix));
        }
        tried.push(prefix);
    }
    let _ = std::fs::remove_dir_all(&probe_dir);
    Ok(None)
}

/// 8.3 form of `path`, if its volume keeps short names (`None` otherwise).
fn short_path(path: &Path) -> Option<String> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut buf = vec![0u16; 1024];
    // SAFETY: `wide` is NUL-terminated and `buf` is writable for the length passed.
    let n = unsafe { GetShortPathNameW(wide.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
    let n = n as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    Some(
        std::ffi::OsString::from_wide(&buf[..n])
            .to_string_lossy()
            .into_owned(),
    )
}

fn run_script(st: &state::State, path: &str, timeout: Duration) -> Result<Value, String> {
    let url = if is_engine_url(path) {
        path.to_string()
    } else {
        stage_script(st, Path::new(path))?
    };
    let mut v = jobs::submit(Job::Exec(format!("run {url}")), timeout)?;
    v["engine_path"] = json!(url);
    Ok(v)
}

fn dump_objects(
    st: &state::State,
    out: &Path,
    commands: &[String],
    timeout: Duration,
) -> Result<Value, String> {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let salt = u64::from(std::process::id()) ^ (st.store.last_seq() << 8);
    let token = scripts::token(n, salt);
    let script = scripts::object_dump_script(&token, commands)?;
    let folder = run_folder(st)?;
    let sub = format!("dump-{token}");
    let dir = folder.dir.join(&sub);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let file = dir.join("devkit_dump.script");
    std::fs::write(&file, script.as_bytes()).map_err(|e| format!("{}: {e}", file.display()))?;
    let url = format!("{}{sub}/devkit_dump.script", folder.prefix);

    let since = st.store.last_seq();
    let run = jobs::submit(Job::Exec(format!("run {url}")), job_timeout()).inspect_err(|_| {
        let _ = std::fs::remove_dir_all(&dir);
    })?;
    let begin = format!("{}{token}|", scripts::BEGIN);
    let end = format!("{}{token}|", scripts::END);
    let started = Instant::now();
    let finished = loop {
        if st
            .store
            .wait_for(&end, since, Duration::from_millis(250))
            .is_some()
        {
            break true;
        }
        let elapsed = started.elapsed();
        if elapsed >= timeout {
            break false;
        }
        // The script failed or never started: no reason to wait for the full timeout.
        let no_begin = st.store.wait_for(&begin, since, Duration::ZERO).is_none();
        let errors = !st.store.errors_since(since).is_empty();
        if no_begin
            && ((errors && elapsed > Duration::from_secs(5)) || elapsed > Duration::from_secs(30))
        {
            break false;
        }
    };
    let lines = st.store.lines_since(since, usize::MAX);
    let dump = scripts::parse_dump(&token, lines.iter().map(|l| l.text.as_str()));
    let errors = st.store.errors_since(since);
    let doc = json!({
        "source": "em4-devkit dump_objects",
        "complete": dump.complete && finished,
        "reported": dump.reported,
        "count": dump.objects.len(),
        "objects": dump.objects,
        "malformed": dump.malformed,
        "script_errors": errors,
    });
    if let Some(parent) = out.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let bytes = serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?;
    std::fs::write(out, bytes).map_err(|e| format!("{}: {e}", out.display()))?;
    let _ = std::fs::remove_dir_all(&dir);
    Ok(json!({
        "path": out,
        "complete": dump.complete && finished,
        "reported": dump.reported,
        "count": doc["count"],
        "script_errors": errors,
        "engine_path": url,
        "run": run,
    }))
}

#[cfg(test)]
mod tests {
    use super::is_engine_url;

    #[test]
    fn engine_urls_and_files() {
        assert!(is_engine_url("mod:/Scripts/x.script"));
        assert!(is_engine_url("base:/scripts/x.script"));
        assert!(!is_engine_url(r"C:\x\y.script"));
        assert!(!is_engine_url("relative/y.script"));
        assert!(!is_engine_url("we ird:/x"));
    }
}
