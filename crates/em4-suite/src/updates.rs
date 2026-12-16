//! Update check and self-update, without any window.
//!
//! The suite checks GitHub for a newer release. An installed copy updates itself by
//! downloading the release's setup (SHA-256 verified), starting it and quitting; the setup
//! swaps the files and starts the suite again. A copy that was not installed with the setup
//! ("portable", or a development build) cannot replace itself and opens the release page.

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use em4_core::fsutil::write_atomic;
use em4_install::{UNINSTALL_KEY, installed_dir, same_folder, spawn_update};
use em4_update::{Error, Source, Update, Updater, Version};

use em4_core::Lang;

use crate::settings::settings_dir;
use crate::strings::{Key, tr};

pub const REPOSITORY: &str = "frechdax1337/em4-aio-suite";
const SETTINGS_FILE: &str = "update.txt";
const DOWNLOAD_DIR: &str = "em4-aio-suite-update";
/// Automatic checks happen at most this often.
const CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;
/// Only release pages of this project are ever opened in the browser.
const PAGE_PREFIX: &str = "https://github.com/frechdax1337/em4-aio-suite/";

/// The running version.
pub fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("the crate version is valid semver")
}

pub fn updater(include_prereleases: bool) -> Updater {
    Updater::new(Source::github(REPOSITORY), current_version())
        .with_prereleases(include_prereleases || !current_version().pre.is_empty())
}

/// An update error as text for the user.
pub fn describe_error(lang: Lang, error: &Error) -> String {
    match error {
        Error::RateLimited => tr(lang, Key::UpdRateLimited).to_owned(),
        Error::ChecksumMismatch { .. } => tr(lang, Key::UpdErrChecksum).to_owned(),
        Error::NoChecksum => tr(lang, Key::UpdErrNoChecksum).to_owned(),
        other => other.to_string(),
    }
}

// ------------------------------------------------------------------ settings

/// The user's choices about update checks, kept in `%APPDATA%\em4-aio-suite\update.txt`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpdateSettings {
    /// Look for updates when the program starts (at most once a day).
    pub auto_check: bool,
    /// Unix time of the last successful check, 0 if never.
    pub last_check: u64,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        UpdateSettings {
            auto_check: true,
            last_check: 0,
        }
    }
}

impl UpdateSettings {
    pub fn parse(text: &str) -> Self {
        let mut settings = UpdateSettings::default();
        for line in text.lines() {
            match line.trim().split_once('=') {
                Some(("auto_check", value)) => settings.auto_check = value.trim() != "0",
                Some(("last_check", value)) => {
                    settings.last_check = value.trim().parse().unwrap_or(0);
                }
                _ => {}
            }
        }
        settings
    }

    pub fn render(&self) -> String {
        format!(
            "auto_check={}\r\nlast_check={}\r\n",
            u8::from(self.auto_check),
            self.last_check
        )
    }

    /// Is an automatic check due at `now` (Unix seconds)?
    pub fn due(&self, now: u64) -> bool {
        self.auto_check && now.saturating_sub(self.last_check) >= CHECK_INTERVAL_SECS
    }

    pub fn load_from(dir: &Path) -> Self {
        fs::read_to_string(dir.join(SETTINGS_FILE))
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    pub fn save_to(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        write_atomic(&dir.join(SETTINGS_FILE), self.render().as_bytes())
    }

    /// From the default location; defaults when missing.
    pub fn load() -> Self {
        settings_dir().map_or_else(Self::default, |dir| Self::load_from(&dir))
    }

    /// To the default location; errors are ignored (the next start just asks again).
    pub fn save(&self) {
        if let Some(dir) = settings_dir() {
            let _ = self.save_to(&dir);
        }
    }
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

// ------------------------------------------------------------------ how we were installed

/// Can this copy replace itself?
pub fn is_installed() -> bool {
    let Some(exe_dir) = env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_owned))
    else {
        return false;
    };
    installed_here(installed_dir(UNINSTALL_KEY).as_deref(), &exe_dir)
}

