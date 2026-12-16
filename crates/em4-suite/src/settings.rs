//! Tiny persistent settings: the last chosen game folder.

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use em4_core::GameInstall;
use em4_core::fsutil::write_atomic;

const DIR_NAME: &str = "em4-aio-suite";
const LAST_GAME_FILE: &str = "last_game.txt";

/// `%APPDATA%\em4-aio-suite`, if `%APPDATA%` is set.
pub fn settings_dir() -> Option<PathBuf> {
    env::var_os("APPDATA").map(|appdata| PathBuf::from(appdata).join(DIR_NAME))
}

/// The game folder remembered in `dir`, if the file exists and the folder still does.
pub fn read_last_game(dir: &Path) -> Option<GameInstall> {
    let text = fs::read_to_string(dir.join(LAST_GAME_FILE)).ok()?;
    let folder = PathBuf::from(text.trim());
    folder.is_dir().then(|| GameInstall::from_root(folder))
}

/// Remembers `game`'s folder in `dir` (created if missing).
pub fn write_last_game(dir: &Path, game: &GameInstall) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let text = game.root().to_string_lossy().into_owned();
    write_atomic(&dir.join(LAST_GAME_FILE), text.as_bytes())
}

/// Last game folder from the default settings location; errors are ignored.
pub fn load_last_game() -> Option<GameInstall> {
    read_last_game(&settings_dir()?)
}

/// Stores the last game folder in the default location; errors are ignored.
pub fn save_last_game(game: &GameInstall) {
    if let Some(dir) = settings_dir() {
        let _ = write_last_game(&dir, game);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_an_existing_folder() {
        let settings = tempfile::tempdir().unwrap();
        let game_dir = tempfile::tempdir().unwrap();
        let game = GameInstall::from_root(game_dir.path());
        write_last_game(&settings.path().join("nested"), &game).unwrap();
        assert_eq!(read_last_game(&settings.path().join("nested")), Some(game));
    }

    #[test]
    fn missing_file_or_folder_yields_none() {
        let settings = tempfile::tempdir().unwrap();
        assert_eq!(read_last_game(settings.path()), None);
        fs::write(
            settings.path().join(LAST_GAME_FILE),
            "Z:\\does\\not\\exist\n",
        )
        .unwrap();
        assert_eq!(read_last_game(settings.path()), None);
    }
}
