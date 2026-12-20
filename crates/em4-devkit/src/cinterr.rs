//! Assembles CINT error reports.
//!
//! CINT hands its error output to the registered message callback piece by piece: one call
//! per `G__fprinterr`, e.g. `"Error: Function Foo() is not defined in current scope "`, then
//! `" FILE:x LINE:12\n"`, then maybe `"Possible candidates are..."` and
//! `"*** Interpreter error recovered ***\n"`. The engine logs every piece as its own line
//! `?(<process>): <piece>`. This module groups the pieces into one [`ScriptError`].

use crate::protocol::ScriptError;

/// Parses CINT's position suffix `FILE:<name> LINE:<n>` anywhere in a fragment.
pub fn parse_file_line(fragment: &str) -> Option<(String, u32)> {
    let f = fragment.find("FILE:")?;
    let rest = &fragment[f + 5..];
    let l = rest.find(" LINE:")?;
    let file = rest[..l].trim().to_string();
    let digits: String = rest[l + 6..]
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let line = digits.parse().ok()?;
    (!file.is_empty()).then_some((file, line))
}

/// Maps a position inside the engine's process wrapper back to the author's file.
///
/// The engine loads a process script (console `run`, the scheduler at 0x74B640) as a memory
/// file named `<path><counter hex><id hex>` (format `%s%x%x`, 0x749CEE) whose text is
/// `namespace <name> { const int PROCESS_ID=<n>;\n` + script + `\n};` (0xA03DA0). CINT then
/// reports that name and a line one higher than in the file on disk. Returns the original path
/// and line for such a name (it ends in `.script` plus hex digits), `None` for any other file.
pub fn unwrap_process_position(file: &str, line: u32) -> Option<(String, u32)> {
    let lower = file.to_ascii_lowercase();
    let cut = lower.rfind(".script")? + ".script".len();
    let suffix = &file[cut..];
    if suffix.is_empty() || !suffix.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some((file[..cut].to_string(), line.saturating_sub(1).max(1)))
}

/// Sets the report's position, undoing the process wrapper (raw values kept).
fn set_position(report: &mut ScriptError, file: String, line: u32) {
    match unwrap_process_position(&file, line) {
        Some((orig, orig_line)) => {
            report.file = Some(orig);
            report.line = Some(orig_line);
            report.raw_file = Some(file);
            report.raw_line = Some(line);
        }
        None => {
            report.file = Some(file);
            report.line = Some(line);
        }
    }
}

/// The engine's script error line `?(<process>): <text>` split into process and text.
pub fn parse_engine_error_line(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix("?(")?;
    let close = rest.find("): ")?;
    Some((rest[..close].to_string(), rest[close + 3..].to_string()))
}

/// Does this fragment start a new report (rather than continue the previous one)?
///
/// CINT's recovery notes (`!!!Dictionary position rewound...`, `!!!Error recovered!!!`) follow
/// the error they belong to, so they continue it (seen in the devkit acceptance test).
fn starts_report(fragment: &str) -> bool {
    let t = fragment.trim_start();
    [
        "Error:",
        "Syntax Error",
        "Warning:",
        "Limitation:",
        "Internal Error",
        "Note:",
    ]
    .iter()
    .any(|p| t.starts_with(p))
}

/// Everything known when a fragment arrives.
#[derive(Debug, Clone, Default)]
pub struct Fragment {
    pub text: String,
    pub process: Option<String>,
    pub last_error_file: Option<String>,
    pub last_error_line: Option<i32>,
}

/// What [`Assembler::feed`] did with a fragment.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// The fragment completed (or forced out) these reports.
    Finished(Vec<ScriptError>),
    /// The fragment belongs to the report that was finished last (e.g. "error recovered");
    /// the caller appends it to that report's `fragments`.
    AppendToLast(String),
    /// Kept for the open report.
    Pending,
}

/// Groups fragments. Not thread-safe by itself; the log store owns it behind its lock.
#[derive(Debug, Default)]
pub struct Assembler {
    open: Option<ScriptError>,
}

