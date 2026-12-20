//! Unattended test runs (D4): start the game with the devkit switched on, drive it through a
//! scenario, check the results, end it and write a report.
//!
//! A scenario is a JSON file:
//!
//! ```json
//! { "name": "abnahme", "mod": "Fuchsburg Modifikation", "windowed": true,
//!   "steps": [ {"wait_log": {"pattern": "Loading gamma ramp", "timeout_ms": 600000}},
//!              {"freeplay": {}},
//!              {"wait_log": {"pattern": "STARTSCRIPT: Status 6 abgeschlossen"}},
//!              {"dump_objects": {"path": "objects.json", "min_objects": 1}},
//!              {"run_script": {"path": "devkit_fehler.script"}},
//!              {"expect_error": {"file_contains": "devkit_fehler", "line": 7}},
//!              {"screenshot": {"path": "bild.jpg"}},
//!              {"quit": {}} ] }
//! ```
//!
//! Relative script paths are resolved against the scenario file, output paths against the run's
//! output folder.

use crate::client::Client;
use crate::protocol::{Command, FreeplayMap, ScriptError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command as Process};
use std::time::{Duration, Instant};

fn yes() -> bool {
    true
}
fn d_start_ms() -> u64 {
    120_000
}
fn d_wait_ms() -> u64 {
    300_000
}
fn d_ready() -> String {
    "Loading parameters for event".into()
}
fn d_retries() -> u32 {
    3
}
fn d_retry_ms() -> u64 {
    60_000
}
fn d_err_ms() -> u64 {
    10_000
}
fn d_quit_ms() -> u64 {
    30_000
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scenario {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Mod folder name for `-mod`; none = base game.
    #[serde(rename = "mod", default)]
    pub mod_name: Option<String>,
    /// Run in a window (temporarily sets `Windowed = 1` in `scripts\em4-widescreen.ini`).
    #[serde(default = "yes")]
    pub windowed: bool,
    /// Suppress the blocking "Script Error" box.
    #[serde(default = "yes")]
    pub test_mode: bool,
    /// How long to wait for the plugin's pipe after the start.
    #[serde(default = "d_start_ms")]
    pub start_timeout_ms: u64,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// Waits for a log line after the previous match.
    WaitLog {
        pattern: String,
        #[serde(default = "d_wait_ms")]
        timeout_ms: u64,
    },
    Exec {
        line: String,
    },
    Eval {
        expr: String,
        #[serde(default)]
        expect: Option<Value>,
    },
    /// Selects the map and starts the endless game; retried until `ready` shows up in the log.
    Freeplay {
        #[serde(default)]
        map: FreeplayMap,
        #[serde(default = "d_ready")]
        ready: String,
        #[serde(default = "d_retries")]
        retries: u32,
        #[serde(default = "d_retry_ms")]
        retry_timeout_ms: u64,
    },
    RunScript {
        path: String,
    },
    /// A script error since the last action step that matches all given criteria.
    ExpectError {
        #[serde(default)]
        file_contains: Option<String>,
        #[serde(default)]
        line: Option<u32>,
        #[serde(default)]
        message_contains: Option<String>,
        #[serde(default = "d_err_ms")]
        timeout_ms: u64,
    },
    /// No script error since the last action step.
    ExpectNoErrors,
    DumpObjects {
        path: String,
        #[serde(default)]
        commands: Vec<String>,
        #[serde(default)]
        min_objects: usize,
    },
    ApiDump {
        path: String,
    },
    Screenshot {
        path: String,
    },
    Sleep {
        ms: u64,
    },
    Quit {
        #[serde(default = "d_quit_ms")]
        timeout_ms: u64,
    },
}

impl Step {
    pub fn kind(&self) -> &'static str {
        match self {
            Step::WaitLog { .. } => "wait_log",
            Step::Exec { .. } => "exec",
            Step::Eval { .. } => "eval",
            Step::Freeplay { .. } => "freeplay",
            Step::RunScript { .. } => "run_script",
            Step::ExpectError { .. } => "expect_error",
            Step::ExpectNoErrors => "expect_no_errors",
            Step::DumpObjects { .. } => "dump_objects",
            Step::ApiDump { .. } => "api_dump",
            Step::Screenshot { .. } => "screenshot",
            Step::Sleep { .. } => "sleep",
            Step::Quit { .. } => "quit",
        }
    }
}

