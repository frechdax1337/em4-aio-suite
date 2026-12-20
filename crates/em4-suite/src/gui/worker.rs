//! Background jobs: workers push messages into a queue and wake the UI thread with a
//! `Notice`; the UI thread drains the queue. The window never blocks on a job.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

use em4_core::Lang;
use em4_suite::ops::Report;
use em4_suite::strings::{Key, tr};

/// What a worker can tell the UI thread.
#[derive(Debug)]
pub enum Msg {
    Log(String),
    /// A mod of that name exists; the UI should ask whether to overwrite it.
    AskOverwrite {
        source: PathBuf,
        name: String,
    },
    /// A background update check ended.
    UpdateChecked {
        result: Result<Option<em4_update::Update>, String>,
        /// The user asked for it (as opposed to the check at program start).
        manual: bool,
    },
    /// The installer of an update is downloaded and verified; start it and quit.
    UpdateReady(PathBuf),
    /// The files of a mod were counted (`None` if that failed).
    ModStats {
        name: String,
        stats: Option<em4_mods::FolderStats>,
    },
    /// Background work of the workshop tab (live list, console, dumps, test runs).
    Workshop(em4_suite::workshop::Event),
    /// Always the last message of a job.
    Finished,
}

#[derive(Clone, Default)]
pub struct Queue(Arc<Mutex<VecDeque<Msg>>>);

impl Queue {
    fn lock(&self) -> MutexGuard<'_, VecDeque<Msg>> {
        // A poisoned queue only means a worker panicked mid-push; the data is still valid.
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Takes everything queued so far.
    pub fn drain(&self) -> Vec<Msg> {
        self.lock().drain(..).collect()
    }

    pub fn reporter(&self, notice: nwg::NoticeSender, lang: Lang) -> Reporter {
        Reporter {
            queue: self.clone(),
            notice,
            lang,
        }
    }
}

/// Handle given to a job to talk to the UI thread.
#[derive(Clone)]
pub struct Reporter {
    queue: Queue,
    notice: nwg::NoticeSender,
    lang: Lang,
}

impl Reporter {
    pub fn send(&self, msg: Msg) {
        self.queue.lock().push_back(msg);
        self.notice.notice();
    }

    pub fn log(&self, text: impl Into<String>) {
        self.send(Msg::Log(text.into()));
    }

    /// Logs every line of `report`, error lines prefixed, plus the administrator hint if needed.
    pub fn report(&self, report: &Report) {
        for line in format_report(self.lang, report) {
            self.log(line);
        }
    }
}

/// The log lines for `report` (errors prefixed, administrator hint appended when relevant).
pub fn format_report(lang: Lang, report: &Report) -> Vec<String> {
    let mut lines: Vec<String> = report
        .lines
        .iter()
        .map(|line| {
            if line.is_error {
                format!("{}{}", tr(lang, Key::ErrorPrefix), line.text)
            } else {
                line.text.clone()
            }
        })
        .collect();
    if report.permission_denied {
        lines.push(tr(lang, Key::AdminHint).to_owned());
    }
    lines
}

/// Runs `job` on a new thread. A panic becomes a log line; `Finished` is always sent.
pub fn spawn(reporter: Reporter, job: impl FnOnce(&Reporter) + Send + 'static) {
    thread::spawn(move || {
        if catch_unwind(AssertUnwindSafe(|| job(&reporter))).is_err() {
            let lang = reporter.lang;
            reporter.log(format!(
                "{}{}",
                tr(lang, Key::ErrorPrefix),
                tr(lang, Key::InternalError)
            ));
        }
        reporter.send(Msg::Finished);
    });
}

/// Runs `job` on a new thread without touching the busy state of the window: it never
/// sends `Finished`. If the job panics, `on_panic` is sent instead of its own result.
pub fn spawn_detached(
    reporter: Reporter,
    on_panic: Msg,
    job: impl FnOnce(&Reporter) + Send + 'static,
) {
    thread::spawn(move || {
        if catch_unwind(AssertUnwindSafe(|| job(&reporter))).is_err() {
            reporter.send(on_panic);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_get_a_prefix_and_denied_adds_the_hint() {
        let mut report = Report::default();
        report.info("fine");
        report.error("broken", true);
        let lines = format_report(Lang::En, &report);
        assert_eq!(lines[0], "fine");
        assert_eq!(lines[1], "ERROR: broken");
        assert_eq!(lines[2], tr(Lang::En, Key::AdminHint));
    }
}
