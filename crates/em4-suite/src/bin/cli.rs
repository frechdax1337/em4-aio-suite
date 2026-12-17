//! `em4-suite-cli`: console front end of the EM4 AIO suite.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use em4_core::{GameInstall, Lang};
use em4_memory::i18n;
use em4_memory::patcher::PatchOptions;
use em4_mods as mods;
use em4_suite::ops::{self, MemoryAction, ModInstall, Report};
use em4_suite::strings::{Key, tr, tr_args};
use em4_suite::updates;
use em4_suite::widescreen as ws;

#[derive(Debug, Parser)]
#[command(name = "em4-suite-cli", version, about = "EM4 AIO Suite (console)")]
struct Cli {
    /// Output language (default: from the environment).
    #[arg(long, global = true)]
    lang: Option<Lang>,

    /// Game executable or game folder (default: first detected Steam installation).
    #[arg(long, global = true, value_name = "PATH")]
    game: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Find Steam installations of Emergency 4.
    Detect,
    /// Summary of memory patch, widescreen fix and mods.
    Status,
    /// Large-address-aware memory patch for all game executables.
    Memory {
        #[command(subcommand)]
        action: MemoryCommand,
    },
    /// Widescreen fix by Simorss.
    Widescreen {
        #[command(subcommand)]
        action: WidescreenCommand,
    },
    /// Mod management.
    Mods {
        #[command(subcommand)]
        action: ModsCommand,
    },
    /// Start the game.
    Launch {
        /// Start with this mod.
        #[arg(long = "mod", value_name = "NAME")]
        mod_name: Option<String>,
    },
    /// Look for a newer version of the suite and install it.
    Update {
        #[command(subcommand)]
        action: UpdateCommand,
    },
}

#[derive(Debug, Subcommand)]
enum UpdateCommand {
    /// Look for a newer release.
    Check {
        /// Also consider pre-releases.
        #[arg(long)]
        prerelease: bool,
    },
    /// Download the newer release and install it (only for copies installed with the setup).
    Install {
        /// Also consider pre-releases.
        #[arg(long)]
        prerelease: bool,
    },
}

#[derive(Debug, Subcommand)]
enum MemoryCommand {
    Patch(PatchArgs),
    /// Show the patch status.
    Info,
    /// Only back up the executable as `<name>_backup.exe` (never overwrites an existing backup).
    Backup,
    /// Put the backups back.
    Restore,
    /// Clear the flag in place, no backup needed.
    Unpatch,
}

#[derive(Debug, Args)]
struct PatchArgs {
    /// Do not create `<name>_backup.exe`.
    #[arg(long)]
    no_backup: bool,
    /// Show what would happen without writing anything.
    #[arg(long)]
    dry_run: bool,
}

#[derive(Debug, Subcommand)]
enum WidescreenCommand {
    /// Install the widescreen fix.
    Install,
    Uninstall,
    /// Show or change the plugin settings.
    Config {
        /// Print the current settings (default when no --set is given).
        #[arg(long, conflicts_with = "set")]
        show: bool,
        /// Change settings: res_x, res_y, enabled, windowed, keep_ui_aspect_ratio, base_fov.
        #[arg(long, num_args = 1.., value_name = "KEY=VALUE")]
        set: Vec<String>,
    },
    /// Print the plugin's log.
    Log {
        #[arg(long, default_value_t = 50)]
        lines: usize,
    },
}

#[derive(Debug, Subcommand)]
enum ModsCommand {
    List,
    /// Install a .zip/.7z/.rar archive or a folder.
    Install {
        source: PathBuf,
        /// Replace an installed mod of the same name.
        #[arg(long)]
        overwrite: bool,
    },
    Uninstall {
        name: String,
    },
    /// Start the game, optionally with a mod.
    Launch {
        name: Option<String>,
    },
    /// Create a launch shortcut for a mod (default: on the Desktop).
    Shortcut {
        name: String,
        /// Folder for the shortcut.
        #[arg(long, value_name = "FOLDER")]
        dir: Option<PathBuf>,
    },
}

type Outcome = Result<(), String>;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let lang = cli.lang.unwrap_or_else(Lang::from_environment);
    match run(&cli, lang) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: &Cli, lang: Lang) -> Outcome {
    match &cli.command {
        Command::Detect => return detect(lang),
        Command::Update { action } => return update(lang, action),
        _ => {}
    }
    let game = ops::resolve_game(lang, cli.game.as_deref())?;
    match &cli.command {
        Command::Detect | Command::Update { .. } => Ok(()),
        Command::Status => status(lang, &game),
        Command::Memory { action } => memory(lang, &game, action),
        Command::Widescreen { action } => widescreen(lang, &game, action),
        Command::Mods { action } => mods_command(lang, &game, action),
        Command::Launch { mod_name } => {
            print_report(lang, ops::launch_game(lang, &game, mod_name.as_deref()))
        }
    }
}