/// Does `e` satisfy the criteria of an `expect_error` step?
pub fn error_matches(
    e: &ScriptError,
    file_contains: Option<&str>,
    line: Option<u32>,
    message_contains: Option<&str>,
) -> bool {
    let file = e
        .file
        .as_deref()
        .or(e.last_error_file.as_deref())
        .unwrap_or("");
    let file_ok = file_contains.is_none_or(|f| file.to_lowercase().contains(&f.to_lowercase()));
    let line_ok = line.is_none_or(|l| e.line == Some(l));
    let msg_ok = message_contains
        .is_none_or(|m| e.message.contains(m) || e.fragments.iter().any(|f| f.contains(m)));
    file_ok && line_ok && msg_ok
}

// ---------------------------------------------------------------------------------------
// game process and the widescreen INI

/// Is an `Em4.exe` running? Returns its process ids.
pub fn running_game_pids() -> Vec<u32> {
    let out = Process::new("tasklist")
        .args(["/FI", "IMAGENAME eq Em4.exe", "/FO", "CSV", "/NH"])
        .output();
    let Ok(out) = out else { return Vec::new() };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let mut f = l.split("\",\"");
            let name = f.next()?.trim_start_matches('"');
            if !name.eq_ignore_ascii_case("em4.exe") {
                return None;
            }
            f.next()?.trim_matches('"').parse().ok()
        })
        .collect()
}

pub const WIDESCREEN_INI: &str = "em4-widescreen.ini";
const BACKUP_SUFFIX: &str = ".devkit-backup";

/// `text` with `Windowed = 1` in section `[MAIN]`, or `None` if it already says so.
pub fn with_windowed(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len() + 16);
    let mut in_main = true;
    let mut found = false;
    let mut changed = false;
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    for line in text.split_inclusive('\n') {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            in_main = t[1..t.len() - 1].trim().eq_ignore_ascii_case("MAIN");
        } else if in_main && !t.starts_with(';') && !t.starts_with('#') {
            if let Some((k, v)) = t.split_once('=') {
                if k.trim().eq_ignore_ascii_case("Windowed") {
                    found = true;
                    let value = v.split(';').next().unwrap_or("").trim();
                    if value != "1" {
                        out.push_str("Windowed = 1");
                        out.push_str(eol);
                        changed = true;
                        continue;
                    }
                }
            }
        }
        out.push_str(line);
    }
    if !found {
        if !out.ends_with('\n') && !out.is_empty() {
            out.push_str(eol);
        }
        if !text.to_ascii_uppercase().contains("[MAIN]") {
            out.push_str("[MAIN]");
            out.push_str(eol);
        }
        out.push_str("Windowed = 1");
        out.push_str(eol);
        changed = true;
    }
    changed.then_some(out)
}

/// Temporarily switches the widescreen plugin to windowed mode; restores the user's file when
/// dropped. A backup file guards against a crash of this program in between.
pub struct WindowedOverride {
    path: PathBuf,
    original: Vec<u8>,
    backup: PathBuf,
}

impl WindowedOverride {
    /// `Ok(None)` if there is no widescreen INI or it is already windowed.
    pub fn apply(scripts_dir: &Path) -> io::Result<Option<WindowedOverride>> {
        restore_stale_backup(scripts_dir)?;
        let path = scripts_dir.join(WIDESCREEN_INI);
        let Ok(original) = fs::read(&path) else {
            return Ok(None);
        };
        let text = String::from_utf8_lossy(&original).into_owned();
        let Some(changed) = with_windowed(&text) else {
            return Ok(None);
        };
        let backup = scripts_dir.join(format!("{WIDESCREEN_INI}{BACKUP_SUFFIX}"));
        fs::write(&backup, &original)?;
        fs::write(&path, changed.as_bytes())?;
        Ok(Some(WindowedOverride {
            path,
            original,
            backup,
        }))
    }

    pub fn restore(&self) -> io::Result<()> {
        fs::write(&self.path, &self.original)?;
        let _ = fs::remove_file(&self.backup);
        Ok(())
    }
}

