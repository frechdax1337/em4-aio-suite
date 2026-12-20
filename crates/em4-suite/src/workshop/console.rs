//! The console: one line typed in the tab goes to the running game, either as a console command
//! (what the player could type into the game's own console, e.g. `freeplay` or `ps`) or as a C
//! expression that CINT evaluates. The answer, with the log lines and script errors it caused,
//! becomes a text block for the tab's output box.

use em4_core::Lang;
use em4devkit::protocol::{LogLine, ScriptError};
use serde_json::Value;

use crate::strings::{Key, tr, tr_args};

/// How the typed line is meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// A console command (`Console::Execute`).
    Command,
    /// A C expression (`G__calc`).
    Expression,
}

/// The log lines and errors in an answer, one indented line each.
fn caused(lang: Lang, data: &Value, out: &mut String) {
    let lines: Vec<LogLine> = serde_json::from_value(data["log"].clone()).unwrap_or_default();
    let errors: Vec<ScriptError> =
        serde_json::from_value(data["errors"].clone()).unwrap_or_default();
    for line in &lines {
        out.push_str("\n    ");
        out.push_str(line.text.trim_end());
    }
    for error in &errors {
        let file = error
            .file
            .as_deref()
            .or(error.last_error_file.as_deref())
            .unwrap_or("?");
        let at = error.line.map_or_else(String::new, |l| format!(":{l}"));
        out.push_str("\n    ");
        out.push_str(&tr_args(
            lang,
            Key::WkConsoleScriptError,
            &[&format!("{file}{at}"), error.message.trim()],
        ));
    }
}

/// Text block for the answer to a console command.
pub fn format_command(lang: Lang, line: &str, data: &Value) -> String {
    let mut out = format!("> {line}\n  ");
    out.push_str(tr(
        lang,
        if data["result"].as_bool() == Some(true) {
            Key::WkConsoleAccepted
        } else {
            Key::WkConsoleRejected
        },
    ));
    caused(lang, data, &mut out);
    out
}

/// Text block for the answer to an expression.
pub fn format_expression(lang: Lang, expr: &str, data: &Value) -> String {
    let value = &data["value"];
    let shown = match &value["value"] {
        Value::Null => tr(lang, Key::WkConsoleNoValue).to_owned(),
        Value::String(s) => format!("\"{s}\""),
        other => other.to_string(),
    };
    let kind = value["type"].as_str().unwrap_or("?");
    let mut out = format!("= {expr}\n  {shown}  ({kind})");
    caused(lang, data, &mut out);
    out
}

/// Text block for a request that failed (no game, pipe closed, plugin error).
pub fn format_failure(lang: Lang, typed: &str, why: &str) -> String {
    format!(
        "> {typed}\n  {}",
        tr_args(lang, Key::WkConsoleFailed, &[why])
    )
}

/// Sends `text` to the running game and returns the text block for the output box. Blocks
/// until the game answers; call it from a worker thread.
#[cfg(windows)]
pub fn send(lang: Lang, mode: Mode, text: &str) -> String {
    use em4devkit::client::Client;
    use em4devkit::protocol::{Command, DEFAULT_JOB_TIMEOUT_MS};
    use std::time::Duration;

    let mut client = match Client::connect(Duration::from_secs(2)) {
        Ok(client) => client,
        Err(_) => return format_failure(lang, text, tr(lang, Key::WkNotConnected)),
    };
    match mode {
        Mode::Command => match client.ok(Command::Exec {
            line: text.to_owned(),
            timeout_ms: DEFAULT_JOB_TIMEOUT_MS,
        }) {
            Ok(data) => format_command(lang, text, &data),
            Err(err) => format_failure(lang, text, &err.to_string()),
        },
        Mode::Expression => match client.ok(Command::Eval {
            expr: text.to_owned(),
        }) {
            Ok(data) => format_expression(lang, text, &data),
            Err(err) => format_failure(lang, text, &err.to_string()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn command_answer_with_log_and_error() {
        let data = json!({
            "result": true,
            "log": [{"seq": 5, "t_ms": 1, "kind": "info", "text": "!hello"}],
            "errors": [{"seq": 6, "t_ms": 1, "file": "a.script", "line": 3,
                        "message": "Error: x", "fragments": []}],
        });
        let text = format_command(Lang::En, "ps", &data);
        assert_eq!(
            text,
            "> ps\n  accepted\n    !hello\n    script error a.script:3: Error: x"
        );
        let rejected = format_command(Lang::De, "quatsch", &json!({"result": false}));
        assert!(rejected.contains(tr(Lang::De, Key::WkConsoleRejected)));
    }

    #[test]
    fn expression_values() {
        let int = json!({"value": {"type": "i", "value": 3}});
        assert_eq!(format_expression(Lang::En, "1+2", &int), "= 1+2\n  3  (i)");
        let text = json!({"value": {"type": "C", "value": "abc"}});
        assert_eq!(
            format_expression(Lang::En, "s", &text),
            "= s\n  \"abc\"  (C)"
        );
        let none = json!({"value": {"type": "0", "value": null}});
        assert!(format_expression(Lang::En, "f()", &none).contains("no value"));
    }

    #[test]
    fn failures_name_the_reason() {
        assert_eq!(
            format_failure(Lang::En, "x", "pipe closed"),
            "> x\n  failed: pipe closed"
        );
    }
}