/// Prints a report (errors to stderr) and turns failures into an error.
fn print_report(lang: Lang, report: Report) -> Outcome {
    for line in &report.lines {
        if line.is_error {
            eprintln!("{}{}", tr(lang, Key::ErrorPrefix), line.text);
        } else {
            println!("{}", line.text);
        }
    }
    if report.permission_denied {
        eprintln!("{}", tr(lang, Key::AdminHint));
    }
    if report.is_ok() {
        Ok(())
    } else {
        Err(i18n::summary(lang, report.failed))
    }
}

fn update(lang: Lang, command: &UpdateCommand) -> Outcome {
    let (UpdateCommand::Check { prerelease } | UpdateCommand::Install { prerelease }) = command;
    let current = updates::current_version().to_string();
    let found = updates::updater(*prerelease).check().map_err(|err| {
        tr_args(
            lang,
            Key::UpdCheckFailed,
            &[&updates::describe_error(lang, &err)],
        )
    })?;
    let Some(update) = found else {
        println!("{}", tr_args(lang, Key::UpdUpToDate, &[&current]));
        return Ok(());
    };
    println!(
        "{}",
        tr_args(
            lang,
            Key::UpdAvailable,
            &[&update.version.to_string(), &current]
        )
    );
    if matches!(command, UpdateCommand::Check { .. }) {
        println!("{}", update.page_url);
        return Ok(());
    }

    if !updates::is_installed() || update.installer.is_none() {
        println!("{}", tr(lang, Key::UpdPortableHint));
        println!("{}", update.page_url);
        return Err(tr(lang, Key::UpdOpenPage).to_owned());
    }
    println!("{}", tr_args(lang, Key::UpdDownloading, &[&update.tag]));
    let mut next_mark = 25;
    let setup = updates::download(&update, &mut |done, total| {
        if total == 0 {
            return;
        }
        while done * 100 / total >= next_mark && next_mark <= 100 {
            println!(
                "{}",
                tr_args(lang, Key::UpdProgress, &[&next_mark.to_string()])
            );
            next_mark += 25;
        }
    })
    .map_err(|err| {
        tr_args(
            lang,
            Key::UpdDownloadFailed,
            &[&updates::describe_error(lang, &err)],
        )
    })?;
    println!("{}", tr(lang, Key::UpdVerifiedCli));
    // the setup waits for this program to end, then replaces the files (no restart of the GUI)
    updates::start_installer(&setup, false)
        .map_err(|err| tr_args(lang, Key::UpdStartFailed, &[&err.to_string()]))
}

fn detect(lang: Lang) -> Outcome {
    let found = GameInstall::detect();
    if found.is_empty() {
        return Err(i18n::detect_none(lang).to_owned());
    }
    println!("{}", i18n::detect_found(lang));
    for install in found {
        println!("  {}", install.root().display());
    }
    Ok(())
}

fn status(lang: Lang, game: &GameInstall) -> Outcome {
    println!(
        "{}",
        tr_args(
            lang,
            Key::GameSelected,
            &[&game.root().display().to_string()]
        )
    );
    println!("\n[{}]", tr(lang, Key::TabMemory));
    ops::memory_status(lang, game)
        .iter()
        .for_each(|line| println!("  {line}"));
    println!("\n[{}]", tr(lang, Key::TabWidescreen));
    println!("  {}", ws::state(lang, game).text);
    println!("\n[{}]", tr(lang, Key::TabMods));
    if let Some(note) = ops::launch_note(lang, game) {
        println!("  {note}");
    }
    match mods::list(game) {
        Ok(list) => println!(
            "  {}",
            tr_args(lang, Key::ModsCount, &[&list.len().to_string()])
        ),
        Err(err) => println!("  {err}"),
    }
    Ok(())
}

fn memory(lang: Lang, game: &GameInstall, command: &MemoryCommand) -> Outcome {
    let action = match command {
        MemoryCommand::Patch(args) => MemoryAction::Patch(PatchOptions {
            backup: !args.no_backup,
            dry_run: args.dry_run,
        }),
        MemoryCommand::Info => MemoryAction::Info,
        MemoryCommand::Backup => MemoryAction::Backup,
        MemoryCommand::Restore => MemoryAction::Restore,
        MemoryCommand::Unpatch => MemoryAction::Unpatch,
    };
    print_report(lang, ops::run_memory(lang, game, action))
}

