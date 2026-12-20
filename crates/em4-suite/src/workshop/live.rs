//! The live list: every script error and engine log line of a game started with the devkit,
//! and starting that game ("play with devkit").
//!
//! A background thread keeps its own pipe connection and asks the plugin for new log lines and
//! script errors a few times per second. The plugin keeps them in memory from the moment it is
//! switched on, so the list also shows what happened while the game was loading.

use em4_core::Lang;
use em4devkit::protocol::{LineKind, LogLine, ScriptError};

use crate::strings::{Key, tr, tr_args};

/// What one row of the list is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A CINT script error with file and line.
    ScriptError,
    /// An engine log line starting with `?` (errors, also the engine's own copy of script errors).
    Error,
    /// A line starting with `!`: engine warnings, and also the `System::Log` output of scripts.
    Notice,
    /// A line of the Vision engine (`|`).
    Engine,
    /// Any other log line.
    Plain,
}

impl Kind {
    pub fn label(self, lang: Lang) -> &'static str {
        tr(
            lang,
            match self {
                Kind::ScriptError => Key::WkKindScript,
                Kind::Error => Key::WkKindError,
                Kind::Notice => Key::WkKindNotice,
                Kind::Engine => Key::WkKindEngine,
                Kind::Plain => Key::WkKindLog,
            },
        )
    }
}

/// One row of the live list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The plugin's sequence number (log lines and errors share one sequence).
    pub seq: u64,
    pub kind: Kind,
    /// Script file (empty for log lines).
    pub file: String,
    pub line: Option<u32>,
    pub message: String,
    /// More text for the details: script process, CINT's fragments, its raw position.
    pub details: Vec<String>,
}

impl Entry {
    pub fn from_log(line: &LogLine) -> Entry {
        let kind = match line.kind {
            LineKind::Error => Kind::Error,
            LineKind::Info => Kind::Notice,
            LineKind::Vision => Kind::Engine,
            LineKind::Plain => Kind::Plain,
        };
        let text = match line.kind {
            LineKind::Plain => line.text.as_str(),
            _ => line.text.get(1..).unwrap_or(""),
        };
        Entry {
            seq: line.seq,
            kind,
            file: String::new(),
            line: None,
            message: text.trim_end().to_owned(),
            details: Vec::new(),
        }
    }

    pub fn from_error(error: &ScriptError) -> Entry {
        let file = error
            .file
            .clone()
            .or_else(|| error.last_error_file.clone())
            .unwrap_or_default();
        let line = error
            .line
            .or_else(|| error.last_error_line.and_then(|l| u32::try_from(l).ok()));
        let mut details = Vec::new();
        if let Some(process) = &error.process {
            details.push(format!("process: {process}"));
        }
        if let (Some(raw_file), Some(raw_line)) = (&error.raw_file, error.raw_line) {
            details.push(format!("CINT: {raw_file}:{raw_line}"));
        }
        details.extend(error.fragments.iter().map(|f| f.trim_end().to_owned()));
        Entry {
            seq: error.seq,
            kind: Kind::ScriptError,
            file,
            line,
            message: error.message.trim().to_owned(),
            details,
        }
    }

    /// The file name without its folder, for the narrow column.
    pub fn file_name(&self) -> &str {
        self.file.rsplit(['/', '\\']).next().unwrap_or(&self.file)
    }

    /// Everything about the row, for the log box below the tabs.
    pub fn describe(&self, lang: Lang) -> String {
        let mut text = format!("[{}] ", self.kind.label(lang));
        if !self.file.is_empty() {
            text.push_str(&self.file);
            if let Some(line) = self.line {
                text.push_str(&format!(":{line}"));
            }
            text.push_str(": ");
        }
        text.push_str(&self.message);
        for detail in &self.details {
            text.push_str("\n    ");
            text.push_str(detail);
        }
        text
    }
}

/// Merges new log lines and errors into rows ordered by sequence number.
pub fn merge(lines: &[LogLine], errors: &[ScriptError]) -> Vec<Entry> {
    let mut rows: Vec<Entry> = lines
        .iter()
        .map(Entry::from_log)
        .chain(errors.iter().map(Entry::from_error))
        .collect();
    rows.sort_by_key(|row| row.seq);
    rows
}

/// Which rows the list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    /// Only script errors.
    ScriptErrors,
    /// Script errors and error lines (`?`).
    Errors,
    /// Errors and notices (`!`): with many mods mostly script output, so not the default.
    Notices,
    /// Everything the engine logs.
    All,
}

