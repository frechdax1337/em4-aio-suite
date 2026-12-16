//! Locating the user's Desktop folder.

use std::path::PathBuf;

/// The Desktop folder: the shell's answer (follows OneDrive redirection), else `%USERPROFILE%\Desktop`.
pub fn desktop_dir() -> Option<PathBuf> {
    em4_core::folders::desktop()
}
