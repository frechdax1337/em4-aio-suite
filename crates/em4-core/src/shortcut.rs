//! Windows shell links (`.lnk`).
//!
//! The link is written by Windows' own `WScript.Shell` object, driven through a fixed
//! PowerShell script. Every value reaches the script as an environment variable, none is
//! interpolated into the script text, so odd characters in paths cannot change what runs.

use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const LNK_SCRIPT: &str = "$ErrorActionPreference = 'Stop'; \
$s = (New-Object -ComObject WScript.Shell).CreateShortcut($env:EM4_LNK_PATH); \
$s.TargetPath = $env:EM4_LNK_TARGET; \
$s.Arguments = $env:EM4_LNK_ARGS; \
$s.WorkingDirectory = $env:EM4_LNK_WORKDIR; \
$s.IconLocation = $env:EM4_LNK_ICON; \
$s.Description = $env:EM4_LNK_DESC; \
$s.Save()";

const MAX_STDERR_CHARS: usize = 300;

/// What a shortcut should look like.
#[derive(Debug, Clone, Copy)]
pub struct Lnk<'a> {
    /// Where the `.lnk` file is written (an existing one is replaced).
    pub link: &'a Path,
    pub target: &'a Path,
    pub arguments: &'a str,
    pub work_dir: &'a Path,
    /// File whose first icon is shown.
    pub icon: &'a Path,
    pub description: &'a str,
}

#[derive(Debug)]
pub enum ShortcutError {
    Io { path: PathBuf, source: io::Error },
    Failed(String),
}

impl fmt::Display for ShortcutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ShortcutError::Io { path, source } => write!(f, "{}: {source}", path.display()),
            ShortcutError::Failed(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ShortcutError {}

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

fn lnk_command(lnk: &Lnk<'_>) -> Command {
    let mut cmd = Command::new(powershell_program());
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", LNK_SCRIPT])
        .env("EM4_LNK_PATH", lnk.link)
        .env("EM4_LNK_TARGET", lnk.target)
        .env("EM4_LNK_ARGS", lnk.arguments)
        .env("EM4_LNK_WORKDIR", lnk.work_dir)
        .env("EM4_LNK_ICON", format!("{},0", lnk.icon.display()))
        .env("EM4_LNK_DESC", lnk.description)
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

/// Writes the shortcut, replacing an existing file of the same name. The folder must exist.
pub fn create_lnk(lnk: &Lnk<'_>) -> Result<(), ShortcutError> {
    match fs::remove_file(lnk.link) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(source) => {
            return Err(ShortcutError::Io {
                path: lnk.link.to_owned(),
                source,
            });
        }
    }
    let output = lnk_command(lnk)
        .output()
        .map_err(|e| ShortcutError::Failed(format!("could not run powershell.exe: {e}")))?;
    if !output.status.success() {
        return Err(ShortcutError::Failed(format!(
            "powershell.exe failed ({}): {}",
            output.status,
            stderr_tail(&output.stderr)
        )));
    }
    if !lnk.link.is_file() {
        return Err(ShortcutError::Failed(
            "powershell.exe reported success but wrote no file".to_owned(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_stay_out_of_the_script() {
        let cmd = lnk_command(&Lnk {
            link: Path::new("C:\\o'u t\\x.lnk"),
            target: Path::new("C:\\g\\Em4.exe"),
            arguments: "-game -mod \"A $b\"",
            work_dir: Path::new("C:\\g"),
            icon: Path::new("C:\\g\\Em4.exe"),
            description: "it's $(bad)",
        });
        let args: Vec<_> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args.last().map(String::as_str), Some(LNK_SCRIPT));
        assert!(
            !args
                .iter()
                .any(|a| a.contains("o'u t") || a.contains("$b") || a.contains("bad"))
        );
        assert_eq!(cmd.get_envs().count(), 6);
    }

    #[test]
    fn stderr_is_shortened_from_the_front() {
        let long = "x".repeat(1000) + "TAIL";
        let tail = stderr_tail(long.as_bytes());
        assert_eq!(tail.chars().count(), MAX_STDERR_CHARS);
        assert!(tail.ends_with("TAIL"));
    }
}
