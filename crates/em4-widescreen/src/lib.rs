//! Installer and configuration for the Emergency 4 widescreen plugin.
//!
//! The plugin is our own Rust re-implementation of the idea behind Simorss'
//! *Emergency 4 Widescreen Fix* (`em4-asi` crate, a 32-bit DLL). The DLL is built
//! together with this crate and embedded, so installing needs no network access.
//!
//! It is installed either as `dinput8.dll` (it then loads the game patch itself,
//! [`Mode::Proxy`]) or, if the game folder already has a foreign `dinput8.dll`, as
//! `scripts/em4-widescreen.asi` for that ASI loader ([`Mode::Asi`]). What was
//! installed is recorded in a small manifest so an uninstall removes only that.

mod ini;
mod install;
mod manifest;
#[cfg(test)]
mod pe;

use std::fmt;
use std::fs;
use std::io;
use std::path::PathBuf;

use em4_core::GameInstall;

use install::{INI, LOG, game_path};

/// Values of the `[MAIN]` section of the plugin's `scripts/em4-widescreen.ini`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidescreenConfig {
    pub enabled: bool,
    /// 0/0 = desktop resolution of the monitor under the mouse at startup.
    pub res_x: u32,
    pub res_y: u32,
    pub windowed: bool,
    pub keep_ui_aspect_ratio: bool,
    /// 0 = automatic.
    pub base_fov: u32,
}

impl Default for WidescreenConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            res_x: 0,
            res_y: 0,
            windowed: false,
            keep_ui_aspect_ratio: true,
            base_fov: 0,
        }
    }
}

/// How the plugin is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Installed as `dinput8.dll`; applies the patch itself and also loads other
    /// `scripts/*.asi` and `plugins/*.asi` files.
    Proxy,
    /// Installed as `scripts/em4-widescreen.asi`; relies on an existing ASI loader.
    Asi,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    /// The plugin is installed (in either mode).
    pub installed: bool,
    /// How it is installed; `None` if not [`installed`](Self::installed).
    pub mode: Option<Mode>,
    /// `scripts/em4-widescreen.ini` exists.
    pub ini_present: bool,
    /// A `dinput8.dll` exists that this suite did not install and will not touch.
    pub foreign_loader: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstallReport {
    /// Files written, relative to the game folder.
    pub files: Vec<PathBuf>,
    /// Human-readable notes, e.g. that an existing `dinput8.dll` was kept.
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UninstallReport {
    pub removed: Vec<PathBuf>,
    pub warnings: Vec<String>,
}

#[derive(Debug)]
pub enum Error {
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// The embedded plugin DLL is missing or not a Windows executable.
    PayloadMissing,
    /// INI could not be parsed/validated (e.g. only one of ResX/ResY set, out of range).
    InvalidConfig(String),
    NotInstalled,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::PayloadMissing => {
                f.write_str("the embedded widescreen plugin is missing or invalid")
            }
            Self::InvalidConfig(m) => write!(f, "invalid configuration: {m}"),
            Self::NotInstalled => f.write_str("widescreen plugin is not installed"),
        }
    }
}

impl std::error::Error for Error {}

/// What is currently installed in the game folder.
pub fn status(game: &GameInstall) -> Status {
    let mode = install::current_mode(game);
    Status {
        installed: mode.is_some(),
        mode,
        ini_present: game_path(game, INI).is_file(),
        foreign_loader: game_path(game, install::LOADER).is_file()
            && !install::loader_is_ours(game),
    }
}

/// Reads the INI; missing keys fall back to [`WidescreenConfig::default`].
///
/// If no INI exists yet, the defaults are returned. Parsing is as strict as the
/// plugin's own (e.g. flags must be exactly 0 or 1) and understands UTF-8 and
/// UTF-16 files.
pub fn read_config(game: &GameInstall) -> Result<WidescreenConfig, Error> {
    let path = game_path(game, INI);
    match fs::read(&path) {
        Ok(bytes) => ini::parse(&ini::decode(&bytes).0),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(WidescreenConfig::default()),
        Err(source) => Err(Error::Io { path, source }),
    }
}