impl Filter {
    /// In the order of the filter list in the tab.
    pub const ALL: [Filter; 4] = [
        Filter::ScriptErrors,
        Filter::Errors,
        Filter::Notices,
        Filter::All,
    ];

    /// The filter a new tab starts with.
    pub const DEFAULT: Filter = Filter::Errors;

    /// Position in [`Filter::ALL`].
    pub fn index(self) -> usize {
        Filter::ALL.iter().position(|f| *f == self).unwrap_or(0)
    }

    pub fn admits(self, kind: Kind) -> bool {
        match self {
            Filter::ScriptErrors => kind == Kind::ScriptError,
            Filter::Errors => matches!(kind, Kind::ScriptError | Kind::Error),
            Filter::Notices => matches!(kind, Kind::ScriptError | Kind::Error | Kind::Notice),
            Filter::All => true,
        }
    }

    pub fn label(self, lang: Lang) -> &'static str {
        tr(
            lang,
            match self {
                Filter::ScriptErrors => Key::WkFilterScript,
                Filter::Errors => Key::WkFilterErrors,
                Filter::Notices => Key::WkFilterNotices,
                Filter::All => Key::WkFilterAll,
            },
        )
    }
}

/// The rows kept in memory at most; older ones are dropped first.
pub const MAX_ROWS: usize = 20_000;

/// News from the live connection.
#[derive(Debug)]
pub enum LiveEvent {
    /// Waiting for the game: it was started, or the tab waits for its pipe.
    Started(String),
    /// Connected to the plugin.
    Connected(String),
    /// New rows.
    Rows(Vec<Entry>),
    /// The connection ended (game closed, start failed, stopped).
    Ended(String),
}

/// A short count for the status line: "1532 lines, 3 script errors".
pub fn count_text(lang: Lang, rows: &[Entry]) -> String {
    let errors = rows.iter().filter(|r| r.kind == Kind::ScriptError).count();
    tr_args(
        lang,
        Key::WkLiveCount,
        &[&(rows.len() - errors).to_string(), &errors.to_string()],
    )
}

#[cfg(windows)]
pub use run::{PlayOptions, play};

#[cfg(windows)]
mod run {
    use std::path::PathBuf;
    use std::process::Child;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use em4_core::Lang;
    use em4devkit::client::Client;
    use em4devkit::protocol::{Command, LogLine, ScriptError};
    use em4devkit::testrun::{self, Launch, WindowedOverride};

    use super::{LiveEvent, merge};
    use crate::strings::{Key, tr, tr_args};

    /// How "play with devkit" starts.
    #[derive(Debug, Clone)]
    pub struct PlayOptions {
        pub game_dir: PathBuf,
        /// Mod folder for `-mod`; `None` = base game.
        pub mod_name: Option<String>,
        /// Start in a window (for this start only).
        pub windowed: bool,
    }

    /// Lines asked for per request; a full answer means more are waiting.
    const BATCH: usize = 2000;
    /// How long a game that was just started gets to open its pipe.
    const START_TIMEOUT: Duration = Duration::from_secs(300);
    /// How long the tab waits for the pipe of a game that is already running.
    const ATTACH_TIMEOUT: Duration = Duration::from_secs(3);