impl Assembler {
    /// Feeds one fragment. `seq`/`t_ms` stamp a report that this fragment opens.
    pub fn feed(&mut self, frag: Fragment, seq: u64, t_ms: u64) -> Outcome {
        let mut finished = Vec::new();
        let text = frag.text.trim_end_matches(['\r', '\n']).to_string();
        let process_changed = matches!(
            (&self.open, &frag.process),
            (Some(open), Some(p)) if open.process.as_deref() != Some(p.as_str())
        );
        if (starts_report(&text) || process_changed) && self.open.is_some() {
            finished.extend(self.open.take());
        }
        if let Some((file, line)) = parse_file_line(&text) {
            let before = text[..text.find("FILE:").unwrap_or(0)].trim().to_string();
            let report = self
                .open
                .get_or_insert_with(|| new_report(&frag, seq, t_ms, String::new()));
            if !before.is_empty() {
                push_message(report, &before);
            }
            report.fragments.push(text);
            set_position(report, file, line);
            finished.extend(self.open.take());
            return Outcome::Finished(finished);
        }
        if starts_report(&text) || self.open.is_some() {
            let report = self
                .open
                .get_or_insert_with(|| new_report(&frag, seq, t_ms, String::new()));
            push_message(report, text.trim());
            report.fragments.push(text);
            return if finished.is_empty() {
                Outcome::Pending
            } else {
                Outcome::Finished(finished)
            };
        }
        // A trailing piece ("*** Interpreter error recovered ***", "Possible candidates").
        if finished.is_empty() {
            Outcome::AppendToLast(text)
        } else {
            Outcome::Finished(finished)
        }
    }

    /// Hands out an open report, e.g. when a script error had no position suffix.
    pub fn flush(&mut self) -> Option<ScriptError> {
        self.open.take()
    }

    pub fn has_open(&self) -> bool {
        self.open.is_some()
    }
}

fn new_report(frag: &Fragment, seq: u64, t_ms: u64, message: String) -> ScriptError {
    let mut last_error_file = frag.last_error_file.clone().filter(|s| !s.is_empty());
    let mut last_error_line = frag.last_error_line.filter(|&l| l > 0);
    if let (Some(f), Some(l)) = (&last_error_file, last_error_line) {
        if let Some((orig, orig_line)) = unwrap_process_position(f, l.unsigned_abs()) {
            last_error_file = Some(orig);
            last_error_line = i32::try_from(orig_line).ok();
        }
    }
    ScriptError {
        seq,
        t_ms,
        process: frag.process.clone(),
        message,
        last_error_file,
        last_error_line,
        ..ScriptError::default()
    }
}

