//! Logic of the "Workshop" tab (German "Werkstatt"): the developer tools of the EM4 Modkit, built
//! on the devkit plugin (`em4-devkit`). Nothing here depends on the GUI toolkit, so the tab in
//! `gui/werkstatt_tab.rs` stays thin and everything below is tested without a window.
//!
//! | module | role |
//! |---|---|
//! | this one | data folder, mod list, plugin install state, events for the GUI |
//! | [`live`] | the live list of script errors and log lines, playing with the devkit |
//! | [`console`] | console commands and CINT expressions sent to the running game |
//! | [`inspector`] | object dumps: load, search, details |
//! | [`scenarios`] | unattended test runs: list, built-in scenarios, run, summary |
//! | [`scriptbuild`] | check/build for mods with pre-processed scripts (Auenburg) |
//!
//! Talking to a running game (pipe, process start) only exists on Windows; the pure parts build
//! and are tested everywhere.

pub mod console;
pub mod inspector;
pub mod live;
pub mod scenarios;
pub mod scriptbuild;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use em4_core::fsutil::write_atomic;
use em4_core::{GameInstall, Lang};
use em4_widescreen::Mode;
use em4devkit::install as plugin;

use crate::ops::Report;
use crate::settings;
use crate::strings::{Key, tr, tr_args};

/// Sub-folder of the suite's settings folder that holds scenarios, test runs and dumps.
const DIR_NAME: &str = "workshop";
const LAST_MOD_FILE: &str = "last_mod.txt";

/// `%APPDATA%\em4-aio-suite\workshop`, if `%APPDATA%` is set.
pub fn data_dir() -> Option<PathBuf> {
    settings::settings_dir().map(|dir| dir.join(DIR_NAME))
}

/// Folder for the user's own scenario files (`*.json`).
pub fn scenarios_dir(data: &Path) -> PathBuf {
    data.join("scenarios")
}

/// Folder that receives one sub-folder per test run (report, screenshot, dumps, events).
pub fn runs_dir(data: &Path) -> PathBuf {
    data.join("runs")
}

/// Folder for copies of script files that "build" replaced (one sub-folder per build).
pub fn builds_dir(data: &Path) -> PathBuf {
    data.join("builds")
}

/// Folder for object dumps loaded from the running game.
pub fn dumps_dir(data: &Path) -> PathBuf {
    data.join("dumps")
}

/// A label for file names: `name` with everything but letters, digits, `-` and `_` replaced.
pub fn file_label(name: &str) -> String {
    let label: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if label.is_empty() {
        "run".into()
    } else {
        label
    }
}

/// Seconds since 1970, for unique folder names.
pub fn unix_stamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ---------------------------------------------------------------- the chosen mod

/// The mod chosen last in `data`, if remembered. An empty file means "base game".
pub fn read_last_mod(data: &Path) -> Option<String> {
    let text = fs::read_to_string(data.join(LAST_MOD_FILE)).ok()?;
    Some(text.trim().to_owned())
}

/// Remembers the chosen mod (`""` for the base game).
pub fn write_last_mod(data: &Path, name: &str) -> io::Result<()> {
    fs::create_dir_all(data)?;
    write_atomic(&data.join(LAST_MOD_FILE), name.as_bytes())
}

/// [`read_last_mod`] for the default location.
pub fn load_last_mod() -> Option<String> {
    read_last_mod(&data_dir()?)
}

/// [`write_last_mod`] for the default location; errors are ignored.
pub fn save_last_mod(name: &str) {
    if let Some(dir) = data_dir() {
        let _ = write_last_mod(&dir, name);
    }
}

/// One installed mod as the tab lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModEntry {
    /// Folder name, the value passed to `-mod`.
    pub name: String,
    /// The name from the mod's `e4mod.info`, if it differs from the folder name.
    pub title: Option<String>,
}

impl ModEntry {
    /// `AUBMP – Auenburg Modifikation`, or just the folder name.
    pub fn label(&self) -> String {
        match &self.title {
            Some(title) => format!("{} – {title}", self.name),
            None => self.name.clone(),
        }
    }
}

