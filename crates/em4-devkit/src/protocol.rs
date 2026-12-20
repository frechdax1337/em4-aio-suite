//! Wire protocol between the plugin and its clients.
//!
//! Transport: the local named pipe [`PIPE_NAME`] (remote clients are rejected). Each request is
//! one JSON object on one line, answered by exactly one JSON line ([`Response`]) with the same
//! `id`. Example:
//!
//! ```text
//! -> {"id":1,"cmd":"exec","line":"freeplay"}
//! <- {"id":1,"ok":true,"data":{"result":true,"log":[...],"errors":[]}}
//! ```

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Name of the plugin's pipe.
pub const PIPE_NAME: &str = r"\\.\pipe\em4-devkit";
/// Bumped on incompatible changes; reported by `ping`.
pub const PROTOCOL_VERSION: u32 = 1;

/// Default time a main-thread job may wait for the game loop.
pub const DEFAULT_JOB_TIMEOUT_MS: u64 = 60_000;

fn default_job_ms() -> u64 {
    DEFAULT_JOB_TIMEOUT_MS
}
fn default_max() -> usize {
    1000
}
fn default_wait_ms() -> u64 {
    30_000
}
fn default_dump_ms() -> u64 {
    120_000
}
fn yes() -> bool {
    true
}

/// Which free-play map `freeplay` loads. The game decides by the byte the menu writes when
/// the player picks a map (`Em4.exe` 1.3f `0xB89704`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum FreeplayMap {
    /// `mod:Maps/freeplay.e4m` with `fp_params_endless.xml` (what mods such as Fuchsburg use).
    #[default]
    Main,
    /// The Deluxe map `dfreeplay.e4m` with the `*_d.xml` parameters.
    Deluxe,
}

impl FreeplayMap {
    /// Value of the map selection byte.
    pub fn byte(self) -> u8 {
        match self {
            FreeplayMap::Main => 1,
            FreeplayMap::Deluxe => 0,
        }
    }
}

/// One request. `cmd` selects the variant.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    /// Plugin state: version, process id, frames seen, which hooks are active.
    Ping,
    /// One console line (`Console::Execute`), e.g. `freeplay`, `run mod:/x.script`, `ps`.
    Exec {
        line: String,
        #[serde(default = "default_job_ms")]
        timeout_ms: u64,
    },
    /// A C expression evaluated by CINT (`G__calc`) on the main thread.
    Eval { expr: String },
    /// Starts a script process. `path` is an engine path (`mod:/...`, `base:/...`) or a file
    /// on disk, which is copied into the plugin's run folder first.
    RunScript {
        path: String,
        #[serde(default = "default_job_ms")]
        timeout_ms: u64,
    },
    /// Log lines with `seq > since`.
    Log {
        #[serde(default)]
        since: u64,
        #[serde(default = "default_max")]
        max: usize,
    },
    /// Waits until a log line with `seq > since` contains `pattern` (plain substring).
    /// Without `since` only lines that arrive after the request count.
    WaitLog {
        pattern: String,
        #[serde(default)]
        since: Option<u64>,
        #[serde(default = "default_wait_ms")]
        timeout_ms: u64,
    },
    /// Script errors with `seq > since`.
    Errors {
        #[serde(default)]
        since: u64,
    },
    /// Screenshot of the last frame through Vision's own `SaveScreenShot` (JPG or BMP).
    Screenshot {
        path: String,
        #[serde(default = "yes")]
        jpg: bool,
    },
    /// Walks CINT's reflection (`G__ClassInfo` / `G__MethodInfo`) and writes JSON to `path`.
    ApiDump { path: String },
    /// Runs a generated script that logs every game object, collects its output and writes
    /// JSON to `path`. `commands`: command names to test with `HasCommand` per object.
    DumpObjects {
        path: String,
        #[serde(default)]
        commands: Vec<String>,
        #[serde(default = "default_dump_ms")]
        timeout_ms: u64,
    },
    /// Selects the free-play map and runs the console command `freeplay` (endless game).
    Freeplay {
        #[serde(default)]
        map: FreeplayMap,
    },
    /// Ends the game the regular way (console command `quit`).
    Quit,
}

/// A request line.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Request {
    #[serde(default)]
    pub id: u64,
    #[serde(flatten)]
    pub command: Command,
}

