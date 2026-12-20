//! Test runs: the scenarios the tab offers, running one with the devkit's runner, and the
//! summary the tab shows (steps, script errors, screenshot).
//!
//! Two scenarios are built in and work for any mod: a start test (load the game, start free
//! play without a menu click, dump the objects, screenshot, quit) and a devkit self test that
//! adds a deliberate script error and expects it with file and line. The user's own scenario
//! files (`*.json`, format of `em4-devkit`) live in the workshop's `scenarios` folder.

use std::path::{Path, PathBuf};

use em4_core::Lang;
use em4devkit::protocol::FreeplayMap;
use em4devkit::testrun::{Scenario, Step};

use crate::strings::{Key, tr, tr_args};

/// A scenario that comes with the suite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltIn {
    StartTest,
    SelfTest,
}

/// File name of the self test's broken script (written into the run folder).
pub const SELF_TEST_SCRIPT: &str = "devkit_selbsttest.script";

/// The self test's script: the call in line 7 names a function that does not exist, so CINT
/// reports an error there when the script runs.
pub const SELF_TEST_SOURCE: &str = "// EM4 AIO Suite, workshop self test: deliberate script error in line 7.\r\n\
// The function DevkitGibtEsNicht does not exist; CINT reports it when the line runs.\r\n\
bool OnLoad()\r\n\
{\r\n\
\tSystem::Log(\"DVK-SELBSTTEST start\");\r\n\
\tint x = 1;\r\n\
\tDevkitGibtEsNicht(x);\r\n\
\tProcess::Kill();\r\n\
\treturn true;\r\n\
}\r\n";

impl BuiltIn {
    pub const ALL: [BuiltIn; 2] = [BuiltIn::StartTest, BuiltIn::SelfTest];

    pub fn name(self, lang: Lang) -> &'static str {
        tr(
            lang,
            match self {
                BuiltIn::StartTest => Key::WkScnStartName,
                BuiltIn::SelfTest => Key::WkScnSelfName,
            },
        )
    }

    pub fn description(self, lang: Lang) -> &'static str {
        tr(
            lang,
            match self {
                BuiltIn::StartTest => Key::WkScnStartText,
                BuiltIn::SelfTest => Key::WkScnSelfText,
            },
        )
    }

    /// The scenario for `mod_name` (`None` = base game). Paths are relative to the run folder.
    pub fn scenario(self, mod_name: Option<&str>) -> Scenario {
        let wait = |pattern: &str| Step::WaitLog {
            pattern: pattern.into(),
            timeout_ms: 600_000,
        };
        // "Loading gamma ramp" is logged twice: when the video mode is set and when the main
        // menu is up; free play can be started after the second one.
        let mut steps = vec![
            wait("Loading gamma ramp"),
            wait("Loading gamma ramp"),
            Step::Sleep { ms: 1500 },
            Step::Freeplay {
                map: FreeplayMap::Main,
                ready: "Loading parameters for event".into(),
                retries: 3,
                retry_timeout_ms: 300_000,
            },
            Step::Sleep { ms: 5000 },
            Step::DumpObjects {
                path: "objects.json".into(),
                commands: Vec::new(),
                min_objects: 1,
            },
        ];
        if self == BuiltIn::SelfTest {
            steps.push(Step::RunScript {
                path: SELF_TEST_SCRIPT.into(),
            });
            steps.push(Step::ExpectError {
                file_contains: Some("devkit_selbsttest".into()),
                line: Some(7),
                message_contains: Some("DevkitGibtEsNicht".into()),
                timeout_ms: 10_000,
            });
        }
        steps.push(Step::Screenshot {
            path: "screenshot.jpg".into(),
        });
        steps.push(Step::Quit { timeout_ms: 30_000 });
        Scenario {
            name: match self {
                BuiltIn::StartTest => "starttest".into(),
                BuiltIn::SelfTest => "selbsttest".into(),
            },
            description: String::new(),
            mod_name: mod_name.map(str::to_owned),
            windowed: true,
            test_mode: true,
            start_timeout_ms: 300_000,
            steps,
        }
    }
}

