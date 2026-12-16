//! Per-user installation of the EM4 AIO Suite (no administrator rights needed).
//!
//! Layout: the program files live in `%LOCALAPPDATA%\Programs\EM4 AIO Suite`, a Start menu
//! folder holds the shortcut, and an entry under
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall` makes the suite show up in
//! Windows' "Installed apps" list. The setup program copies itself into the install folder;
//! that copy is the uninstaller.

mod files;
mod locations;
mod process;
mod registry;
mod run;

pub use files::{PayloadFile, cleanup_leftovers, replace_file};
pub use locations::{Locations, default_install_dir, same_folder};
pub use process::wait_for_exit;
pub use registry::{UNINSTALL_KEY, UninstallEntry};
pub use run::{
    InstallOptions, Installed, UninstallReport, install, installed_dir, launch_gui, spawn_update,
    step_count, uninstall,
};

use std::fmt;
use std::io;
use std::path::PathBuf;

pub const PRODUCT: &str = "EM4 AIO Suite";
pub const PUBLISHER: &str = "frechdax1337";
pub const HOMEPAGE: &str = "https://github.com/frechdax1337/em4-aio-suite";
/// The GUI program, also what the shortcuts start.
pub const GUI_EXE: &str = "em4-suite.exe";
pub const CLI_EXE: &str = "em4-suite-cli.exe";
/// The setup program's name inside the install folder; it doubles as the uninstaller.
pub const SETUP_EXE: &str = "em4-setup.exe";

/// Command line flags shared by the setup program and whoever starts it.
pub mod flags {
    /// Silent in-place update of the existing installation.
    pub const UPDATE: &str = "--update";
    /// With `--update`: wait for this process id to exit first.
    pub const WAIT_PID: &str = "--wait-pid";
    /// With `--update`: start the suite again afterwards.
    pub const RESTART: &str = "--restart";
    /// No window, no questions.
    pub const SILENT: &str = "--silent";
    pub const UNINSTALL: &str = "--uninstall";
    /// Install into this folder instead of the default.
    pub const DIR: &str = "--dir";
    pub const DESKTOP_SHORTCUT: &str = "--desktop-shortcut";
    /// Internal: second stage of the uninstaller, running from a temporary copy.
    pub const UNINSTALL_STAGE2: &str = "--uninstall-stage2";
}

#[derive(Debug)]
pub enum Error {
    Io {
        path: PathBuf,
        source: io::Error,
    },
    /// A payload file name that is not a plain file name.
    BadPayloadName(String),
    /// The shortcut could not be created.
    Shortcut(String),
    Registry(String),
    /// A required per-user folder is not available.
    NoFolder(&'static str),
}

impl Error {
    pub(crate) fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Error::Io {
            path: path.into(),
            source,
        }
    }

    /// Did Windows refuse access (read-only location, folder needs administrator rights)?
    pub fn is_access_denied(&self) -> bool {
        matches!(self, Error::Io { source, .. } if source.kind() == io::ErrorKind::PermissionDenied)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Error::BadPayloadName(name) => write!(f, "invalid file name in the setup: {name}"),
            Error::Shortcut(message) => write!(f, "shortcut: {message}"),
            Error::Registry(message) => write!(f, "registry: {message}"),
            Error::NoFolder(which) => write!(f, "cannot locate the {which} folder"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}
