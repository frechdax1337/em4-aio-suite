//! Desktop shortcuts that start the game, optionally with a mod.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use em4_core::{GameInstall, fsutil};

use crate::Error;
use crate::launch::{LaunchMethod, checked_exe, game_arguments, launch_method, steam_run_url};

/// File name (without extension) of the shortcut that starts the game without a mod.
const DEFAULT_NAME: &str = "Emergency 4";

/// Fixed script: every value comes from environment variables, none is interpolated.
const LNK_SCRIPT: &str = "$ErrorActionPreference = 'Stop'; \
$s = (New-Object -ComObject WScript.Shell).CreateShortcut($env:EM4_LNK_PATH); \
$s.TargetPath = $env:EM4_LNK_TARGET; \
$s.Arguments = $env:EM4_LNK_ARGS; \
$s.WorkingDirectory = $env:EM4_LNK_WORKDIR; \
$s.IconLocation = $env:EM4_LNK_ICON; \
$s.Save()";

const MAX_STDERR_CHARS: usize = 300;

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

fn powershell_program() -> OsString {
    if let Some(root) = std::env::var_os("SystemRoot") {
        let candidate = Path::new(&root)
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe");
        if candidate.is_file() {
            return candidate.into_os_string();
        }
    }
    OsString::from("powershell.exe")
}

/// The PowerShell command that writes a `.lnk`; all values travel as environment variables.
fn lnk_command(link: &Path, exe: &Path, arguments: &str, work_dir: &Path) -> Command {
    let mut cmd = Command::new(powershell_program());
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", LNK_SCRIPT])
        .env("EM4_LNK_PATH", link)
        .env("EM4_LNK_TARGET", exe)
        .env("EM4_LNK_ARGS", arguments)
        .env("EM4_LNK_WORKDIR", work_dir)
        .env("EM4_LNK_ICON", format!("{},0", exe.display()))
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn stderr_tail(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim();
    let skip = text.chars().count().saturating_sub(MAX_STDERR_CHARS);
    text.chars()
        .skip(skip)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn write_lnk(link: &Path, exe: &Path, arguments: &str, work_dir: &Path) -> Result<(), Error> {
    match fs::remove_file(link) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(Error::io(link, e)),
    }
    let output = lnk_command(link, exe, arguments, work_dir)
        .output()
        .map_err(|e| shortcut_error(format!("could not run powershell.exe: {e}")))?;
    if !output.status.success() {
        return Err(shortcut_error(format!(
            "powershell.exe failed ({}): {}",
            output.status,
            stderr_tail(&output.stderr)
        )));
    }
    if !link.is_file() {
        return Err(shortcut_error(
            "powershell.exe reported success but wrote no file",
        ));
    }
    Ok(())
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

    #[test]
    fn lnk_command_keeps_values_out_of_the_script() {
        let cmd = lnk_command(
            Path::new("C:\\o'u t\\x.lnk"),
            Path::new("C:\\g\\Em4.exe"),
            "-game -mod \"A $b\"",
            Path::new("C:\\g"),
        );
        let args: Vec<_> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args.last().map(String::as_str), Some(LNK_SCRIPT));
        assert!(!args.iter().any(|a| a.contains("o'u t") || a.contains("$b")));
        let envs: Vec<_> = cmd.get_envs().collect();
        assert_eq!(envs.len(), 5);
    }
}
