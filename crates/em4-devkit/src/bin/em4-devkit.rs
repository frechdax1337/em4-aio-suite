//! `em4-devkit`: command-line client of the Emergency 4 devkit plugin.
//!
//! Talks to the plugin's local pipe (`\\.\pipe\em4-devkit`) in a running game, installs the
//! plugin file, starts the game with the devkit switched on and runs test scenarios.
//! Output is JSON on stdout (except `log` and `errors`, which print one line per entry);
//! errors go to stderr with exit code 1.

#[cfg(not(windows))]
fn main() {
    eprintln!("em4-devkit only runs on Windows.");
    std::process::exit(1);
}

#[cfg(windows)]
fn main() {
    if let Err(e) = cli::main() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
mod cli {
    use clap::{Parser, Subcommand};
    use em4devkit::client::Client;
    use em4devkit::protocol::{Command, FreeplayMap, LogLine, ScriptError};
    use em4devkit::testrun::{self, Launch, RunOptions, Scenario};
    use serde_json::Value;
    use std::io;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    #[derive(Parser)]
    #[command(
        name = "em4-devkit",
        version,
        about = "Client of the Emergency 4 devkit plugin (log, console, eval, dumps, screenshots, test runs)"
    )]
    struct Cli {
        /// Game folder (default: EM4_GAME_DIR, then the Steam installation).
        #[arg(long, global = true)]
        game: Option<PathBuf>,
        /// Seconds to wait for the plugin's pipe.
        #[arg(long, global = true, default_value_t = 5)]
        connect_timeout: u64,
        #[command(subcommand)]
        command: Cmd,
    }

    #[derive(Subcommand)]
    enum Cmd {
        /// Plugin state: version, frames, hooks, address checks.
        Ping,
        /// Runs one console line, e.g. `exec ps` or `exec "run mod:/Scripts/x.script"`.
        Exec {
            line: Vec<String>,
            #[arg(long, default_value_t = 60_000)]
            timeout_ms: u64,
        },
        /// Evaluates a C expression with CINT.
        Eval { expr: Vec<String> },
        /// Starts a script process from a file on disk or an engine path (mod:/..., local:/...).
        RunScript {
            path: String,
            #[arg(long, default_value_t = 60_000)]
            timeout_ms: u64,
        },
        /// Prints log lines after --since; --follow keeps printing new ones.
        Log {
            #[arg(long, default_value_t = 0)]
            since: u64,
            #[arg(long, default_value_t = 1000)]
            max: usize,
            #[arg(long)]
            follow: bool,
        },
        /// Waits for a log line containing PATTERN.
        WaitLog {
            pattern: String,
            #[arg(long)]
            since: Option<u64>,
            #[arg(long, default_value_t = 30_000)]
            timeout_ms: u64,
        },
        /// Prints script errors after --since.
        Errors {
            #[arg(long, default_value_t = 0)]
            since: u64,
            /// Print the raw JSON instead of one line per error.
            #[arg(long)]
            json: bool,
        },
        /// Saves a screenshot (JPG, or BMP with --bmp).
        Screenshot {
            path: PathBuf,
            #[arg(long)]
            bmp: bool,
        },
        /// Writes the script API as CINT knows it (classes, bases, methods, globals) to PATH.
        ApiDump { path: PathBuf },
        /// Writes all game objects to PATH; --command NAME checks HasCommand per object.
        DumpObjects {
            path: PathBuf,
            #[arg(long = "command")]
            commands: Vec<String>,
            #[arg(long, default_value_t = 120_000)]
            timeout_ms: u64,
        },
        /// Starts the endless free-play game (main map, or --deluxe for dfreeplay.e4m).
        Freeplay {
            #[arg(long)]
            deluxe: bool,
        },
        /// Ends the game (console command `quit`).
        Quit,
        /// Starts Em4.exe with the devkit switched on for this process only.
        Launch {
            /// Mod folder name, e.g. "Fuchsburg Modifikation".
            #[arg(long = "mod")]
            mod_name: Option<String>,
            /// Keep the "Script Error" box (default: suppressed).
            #[arg(long)]
            with_error_box: bool,
            /// Start in a window (temporarily sets Windowed = 1 in em4-widescreen.ini).
            #[arg(long)]
            windowed: bool,
        },
        /// Copies the plugin DLL to <game>\scripts\em4-devkit.asi.
        InstallPlugin {
            /// The built i686 DLL (default: next to this program or in target\i686-pc-windows-msvc).
            #[arg(long)]
            dll: Option<PathBuf>,
        },
        /// Removes <game>\scripts\em4-devkit.asi (and leaves its log and run folder).
        UninstallPlugin,
        /// Runs a scenario file and writes report.json / report.md.
        Test {
            scenario: PathBuf,
            /// Output folder (default: devkit-runs\<scenario>-<time> in the current folder).
            #[arg(long)]
            out: Option<PathBuf>,
            /// Leave the game running at the end.
            #[arg(long)]
            keep_running: bool,
            /// Use a game that is already running with the devkit.
            #[arg(long)]
            attach: bool,
        },
    }

    fn game_dir(cli: &Cli) -> io::Result<PathBuf> {
        if let Some(g) = &cli.game {
            return Ok(if g.is_file() {
                g.parent().map(Path::to_path_buf).unwrap_or_default()
            } else {
                g.clone()
            });
        }
        if let Some(g) = std::env::var_os("EM4_GAME_DIR") {
            return Ok(PathBuf::from(g));
        }
        em4_core::game::GameInstall::detect()
            .into_iter()
            .next()
            .map(|g| g.root().to_path_buf())
            .ok_or_else(|| {
                io::Error::other("no Emergency 4 installation found; pass --game <folder>")
            })
    }

    fn connect(cli: &Cli) -> io::Result<Client> {
        Client::connect(Duration::from_secs(cli.connect_timeout))
    }

    fn print_json(v: &Value) {
        println!(
            "{}",
            serde_json::to_string_pretty(v).unwrap_or_else(|_| v.to_string())
        );
    }

    fn abs(p: &Path) -> io::Result<String> {
        Ok(std::path::absolute(p)?.to_string_lossy().into_owned())
    }

    fn print_error(e: &ScriptError) {
        println!(
            "#{} {}:{} [{}] {}",
            e.seq,
            e.file
                .as_deref()
                .or(e.last_error_file.as_deref())
                .unwrap_or("?"),
            e.line.map_or_else(|| "?".to_string(), |l| l.to_string()),
            e.process.as_deref().unwrap_or("?"),
            e.message
        );
    }

    fn default_dll() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let dir = exe.parent()?;
        let candidates = [
            dir.join("em4devkit.dll"),
            dir.join("..")
                .join("i686-pc-windows-msvc")
                .join("release")
                .join("em4devkit.dll"),
            dir.join("..")
                .join("..")
                .join("i686-pc-windows-msvc")
                .join("release")
                .join("em4devkit.dll"),
        ];
        // The host build also produces an (empty) x64 DLL next to the program: skip it.
        candidates
            .into_iter()
            .find(|p| std::fs::read(p).is_ok_and(|b| is_x86_dll(&b)))
    }

    /// Is `bytes` a 32-bit x86 PE DLL?
    fn is_x86_dll(bytes: &[u8]) -> bool {
        let Some(pe) = bytes
            .get(0x3C..0x40)
            .and_then(|b| b.try_into().ok())
            .map(u32::from_le_bytes)
        else {
            return false;
        };
        let pe = pe as usize;
        bytes.get(pe..pe + 4) == Some(b"PE\0\0")
            && bytes.get(pe + 4..pe + 6) == Some(&[0x4C, 0x01])
            && bytes
                .get(pe + 22..pe + 24)
                .is_some_and(|c| u16::from_le_bytes([c[0], c[1]]) & 0x2000 != 0)
    }

    pub fn main() -> io::Result<()> {
        let cli = Cli::parse();
        match &cli.command {
            Cmd::Ping => print_json(&connect(&cli)?.ok(Command::Ping)?),
            Cmd::Exec { line, timeout_ms } => print_json(&connect(&cli)?.ok(Command::Exec {
                line: line.join(" "),
                timeout_ms: *timeout_ms,
            })?),
            Cmd::Eval { expr } => print_json(&connect(&cli)?.ok(Command::Eval {
                expr: expr.join(" "),
            })?),
            Cmd::RunScript { path, timeout_ms } => {
                let p = if Path::new(path).exists() {
                    abs(Path::new(path))?
                } else {
                    path.clone()
                };
                print_json(&connect(&cli)?.ok(Command::RunScript {
                    path: p,
                    timeout_ms: *timeout_ms,
                })?)
            }
            Cmd::Log { since, max, follow } => {
                let mut c = connect(&cli)?;
                let mut since = *since;
                loop {
                    let v = c.ok(Command::Log { since, max: *max })?;
                    let lines: Vec<LogLine> =
                        serde_json::from_value(v["lines"].clone()).unwrap_or_default();
                    for l in &lines {
                        println!("{:>7} {}", l.seq, l.text);
                        since = l.seq;
                    }
                    if !follow {
                        break;
                    }
                    if lines.is_empty() {
                        std::thread::sleep(Duration::from_millis(300));
                    }
                }
            }
            Cmd::WaitLog {
                pattern,
                since,
                timeout_ms,
            } => print_json(&connect(&cli)?.ok(Command::WaitLog {
                pattern: pattern.clone(),
                since: *since,
                timeout_ms: *timeout_ms,
            })?),
            Cmd::Errors { since, json } => {
                let v = connect(&cli)?.ok(Command::Errors { since: *since })?;
                if *json {
                    print_json(&v);
                } else {
                    let errors: Vec<ScriptError> =
                        serde_json::from_value(v["errors"].clone()).unwrap_or_default();
                    errors.iter().for_each(print_error);
                }
            }
            Cmd::Screenshot { path, bmp } => {
                let mut p = std::path::absolute(path)?;
                p.set_extension(if *bmp { "bmp" } else { "jpg" });
                print_json(&connect(&cli)?.ok(Command::Screenshot {
                    path: p.to_string_lossy().into_owned(),
                    jpg: !bmp,
                })?)
            }
            Cmd::ApiDump { path } => {
                print_json(&connect(&cli)?.ok(Command::ApiDump { path: abs(path)? })?)
            }
            Cmd::DumpObjects {
                path,
                commands,
                timeout_ms,
            } => print_json(&connect(&cli)?.ok(Command::DumpObjects {
                path: abs(path)?,
                commands: commands.clone(),
                timeout_ms: *timeout_ms,
            })?),
            Cmd::Freeplay { deluxe } => print_json(&connect(&cli)?.ok(Command::Freeplay {
                map: if *deluxe {
                    FreeplayMap::Deluxe
                } else {
                    FreeplayMap::Main
                },
            })?),
            Cmd::Quit => print_json(&connect(&cli)?.ok(Command::Quit)?),
            Cmd::Launch {
                mod_name,
                with_error_box,
                windowed,
            } => {
                let dir = game_dir(&cli)?;
                let running = testrun::running_game_pids();
                if !running.is_empty() {
                    return Err(io::Error::other(format!(
                        "Em4.exe is already running (process {running:?})"
                    )));
                }
                let guard = if *windowed {
                    testrun::WindowedOverride::apply(&dir.join("scripts"))?
                } else {
                    None
                };
                let child = Launch {
                    game_dir: dir,
                    mod_name: mod_name.clone(),
                    test_mode: !with_error_box,
                }
                .spawn()?;
                if let Some(g) = guard {
                    // The widescreen plugin reads its INI when the process starts.
                    let _ = Client::connect(Duration::from_secs(120));
                    g.restore()?;
                }
                println!("{{\"pid\": {}}}", child.id());
            }
            Cmd::InstallPlugin { dll } => {
                let src = dll.clone().or_else(default_dll).ok_or_else(|| {
                    io::Error::other(
                        "plugin DLL not found; build it with `cargo build -p em4-devkit --lib \
                         --release --target i686-pc-windows-msvc` or pass --dll",
                    )
                })?;
                let bytes = std::fs::read(&src)?;
                if !is_x86_dll(&bytes) {
                    return Err(io::Error::other(format!(
                        "{} is not a 32-bit x86 DLL",
                        src.display()
                    )));
                }
                let scripts = game_dir(&cli)?.join("scripts");
                std::fs::create_dir_all(&scripts)?;
                let dst = scripts.join("em4-devkit.asi");
                std::fs::write(&dst, &bytes)?;
                println!(
                    "installed {} -> {}\nThe plugin stays inactive unless EM4_DEVKIT=1 is set \
                     (em4-devkit launch/test do that) or scripts\\em4-devkit.ini says Enabled = 1.",
                    src.display(),
                    dst.display()
                );
            }
            Cmd::UninstallPlugin => {
                let dst = game_dir(&cli)?.join("scripts").join("em4-devkit.asi");
                match std::fs::remove_file(&dst) {
                    Ok(()) => println!("removed {}", dst.display()),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        println!("not installed: {}", dst.display())
                    }
                    Err(e) => return Err(e),
                }
            }
            Cmd::Test {
                scenario,
                out,
                keep_running,
                attach,
            } => {
                let text = std::fs::read_to_string(scenario)?;
                let scn: Scenario = serde_json::from_str(&text)
                    .map_err(|e| io::Error::other(format!("{}: {e}", scenario.display())))?;
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let out_dir = match out {
                    Some(o) => std::path::absolute(o)?,
                    None => std::path::absolute(
                        Path::new("devkit-runs").join(format!("{}-{stamp}", scn.name)),
                    )?,
                };
                let scenario_dir = std::path::absolute(scenario)?
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_default();
                let opts = RunOptions {
                    game_dir: game_dir(&cli)?,
                    out_dir,
                    scenario_dir,
                    keep_running: *keep_running,
                    attach: *attach,
                };
                let report = testrun::run(&scn, &opts)?;
                println!("{}", testrun::markdown(&report));
                println!("report: {}", report.out_dir.join("report.json").display());
                if !report.ok {
                    return Err(io::Error::other("test run failed"));
                }
            }
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::is_x86_dll;

        #[test]
        fn rejects_garbage() {
            assert!(!is_x86_dll(b"MZ"));
            assert!(!is_x86_dll(&[0u8; 512]));
        }
    }
}