/// The installed mods with the names from their `e4mod.info`.
pub fn list_mods(game: &GameInstall) -> Result<Vec<ModEntry>, String> {
    let mods = em4_mods::list(game).map_err(|e| e.to_string())?;
    Ok(mods
        .into_iter()
        .map(|info| {
            let title = fs::read(info.path.join("e4mod.info"))
                .ok()
                .and_then(|bytes| mod_title(&bytes))
                .filter(|title| !title.eq_ignore_ascii_case(&info.name));
            ModEntry {
                name: info.name,
                title,
            }
        })
        .collect())
}

/// The `name` attribute of the `<mod>` element in an `e4mod.info` file (UTF-16 with BOM, as the
/// game writes it, or plain 8-bit text).
pub fn mod_title(bytes: &[u8]) -> Option<String> {
    let text = decode_text(bytes);
    let element = &text[text.find("<mod ")?..];
    let element = &element[..element.find('>').unwrap_or(element.len())];
    let value = &element[element.find("name=\"")? + 6..];
    let title = value[..value.find('"')?].trim();
    (!title.is_empty()).then(|| title.to_owned())
}

/// UTF-16 (LE or BE, with BOM) or UTF-8 / Latin-1 text.
fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |be: bool| {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| {
                if be {
                    u16::from_be_bytes([c[0], c[1]])
                } else {
                    u16::from_le_bytes([c[0], c[1]])
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, ..] => utf16(false),
        [0xFE, 0xFF, ..] => utf16(true),
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => text.trim_start_matches('\u{feff}').to_owned(),
            Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
        },
    }
}

// ---------------------------------------------------------------- the plugin

/// What loads `scripts\*.asi` files into the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loader {
    /// The suite's widescreen fix, installed as `dinput8.dll`: it loads the devkit plugin.
    Suite,
    /// Another ASI loader. It may load the plugin; the suite cannot tell.
    Other,
    /// Nothing that loads plugins: the devkit cannot work.
    Missing,
}

/// The devkit's state in one game folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginStatus {
    /// `scripts\em4-devkit.asi` exists ("developer mode" is on).
    pub installed: bool,
    pub loader: Loader,
}

/// Looks at the game folder (files only, nothing is started).
pub fn plugin_status(game: &GameInstall) -> PluginStatus {
    let widescreen = em4_widescreen::status(game);
    let loader = match widescreen.mode {
        Some(Mode::Proxy) => Loader::Suite,
        // the widescreen fix as an ASI plugin means some other loader is there
        Some(Mode::Asi) => Loader::Other,
        None if widescreen.foreign_loader => Loader::Other,
        None => Loader::Missing,
    };
    PluginStatus {
        installed: plugin::is_installed(game.root()),
        loader,
    }
}

/// One line about the plugin for the tab's status row.
pub fn describe_plugin(lang: Lang, status: &PluginStatus) -> String {
    let state = tr(
        lang,
        if status.installed {
            Key::WkPluginOn
        } else {
            Key::WkPluginOff
        },
    );
    let loader = tr(
        lang,
        match status.loader {
            Loader::Suite => Key::WkLoaderSuite,
            Loader::Other => Key::WkLoaderOther,
            Loader::Missing => Key::WkLoaderMissing,
        },
    );
    format!("{state} · {loader}")
}

/// The built plugin DLL the tab would install, if one is found next to the program or in the
/// cargo target folder of a developer build.
pub fn find_plugin_dll() -> Option<PathBuf> {
    plugin::find_dll_near_program()
}

/// Copies the plugin DLL into the game folder ("developer mode" on).
pub fn install_plugin(lang: Lang, game: &GameInstall, dll: &Path) -> Report {
    let mut report = Report::default();
    if game_is_running() {
        report.error(tr(lang, Key::WkGameRunning), false);
        return report;
    }
    match plugin::install(game.root(), dll) {
        Ok(target) => {
            report.info(tr_args(
                lang,
                Key::WkPluginInstalled,
                &[&target.display().to_string()],
            ));
            if plugin_status(game).loader == Loader::Missing {
                report.error(tr(lang, Key::WkNeedsLoader), false);
            }
        }
        Err(err) => report.error(
            tr_args(lang, Key::WkPluginInstallFailed, &[&err.to_string()]),
            crate::ops::is_denied(&err),
        ),
    }
    report
}