    /// Starts the game with the devkit switched on (error box suppressed) and follows its log
    /// until the game ends or `stop` is set. If a game is already running, the tab connects to
    /// it instead of starting a second one. Everything is reported through `send`.
    pub fn play(lang: Lang, opts: &PlayOptions, stop: &Arc<AtomicBool>, send: impl Fn(LiveEvent)) {
        let running = testrun::running_game_pids();
        let mut child: Option<Child> = None;
        let mut guard: Option<WindowedOverride> = None;
        let timeout = if running.is_empty() {
            if opts.windowed {
                match WindowedOverride::apply(&opts.game_dir.join("scripts")) {
                    Ok(g) => guard = g,
                    Err(err) => {
                        send(LiveEvent::Ended(tr_args(
                            lang,
                            Key::WkWindowedFailed,
                            &[&err.to_string()],
                        )));
                        return;
                    }
                }
            }
            let launch = Launch {
                game_dir: opts.game_dir.clone(),
                mod_name: opts.mod_name.clone(),
                test_mode: true,
            };
            match launch.spawn() {
                Ok(c) => {
                    send(LiveEvent::Started(tr_args(
                        lang,
                        Key::WkStarted,
                        &[&c.id().to_string()],
                    )));
                    child = Some(c);
                }
                Err(err) => {
                    drop(guard);
                    send(LiveEvent::Ended(tr_args(
                        lang,
                        Key::WkStartFailed,
                        &[&err.to_string()],
                    )));
                    return;
                }
            }
            START_TIMEOUT
        } else {
            send(LiveEvent::Started(tr(lang, Key::WkAttaching).to_owned()));
            ATTACH_TIMEOUT
        };

        let client = connect(timeout, stop, child.as_mut());
        // the widescreen plugin read its INI long before the devkit's pipe exists
        if let Some(g) = guard.take() {
            let _ = g.restore();
        }
        let mut client = match client {
            Ok(client) => client,
            Err(why) => {
                let text = match why {
                    Wait::Stopped => tr(lang, Key::WkStopped).to_owned(),
                    Wait::Exited(code) => tr_args(lang, Key::WkGameExited, &[&code]),
                    Wait::TimedOut if child.is_none() => tr(lang, Key::WkNoPipe).to_owned(),
                    Wait::TimedOut => tr(lang, Key::WkNoPipeStarted).to_owned(),
                };
                send(LiveEvent::Ended(text));
                return;
            }
        };
        let ping = client.ok(Command::Ping).unwrap_or_default();
        let pid = ping["pid"]
            .as_u64()
            .map(|p| p.to_string())
            .unwrap_or_default();
        let box_note = if ping["test_mode"].as_bool() == Some(true) {
            tr(lang, Key::WkBoxSuppressed)
        } else {
            tr(lang, Key::WkBoxShown)
        };
        send(LiveEvent::Connected(tr_args(
            lang,
            Key::WkConnected,
            &[&pid, box_note],
        )));
        let end = follow(&mut client, stop, &send);
        let text = match end {
            Follow::Stopped => tr(lang, Key::WkStopped).to_owned(),
            Follow::Closed => match child.as_mut().and_then(wait_exit) {
                Some(code) => tr_args(lang, Key::WkGameExited, &[&code]),
                None if child.is_none() && process_gone(ping["pid"].as_u64()) => {
                    tr(lang, Key::WkGameEnded).to_owned()
                }
                None => tr(lang, Key::WkConnectionLost).to_owned(),
            },
        };
        send(LiveEvent::Ended(text));
    }

    enum Wait {
        Stopped,
        Exited(String),
        TimedOut,
    }

    /// Tries to open the pipe until `timeout`, `stop` or the end of `child`.
    fn connect(
        timeout: Duration,
        stop: &AtomicBool,
        mut child: Option<&mut Child>,
    ) -> Result<Client, Wait> {
        let deadline = Instant::now() + timeout;
        loop {
            if stop.load(Ordering::Relaxed) {
                return Err(Wait::Stopped);
            }
            if let Some(Ok(Some(status))) = child.as_mut().map(|c| c.try_wait()) {
                return Err(Wait::Exited(status.to_string()));
            }
            // a zero timeout means one attempt
            if let Ok(client) = Client::connect(Duration::ZERO) {
                return Ok(client);
            }
            if Instant::now() >= deadline {
                return Err(Wait::TimedOut);
            }
            std::thread::sleep(Duration::from_millis(400));
        }
    }

    enum Follow {
        Stopped,
        Closed,
    }

    /// Asks for new lines and errors until the pipe closes or `stop` is set.
    fn follow(client: &mut Client, stop: &AtomicBool, send: &impl Fn(LiveEvent)) -> Follow {
        let mut line_seq = 0u64;
        let mut error_seq = 0u64;
        loop {
            if stop.load(Ordering::Relaxed) {
                return Follow::Stopped;
            }
            let Ok(log) = client.ok(Command::Log {
                since: line_seq,
                max: BATCH,
            }) else {
                return Follow::Closed;
            };
            let Ok(errs) = client.ok(Command::Errors { since: error_seq }) else {
                return Follow::Closed;
            };
            let lines: Vec<LogLine> =
                serde_json::from_value(log["lines"].clone()).unwrap_or_default();
            let errors: Vec<ScriptError> =
                serde_json::from_value(errs["errors"].clone()).unwrap_or_default();
            if let Some(last) = lines.last() {
                line_seq = last.seq;
            }
            if let Some(last) = errors.last() {
                error_seq = last.seq;
            }
            let full = lines.len() >= BATCH;
            if !lines.is_empty() || !errors.is_empty() {
                send(LiveEvent::Rows(merge(&lines, &errors)));
            }
            if !full {
                std::thread::sleep(Duration::from_millis(300));
            }
        }
    }