fn installed_here(registered: Option<&Path>, exe_dir: &Path) -> bool {
    registered.is_some_and(|dir| same_folder(dir, exe_dir))
}

// ------------------------------------------------------------------ download and start

/// Where updates are downloaded to: a fresh subfolder of `%TEMP%\em4-aio-suite-update`.
pub fn download_root() -> PathBuf {
    env::temp_dir().join(DOWNLOAD_DIR)
}

/// Deletes downloads of earlier updates; what is still in use stays.
pub fn cleanup_downloads() {
    let _ = fs::remove_dir_all(download_root());
}

/// Downloads and verifies the installer of `update`; `progress` gets (bytes, total or 0).
pub fn download(update: &Update, progress: &mut dyn FnMut(u64, u64)) -> Result<PathBuf, Error> {
    let dir = download_root().join(unix_now().to_string());
    updater(update.prerelease).download_installer(update, &dir, progress)
}

/// Starts the downloaded setup as the in-place updater; with `restart` it launches the
/// suite again afterwards. The caller must quit right after: the setup waits for this
/// process to end before it replaces the files.
pub fn start_installer(setup: &Path, restart: bool) -> io::Result<()> {
    spawn_update(setup, std::process::id(), restart).map(|_| ())
}

/// Opens the release page of `update` in the browser (only pages of this project).
pub fn open_release_page(update: &Update) -> io::Result<()> {
    if !update.page_url.starts_with(PAGE_PREFIX) {
        return Err(io::Error::other(
            "the release page is not on the project's GitHub",
        ));
    }
    Command::new("explorer.exe")
        .arg(&update.page_url)
        .spawn()
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            UpdateSettings::load_from(dir.path()),
            UpdateSettings::default()
        );
        assert!(
            UpdateSettings::default().auto_check,
            "checking is on unless switched off"
        );

        let settings = UpdateSettings {
            auto_check: false,
            last_check: 1_797_379_200,
        };
        settings.save_to(&dir.path().join("nested")).unwrap();
        assert_eq!(
            UpdateSettings::load_from(&dir.path().join("nested")),
            settings
        );
    }

    #[test]
    fn settings_ignore_junk() {
        let parsed = UpdateSettings::parse("what\nauto_check=0\nlast_check=abc\nunknown=1\n");
        assert_eq!(
            parsed,
            UpdateSettings {
                auto_check: false,
                last_check: 0
            }
        );
        assert_eq!(UpdateSettings::parse(""), UpdateSettings::default());
    }

    #[test]
    fn checks_are_due_once_a_day() {
        let mut settings = UpdateSettings::default();
        assert!(settings.due(1_000_000), "never checked");
        settings.last_check = 1_000_000;
        assert!(!settings.due(1_000_000 + CHECK_INTERVAL_SECS - 1));
        assert!(settings.due(1_000_000 + CHECK_INTERVAL_SECS));
        assert!(!settings.due(5), "clock went backwards: not due");
        settings.auto_check = false;
        assert!(!settings.due(u64::MAX), "switched off");
    }

    #[test]
    fn installed_means_the_registered_folder_is_ours() {
        let here = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        assert!(installed_here(Some(here.path()), here.path()));
        assert!(!installed_here(Some(elsewhere.path()), here.path()));
        assert!(!installed_here(None, here.path()));
    }

    #[test]
    fn prerelease_builds_follow_prereleases() {
        // the crate version decides; both outcomes must at least construct
        let _ = updater(false);
        let _ = updater(true);
        assert!(current_version() >= Version::new(0, 2, 0));
    }

    #[test]
    fn only_project_pages_are_opened() {
        let update = Update {
            version: Version::new(9, 9, 9),
            tag: "v9.9.9".into(),
            prerelease: false,
            page_url: "https://evil.example/phish".into(),
            notes: String::new(),
            installer: None,
            checksums: None,
        };
        assert!(open_release_page(&update).is_err());
    }
}
