//! Starting the game, optionally with a mod.

use std::path::PathBuf;
use std::process::{Child, Command};

use em4_core::GameInstall;

use crate::Error;
use crate::names::validate_name;

/// Builds the command that starts the game: `<exe> -game [-mod <name>]`,
/// run in the game folder. The mod name is a single argument.
///
/// Checks that the executable and (for `Some`) the mod folder exist.
pub fn launch_command(game: &GameInstall, mod_name: Option<&str>) -> Result<Command, Error> {
    if let Some(name) = mod_name {
        validate_name(name)?;
    }
    let exe = game.launch_exe().ok_or(Error::NoExecutable)?;
    if let Some(name) = mod_name {
        if !game.mods_dir().join(name).is_dir() {
            return Err(Error::NotInstalled(name.to_owned()));
        }
    }
    let mut cmd = Command::new(exe);
    cmd.current_dir(game.root()).arg("-game");
    if let Some(name) = mod_name {
        cmd.arg("-mod").arg(name);
    }
    Ok(cmd)
}

pub fn launch(game: &GameInstall, mod_name: Option<&str>) -> Result<Child, Error> {
    let mut cmd = launch_command(game, mod_name)?;
    let exe = PathBuf::from(cmd.get_program());
    cmd.spawn().map_err(|e| Error::io(exe, e))
}
