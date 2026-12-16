//! Desktop shortcuts that start the game, optionally with a mod.

use std::fs;
use std::path::{Path, PathBuf};

use em4_core::shortcut::{self as lnk, Lnk};
use em4_core::{GameInstall, fsutil};

use crate::Error;
use crate::launch::{LaunchMethod, checked_exe, game_arguments, launch_method, steam_run_url};

/// File name (without extension) of the shortcut that starts the game without a mod.
const DEFAULT_NAME: &str = "Emergency 4";

/// The kind of shortcut file that was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutKind {
    /// Windows shell link targeting the game executable.
    Lnk,
    /// Internet shortcut opening a `steam://run/...` URL.
    Url,
}

/// A shortcut that was created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    pub path: PathBuf,
    pub kind: ShortcutKind,
}

/// The `.url` file content for a Steam start.
fn url_file_content(mod_name: Option<&str>, exe: &Path) -> String {
    format!(
        "[InternetShortcut]\r\nURL={}\r\nIconFile={}\r\nIconIndex=0\r\n",
        steam_run_url(mod_name),
        exe.display()
    )
}

fn shortcut_error(message: impl Into<String>) -> Error {
    Error::Shortcut(message.into())
}

fn write_lnk(link: &Path, exe: &Path, arguments: &str, work_dir: &Path) -> Result<(), Error> {
    lnk::create_lnk(&Lnk {
        link,
        target: exe,
        arguments,
        work_dir,
        icon: exe,
        description: "",
    })
    .map_err(|e| shortcut_error(e.to_string()))
}

/// Creates `<dir>/<mod name>.lnk` (or `.url` for a Steam-wrapped executable).
///
/// Without a mod the file is named `Emergency 4`. The mod must exist and have a
/// valid name; `dir` is created if missing and an existing shortcut of the same
/// name is replaced. A `.lnk` runs the executable with `-game -mod "<Name>"` in
/// the game folder; a `.url` opens the Steam run URL.
pub fn create_shortcut(
    game: &GameInstall,
    mod_name: Option<&str>,
    dir: &Path,
) -> Result<Shortcut, Error> {
    let exe = checked_exe(game, mod_name)?;
    let stem = mod_name.unwrap_or(DEFAULT_NAME);
    fs::create_dir_all(dir).map_err(|e| Error::io(dir, e))?;
    let dir = std::path::absolute(dir).map_err(|e| Error::io(dir, e))?;

    match launch_method(game) {
        LaunchMethod::Steam => {
            let path = dir.join(format!("{stem}.url"));
            let content = url_file_content(mod_name, &exe);
            fsutil::write_atomic(&path, content.as_bytes()).map_err(|e| Error::io(&path, e))?;
            Ok(Shortcut {
                path,
                kind: ShortcutKind::Url,
            })
        }
        LaunchMethod::Direct => {
            let path = dir.join(format!("{stem}.lnk"));
            write_lnk(&path, &exe, &game_arguments(mod_name), game.root())?;
            Ok(Shortcut {
                path,
                kind: ShortcutKind::Lnk,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_file_has_exact_format() {
        let content = url_file_content(Some("My Mod"), Path::new("C:\\Game\\Em4.exe"));
        assert_eq!(
            content,
            "[InternetShortcut]\r\nURL=steam://run/757210//-game%20-mod%20%22My%20Mod%22/\r\n\
             IconFile=C:\\Game\\Em4.exe\r\nIconIndex=0\r\n"
        );
    }
}
