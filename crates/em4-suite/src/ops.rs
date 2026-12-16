//! Operations used by both front ends. Each returns a [`Report`] of localized lines
//! so the GUI log and the CLI print exactly the same information.

use std::fmt::Display;
use std::io;
use std::path::Path;

use em4_core::{GameInstall, Lang};
use em4_memory::i18n;
use em4_memory::patcher::{self, PatchOptions};
use em4_mods as mods;

use crate::strings::{Key, tr, tr_args, yes_no};

/// One line of output; errors are shown with a prefix by the front end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub is_error: bool,
}

/// The outcome of one operation.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub lines: Vec<Line>,
    /// Number of failed steps; non-zero means the operation as a whole failed.
    pub failed: usize,
    /// At least one failure was an access-denied error (administrator rights may help).
    pub permission_denied: bool,
}

impl Report {
    pub fn info(&mut self, text: impl Into<String>) {
        self.lines.push(Line {
            text: text.into(),
            is_error: false,
        });
    }

    pub fn error(&mut self, text: impl Into<String>, permission_denied: bool) {
        self.failed += 1;
        self.permission_denied |= permission_denied;
        self.lines.push(Line {
            text: text.into(),
            is_error: true,
        });
    }

    pub fn is_ok(&self) -> bool {
        self.failed == 0
    }

    pub(crate) fn from_error(lang: Lang, context: Key, err: &dyn Display, denied: bool) -> Self {
        let mut report = Self::default();
        report.error(format!("{}: {err}", tr(lang, context)), denied);
        report
    }
}

pub(crate) fn is_denied(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::PermissionDenied
}

pub fn memory_denied(err: &patcher::Error) -> bool {
    matches!(err, patcher::Error::Io { source, .. } if is_denied(source))
}

pub fn mods_denied(err: &mods::Error) -> bool {
    matches!(err, mods::Error::Io { source, .. } if is_denied(source))
}

// ---------------------------------------------------------------- game selection

/// Resolves a user-supplied path: an executable (or any file in the game folder) or the folder itself.
pub fn game_from_path(path: &Path) -> Result<GameInstall, String> {
    if path.is_dir() {
        Ok(GameInstall::from_root(path))
    } else {
        GameInstall::from_exe(path).map_err(|e| e.to_string())
    }
}

/// The game to work with: the explicit path, else the first detected installation,
/// else the one remembered from the last GUI session.
pub fn resolve_game(lang: Lang, explicit: Option<&Path>) -> Result<GameInstall, String> {
    if let Some(path) = explicit {
        return game_from_path(path);
    }
    GameInstall::detect()
        .into_iter()
        .next()
        .or_else(crate::settings::load_last_game)
        .ok_or_else(|| i18n::detect_none(lang).to_owned())
}

// ---------------------------------------------------------------- memory patch

#[derive(Debug, Clone, Copy)]
pub enum MemoryAction {
    Patch(PatchOptions),
    Info,
    Restore,
    Unpatch,
    /// Only copy the executable to `<name>_backup.exe`.
    Backup,
}

/// Applies `action` to every executable in the game folder.
pub fn run_memory(lang: Lang, game: &GameInstall, action: MemoryAction) -> Report {
    let executables = game.executables();
    let mut report = Report::default();
    if executables.is_empty() {
        report.error(tr(lang, Key::MemNoExe), false);
        return report;
    }
    for exe in executables {
        match apply_memory(lang, &exe, action) {
            Ok(text) => report.info(text),
            Err(err) => report.error(i18n::error(lang, &err), memory_denied(&err)),
        }
    }
    report
}

fn apply_memory(lang: Lang, exe: &Path, action: MemoryAction) -> Result<String, patcher::Error> {
    Ok(match action {
        MemoryAction::Patch(options) => i18n::patched(lang, exe, &patcher::patch(exe, &options)?),
        MemoryAction::Info => i18n::inspection(lang, exe, &patcher::inspect(exe)?),
        MemoryAction::Restore => i18n::restored(lang, exe, &patcher::restore(exe)?),
        MemoryAction::Unpatch => i18n::unpatched(lang, exe, patcher::unpatch(exe)?),
        MemoryAction::Backup => i18n::backed_up(lang, exe, &patcher::backup(exe)?),
    })
}

/// One compact status line per game executable.
pub fn memory_status(lang: Lang, game: &GameInstall) -> Vec<String> {
    let executables = game.executables();
    if executables.is_empty() {
        return vec![tr(lang, Key::MemNoExe).to_owned()];
    }
    executables
        .iter()
        .map(|exe| {
            let name = exe.file_name().unwrap_or_default().to_string_lossy();
            match patcher::inspect(exe) {
                Ok(info) if info.steam_stub => tr_args(lang, Key::MemSteamStub, &[&name]),
                Ok(info) => tr_args(
                    lang,
                    Key::MemStatusLine,
                    &[
                        &name,
                        yes_no(lang, info.large_address_aware),
                        yes_no(lang, info.backup.is_some()),
                    ],
                ),
                Err(err) => tr_args(lang, Key::MemStatusError, &[&name, &err.to_string()]),
            }
        })
        .collect()
}