impl Drop for WindowedOverride {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

/// Puts back a widescreen INI that an interrupted run left modified.
pub fn restore_stale_backup(scripts_dir: &Path) -> io::Result<bool> {
    let backup = scripts_dir.join(format!("{WIDESCREEN_INI}{BACKUP_SUFFIX}"));
    if !backup.is_file() {
        return Ok(false);
    }
    fs::copy(&backup, scripts_dir.join(WIDESCREEN_INI))?;
    fs::remove_file(&backup)?;
    Ok(true)
}

/// How to start the game.
#[derive(Debug, Clone)]
pub struct Launch {
    pub game_dir: PathBuf,
    pub mod_name: Option<String>,
    pub test_mode: bool,
}

impl Launch {
    pub fn exe(&self) -> PathBuf {
        self.game_dir.join("Em4.exe")
    }

    /// Starts `Em4.exe -game [-mod <name>]` with the devkit switched on for this process only.
    ///
    /// `__COMPAT_LAYER=RunAsInvoker` lets the game start without elevation even if the user set
    /// "Run as administrator" for it in its compatibility settings (otherwise `CreateProcess`
    /// fails with error 740, and an elevated process would not inherit the environment that
    /// switches the devkit on). It only affects the process started here; the user's setting
    /// is not changed.
    pub fn spawn(&self) -> io::Result<Child> {
        let mut cmd = Process::new(self.exe());
        cmd.current_dir(&self.game_dir).arg("-game");
        if let Some(m) = &self.mod_name {
            cmd.arg("-mod").arg(m);
        }
        cmd.env("__COMPAT_LAYER", "RunAsInvoker")
            .env("EM4_DEVKIT", "1")
            .env("EM4_DEVKIT_NOBOX", if self.test_mode { "1" } else { "0" })
            .spawn()
    }
}

// ---------------------------------------------------------------------------------------
// running a scenario

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepResult {
    pub index: usize,
    pub kind: String,
    pub ok: bool,
    pub ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub detail: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub scenario: String,
    pub ok: bool,
    pub started: String,
    pub seconds: f64,
    pub game_pid: Option<u32>,
    pub plugin: Value,
    pub steps: Vec<StepResult>,
    pub script_errors: Vec<ScriptError>,
    pub notes: Vec<String>,
    pub out_dir: PathBuf,
}

pub struct RunOptions {
    pub game_dir: PathBuf,
    pub out_dir: PathBuf,
    pub scenario_dir: PathBuf,
    /// Leave the game running at the end.
    pub keep_running: bool,
    /// Use a game that already runs with the devkit instead of starting one.
    pub attach: bool,
}

struct Runner<'a> {
    client: Client,
    opts: &'a RunOptions,
    /// Log cursor: `wait_log` only matches lines after this.
    cursor: u64,
    /// Sequence number before the last action step (for error expectations).
    mark: u64,
    quit_sent: bool,
}

fn now_label() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("unix-{secs}")
}

fn out_path(opts: &RunOptions, p: &str) -> PathBuf {
    let p = Path::new(p);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        opts.out_dir.join(p)
    }
}

fn in_path(opts: &RunOptions, p: &str) -> PathBuf {
    let p = Path::new(p);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        opts.scenario_dir.join(p)
    }
}