fn widescreen(lang: Lang, game: &GameInstall, command: &WidescreenCommand) -> Outcome {
    match command {
        WidescreenCommand::Install => print_report(lang, ws::install(lang, game)),
        WidescreenCommand::Uninstall => print_report(lang, ws::uninstall(lang, game)),
        WidescreenCommand::Config { set, .. } => widescreen_config(lang, game, set),
        WidescreenCommand::Log { lines } => print_report(lang, ws::log(lang, game, *lines)),
    }
}

fn widescreen_config(lang: Lang, game: &GameInstall, set: &[String]) -> Outcome {
    let mut config = ws::read_config(game)?;
    if set.is_empty() {
        println!("{}", ws::format_config(&config));
        return Ok(());
    }
    for assignment in set {
        ws::apply_assignment(&mut config, assignment)?;
    }
    print_report(lang, ws::save(lang, game, &config))?;
    println!("{}", ws::format_config(&config));
    Ok(())
}

fn mods_command(lang: Lang, game: &GameInstall, command: &ModsCommand) -> Outcome {
    match command {
        ModsCommand::List => {
            for info in mods::list(game).map_err(|e| e.to_string())? {
                println!("{}", info.name);
            }
            Ok(())
        }
        ModsCommand::Install { source, overwrite } => {
            match ops::mods_install(lang, game, source, *overwrite) {
                ModInstall::Done(report) => print_report(lang, report),
                ModInstall::AlreadyInstalled(name) => Err(format!(
                    "{} (--overwrite)",
                    tr_args(lang, Key::ModsOverwriteText, &[&name])
                )),
            }
        }
        ModsCommand::Uninstall { name } => {
            print_report(lang, ops::mods_uninstall(lang, game, name))
        }
        ModsCommand::Shortcut { name, dir } => {
            print_report(lang, ops::create_shortcut(lang, game, name, dir.as_deref()))
        }
        ModsCommand::Launch { name } => {
            print_report(lang, ops::launch_game(lang, game, name.as_deref()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Cli {
        let mut full = vec!["em4-suite-cli"];
        full.extend_from_slice(args);
        Cli::try_parse_from(full).unwrap()
    }

    #[test]
    fn parses_global_options_and_memory_patch() {
        let cli = parse(&[
            "--lang",
            "de",
            "--game",
            "C:/em4",
            "memory",
            "patch",
            "--no-backup",
            "--dry-run",
        ]);
        assert_eq!(cli.lang, Some(Lang::De));
        assert_eq!(cli.game, Some(PathBuf::from("C:/em4")));
        match cli.command {
            Command::Memory {
                action: MemoryCommand::Patch(args),
            } => {
                assert!(args.no_backup && args.dry_run);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn parses_widescreen_config_assignments() {
        let cli = parse(&["widescreen", "config", "--set", "res_x=2560", "res_y=1080"]);
        match cli.command {
            Command::Widescreen {
                action: WidescreenCommand::Config { set, show },
            } => {
                assert_eq!(set, ["res_x=2560", "res_y=1080"]);
                assert!(!show);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn parses_mods_and_launch() {
        match parse(&["mods", "install", "x.zip", "--overwrite"]).command {
            Command::Mods {
                action: ModsCommand::Install { source, overwrite },
            } => {
                assert_eq!(source, PathBuf::from("x.zip"));
                assert!(overwrite);
            }
            other => panic!("unexpected {other:?}"),
        }
        match parse(&["launch", "--mod", "Foo"]).command {
            Command::Launch { mod_name } => assert_eq!(mod_name.as_deref(), Some("Foo")),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn parses_mods_shortcut() {
        match parse(&["mods", "shortcut", "Foo", "--dir", "C:/out"]).command {
            Command::Mods {
                action: ModsCommand::Shortcut { name, dir },
            } => {
                assert_eq!(name, "Foo");
                assert_eq!(dir, Some(PathBuf::from("C:/out")));
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(Cli::try_parse_from(["em4-suite-cli", "mods", "shortcut"]).is_err());
    }

    #[test]
    fn rejects_bad_input() {
        assert!(Cli::try_parse_from(["em4-suite-cli", "--lang", "fr", "detect"]).is_err());
        assert!(
            Cli::try_parse_from([
                "em4-suite-cli",
                "widescreen",
                "config",
                "--show",
                "--set",
                "a=1"
            ])
            .is_err()
        );
        assert!(Cli::try_parse_from(["em4-suite-cli"]).is_err());
    }
}