    /// Exit code of `child` once it has ended (waits a few seconds after the pipe closed).
    /// Has the game we attached to (not started ourselves) ended within a few seconds?
    fn process_gone(pid: Option<u64>) -> bool {
        let Some(pid) = pid.and_then(|p| u32::try_from(p).ok()) else {
            return false;
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if !testrun::running_game_pids().contains(&pid) {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    fn wait_exit(child: &mut Child) -> Option<String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Ok(Some(status)) = child.try_wait() {
                return Some(status.to_string());
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(seq: u64, text: &str) -> LogLine {
        LogLine {
            seq,
            t_ms: 0,
            kind: LineKind::of(text),
            text: text.into(),
        }
    }

    #[test]
    fn log_lines_lose_their_prefix() {
        let row = Entry::from_log(&line(3, "!POLHund.e4p not found  "));
        assert_eq!(row.kind, Kind::Notice);
        assert_eq!(row.message, "POLHund.e4p not found");
        assert_eq!(Entry::from_log(&line(4, "|Loading")).kind, Kind::Engine);
        assert_eq!(Entry::from_log(&line(5, "?(p): x")).message, "(p): x");
        let plain = Entry::from_log(&line(6, "Init Input..."));
        assert_eq!(
            (plain.kind, plain.message.as_str()),
            (Kind::Plain, "Init Input...")
        );
    }

    #[test]
    fn errors_keep_file_line_and_details() {
        let error = ScriptError {
            seq: 9,
            process: Some("devkit_fehler".into()),
            file: Some("E:/game/scripts/em4-devkit/run/r1/devkit_fehler.script".into()),
            line: Some(7),
            raw_file: Some("devkit_fehler.script_1a".into()),
            raw_line: Some(8),
            message: "Error: Function DevkitGibtEsNicht(x) is not defined ".into(),
            fragments: vec!["Error: Function DevkitGibtEsNicht(x) is not defined".into()],
            ..ScriptError::default()
        };
        let row = Entry::from_error(&error);
        assert_eq!(row.kind, Kind::ScriptError);
        assert_eq!(row.file_name(), "devkit_fehler.script");
        assert_eq!(row.line, Some(7));
        assert!(row.message.ends_with("is not defined"));
        let text = row.describe(Lang::En);
        assert!(text.contains("devkit_fehler.script:7: Error"));
        assert!(text.contains("process: devkit_fehler"));
        assert!(text.contains("CINT: devkit_fehler.script_1a:8"));
    }

    #[test]
    fn last_error_position_is_the_fallback() {
        let error = ScriptError {
            last_error_file: Some(r"C:\x\a.script".into()),
            last_error_line: Some(12),
            message: "m".into(),
            ..ScriptError::default()
        };
        let row = Entry::from_error(&error);
        assert_eq!((row.file_name(), row.line), ("a.script", Some(12)));
    }

    #[test]
    fn merge_orders_by_sequence() {
        let errors = [ScriptError {
            seq: 2,
            message: "e".into(),
            ..ScriptError::default()
        }];
        let rows = merge(&[line(1, "a"), line(3, "b")], &errors);
        let seqs: Vec<u64> = rows.iter().map(|r| r.seq).collect();
        assert_eq!(seqs, [1, 2, 3]);
        assert_eq!(rows[1].kind, Kind::ScriptError);
        assert_eq!(
            count_text(Lang::En, &rows),
            "2 log lines, 1 script error(s)"
        );
    }

    #[test]
    fn filters() {
        assert!(Filter::ScriptErrors.admits(Kind::ScriptError));
        assert!(!Filter::ScriptErrors.admits(Kind::Notice));
        assert!(Filter::Errors.admits(Kind::Error));
        assert!(!Filter::Errors.admits(Kind::Notice));
        assert!(Filter::Notices.admits(Kind::Notice));
        assert!(Filter::Notices.admits(Kind::Error));
        assert!(!Filter::Notices.admits(Kind::Engine));
        assert_eq!(Filter::ALL[Filter::DEFAULT.index()], Filter::DEFAULT);
        assert!(Filter::All.admits(Kind::Plain));
    }
}
