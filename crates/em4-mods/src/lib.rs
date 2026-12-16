//! Mod management for Emergency 4: `<game>/Mods/<ModName>/...`, started with
//! `Em4Deluxe.exe -game -mod "<ModName>"` and the game folder as working directory.
//!
//! STUB: signatures are the contract the GUI/CLI are built against.

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Child;

use em4_core::GameInstall;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModInfo {
    /// Folder name, also the value passed to `-mod`.
    pub name: String,
    pub path: PathBuf,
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
    /// Mod name empty or contains path separators / `..`.
    InvalidName(String),
    /// No game executable found to launch.
    NoExecutable,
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
        }
    }
}

impl std::error::Error for Error {}

/// Sorted mod folders in `<game>/Mods` (empty if the folder does not exist).
pub fn list(_game: &GameInstall) -> Result<Vec<ModInfo>, Error> {
    todo!()
}

/// Installs from a `.zip` / `.7z` / `.rar` archive or a plain folder. Blocking; call from a worker thread.
pub fn install(
    _game: &GameInstall,
    _source: &Path,
    _options: InstallOptions,
) -> Result<InstallReport, Error> {
    todo!()
}

/// Deletes `<game>/Mods/<name>`.
pub fn uninstall(_game: &GameInstall, _name: &str) -> Result<(), Error> {
    todo!()
}

/// Starts the game, optionally with a mod. Does not wait for it to exit.
pub fn launch(_game: &GameInstall, _mod_name: Option<&str>) -> Result<Child, Error> {
    todo!()
}