pub(crate) fn add_warnings(lang: Lang, report: &mut Report, warnings: &[String]) {
    for warning in warnings {
        report.info(format!("{}{warning}", tr(lang, Key::WarningPrefix)));
    }
}

// ---------------------------------------------------------------- mods

/// Result of a mod installation attempt.
#[derive(Debug, PartialEq, Eq)]
pub enum ModInstall {
    Done(Report),
    /// A mod of that name exists; retry with `overwrite` to replace it.
    AlreadyInstalled(String),
}

/// Installs a mod archive or folder. Blocking.
pub fn mods_install(lang: Lang, game: &GameInstall, source: &Path, overwrite: bool) -> ModInstall {
    let options = mods::InstallOptions { overwrite };
    match mods::install(game, source, options) {
        Ok(done) => {
            let mut report = Report::default();
            let names = done.installed.join(", ");
            report.info(tr_args(
                lang,
                Key::ModsInstalled,
                &[&names, &done.files.to_string()],
            ));
            add_warnings(lang, &mut report, &done.warnings);
            ModInstall::Done(report)
        }
        Err(mods::Error::AlreadyInstalled(name)) => ModInstall::AlreadyInstalled(name),
        Err(err) => ModInstall::Done(Report::from_error(
            lang,
            Key::CtxMods,
            &err,
            mods_denied(&err),
        )),
    }
}

pub fn mods_uninstall(lang: Lang, game: &GameInstall, name: &str) -> Report {
    match mods::uninstall(game, name) {
        Ok(()) => {
            let mut report = Report::default();
            report.info(tr_args(lang, Key::ModsUninstalled, &[name]));
            report
        }
        Err(err) => Report::from_error(lang, Key::CtxMods, &err, mods_denied(&err)),
    }
}

/// Starts the game, with `mod_name` if given, and says how. Does not wait for it to exit.
pub fn launch_game(lang: Lang, game: &GameInstall, mod_name: Option<&str>) -> Report {
    match mods::launch(game, mod_name) {
        Ok(launched) => {
            let mut report = Report::default();
            report.info(match mod_name {
                Some(name) => tr_args(lang, Key::ModsLaunchedWith, &[name]),
                None => tr(lang, Key::ModsLaunched).to_owned(),
            });
            report.info(tr(lang, launched_key(&launched)));
            report
        }
        Err(err) => Report::from_error(lang, Key::CtxMods, &err, mods_denied(&err)),
    }
}

fn launched_key(launched: &mods::Launched) -> Key {
    match launched {
        mods::Launched::Process(_) => Key::LaunchedDirect,
        mods::Launched::Steam => Key::LaunchedSteam,
    }
}

/// A one-line note if this installation has to be started through Steam.
pub fn launch_note(lang: Lang, game: &GameInstall) -> Option<&'static str> {
    (mods::launch_method(game) == mods::LaunchMethod::Steam).then(|| tr(lang, Key::SteamNote))
}

fn shortcut_kind_key(kind: mods::ShortcutKind) -> Key {
    match kind {
        mods::ShortcutKind::Lnk => Key::ShortcutLnk,
        mods::ShortcutKind::Url => Key::ShortcutUrl,
    }
}

/// Creates a launch shortcut for `mod_name` in `dir` (default: the Desktop).
pub fn create_shortcut(
    lang: Lang,
    game: &GameInstall,
    mod_name: &str,
    dir: Option<&Path>,
) -> Report {
    let Some(dir) = dir
        .map(Path::to_path_buf)
        .or_else(crate::shell::desktop_dir)
    else {
        return Report::from_error(lang, Key::CtxMods, &tr(lang, Key::ShortcutNoDesktop), false);
    };
    match mods::create_shortcut(game, Some(mod_name), &dir) {
        Ok(shortcut) => {
            let mut report = Report::default();
            report.info(tr_args(
                lang,
                Key::ShortcutCreated,
                &[
                    &shortcut.path.display().to_string(),
                    tr(lang, shortcut_kind_key(shortcut.kind)),
                ],
            ));
            report
        }
        Err(err) => Report::from_error(lang, Key::CtxMods, &err, mods_denied(&err)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_texts_cover_both_methods_and_kinds() {
        assert_ne!(
            tr(Lang::En, shortcut_kind_key(mods::ShortcutKind::Lnk)),
            tr(Lang::En, shortcut_kind_key(mods::ShortcutKind::Url))
        );
        assert_eq!(launched_key(&mods::Launched::Steam), Key::LaunchedSteam);
    }

    #[test]
    fn missing_executables_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let game = GameInstall::from_root(dir.path());
        let report = run_memory(Lang::En, &game, MemoryAction::Info);
        assert!(!report.is_ok());
        assert_eq!(memory_status(Lang::En, &game).len(), 1);
    }

    #[test]
    fn game_paths_accept_folders_and_files() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("em4.exe");
        std::fs::write(&exe, b"x").unwrap();
        assert_eq!(game_from_path(dir.path()).unwrap().root(), dir.path());
        assert_eq!(game_from_path(&exe).unwrap().root(), dir.path());
        assert!(game_from_path(&dir.path().join("missing.exe")).is_err());
    }
}
