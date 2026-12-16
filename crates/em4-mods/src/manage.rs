//! Listing and removing installed mods.

use std::fs;
use std::io;

use em4_core::GameInstall;

use crate::names::validate_name;
use crate::{Error, ModInfo};

pub fn list(game: &GameInstall) -> Result<Vec<ModInfo>, Error> {
    let mods_dir = game.mods_dir();
    let entries = match fs::read_dir(&mods_dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(Error::io(&mods_dir, e)),
    };
    let mut mods = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| Error::io(&mods_dir, e))?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let path = entry.path();
        if name.starts_with('.') || !path.is_dir() {
            continue;
        }
        mods.push(ModInfo { name, path });
    }
    mods.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(mods)
}

pub fn uninstall(game: &GameInstall, name: &str) -> Result<(), Error> {
    validate_name(name)?;
    let mods_dir = game.mods_dir();
    let target = mods_dir.join(name);
    match fs::symlink_metadata(&target) {
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err(Error::NotInstalled(name.to_owned()));
        }
        Err(e) => return Err(Error::io(&target, e)),
    }

    // Resolve links: the real folder must be exactly `Mods/<name>`, nothing else.
    let real_mods = mods_dir
        .canonicalize()
        .map_err(|e| Error::io(&mods_dir, e))?;
    let real = target.canonicalize().map_err(|e| Error::io(&target, e))?;
    let inside = real.parent() == Some(real_mods.as_path())
        && real
            .file_name()
            .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name));
    if !inside {
        return Err(Error::io(
            &target,
            io::Error::new(
                io::ErrorKind::PermissionDenied,
                "refusing to delete: the folder is a link that leaves the Mods folder",
            ),
        ));
    }
    if !real.is_dir() {
        return Err(Error::NotInstalled(name.to_owned()));
    }
    fs::remove_dir_all(&real).map_err(|e| Error::io(&target, e))
}