/// Where a listed scenario comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    BuiltIn(BuiltIn),
    File(PathBuf),
}

/// One row of the scenario list.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub name: String,
    pub description: String,
    /// The mod the scenario names; `None` = the mod chosen in the tab.
    pub mod_name: Option<String>,
    pub source: Source,
    /// Why a file cannot be used (it is listed anyway, so the user sees the mistake).
    pub problem: Option<String>,
}

impl Listed {
    /// The mod column: the scenario's own mod, or "chosen mod".
    pub fn mod_label(&self, lang: Lang) -> String {
        self.mod_name
            .clone()
            .unwrap_or_else(|| tr(lang, Key::WkScnChosenMod).to_owned())
    }

    pub fn origin_label(&self, lang: Lang) -> &'static str {
        tr(
            lang,
            match self.source {
                Source::BuiltIn(_) => Key::WkScnBuiltIn,
                Source::File(_) => Key::WkScnFile,
            },
        )
    }
}

/// Reads one scenario file.
pub fn read_file(path: &Path) -> Result<Scenario, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())
}

/// The built-in scenarios, then the `*.json` files in `dir` (sorted by file name).
pub fn list(lang: Lang, dir: Option<&Path>) -> Vec<Listed> {
    let mut out: Vec<Listed> = BuiltIn::ALL
        .iter()
        .map(|&b| Listed {
            name: b.name(lang).to_owned(),
            description: b.description(lang).to_owned(),
            mod_name: None,
            source: Source::BuiltIn(b),
            problem: None,
        })
        .collect();
    let Some(entries) = dir.and_then(|d| std::fs::read_dir(d).ok()) else {
        return out;
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("json"))
        })
        .collect();
    files.sort();
    for path in files {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        out.push(match read_file(&path) {
            Ok(scn) => Listed {
                name: if scn.name.is_empty() { stem } else { scn.name },
                description: scn.description,
                mod_name: scn.mod_name,
                source: Source::File(path),
                problem: None,
            },
            Err(why) => Listed {
                name: stem,
                description: String::new(),
                mod_name: None,
                source: Source::File(path),
                problem: Some(why),
            },
        });
    }
    out
}

/// One step of a finished run, for the report box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepLine {
    pub index: usize,
    pub kind: String,
    pub ok: bool,
    pub ms: u64,
    pub text: String,
}

/// What the tab shows of a finished run.
#[derive(Debug, Clone, PartialEq)]
pub struct RunSummary {
    pub scenario: String,
    pub ok: bool,
    pub seconds: f64,
    pub steps: Vec<StepLine>,
    /// `file:line message` per script error of the whole run.
    pub script_errors: Vec<String>,
    pub notes: Vec<String>,
    pub out_dir: PathBuf,
    /// The last screenshot the run took (or the one taken when a step failed).
    pub screenshot: Option<PathBuf>,
}

/// The report box text.
pub fn summary_text(lang: Lang, run: &RunSummary) -> String {
    let verdict = tr(
        lang,
        if run.ok {
            Key::WkRunPassed
        } else {
            Key::WkRunFailed
        },
    );
    let mut lines = vec![tr_args(
        lang,
        Key::WkRunHeadline,
        &[&run.scenario, verdict, &format!("{:.0}", run.seconds)],
    )];
    for step in &run.steps {
        let mark = if step.ok { "ok" } else { "!!" };
        let mut line = format!("{mark} {:>2} {} ({} ms)", step.index, step.kind, step.ms);
        if !step.text.is_empty() {
            line.push_str(": ");
            line.push_str(&step.text);
        }
        lines.push(line);
    }
    lines.push(tr_args(
        lang,
        Key::WkRunErrors,
        &[&run.script_errors.len().to_string()],
    ));
    lines.extend(run.script_errors.iter().map(|e| format!("  {e}")));
    lines.extend(run.notes.iter().map(|n| format!("- {n}")));
    lines.join("\n")
}

