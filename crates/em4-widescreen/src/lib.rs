//! Installer and configuration for the *Emergency 4 Widescreen Fix* ASI plugin
//! (<https://github.com/Simorss/OldGamesFixes>, `Emergency4` folder).
//!
//! STUB: signatures are the contract the GUI/CLI are built against.
//! Implementations are filled in by the widescreen crate owner; do not change
//! public signatures without telling the integrator.

use std::fmt;
use std::path::{Path, PathBuf};

use em4_core::GameInstall;

/// Pinned official release asset.
pub const RELEASE_URL: &str = "https://github.com/Simorss/OldGamesFixes/releases/download/emergency4/Emergency4.WidescreenFix-v1.0.zip";
/// SHA-256 of [`RELEASE_URL`] (from the release's SHA256SUMS.txt).
pub const RELEASE_SHA256: &str = "6bfbfc416f79bd48f9fe932c22190d72943c2ede7c1d8c53528a55f939032c03";

/// Values of the plugin's `scripts/Emergency4.WidescreenFix.ini` `[MAIN]` section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidescreenConfig {
    pub enabled: bool,
    /// 0/0 = desktop resolution of the monitor under the mouse at startup.
    pub res_x: u32,
    pub res_y: u32,
    pub windowed: bool,
    pub keep_ui_aspect_ratio: bool,
    /// 0 = automatic.
    pub base_fov: u32,
}

impl Default for WidescreenConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            res_x: 0,
            res_y: 0,
            windowed: false,
            keep_ui_aspect_ratio: true,
            base_fov: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    /// `scripts/Emergency4.WidescreenFix.asi` exists.
    pub asi_installed: bool,
    /// `scripts/Emergency4.WidescreenFix.ini` exists.
    pub ini_present: bool,
    /// A `dinput8.dll` exists in the game folder.
    pub loader_present: bool,
    /// That `dinput8.dll` was installed by this suite (recorded in the manifest).
    pub loader_installed_by_suite: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    Downloading { done: u64, total: Option<u64> },
    Verifying,
    Extracting,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstallReport {
    /// Files written, relative to the game folder.
    pub files: Vec<PathBuf>,
    /// Human-readable notes, e.g. "existing dinput8.dll kept; make sure it is an ASI loader".
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UninstallReport {
    pub removed: Vec<PathBuf>,
    pub warnings: Vec<String>,
}

#[derive(Debug)]
pub enum Error {
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// Network/HTTP failure while downloading.
    Download(String),
    /// Downloaded or supplied archive does not match the pinned SHA-256.
    HashMismatch {
        expected: String,
        actual: String,
    },
    /// Archive lacks the expected files or contains unsafe paths.
    BadArchive(String),
    /// INI could not be parsed/validated (e.g. only one of ResX/ResY set, out of range).
    InvalidConfig(String),
    NotInstalled,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Download(m) => write!(f, "download failed: {m}"),
            Self::HashMismatch { expected, actual } => {
                write!(f, "checksum mismatch (expected {expected}, got {actual})")
            }
            Self::BadArchive(m) => write!(f, "invalid archive: {m}"),
            Self::InvalidConfig(m) => write!(f, "invalid configuration: {m}"),
            Self::NotInstalled => f.write_str("widescreen fix is not installed"),
        }
    }
}

impl std::error::Error for Error {}

pub fn status(_game: &GameInstall) -> Status {
    todo!()
}

/// Reads the INI; missing keys fall back to [`WidescreenConfig::default`].
pub fn read_config(_game: &GameInstall) -> Result<WidescreenConfig, Error> {
    todo!()
}

/// Validates and writes the INI, preserving comments and the license notice.
pub fn write_config(_game: &GameInstall, _config: &WidescreenConfig) -> Result<(), Error> {
    todo!()
}

/// Downloads [`RELEASE_URL`], verifies [`RELEASE_SHA256`], installs. Blocking; call from a worker thread.
pub fn install_from_release(
    _game: &GameInstall,
    _progress: &mut dyn FnMut(Progress),
) -> Result<InstallReport, Error> {
    todo!()
}

/// Offline install from an already downloaded release zip (SHA-256 is checked; mismatch is an error).
pub fn install_from_zip(_game: &GameInstall, _zip: &Path) -> Result<InstallReport, Error> {
    todo!()
}

/// Removes the plugin, its INI and log; removes `dinput8.dll` only if the suite installed it.
pub fn uninstall(_game: &GameInstall) -> Result<UninstallReport, Error> {
    todo!()
}

/// Last `max_lines` lines of `scripts/Emergency4.WidescreenFix.log`, if it exists.
pub fn read_log(_game: &GameInstall, _max_lines: usize) -> Option<String> {
    todo!()
}