/// Validates and writes the INI, preserving comments and everything else.
///
/// Edits the existing file in place (only the values of known keys change; line
/// endings and the text encoding - UTF-8, UTF-8 with BOM, UTF-16 - are kept). If
/// the file does not exist it is created from the embedded template.
pub fn write_config(game: &GameInstall, config: &WidescreenConfig) -> Result<(), Error> {
    ini::validate(config)?;
    let path = game_path(game, INI);
    let (current, encoding) = match fs::read(&path) {
        Ok(bytes) => ini::decode(&bytes),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            (ini::TEMPLATE.to_owned(), ini::Encoding::Utf8)
        }
        Err(source) => return Err(Error::Io { path, source }),
    };
    let updated = ini::encode(&ini::apply(&current, config), encoding);
    let scripts = game.scripts_dir();
    fs::create_dir_all(&scripts).map_err(|source| Error::Io {
        path: scripts,
        source,
    })?;
    em4_core::fsutil::write_atomic(&path, &updated).map_err(|source| Error::Io { path, source })
}

/// Installs the embedded plugin. Blocking, no network access.
///
/// * No `dinput8.dll` (or one installed by this suite): installed as `dinput8.dll`.
/// * A foreign `dinput8.dll` is never touched; the plugin goes to
///   `scripts/em4-widescreen.asi` instead and a warning is reported.
/// * The INI is only written if it does not exist yet.
pub fn install(game: &GameInstall) -> Result<InstallReport, Error> {
    install::install_payload(game, install::PAYLOAD)
}

/// Removes the plugin, its INI and log; removes `dinput8.dll` only if the suite installed it.
///
/// Returns [`Error::NotInstalled`] if there was nothing to remove.
pub fn uninstall(game: &GameInstall) -> Result<UninstallReport, Error> {
    install::uninstall(game)
}