/// A progress line for the log while a run is going.
#[cfg(windows)]
pub fn progress_text(lang: Lang, progress: &em4devkit::testrun::Progress<'_>) -> Option<String> {
    use em4devkit::testrun::Progress;
    match progress {
        Progress::Connecting => Some(tr(lang, Key::WkRunConnecting).to_owned()),
        Progress::StepStarted { index, total, kind } => Some(tr_args(
            lang,
            Key::WkRunStep,
            &[&index.to_string(), &total.to_string(), kind],
        )),
        Progress::StepDone(step) if !step.ok => Some(tr_args(
            lang,
            Key::WkRunStepFailed,
            &[&step.index.to_string(), step.error.as_deref().unwrap_or("")],
        )),
        Progress::StepDone(_) => None,
    }
}

/// Turns the runner's report into the summary.
#[cfg(windows)]
pub fn summarize(report: &em4devkit::testrun::Report) -> RunSummary {
    let steps = report
        .steps
        .iter()
        .map(|s| StepLine {
            index: s.index,
            kind: s.kind.clone(),
            ok: s.ok,
            ms: s.ms,
            text: s
                .error
                .clone()
                .unwrap_or_else(|| step_detail(&s.kind, &s.detail)),
        })
        .collect();
    let script_errors = report
        .script_errors
        .iter()
        .map(|e| {
            let file = e
                .file
                .as_deref()
                .or(e.last_error_file.as_deref())
                .unwrap_or("?");
            let file = file.rsplit(['/', '\\']).next().unwrap_or(file);
            let line = e.line.map_or_else(|| "?".to_owned(), |l| l.to_string());
            format!("{file}:{line} {}", e.message.trim())
        })
        .collect();
    let shots: Vec<PathBuf> = report
        .steps
        .iter()
        .filter(|s| s.kind == "screenshot" && s.ok)
        .filter_map(|s| s.detail["path"].as_str().map(PathBuf::from))
        .collect();
    let failure = report.out_dir.join("failure.jpg");
    let screenshot = shots
        .last()
        .cloned()
        .or_else(|| failure.is_file().then_some(failure));
    RunSummary {
        scenario: report.scenario.clone(),
        ok: report.ok,
        seconds: report.seconds,
        steps,
        script_errors,
        notes: report.notes.clone(),
        out_dir: report.out_dir.clone(),
        screenshot,
    }
}