impl Runner<'_> {
    fn last_seq(&mut self) -> io::Result<u64> {
        Ok(self.client.ok(Command::Ping)?["last_seq"]
            .as_u64()
            .unwrap_or(0))
    }

    fn step(&mut self, step: &Step) -> Result<Value, String> {
        let e = |err: io::Error| err.to_string();
        match step {
            Step::WaitLog {
                pattern,
                timeout_ms,
            } => {
                let v = self
                    .client
                    .ok(Command::WaitLog {
                        pattern: pattern.clone(),
                        since: Some(self.cursor),
                        timeout_ms: *timeout_ms,
                    })
                    .map_err(e)?;
                self.cursor = v["line"]["seq"].as_u64().unwrap_or(self.cursor);
                Ok(v)
            }
            Step::Exec { line } => {
                self.mark = self.last_seq().map_err(e)?;
                self.client
                    .ok(Command::Exec {
                        line: line.clone(),
                        timeout_ms: crate::protocol::DEFAULT_JOB_TIMEOUT_MS,
                    })
                    .map_err(e)
            }
            Step::Eval { expr, expect } => {
                self.mark = self.last_seq().map_err(e)?;
                let v = self
                    .client
                    .ok(Command::Eval { expr: expr.clone() })
                    .map_err(e)?;
                if let Some(want) = expect {
                    if &v["value"]["value"] != want {
                        return Err(format!(
                            "eval {expr:?} gave {} instead of {want}",
                            v["value"]["value"]
                        ));
                    }
                }
                Ok(v)
            }
            Step::Freeplay {
                map,
                ready,
                retries,
                retry_timeout_ms,
            } => {
                self.mark = self.last_seq().map_err(e)?;
                let mut attempts = Vec::new();
                for attempt in 1..=(*retries).max(1) {
                    let since = self.last_seq().map_err(e)?;
                    let started = self.client.ok(Command::Freeplay { map: *map }).map_err(e)?;
                    let waited = self.client.call(Command::WaitLog {
                        pattern: ready.clone(),
                        since: Some(since),
                        timeout_ms: *retry_timeout_ms,
                    });
                    let ok = matches!(&waited, Ok(r) if r.ok);
                    attempts
                        .push(json!({"attempt": attempt, "exec": started["result"], "ready": ok}));
                    if ok {
                        if let Ok(r) = waited {
                            self.cursor = r.data["line"]["seq"].as_u64().unwrap_or(self.cursor);
                        }
                        return Ok(json!({ "attempts": attempts }));
                    }
                }
                Err(format!(
                    "free play did not start: no {ready:?} after {} attempts ({attempts:?})",
                    retries
                ))
            }
            Step::RunScript { path } => {
                self.mark = self.last_seq().map_err(e)?;
                let p = in_path(self.opts, path);
                self.client
                    .ok(Command::RunScript {
                        path: p.to_string_lossy().into_owned(),
                        timeout_ms: crate::protocol::DEFAULT_JOB_TIMEOUT_MS,
                    })
                    .map_err(e)
            }
            Step::ExpectError {
                file_contains,
                line,
                message_contains,
                timeout_ms,
            } => {
                let deadline = Instant::now() + Duration::from_millis(*timeout_ms);
                loop {
                    let v = self
                        .client
                        .ok(Command::Errors { since: self.mark })
                        .map_err(e)?;
                    let errors: Vec<ScriptError> =
                        serde_json::from_value(v["errors"].clone()).unwrap_or_default();
                    if let Some(hit) = errors.iter().find(|x| {
                        error_matches(
                            x,
                            file_contains.as_deref(),
                            *line,
                            message_contains.as_deref(),
                        )
                    }) {
                        return Ok(json!({ "matched": hit, "all": errors }));
                    }
                    if Instant::now() >= deadline {
                        return Err(format!(
                            "no matching script error (file contains {file_contains:?}, line \
                             {line:?}, message contains {message_contains:?}); seen: {}",
                            serde_json::to_string(&errors).unwrap_or_default()
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
            }
            Step::ExpectNoErrors => {
                let v = self
                    .client
                    .ok(Command::Errors { since: self.mark })
                    .map_err(e)?;
                if v["errors"].as_array().is_some_and(|a| !a.is_empty()) {
                    Err(format!("script errors: {}", v["errors"]))
                } else {
                    Ok(v)
                }
            }
            Step::DumpObjects {
                path,
                commands,
                min_objects,
            } => {
                self.mark = self.last_seq().map_err(e)?;
                let p = out_path(self.opts, path);
                let v = self
                    .client
                    .ok(Command::DumpObjects {
                        path: p.to_string_lossy().into_owned(),
                        commands: commands.clone(),
                        timeout_ms: 120_000,
                    })
                    .map_err(e)?;
                let count = v["count"].as_u64().unwrap_or(0) as usize;
                if !v["complete"].as_bool().unwrap_or(false) {
                    return Err(format!("object dump incomplete: {v}"));
                }
                if count < *min_objects {
                    return Err(format!(
                        "object dump has {count} objects, expected at least {min_objects}"
                    ));
                }
                Ok(v)
            }
            Step::ApiDump { path } => {
                let p = out_path(self.opts, path);
                self.client
                    .ok(Command::ApiDump {
                        path: p.to_string_lossy().into_owned(),
                    })
                    .map_err(e)
            }
            Step::Screenshot { path } => {
                let p = out_path(self.opts, path);
                let jpg = !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("bmp"));
                self.client
                    .ok(Command::Screenshot {
                        path: p.to_string_lossy().into_owned(),
                        jpg,
                    })
                    .map_err(e)
            }
            Step::Sleep { ms } => {
                std::thread::sleep(Duration::from_millis(*ms));
                Ok(Value::Null)
            }
            Step::Quit { .. } => {
                self.quit_sent = true;
                self.client.ok(Command::Quit).map_err(e)
            }
        }
    }
}

fn wait_exit(child: &mut Child, timeout: Duration) -> Option<std::process::ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Some(status);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// What [`run_with`] reports while a scenario runs.
#[derive(Debug, Clone, Copy)]
pub enum Progress<'a> {
    /// The game is started (or attached to); waiting for the plugin's pipe.
    Connecting,
    /// Step `index` (1-based) of `total` begins.
    StepStarted {
        index: usize,
        total: usize,
        kind: &'static str,
    },
    /// A step ended.
    StepDone(&'a StepResult),
}

/// Runs a scenario and writes `report.json` and `report.md` to `opts.out_dir`. Progress goes to
/// standard error.
pub fn run(scn: &Scenario, opts: &RunOptions) -> io::Result<Report> {
    run_with(scn, opts, &mut |progress| {
        if let Progress::StepDone(st) = progress {
            eprintln!(
                "[{}] step {} {}: {}",
                if st.ok { "ok" } else { "FAIL" },
                st.index,
                st.kind,
                st.error.as_deref().unwrap_or("done")
            );
        }
    })
}

/// Like [`run`], with every step announced to `on_progress`.
pub fn run_with(
    scn: &Scenario,
    opts: &RunOptions,
    on_progress: &mut dyn FnMut(Progress<'_>),
) -> io::Result<Report> {
    fs::create_dir_all(&opts.out_dir)?;
    let started_at = Instant::now();
    let scripts_dir = opts.game_dir.join("scripts");
    let mut notes = Vec::new();
    if restore_stale_backup(&scripts_dir)? {
        notes.push("restored em4-widescreen.ini left modified by an interrupted run".into());
    }

    let mut child: Option<Child> = None;
    let mut ini_guard: Option<WindowedOverride> = None;
    if !opts.attach {
        let running = running_game_pids();
        if !running.is_empty() {
            return Err(io::Error::other(format!(
                "Em4.exe is already running (process {running:?}); close it or use --attach"
            )));
        }
        if scn.windowed {
            ini_guard = WindowedOverride::apply(&scripts_dir)?;
            if ini_guard.is_some() {
                notes.push(
                    "em4-widescreen.ini: Windowed = 1 for the start of this run, restored afterwards"
                        .into(),
                );
            }
        }
        let launch = Launch {
            game_dir: opts.game_dir.clone(),
            mod_name: scn.mod_name.clone(),
            test_mode: scn.test_mode,
        };
        child = Some(launch.spawn()?);
    }
    let game_pid = child.as_ref().map(Child::id);

    on_progress(Progress::Connecting);
    let connected = Client::connect(Duration::from_millis(scn.start_timeout_ms));
    // The widescreen plugin has read its INI long before the devkit's pipe exists.
    if let Some(g) = ini_guard.take() {
        let _ = g.restore();
    }
    let mut steps = Vec::new();
    let mut plugin = Value::Null;
    let mut script_errors = Vec::new();
    let mut ok = true;
    match connected {
        Err(err) => {
            ok = false;
            notes.push(format!("no connection to the plugin: {err}"));
        }
        Ok(mut client) => {
            plugin = client.ok(Command::Ping).unwrap_or(Value::Null);
            let cursor = if opts.attach {
                plugin["last_seq"].as_u64().unwrap_or(0)
            } else {
                0
            };
            let mut runner = Runner {
                client,
                opts,
                cursor,
                mark: cursor,
                quit_sent: false,
            };
            let total = scn.steps.len();
            for (index, step) in scn.steps.iter().enumerate() {
                on_progress(Progress::StepStarted {
                    index: index + 1,
                    total,
                    kind: step.kind(),
                });
                let t = Instant::now();
                let result = runner.step(step);
                let ms = u64::try_from(t.elapsed().as_millis()).unwrap_or(u64::MAX);
                let (step_ok, error, detail) = match result {
                    Ok(v) => (true, None, v),
                    Err(err) => (false, Some(err), Value::Null),
                };
                steps.push(StepResult {
                    index: index + 1,
                    kind: step.kind().into(),
                    ok: step_ok,
                    ms,
                    error,
                    detail,
                });
                if let Some(done) = steps.last() {
                    on_progress(Progress::StepDone(done));
                }
                if !step_ok {
                    ok = false;
                    let shot = opts.out_dir.join("failure.jpg");
                    if runner
                        .client
                        .ok(Command::Screenshot {
                            path: shot.to_string_lossy().into_owned(),
                            jpg: true,
                        })
                        .is_ok()
                    {
                        notes.push(format!("failure screenshot: {}", shot.display()));
                    }
                    break;
                }
            }
            if let Ok(v) = runner.client.ok(Command::Errors { since: 0 }) {
                script_errors = serde_json::from_value(v["errors"].clone()).unwrap_or_default();
            }
            if !opts.keep_running && !runner.quit_sent && !opts.attach {
                let _ = runner.client.ok(Command::Quit);
            }
        }
    }

    if let Some(c) = child.as_mut() {
        if opts.keep_running {
            notes.push(format!("game left running (process {})", c.id()));
        } else {
            match wait_exit(c, Duration::from_secs(30)) {
                Some(status) => notes.push(format!("game exited ({status})")),
                None => {
                    let _ = c.kill();
                    let _ = c.wait();
                    notes.push("game did not exit within 30 s after quit; terminated".into());
                    ok = false;
                }
            }
        }
    }
    // Keep the plugin's event file with the report.
    let events = scripts_dir.join("em4-devkit").join("events.jsonl");
    if events.is_file() {
        let _ = fs::copy(&events, opts.out_dir.join("events.jsonl"));
    }
    let diag = scripts_dir.join("em4-devkit.log");
    if diag.is_file() {
        let _ = fs::copy(&diag, opts.out_dir.join("em4-devkit.log"));
    }

    let report = Report {
        scenario: scn.name.clone(),
        ok,
        started: now_label(),
        seconds: started_at.elapsed().as_secs_f64(),
        game_pid,
        plugin,
        steps,
        script_errors,
        notes,
        out_dir: opts.out_dir.clone(),
    };
    fs::write(
        opts.out_dir.join("report.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    fs::write(opts.out_dir.join("report.md"), markdown(&report))?;
    Ok(report)
}

/// Short human-readable report.
pub fn markdown(r: &Report) -> String {
    let mut s = format!(
        "# Devkit test run: {}\n\nResult: **{}** in {:.0} s (game process {:?})\n\n| # | step | result | ms | detail |\n|---|---|---|---|---|\n",
        r.scenario,
        if r.ok { "passed" } else { "FAILED" },
        r.seconds,
        r.game_pid
    );
    for st in &r.steps {
        let detail = st
            .error
            .clone()
            .unwrap_or_else(|| summarize(&st.kind, &st.detail));
        s.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            st.index,
            st.kind,
            if st.ok { "ok" } else { "FAIL" },
            st.ms,
            detail.replace('|', "\\|").replace('\n', " ")
        ));
    }
    s.push_str(&format!(
        "\n## Script errors ({})\n\n",
        r.script_errors.len()
    ));
    for e in &r.script_errors {
        s.push_str(&format!(
            "- `{}` line {} ({}): {}\n",
            e.file
                .as_deref()
                .or(e.last_error_file.as_deref())
                .unwrap_or("?"),
            e.line.map_or_else(|| "?".into(), |l| l.to_string()),
            e.process.as_deref().unwrap_or("?"),
            e.message
        ));
    }
    if !r.notes.is_empty() {
        s.push_str("\n## Notes\n\n");
        for n in &r.notes {
            s.push_str(&format!("- {n}\n"));
        }
    }
    s
}

fn summarize(kind: &str, v: &Value) -> String {
    match kind {
        "wait_log" => v["line"]["text"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(80)
            .collect(),
        "dump_objects" => format!(
            "{} objects -> {}",
            v["count"],
            v["path"].as_str().unwrap_or("")
        ),
        "api_dump" => format!(
            "{} classes, {} methods, {} global functions",
            v["classes"], v["methods"], v["global_functions"]
        ),
        "screenshot" => format!(
            "{} ({} bytes)",
            v["path"].as_str().unwrap_or(""),
            v["bytes"]
        ),
        "expect_error" => {
            let m = &v["matched"];
            format!(
                "{} line {}: {}",
                m["file"].as_str().unwrap_or("?"),
                m["line"],
                m["message"].as_str().unwrap_or("")
            )
        }
        "eval" => v["value"].to_string(),
        "freeplay" => v["attempts"].to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenario_parses_with_defaults() {
        let s: Scenario = serde_json::from_str(
            r#"{"name":"x","mod":"Fuchsburg Modifikation","steps":[
                {"wait_log":{"pattern":"Loading gamma ramp"}},
                {"freeplay":{}},
                {"run_script":{"path":"a.script"}},
                {"expect_error":{"line":7}},
                "expect_no_errors",
                {"quit":{}}]}"#,
        )
        .unwrap();
        assert!(s.windowed && s.test_mode);
        assert_eq!(s.mod_name.as_deref(), Some("Fuchsburg Modifikation"));
        assert_eq!(s.steps.len(), 6);
        assert_eq!(
            s.steps[1],
            Step::Freeplay {
                map: FreeplayMap::Main,
                ready: "Loading parameters for event".into(),
                retries: 3,
                retry_timeout_ms: 60_000
            }
        );
        assert_eq!(s.steps[4], Step::ExpectNoErrors);
    }

    #[test]
    fn shipped_acceptance_scenario_parses() {
        let text = include_str!("../scenarios/abnahme-fuchsburg.json");
        let s: Scenario = serde_json::from_str(text).unwrap();
        assert!(
            s.steps
                .iter()
                .any(|st| matches!(st, Step::DumpObjects { .. }))
        );
        assert!(
            s.steps
                .iter()
                .any(|st| matches!(st, Step::ExpectError { .. }))
        );
        assert!(matches!(s.steps.last(), Some(Step::Quit { .. })));
    }

    #[test]
    fn windowed_ini_edit() {
        let ini = "; c\r\n[MAIN]\r\nEnabled = 1\r\nWindowed = 0\r\nResX = 0\r\n";
        let out = with_windowed(ini).unwrap();
        assert_eq!(
            out,
            "; c\r\n[MAIN]\r\nEnabled = 1\r\nWindowed = 1\r\nResX = 0\r\n"
        );
        assert_eq!(with_windowed(&out), None);
        assert_eq!(
            with_windowed("[MAIN]\nEnabled = 1\n").unwrap(),
            "[MAIN]\nEnabled = 1\nWindowed = 1\n"
        );
        assert_eq!(
            with_windowed("[MAIN]\nWindowed = 1 ; yes\n"),
            None,
            "inline comment"
        );
    }

    #[test]
    fn windowed_override_restores() {
        let dir = std::env::temp_dir().join(format!("em4-devkit-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let ini = dir.join(WIDESCREEN_INI);
        fs::write(&ini, "[MAIN]\r\nWindowed = 0\r\n").unwrap();
        {
            let g = WindowedOverride::apply(&dir).unwrap().unwrap();
            assert!(fs::read_to_string(&ini).unwrap().contains("Windowed = 1"));
            assert!(dir.join("em4-widescreen.ini.devkit-backup").is_file());
            drop(g);
        }
        assert_eq!(
            fs::read_to_string(&ini).unwrap(),
            "[MAIN]\r\nWindowed = 0\r\n"
        );
        assert!(!dir.join("em4-widescreen.ini.devkit-backup").exists());
        // A stale backup (crashed run) is put back.
        fs::write(&ini, "[MAIN]\r\nWindowed = 1\r\n").unwrap();
        fs::write(dir.join("em4-widescreen.ini.devkit-backup"), "orig").unwrap();
        assert!(restore_stale_backup(&dir).unwrap());
        assert_eq!(fs::read_to_string(&ini).unwrap(), "orig");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn error_criteria() {
        let e = ScriptError {
            file: Some("C:/x/devkit_fehler.script".into()),
            line: Some(7),
            message: "Error: Function DevkitGibtEsNicht(x) is not defined".into(),
            ..ScriptError::default()
        };
        assert!(error_matches(
            &e,
            Some("DEVKIT_FEHLER"),
            Some(7),
            Some("DevkitGibtEsNicht")
        ));
        assert!(!error_matches(&e, None, Some(8), None));
        assert!(!error_matches(&e, Some("other"), None, None));
        assert!(error_matches(&e, None, None, None));
    }
}
