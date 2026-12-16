//! Starting the game, optionally with a mod.

use std::path::PathBuf;
use std::process::{Child, Command};

use em4_core::GameInstall;

use crate::Error;
use crate::names::validate_name;

/// Steam application id of EMERGENCY 4 Deluxe.
pub const STEAM_APP_ID: u32 = 757_210;

/// How the game executable is started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchMethod {
    /// Run the executable with `-game [-mod <name>]` in the game folder.
    Direct,
    /// Open a `steam://run/...` URL; the executable carries the Steam wrapper.
    Steam,
}

/// What [`launch`] started.
#[derive(Debug)]
pub enum Launched {
    /// The game process (direct start).
    Process(Child),
    /// Steam was asked to start the game; there is no process to follow.
    Steam,
}

/// [`LaunchMethod::Steam`] iff the launch executable carries the Steam wrapper;
/// a missing or unreadable executable counts as [`LaunchMethod::Direct`].
pub fn launch_method(game: &GameInstall) -> LaunchMethod {
    let wrapped = game
        .launch_exe()
        .and_then(|exe| em4_memory::patcher::inspect(&exe).ok())
        .is_some_and(|info| info.steam_stub);
    if wrapped {
        LaunchMethod::Steam
    } else {
        LaunchMethod::Direct
    }
}

/// The game's command-line arguments as one string: `-game` or `-game -mod "<Name>"`.
pub(crate) fn game_arguments(mod_name: Option<&str>) -> String {
    match mod_name {
        Some(name) => format!("-game -mod \"{name}\""),
        None => "-game".to_owned(),
    }
}

/// Percent-encodes everything except `A-Za-z0-9-._~` (UTF-8 bytes, uppercase hex).
fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `steam://run/757210//<encoded arguments>/` for `-game` or `-game -mod "<Name>"`.
///
/// The name is not validated here; [`launch`] and `create_shortcut` do that.
pub fn steam_run_url(mod_name: Option<&str>) -> String {
    format!(
        "steam://run/{STEAM_APP_ID}//{}/",
        percent_encode(&game_arguments(mod_name))
    )
}

/// Validates the mod name and checks that the executable and mod folder exist.
/// Returns the executable to start.
pub(crate) fn checked_exe(game: &GameInstall, mod_name: Option<&str>) -> Result<PathBuf, Error> {
    if let Some(name) = mod_name {
        validate_name(name)?;
    }
    let exe = game.launch_exe().ok_or(Error::NoExecutable)?;
    if let Some(name) = mod_name {
        if !game.mods_dir().join(name).is_dir() {
            return Err(Error::NotInstalled(name.to_owned()));
        }
    }
    Ok(exe)
}

/// Builds the command that starts the game directly: `<exe> -game [-mod <name>]`,
/// run in the game folder. The mod name is a single argument.
///
/// Checks that the executable and (for `Some`) the mod folder exist.
pub fn launch_command(game: &GameInstall, mod_name: Option<&str>) -> Result<Command, Error> {
    let exe = checked_exe(game, mod_name)?;
    let mut cmd = Command::new(exe);
    cmd.current_dir(game.root()).arg("-game");
    if let Some(name) = mod_name {
        cmd.arg("-mod").arg(name);
    }
    Ok(cmd)
}

/// Builds the command that asks Steam (through the shell) to run `url`.
fn steam_command(url: &str) -> Command {
    let mut cmd = Command::new("explorer.exe");
    cmd.arg(url);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn spawn(mut cmd: Command) -> Result<Child, Error> {
    let program = PathBuf::from(cmd.get_program());
    cmd.spawn().map_err(|e| Error::io(program, e))
}

pub fn launch(game: &GameInstall, mod_name: Option<&str>) -> Result<Launched, Error> {
    match launch_method(game) {
        LaunchMethod::Direct => spawn(launch_command(game, mod_name)?).map(Launched::Process),
        LaunchMethod::Steam => {
            checked_exe(game, mod_name)?;
            // explorer.exe only hands the URL to Steam and exits; nothing to follow.
            spawn(steam_command(&steam_run_url(mod_name))).map(|_| Launched::Steam)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_everything_but_unreserved() {
        assert_eq!(percent_encode("AZaz09-._~"), "AZaz09-._~");
        assert_eq!(percent_encode("a b\"c"), "a%20b%22c");
        assert_eq!(percent_encode("ä"), "%C3%A4");
        assert_eq!(percent_encode("/:?&=%"), "%2F%3A%3F%26%3D%25");
    }

    #[test]
    fn steam_command_passes_url_as_single_argument() {
        let cmd = steam_command("steam://run/1//a%20b/");
        assert_eq!(cmd.get_program(), "explorer.exe");
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args, ["steam://run/1//a%20b/"]);
    }
}