/// Last `max_lines` lines of `scripts/em4-widescreen.log`, if it exists.
pub fn read_log(game: &GameInstall, max_lines: usize) -> Option<String> {
    let bytes = fs::read(game_path(game, LOG)).ok()?;
    let text = match ini::decode(&bytes) {
        (_, ini::Encoding::Legacy8Bit) => String::from_utf8_lossy(&bytes).into_owned(),
        (text, _) => text,
    };
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    Some(lines[start..].join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install::tests::{P1, game};
    use crate::install::{ASI, LOADER, install_payload};

    fn custom() -> WidescreenConfig {
        WidescreenConfig {
            enabled: true,
            res_x: 3440,
            res_y: 1440,
            windowed: true,
            keep_ui_aspect_ratio: false,
            base_fov: 75,
        }
    }

    #[test]
    fn status_of_empty_folder() {
        let (_d, game) = game();
        assert_eq!(
            status(&game),
            Status {
                installed: false,
                mode: None,
                ini_present: false,
                foreign_loader: false,
            }
        );
    }

    #[test]
    fn status_in_proxy_mode_and_after_uninstall() {
        let (_d, game) = game();
        install_payload(&game, P1).unwrap();
        assert_eq!(
            status(&game),
            Status {
                installed: true,
                mode: Some(Mode::Proxy),
                ini_present: true,
                foreign_loader: false,
            }
        );
        uninstall(&game).unwrap();
        assert!(!status(&game).installed);
        assert!(!status(&game).ini_present);
    }

    #[test]
    fn status_in_asi_mode_reports_the_foreign_loader() {
        let (_d, game) = game();
        fs::write(game_path(&game, LOADER), b"foreign").unwrap();
        assert!(status(&game).foreign_loader);
        assert!(!status(&game).installed, "a foreign loader alone is not us");
        install_payload(&game, P1).unwrap();
        let s = status(&game);
        assert!(s.installed && s.foreign_loader && s.ini_present);
        assert_eq!(s.mode, Some(Mode::Asi));
        assert!(game_path(&game, ASI).is_file());
    }

    #[test]
    fn public_install_embeds_the_real_dll() {
        let (_d, game) = game();
        let report = install(&game).unwrap();
        assert_eq!(report.files.len(), 2);
        assert_eq!(
            fs::read(game_path(&game, LOADER)).unwrap(),
            install::PAYLOAD
        );
    }

    #[test]
    fn config_without_ini_is_default_and_write_creates_from_template() {
        let (_d, game) = game();
        assert_eq!(read_config(&game).unwrap(), WidescreenConfig::default());
        write_config(&game, &custom()).unwrap();
        assert_eq!(read_config(&game).unwrap(), custom());
        let text = fs::read_to_string(game_path(&game, INI)).unwrap();
        assert!(text.contains("Simorss"), "credit comment is kept");
        assert!(!text.contains("Emergency4.WidescreenFix"));
        assert!(text.contains("\r\n"));
        assert!(
            !game
                .scripts_dir()
                .join("em4-widescreen.ini.em4.tmp")
                .exists()
        );
    }

    #[test]
    fn write_config_preserves_existing_file() {
        let (_d, game) = game();
        install_payload(&game, P1).unwrap();
        let path = game_path(&game, INI);
        let mut text = fs::read_to_string(&path).unwrap();
        text.insert_str(0, "; my own note\r\n");
        text.push_str("\r\n[Extra]\r\nThing = 1\r\n");
        fs::write(&path, &text).unwrap();

        write_config(&game, &custom()).unwrap();
        let after = fs::read_to_string(&path).unwrap();
        assert!(after.starts_with("; my own note\r\n"));
        assert!(after.ends_with("[Extra]\r\nThing = 1\r\n"));
        assert!(after.contains("Field-of-view base value"));
        assert_eq!(after.matches("\r\n").count(), after.matches('\n').count());
        assert_eq!(read_config(&game).unwrap(), custom());
    }

    #[test]
    fn invalid_config_is_rejected_and_file_untouched() {
        let (_d, game) = game();
        write_config(&game, &WidescreenConfig::default()).unwrap();
        let before = fs::read(game_path(&game, INI)).unwrap();
        for (x, y) in [
            (1920, 0),
            (0, 1080),
            (100, 1080),
            (1920, 100),
            (20000, 1080),
        ] {
            let cfg = WidescreenConfig {
                res_x: x,
                res_y: y,
                ..WidescreenConfig::default()
            };
            assert!(matches!(
                write_config(&game, &cfg),
                Err(Error::InvalidConfig(_))
            ));
        }
        assert_eq!(fs::read(game_path(&game, INI)).unwrap(), before);
    }

    #[test]
    fn read_config_is_strict_like_the_plugin() {
        let (_d, game) = game();
        fs::create_dir_all(game.scripts_dir()).unwrap();
        let path = game_path(&game, INI);
        for bad in [
            "ResX = wide",
            "Enabled = 2",
            "BaseFOV = 10000",
            "ResX = 1920;x\nResY = 1080",
        ] {
            fs::write(&path, format!("[MAIN]\n{bad}\n")).unwrap();
            assert!(
                matches!(read_config(&game), Err(Error::InvalidConfig(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn utf16_ini_is_read_and_rewritten_as_utf16() {
        let (_d, game) = game();
        fs::create_dir_all(game.scripts_dir()).unwrap();
        let path = game_path(&game, INI);
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend(
            "[MAIN]\r\nResX=800\r\nResY=600\r\n"
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        );
        fs::write(&path, &bytes).unwrap();
        assert_eq!(read_config(&game).unwrap().res_x, 800);

        write_config(&game, &custom()).unwrap();
        let after = fs::read(&path).unwrap();
        assert_eq!(&after[..2], [0xFF, 0xFE]);
        assert_eq!(read_config(&game).unwrap(), custom());
    }

    #[test]
    fn ansi_comments_survive_a_config_write() {
        let (_d, game) = game();
        fs::create_dir_all(game.scripts_dir()).unwrap();
        let path = game_path(&game, INI);
        fs::write(&path, b"; K\xfchl\r\n[MAIN]\r\nResX = 0\r\nResY = 0\r\n").unwrap();
        write_config(&game, &custom()).unwrap();
        let after = fs::read(&path).unwrap();
        assert!(after.starts_with(b"; K\xfchl\r\n[MAIN]\r\n"));
        assert_eq!(read_config(&game).unwrap(), custom());
    }

    #[test]
    fn read_log_returns_tail() {
        let (_d, game) = game();
        assert_eq!(read_log(&game, 5), None);
        fs::create_dir_all(game.scripts_dir()).unwrap();
        fs::write(game_path(&game, LOG), "a\r\nb\nc\nd\n").unwrap();
        assert_eq!(read_log(&game, 2).as_deref(), Some("c\nd"));
        assert_eq!(read_log(&game, 99).as_deref(), Some("a\nb\nc\nd"));
        assert_eq!(read_log(&game, 0).as_deref(), Some(""));
    }
}
