//! A located Emergency 4 installation.

use std::fmt;
use std::path::{Path, PathBuf};

use crate::detect;

/// Executables that make up an installation; `Em4Deluxe.exe` is the one that understands `-mod`.
pub const EXECUTABLE_NAMES: &[&str] = &["em4.exe", "Em4Deluxe.exe"];
const DELUXE_EXE: &str = "Em4Deluxe.exe";

#[derive(Debug)]
pub enum GameError {
    NotAFile(PathBuf),
    NoParentDirectory(PathBuf),
}

impl fmt::Display for GameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAFile(p) => write!(f, "{}: not a file", p.display()),
            Self::NoParentDirectory(p) => write!(f, "{}: has no parent directory", p.display()),
        }
    }
}

impl std::error::Error for GameError {}

/// The folder containing the game executable(s). Everything the suite installs
/// (ASI plugin, mods) is relative to [`GameInstall::root`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameInstall {
    root: PathBuf,
}

impl GameInstall {
    /// From the path of any game executable (or any file inside the game folder).
    pub fn from_exe(exe: &Path) -> Result<Self, GameError> {
        if !exe.is_file() {
            return Err(GameError::NotAFile(exe.to_owned()));
        }
        let root = exe
            .parent()
            .ok_or_else(|| GameError::NoParentDirectory(exe.to_owned()))?;
        Ok(Self {
            root: root.to_owned(),
        })
    }

    pub fn from_root(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Steam installations found on this machine, one entry per game folder.
    pub fn detect() -> Vec<Self> {
        let mut found: Vec<Self> = Vec::new();
        for exe in detect::find_executables() {
            if let Ok(install) = Self::from_exe(&exe) {
                if !found.contains(&install) {
                    found.push(install);
                }
            }
        }
        found
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn mods_dir(&self) -> PathBuf {
        self.root.join("Mods")
    }

    pub fn scripts_dir(&self) -> PathBuf {
        self.root.join("scripts")
    }

    /// Game executables that exist in the folder.
    pub fn executables(&self) -> Vec<PathBuf> {
        EXECUTABLE_NAMES
            .iter()
            .map(|n| self.root.join(n))
            .filter(|p| p.is_file())
            .collect()
    }

    /// The executable to start the game with: `Em4Deluxe.exe` if present, else `em4.exe`.
    pub fn launch_exe(&self) -> Option<PathBuf> {
        let deluxe = self.root.join(DELUXE_EXE);
        if deluxe.is_file() {
            Some(deluxe)
        } else {
            self.executables().into_iter().next()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn locates_executables_and_prefers_deluxe() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("em4.exe"), b"x").unwrap();
        let game = GameInstall::from_exe(&dir.path().join("em4.exe")).unwrap();
        assert_eq!(game.launch_exe().unwrap(), dir.path().join("em4.exe"));
        fs::write(dir.path().join("Em4Deluxe.exe"), b"x").unwrap();
        assert_eq!(game.launch_exe().unwrap(), dir.path().join("Em4Deluxe.exe"));
        assert_eq!(game.executables().len(), 2);
        assert_eq!(game.mods_dir(), dir.path().join("Mods"));
    }

    #[test]
    fn rejects_non_files() {
        let dir = tempfile::tempdir().unwrap();
        assert!(GameInstall::from_exe(dir.path()).is_err());
    }
}