/// Short detail of a successful step.
fn step_detail(kind: &str, v: &serde_json::Value) -> String {
    match kind {
        "dump_objects" => format!("{} objects", v["count"]),
        "expect_error" => {
            let m = &v["matched"];
            let file = m["file"].as_str().unwrap_or("?");
            let file = file.rsplit(['/', '\\']).next().unwrap_or(file);
            format!("{file}:{}", m["line"])
        }
        "wait_log" => v["line"]["text"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(60)
            .collect(),
        "eval" => v["value"]["value"].to_string(),
        _ => String::new(),
    }
}

/// Everything a run needs from the tab.
#[derive(Debug, Clone)]
pub struct RunRequest {
    pub game_dir: PathBuf,
    pub scenario: Listed,
    /// The mod chosen in the tab, for scenarios that name none.
    pub chosen_mod: Option<String>,
    /// The workshop's `runs` folder.
    pub runs_dir: PathBuf,
}

/// Runs the scenario (starts the game, drives it, quits it) and returns the summary. Blocks for
/// minutes; call it from a worker thread. `progress` gets a line per step.
#[cfg(windows)]
pub fn run(
    lang: Lang,
    request: &RunRequest,
    mut progress: impl FnMut(String),
) -> Result<RunSummary, String> {
    use em4devkit::testrun::{self, RunOptions};

    let listed = &request.scenario;
    if let Some(why) = &listed.problem {
        return Err(why.clone());
    }
    let (mut scenario, scenario_dir) = match &listed.source {
        Source::BuiltIn(b) => (b.scenario(None), None),
        Source::File(path) => (read_file(path)?, path.parent().map(Path::to_path_buf)),
    };
    if scenario.mod_name.is_none() {
        scenario.mod_name = request.chosen_mod.clone();
    }
    let mod_part = scenario.mod_name.as_deref().unwrap_or("base");
    let out_dir = request.runs_dir.join(format!(
        "{}-{}-{}",
        super::file_label(&scenario.name),
        super::file_label(mod_part),
        super::unix_stamp()
    ));
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    if listed.source == Source::BuiltIn(BuiltIn::SelfTest) {
        let script = out_dir.join(SELF_TEST_SCRIPT);
        std::fs::write(&script, SELF_TEST_SOURCE)
            .map_err(|e| format!("{}: {e}", script.display()))?;
    }
    let opts = RunOptions {
        game_dir: request.game_dir.clone(),
        scenario_dir: scenario_dir.unwrap_or_else(|| out_dir.clone()),
        out_dir,
        keep_running: false,
        attach: false,
    };
    let report = testrun::run_with(&scenario, &opts, &mut |p| {
        if let Some(line) = progress_text(lang, &p) {
            progress(line);
        }
    })
    .map_err(|e| e.to_string())?;
    Ok(summarize(&report))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_ins_are_complete_scenarios() {
        let start = BuiltIn::StartTest.scenario(Some("AUBMP"));
        assert_eq!(start.mod_name.as_deref(), Some("AUBMP"));
        assert!(start.windowed && start.test_mode);
        assert!(matches!(start.steps.last(), Some(Step::Quit { .. })));
        assert!(
            !start
                .steps
                .iter()
                .any(|s| matches!(s, Step::ExpectError { .. }))
        );
        let selftest = BuiltIn::SelfTest.scenario(None);
        assert!(
            selftest
                .steps
                .iter()
                .any(|s| matches!(s, Step::ExpectError { line: Some(7), .. }))
        );
        // the runner and the CLI read the same JSON
        let json = serde_json::to_string(&selftest).unwrap();
        let back: Scenario = serde_json::from_str(&json).unwrap();
        assert_eq!(back.steps, selftest.steps);
    }

    #[test]
    fn self_test_error_is_in_line_seven() {
        let line = SELF_TEST_SOURCE
            .lines()
            .position(|l| l.contains("DevkitGibtEsNicht("))
            .map(|i| i + 1);
        assert_eq!(line, Some(7));
        assert!(
            SELF_TEST_SCRIPT
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        );
    }

    #[test]
    fn lists_built_ins_and_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("b.json"),
            r#"{"name":"schaum","mod":"Fuchsburg Modifikation","steps":[{"quit":{}}]}"#,
        )
        .unwrap();
        std::fs::write(dir.path().join("a.json"), "{ broken").unwrap();
        std::fs::write(dir.path().join("notes.txt"), "x").unwrap();
        let listed = list(Lang::En, Some(dir.path()));
        assert_eq!(listed.len(), 4);
        assert_eq!(listed[0].source, Source::BuiltIn(BuiltIn::StartTest));
        assert_eq!(listed[2].name, "a");
        assert!(listed[2].problem.is_some());
        assert_eq!(listed[3].name, "schaum");
        assert_eq!(listed[3].mod_label(Lang::En), "Fuchsburg Modifikation");
        assert_eq!(
            listed[0].mod_label(Lang::En),
            tr(Lang::En, Key::WkScnChosenMod)
        );
        assert_eq!(list(Lang::En, None).len(), 2);
    }

    #[test]
    fn summary_lists_steps_and_errors() {
        let run = RunSummary {
            scenario: "starttest".into(),
            ok: false,
            seconds: 61.4,
            steps: vec![
                StepLine {
                    index: 1,
                    kind: "wait_log".into(),
                    ok: true,
                    ms: 900,
                    text: String::new(),
                },
                StepLine {
                    index: 2,
                    kind: "freeplay".into(),
                    ok: false,
                    ms: 5,
                    text: "no pipe".into(),
                },
            ],
            script_errors: vec!["a.script:3 Error: x".into()],
            notes: vec!["game exited".into()],
            out_dir: PathBuf::from("r"),
            screenshot: None,
        };
        let text = summary_text(Lang::En, &run);
        assert!(text.starts_with("starttest: FAILED in 61 s"));
        assert!(text.contains("ok  1 wait_log (900 ms)"));
        assert!(text.contains("!!  2 freeplay (5 ms): no pipe"));
        assert!(text.contains("  a.script:3 Error: x"));
        assert!(text.ends_with("- game exited"));
    }
}
