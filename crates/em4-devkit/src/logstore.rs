//! In-memory event store: engine log lines and assembled script errors, numbered with one
//! shared sequence so clients can ask for "everything after `seq`". Thread-safe; writers are
//! the game's threads (logger, CINT callback), readers the pipe threads, which can wait for a
//! line to appear.

use crate::cinterr::{Assembler, Fragment, Outcome};
use crate::protocol::{LineKind, LogLine, ScriptError};
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Log lines kept in memory (the engine keeps its full log in `logfile.txt`).
pub const MAX_LINES: usize = 50_000;
/// Script errors kept in memory.
pub const MAX_ERRORS: usize = 5_000;

/// What happened, for the optional event file writer.
#[derive(Debug, Clone)]
pub enum Event {
    Line(LogLine),
    Error(ScriptError),
}

#[derive(Debug)]
struct Inner {
    lines: VecDeque<LogLine>,
    errors: VecDeque<ScriptError>,
    next_seq: u64,
    asm: Assembler,
}

/// See the module documentation.
#[derive(Debug)]
pub struct LogStore {
    inner: Mutex<Inner>,
    changed: Condvar,
    start: Instant,
}

impl Default for LogStore {
    fn default() -> Self {
        Self::new()
    }
}

impl LogStore {
    pub fn new() -> LogStore {
        LogStore {
            inner: Mutex::new(Inner {
                lines: VecDeque::new(),
                errors: VecDeque::new(),
                next_seq: 1,
                asm: Assembler::default(),
            }),
            changed: Condvar::new(),
            start: Instant::now(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic while holding the lock cannot leave the data inconsistent in a way that
        // matters for a log; keep serving.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// The sequence number the next event will get; "since" for events from now on.
    pub fn next_seq(&self) -> u64 {
        self.lock().next_seq
    }

    /// Highest sequence number handed out so far (0 if none).
    pub fn last_seq(&self) -> u64 {
        self.lock().next_seq.saturating_sub(1)
    }

    /// Stores one log line and returns it.
    pub fn push_line(&self, text: String) -> LogLine {
        let mut g = self.lock();
        let line = LogLine {
            seq: g.next_seq,
            t_ms: self.now_ms(),
            kind: LineKind::of(&text),
            text,
        };
        g.next_seq += 1;
        if g.lines.len() >= MAX_LINES {
            g.lines.pop_front();
        }
        g.lines.push_back(line.clone());
        drop(g);
        self.changed.notify_all();
        line
    }

    /// Feeds one CINT error fragment; returns the reports it completed (to be written out).
    pub fn push_fragment(&self, frag: Fragment) -> Vec<ScriptError> {
        let mut g = self.lock();
        // Every fragment consumes a number; a report keeps the number of its first fragment.
        let seq = g.next_seq;
        g.next_seq += 1;
        let t = self.now_ms();
        let outcome = g.asm.feed(frag, seq, t);
        let mut done = Vec::new();
        match outcome {
            Outcome::Finished(reports) => {
                for r in reports {
                    done.push(store_error(&mut g, r));
                }
            }
            Outcome::AppendToLast(text) => {
                if let Some(last) = g.errors.back_mut() {
                    last.fragments.push(text);
                }
            }
            Outcome::Pending => {}
        }
        drop(g);
        self.changed.notify_all();
        done
    }

    /// Closes a report that never got a position suffix (called when the reporting call ends).
    pub fn flush_errors(&self) -> Option<ScriptError> {
        let mut g = self.lock();
        let r = g.asm.flush()?;
        let stored = store_error(&mut g, r);
        drop(g);
        self.changed.notify_all();
        Some(stored)
    }

    /// Log lines with `seq > since`, oldest first, at most `max`.
    pub fn lines_since(&self, since: u64, max: usize) -> Vec<LogLine> {
        let g = self.lock();
        g.lines
            .iter()
            .filter(|l| l.seq > since)
            .take(max)
            .cloned()
            .collect()
    }

    /// Script errors with `seq > since`.
    pub fn errors_since(&self, since: u64) -> Vec<ScriptError> {
        let g = self.lock();
        g.errors.iter().filter(|e| e.seq > since).cloned().collect()
    }

    /// Waits until a line with `seq > since` contains `pattern`; `None` on timeout.
    pub fn wait_for(&self, pattern: &str, since: u64, timeout: Duration) -> Option<LogLine> {
        let deadline = Instant::now() + timeout;
        let mut g = self.lock();
        loop {
            if let Some(hit) = g
                .lines
                .iter()
                .find(|l| l.seq > since && l.text.contains(pattern))
            {
                return Some(hit.clone());
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            g = self
                .changed
                .wait_timeout(g, deadline - now)
                .map(|(g, _)| g)
                .unwrap_or_else(|e| e.into_inner().0);
        }
    }
}

fn store_error(g: &mut Inner, r: ScriptError) -> ScriptError {
    if g.errors.len() >= MAX_ERRORS {
        g.errors.pop_front();
    }
    g.errors.push_back(r.clone());
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn sequence_is_shared_and_monotonic() {
        let s = LogStore::new();
        let a = s.push_line("first".into());
        let done = s.push_fragment(Fragment {
            text: "Error: x FILE:a.script LINE:1".into(),
            ..Fragment::default()
        });
        let b = s.push_line("second".into());
        assert_eq!(a.seq, 1);
        assert_eq!(done.len(), 1);
        assert!(done[0].seq > a.seq && b.seq > done[0].seq);
        assert_eq!(s.lines_since(a.seq, 10).len(), 1);
        assert_eq!(s.errors_since(0).len(), 1);
        assert_eq!(s.errors_since(done[0].seq).len(), 0);
    }

    #[test]
    fn trailer_is_appended_and_open_report_flushed() {
        let s = LogStore::new();
        s.push_fragment(Fragment {
            text: "Error: y".into(),
            ..Fragment::default()
        });
        s.push_fragment(Fragment {
            text: " FILE:b LINE:4".into(),
            ..Fragment::default()
        });
        s.push_fragment(Fragment {
            text: "*** Interpreter error recovered ***".into(),
            ..Fragment::default()
        });
        let e = s.errors_since(0);
        assert_eq!(e[0].fragments.len(), 3);
        s.push_fragment(Fragment {
            text: "Warning: no position".into(),
            ..Fragment::default()
        });
        assert!(s.flush_errors().is_some());
        assert_eq!(s.errors_since(0).len(), 2);
        assert!(s.flush_errors().is_none());
    }

    #[test]
    fn wait_for_sees_existing_and_future_lines() {
        let s = Arc::new(LogStore::new());
        s.push_line("old marker".into());
        assert!(s.wait_for("marker", 0, Duration::ZERO).is_some());
        let since = s.last_seq();
        assert!(
            s.wait_for("marker", since, Duration::from_millis(20))
                .is_none()
        );
        let w = Arc::clone(&s);
        let t = std::thread::spawn(move || w.wait_for("ready", since, Duration::from_secs(5)));
        std::thread::sleep(Duration::from_millis(30));
        s.push_line("STARTSCRIPT: ready".into());
        assert_eq!(t.join().unwrap().unwrap().text, "STARTSCRIPT: ready");
    }

    #[test]
    fn ring_is_bounded() {
        let s = LogStore::new();
        for i in 0..(MAX_LINES + 5) {
            s.push_line(format!("{i}"));
        }
        let all = s.lines_since(0, usize::MAX);
        assert_eq!(all.len(), MAX_LINES);
        assert_eq!(all[0].text, "5");
    }
}
