//! Command line interface.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use crate::detect;
use crate::i18n::{self, Lang};
use crate::patcher::{self, PatchOptions};

#[derive(Debug, Parser)]
#[command(
    name = "em4p",
    version,
    about = "Lifts the 2 GB memory limit of Emergency 4 (em4.exe / Em4Deluxe.exe)",
    long_about = "Lifts the 2 GB memory limit of Emergency 4 by setting the Large Address Aware \
                  flag in the executable's PE header. A backup (em4_backup.exe) is made first."
)]
struct Cli {
    /// Output language (default: derived from EM4P_LANG / LANG, else en)
    #[arg(long, global = true, value_enum)]
    lang: Option<Lang>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Apply the memory patch
    Patch {
        #[arg(required = true, value_name = "EXE")]
        files: Vec<PathBuf>,
        /// Do not create a <name>_backup.exe first
        #[arg(long)]
        no_backup: bool,
        /// Show what would happen, write nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// Show patch status and header details
    Info {
        #[arg(required = true, value_name = "EXE")]
        files: Vec<PathBuf>,
    },
    /// Restore the executable from its <name>_backup.exe
    Restore {
        #[arg(required = true, value_name = "EXE")]
        files: Vec<PathBuf>,
    },
    /// Remove the patch in place (for when no backup exists)
    Unpatch {
        #[arg(required = true, value_name = "EXE")]
        files: Vec<PathBuf>,
    },
    /// Look for Steam installations of Emergency 4
    Detect,
}

pub fn run() -> ExitCode {
    let cli = Cli::parse();
    let lang = cli.lang.unwrap_or_else(Lang::from_environment);

    let failures = match cli.command {
        Command::Patch {
            files,
            no_backup,
            dry_run,
        } => {
            let options = PatchOptions {
                backup: !no_backup,
                dry_run,
            };
            each(&files, lang, |path| {
                patcher::patch(path, &options).map(|o| i18n::patched(lang, path, &o))
            })
        }
        Command::Info { files } => each(&files, lang, |path| {
            patcher::inspect(path).map(|info| i18n::inspection(lang, path, &info))
        }),
        Command::Restore { files } => each(&files, lang, |path| {
            patcher::restore(path).map(|backup| i18n::restored(lang, path, &backup))
        }),
        Command::Unpatch { files } => each(&files, lang, |path| {
            patcher::unpatch(path).map(|o| i18n::unpatched(lang, path, o))
        }),
        Command::Detect => {
            detect_installations(lang);
            0
        }
    };

    if failures > 0 {
        eprintln!("{}", i18n::summary(lang, failures));
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// Runs `action` on every file, printing results; returns the failure count.
fn each(
    files: &[PathBuf],
    lang: Lang,
    action: impl Fn(&std::path::Path) -> Result<String, patcher::Error>,
) -> usize {
    files
        .iter()
        .filter(|path| match action(path) {
            Ok(message) => {
                println!("{message}");
                false
            }
            Err(err) => {
                eprintln!("{}", i18n::error(lang, &err));
                true
            }
        })
        .count()
}

fn detect_installations(lang: Lang) {
    let found = detect::find_executables();
    if found.is_empty() {
        println!("{}", i18n::detect_none(lang));
        return;
    }
    println!("{}", i18n::detect_found(lang));
    for exe in found {
        println!("  {}", exe.display());
    }
}