/// The answer to one request.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Response {
    pub id: u64,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub data: Value,
}

impl Response {
    pub fn success(id: u64, data: Value) -> Response {
        Response {
            id,
            ok: true,
            error: None,
            data,
        }
    }
    pub fn failure(id: u64, error: impl Into<String>) -> Response {
        Response {
            id,
            ok: false,
            error: Some(error.into()),
            data: Value::Null,
        }
    }
}

/// Origin of a log line, from the engine's own prefix character.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LineKind {
    /// `|` Vision engine
    Vision,
    /// `!` warning or `System::Log` from a script
    Info,
    /// `?` error (including script errors `?(<process>): ...`)
    Error,
    /// no prefix
    Plain,
}

impl LineKind {
    pub fn of(text: &str) -> LineKind {
        match text.as_bytes().first() {
            Some(b'|') => LineKind::Vision,
            Some(b'!') => LineKind::Info,
            Some(b'?') => LineKind::Error,
            _ => LineKind::Plain,
        }
    }
}

/// One engine log line as the plugin saw it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LogLine {
    /// Position in the plugin's event sequence (shared with [`ScriptError::seq`]).
    pub seq: u64,
    /// Milliseconds since the plugin was switched on.
    pub t_ms: u64,
    pub kind: LineKind,
    pub text: String,
}

/// One CINT error, assembled from the fragments CINT reports through its message callback.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ScriptError {
    pub seq: u64,
    pub t_ms: u64,
    /// Script process as the engine names it (`?(<process>): ...`), if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process: Option<String>,
    /// File from CINT's `FILE:<name> LINE:<n>` suffix. For a process script (started with
    /// `run`) this is mapped back from the engine's wrapper to the file and line on disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// Position exactly as CINT reported it, when it differs from `file`/`line`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_line: Option<u32>,
    /// The error text without the position suffix.
    pub message: String,
    /// Every fragment as CINT delivered it (including "Possible candidates", "recovered").
    pub fragments: Vec<String>,
    /// `G__lasterror_filename()` / `G__lasterror_linenum()` when the first fragment arrived.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error_line: Option<i32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_round_trip_with_flattened_command() {
        let line = r#"{"id":7,"cmd":"exec","line":"freeplay"}"#;
        let req: Request = serde_json::from_str(line).unwrap();
        assert_eq!(req.id, 7);
        assert_eq!(
            req.command,
            Command::Exec {
                line: "freeplay".into(),
                timeout_ms: DEFAULT_JOB_TIMEOUT_MS
            }
        );
        let back = serde_json::to_string(&req).unwrap();
        assert_eq!(serde_json::from_str::<Request>(&back).unwrap(), req);
    }

    #[test]
    fn defaults_apply() {
        let req: Request = serde_json::from_str(r#"{"cmd":"wait_log","pattern":"x"}"#).unwrap();
        assert_eq!(
            req.command,
            Command::WaitLog {
                pattern: "x".into(),
                since: None,
                timeout_ms: 30_000
            }
        );
        let req: Request = serde_json::from_str(r#"{"cmd":"freeplay"}"#).unwrap();
        assert_eq!(
            req.command,
            Command::Freeplay {
                map: FreeplayMap::Main
            }
        );
        let req: Request = serde_json::from_str(r#"{"cmd":"screenshot","path":"a"}"#).unwrap();
        assert_eq!(
            req.command,
            Command::Screenshot {
                path: "a".into(),
                jpg: true
            }
        );
    }

    #[test]
    fn unknown_command_is_an_error() {
        assert!(serde_json::from_str::<Request>(r#"{"cmd":"format_c"}"#).is_err());
    }

    #[test]
    fn line_kind_from_prefix() {
        assert_eq!(LineKind::of("|Loading"), LineKind::Vision);
        assert_eq!(LineKind::of("!x"), LineKind::Info);
        assert_eq!(LineKind::of("?(p): e"), LineKind::Error);
        assert_eq!(LineKind::of("Init Input..."), LineKind::Plain);
        assert_eq!(LineKind::of(""), LineKind::Plain);
    }

    #[test]
    fn map_bytes() {
        assert_eq!(FreeplayMap::Main.byte(), 1);
        assert_eq!(FreeplayMap::Deluxe.byte(), 0);
    }
}