/// Removes the plugin file from the game folder ("developer mode" off).
pub fn uninstall_plugin(lang: Lang, game: &GameInstall) -> Report {
    let mut report = Report::default();
    if game_is_running() {
        report.error(tr(lang, Key::WkGameRunning), false);
        return report;
    }
    match plugin::uninstall(game.root()) {
        Ok(true) => report.info(tr(lang, Key::WkPluginRemoved)),
        Ok(false) => report.info(tr(lang, Key::WkPluginWasOff)),
        Err(err) => report.error(
            tr_args(lang, Key::WkPluginRemoveFailed, &[&err.to_string()]),
            crate::ops::is_denied(&err),
        ),
    }
    report
}

/// Is an `Em4.exe` running (the plugin file is locked while the game has it loaded)?
pub fn game_is_running() -> bool {
    #[cfg(windows)]
    {
        !em4devkit::testrun::running_game_pids().is_empty()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

// ---------------------------------------------------------------- events for the GUI

/// What background work of the tab reports to the window.
#[derive(Debug)]
pub enum Event {
    /// News from the live connection to the game.
    Live(live::LiveEvent),
    /// The text block a console request produced.
    Console(String),
    /// An object dump was loaded (from the game or a file).
    Dump(Result<inspector::Loaded, String>),
    /// A test run reached a new step.
    RunProgress(String),
    /// A test run ended (the window's busy state ends with the job's `Finished`).
    RunDone(Result<scenarios::RunSummary, String>),
    /// A mod's scripts were built in memory and compared.
    BuildChecked(Result<BuildCheck, String>),
    /// Built scripts were written into the mod.
    BuildWritten(Result<scriptbuild::WriteReport, String>),
}

/// The outcome of "check" (or the first half of "build").
#[derive(Debug)]
pub struct BuildCheck {
    pub mod_name: String,
    pub mod_dir: PathBuf,
    pub report: scriptbuild::CheckReport,
    pub built: Vec<scriptbuild::Built>,
    /// The user pressed "build": ask, then write what changed.
    pub then_write: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_from_utf16_info() {
        let text = "<e4mod>\r\n\t<mod name=\"Auenburg Modifikation\" author=\"OG\" major=\"1\" />\r\n</e4mod>\r\n";
        let mut bytes = vec![0xFF, 0xFE];
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(mod_title(&bytes).as_deref(), Some("Auenburg Modifikation"));
        assert_eq!(
            mod_title(b"<e4mod><mod name=\"X\" /></e4mod>").as_deref(),
            Some("X")
        );
        assert_eq!(mod_title(b"<e4mod><mod name=\"\" /></e4mod>"), None);
        assert_eq!(mod_title(b"garbage"), None);
    }

    #[test]
    fn labels() {
        let plain = ModEntry {
            name: "Fuchsburg Modifikation".into(),
            title: None,
        };
        assert_eq!(plain.label(), "Fuchsburg Modifikation");
        let titled = ModEntry {
            name: "AUBMP".into(),
            title: Some("Auenburg Modifikation".into()),
        };
        assert_eq!(titled.label(), "AUBMP – Auenburg Modifikation");
        assert_eq!(file_label("Starttest: AUBMP 1"), "Starttest__AUBMP_1");
        assert_eq!(file_label(""), "run");
    }

    #[test]
    fn last_mod_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("workshop");
        assert_eq!(read_last_mod(&data), None);
        write_last_mod(&data, "AUBMP").unwrap();
        assert_eq!(read_last_mod(&data).as_deref(), Some("AUBMP"));
        write_last_mod(&data, "").unwrap();
        assert_eq!(read_last_mod(&data).as_deref(), Some(""));
    }

    #[test]
    fn plugin_state_of_an_empty_folder() {
        let dir = tempfile::tempdir().unwrap();
        let game = GameInstall::from_root(dir.path());
        let status = plugin_status(&game);
        assert!(!status.installed);
        assert_eq!(status.loader, Loader::Missing);
        let line = describe_plugin(Lang::De, &status);
        assert!(line.contains(tr(Lang::De, Key::WkPluginOff)));
    }
}