fn push_message(report: &mut ScriptError, text: &str) {
    if text.is_empty() {
        return;
    }
    if !report.message.is_empty() {
        report.message.push(' ');
    }
    report.message.push_str(text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_wrapper_positions_are_mapped_back() {
        let f = "E:/Games/EM 4/scripts/em4-devkit/run/r3/devkit_fehler.script160a5a";
        assert_eq!(
            unwrap_process_position(f, 8),
            Some((
                "E:/Games/EM 4/scripts/em4-devkit/run/r3/devkit_fehler.script".to_string(),
                7
            ))
        );
        assert_eq!(unwrap_process_position("mod:/Scripts/x.script", 8), None);
        assert_eq!(unwrap_process_position("x.scriptzz", 8), None);
        assert_eq!(
            unwrap_process_position("x.SCRIPT1f", 1),
            Some(("x.SCRIPT".into(), 1))
        );

        let mut a = Assembler::default();
        let frag = |t: &str| Fragment {
            text: t.into(),
            ..Fragment::default()
        };
        a.feed(
            frag("Error: Function Foo() is not defined in current scope "),
            1,
            0,
        );
        let Outcome::Finished(r) = a.feed(frag(&format!(" FILE:{f} LINE:8")), 2, 0) else {
            panic!("report not finished");
        };
        assert_eq!(r[0].line, Some(7));
        assert_eq!(r[0].raw_line, Some(8));
        assert_eq!(r[0].raw_file.as_deref(), Some(f));
        assert!(
            r[0].file
                .as_deref()
                .unwrap()
                .ends_with("devkit_fehler.script")
        );
        for t in [
            "Possible candidates are...",
            "!!!Dictionary position rewound... ",
            "!!!Error recovered!!!",
        ] {
            assert_eq!(a.feed(frag(t), 3, 0), Outcome::AppendToLast(t.to_string()));
        }
    }

    fn frag(t: &str) -> Fragment {
        Fragment {
            text: t.into(),
            process: Some("_test1a2b3c".into()),
            ..Fragment::default()
        }
    }

    #[test]
    fn file_line_parsing() {
        assert_eq!(
            parse_file_line(" FILE:C:\\x\\y.script LINE:12\n"),
            Some(("C:\\x\\y.script".into(), 12))
        );
        assert_eq!(
            parse_file_line("Error: x FILE:a.script LINE:3"),
            Some(("a.script".into(), 3))
        );
        assert_eq!(parse_file_line("FILE: LINE:3"), None);
        assert_eq!(parse_file_line("no position"), None);
        assert_eq!(parse_file_line("FILE:a LINE:x"), None);
    }

    #[test]
    fn engine_line_parsing() {
        assert_eq!(
            parse_engine_error_line("?(_LAPatrol9b213b): Error: x"),
            Some(("_LAPatrol9b213b".into(), "Error: x".into()))
        );
        assert_eq!(parse_engine_error_line("?ERROR: dynlight"), None);
    }

    #[test]
    fn typical_sequence_becomes_one_report_plus_trailer() {
        let mut a = Assembler::default();
        assert_eq!(
            a.feed(
                frag("Error: Function Foo() is not defined in current scope "),
                5,
                10
            ),
            Outcome::Pending
        );
        let Outcome::Finished(done) = a.feed(frag(" FILE:dvk.script LINE:7\n"), 6, 11) else {
            panic!("expected a finished report")
        };
        assert_eq!(done.len(), 1);
        let e = &done[0];
        assert_eq!(e.seq, 5);
        assert_eq!(e.file.as_deref(), Some("dvk.script"));
        assert_eq!(e.line, Some(7));
        assert_eq!(
            e.message,
            "Error: Function Foo() is not defined in current scope"
        );
        assert_eq!(e.process.as_deref(), Some("_test1a2b3c"));
        assert_eq!(e.fragments.len(), 2);
        assert_eq!(
            a.feed(frag("*** Interpreter error recovered ***\n"), 7, 12),
            Outcome::AppendToLast("*** Interpreter error recovered ***".into())
        );
        assert!(!a.has_open());
    }

    #[test]
    fn report_without_position_is_closed_by_the_next_report() {
        let mut a = Assembler::default();
        assert_eq!(a.feed(frag("Warning: one"), 1, 0), Outcome::Pending);
        let Outcome::Finished(done) = a.feed(frag("Error: two"), 2, 0) else {
            panic!()
        };
        assert_eq!(done[0].message, "Warning: one");
        assert_eq!(a.flush().unwrap().message, "Error: two");
    }

    #[test]
    fn position_in_the_same_fragment() {
        let mut a = Assembler::default();
        let Outcome::Finished(done) = a.feed(frag("Syntax Error: } FILE:a.script LINE:2"), 3, 0)
        else {
            panic!()
        };
        assert_eq!(done[0].message, "Syntax Error: }");
        assert_eq!(done[0].line, Some(2));
    }

    #[test]
    fn last_error_position_is_kept_only_when_meaningful() {
        let mut a = Assembler::default();
        let f = Fragment {
            text: "Error: x".into(),
            last_error_file: Some(String::new()),
            last_error_line: Some(0),
            ..Fragment::default()
        };
        a.feed(f, 1, 0);
        let e = a.flush().unwrap();
        assert_eq!(e.last_error_file, None);
        assert_eq!(e.last_error_line, None);
    }
}
