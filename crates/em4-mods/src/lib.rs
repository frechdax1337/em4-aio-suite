//! Mod management for Emergency 4: `<game>/Mods/<ModName>/...`, started with
//! `Em4Deluxe.exe -game -mod "<ModName>"` and the game folder as working directory.
//!
//! Supported sources are `.zip` (read in-process), `.7z` / `.rar` (via the
//! `tar.exe` shipped with Windows 10/11) and plain folders. Archives are
//! unpacked into a staging folder inside `Mods/`, their layout is detected
//! (see [`Layout`]) and the mods are then moved into place atomically.

mod archive;
mod install;
mod launch;
mod layout;
mod manage;
mod names;
mod shortcut;
mod tree;

use std::fmt;
use std::path::{Path, PathBuf};

use em4_core::GameInstall;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModInfo {
    /// Folder name, also the value passed to `-mod`.
    pub name: String,
    pub path: PathBuf,
}

/// How much is in a mod folder.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FolderStats {
    pub files: u64,
    pub bytes: u64,
}

/// Counts the files below `path` and adds up their sizes. Links are counted as files and not
/// followed; unreadable entries are skipped. Blocking; call it from a worker thread.
pub fn folder_stats(path: &Path) -> FolderStats {
    let mut stats = FolderStats::default();
    let mut pending = vec![path.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                pending.push(entry.path());
            } else {
                stats.files += 1;
                stats.bytes += entry.metadata().map_or(0, |m| m.len());
            }
        }
    }
    stats
}

#[derive(Debug, Clone, Copy, Default)]
pub struct InstallOptions {
    /// Replace a mod folder of the same name (default: refuse).
    pub overwrite: bool,
}

/// How the archive/folder was interpreted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// Contained a top-level `Mods/` folder; each child folder is a mod.
    ModsFolder,
    /// A single top-level folder, installed as `Mods/<that folder>`.
    SingleFolder,
    /// Loose files, installed as `Mods/<archive or folder name>`.
    LooseFiles,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallReport {
    /// Names of the mods installed.
    pub installed: Vec<String>,
    pub layout: Layout,
    pub files: usize,
    /// e.g. files outside `Mods/` that were skipped.
    pub warnings: Vec<String>,
}

#[derive(Debug)]
pub enum Error {
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// Archive unreadable, unsupported, or contains unsafe paths (zip-slip).
    BadArchive(String),
    /// Mod folder already exists and `overwrite` was not set.
    AlreadyInstalled(String),
    NotInstalled(String),
    /// Mod name empty, hidden, reserved, or contains path separators / `..` / forbidden characters.
    InvalidName(String),
    /// No game executable found to launch.
    NoExecutable,
    /// A desktop shortcut could not be created.
    Shortcut(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::BadArchive(m) => write!(f, "invalid archive: {m}"),
            Self::AlreadyInstalled(n) => write!(f, "mod `{n}` is already installed"),
            Self::NotInstalled(n) => write!(f, "mod `{n}` is not installed"),
            Self::InvalidName(n) => write!(f, "invalid mod name `{n}`"),
            Self::NoExecutable => f.write_str("no game executable found"),
            Self::Shortcut(m) => write!(f, "could not create shortcut: {m}"),
        }
    }
}

impl Error {
    pub(crate) fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

pub use install::STAGING_PREFIX;
pub use launch::{
    LaunchMethod, Launched, STEAM_APP_ID, launch_command, launch_method, steam_run_url,
};
pub use names::validate_name;
pub use shortcut::{Shortcut, ShortcutKind, create_shortcut};

/// Sorted (case-insensitive) mod folders in `<game>/Mods`.
///
/// Files, hidden folders (leading `.`, including our staging folders) are ignored.
/// Returns an empty list if the folder does not exist.
pub fn list(game: &GameInstall) -> Result<Vec<ModInfo>, Error> {
    manage::list(game)
}

/// Installs from a `.zip` / `.7z` / `.rar` archive or a plain folder. Blocking; call from a worker thread.
///
/// All target folders are checked before anything is changed. With
/// `options.overwrite` an existing mod is replaced and restored if the install
/// fails midway. `InstallReport::files` counts the files that were installed.
pub fn install(
    game: &GameInstall,
    source: &Path,
    options: InstallOptions,
) -> Result<InstallReport, Error> {
    install::install(game, source, options)
}

/// Deletes `<game>/Mods/<name>`; refuses names with separators and links leaving `Mods`.
pub fn uninstall(game: &GameInstall, name: &str) -> Result<(), Error> {
    manage::uninstall(game, name)
}

/// Starts the game, optionally with a mod. Does not wait for it to exit.
///
/// A Steam-wrapped executable is started through `steam://run/...` instead of
/// directly (see [`launch_method`]), since a direct start may drop the arguments.
pub fn launch(game: &GameInstall, mod_name: Option<&str>) -> Result<Launched, Error> {
    launch::launch(game, mod_name)
}
