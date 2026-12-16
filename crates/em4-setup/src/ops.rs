//! What the setup does, without any window: install, update, uninstall.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use em4_core::Lang;
use em4_install::{
    InstallOptions, Installed, Locations, SETUP_EXE, UNINSTALL_KEY, flags, installed_dir,
    launch_gui, uninstall, wait_for_exit,
};

use crate::log;
use crate::payload::{self, PayloadError};
use crate::strings::{Key, tr, tr1};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How long an update waits for the suite that started it to quit.
const PARENT_EXIT_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug)]
pub enum SetupError {
    Payload(PayloadError),
    Install(em4_install::Error),
    NotInstalled,
}

impl From<em4_install::Error> for SetupError {
    fn from(e: em4_install::Error) -> Self {
        SetupError::Install(e)
    }
}

pub fn describe(lang: Lang, error: &SetupError) -> String {
    match error {
        SetupError::Payload(PayloadError::Missing) => tr(lang, Key::NoPayload).to_owned(),
        SetupError::Payload(PayloadError::Corrupt(why)) => tr1(lang, Key::PayloadCorrupt, why),
        SetupError::Install(e) if e.is_access_denied() => {
            format!("{}\n{e}", tr(lang, Key::AccessDenied))
        }
        SetupError::Install(e) => e.to_string(),
        SetupError::NotInstalled => tr(lang, Key::NotInstalled).to_owned(),
    }
}

/// What to install and where.
#[derive(Debug, Clone)]
pub struct Request {
    pub dir: Option<PathBuf>,
    pub desktop_shortcut: bool,
    pub keep_shortcuts: bool,
}

/// Installs the carried files. `progress` gets (steps done, total steps).
pub fn install(
    request: &Request,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<(Locations, Installed), SetupError> {
    let files = payload::load().map_err(SetupError::Payload)?;
    let locations = Locations::for_current_user(request.dir.clone())?;
    let me = std::env::current_exe().map_err(|e| em4_install::Error::NoFolder(leak(e)))?;
    log::line(&format!(
        "installing {VERSION} into {}",
        locations.install_dir.display()
    ));
    let options = InstallOptions {
        version: VERSION,
        desktop_shortcut: request.desktop_shortcut,
        keep_shortcuts: request.keep_shortcuts,
        registry_key: UNINSTALL_KEY,
    };
    let installed = em4_install::install(&files, &me, &locations, &options, progress)?;
    for warning in &installed.warnings {
        log::line(&format!("warning: {warning}"));
    }
    Ok((locations, installed))
}

/// `std::io::Error` into the `&'static str` that `Error::NoFolder` wants; only on a path
/// that effectively cannot fail (the running program's own path).
fn leak(e: std::io::Error) -> &'static str {
    log::line(&format!("cannot determine the setup's own path: {e}"));
    "setup program"
}

/// The silent in-place update the suite asks for.
pub fn update(wait_pid: Option<u32>, restart: bool) -> Result<(), SetupError> {
    if let Some(pid) = wait_pid {
        let gone = wait_for_exit(pid, PARENT_EXIT_TIMEOUT);
        log::line(&format!("waited for process {pid}: exited={gone}"));
    }
    let dir = installed_dir(UNINSTALL_KEY).ok_or(SetupError::NotInstalled)?;
    let locations = Locations::for_current_user(Some(dir))?;
    let had_desktop_link = locations.desktop_link().is_some_and(|link| link.is_file());
    let request = Request {
        dir: Some(locations.install_dir.clone()),
        desktop_shortcut: had_desktop_link,
        keep_shortcuts: true,
    };
    let (locations, _) = install(&request, &mut |_, _| {})?;
    if restart {
        if let Err(e) = launch_gui(&locations) {
            log::line(&format!("could not restart the suite: {e}"));
        }
    }
    Ok(())
}

/// The folder an uninstall run should remove: next to this setup copy, else the registered one.
pub fn uninstall_target() -> Option<PathBuf> {
    let me = std::env::current_exe().ok()?;
    let beside = me
        .parent()
        .filter(|_| {
            me.file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case(SETUP_EXE))
        })
        .map(Path::to_owned);
    beside.or_else(|| installed_dir(UNINSTALL_KEY))
}

pub fn lang_tag(lang: Lang) -> &'static str {
    match lang {
        Lang::En => "en",
        Lang::De => "de",
    }
}

/// Starts stage two of the uninstall from a temporary copy of this program (a program cannot
/// delete the file it is running from) and returns; the caller then exits.
pub fn start_uninstall_stage2(dir: &Path, silent: bool, lang: Lang) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let copy = std::env::temp_dir().join(format!(
        "em4-aio-suite-uninstall-{}.exe",
        std::process::id()
    ));
    fs::copy(&me, &copy).map_err(|e| format!("{}: {e}", copy.display()))?;
    let mut command = Command::new(&copy);
    command
        .arg(flags::UNINSTALL_STAGE2)
        .arg(dir)
        .args([flags::WAIT_PID, &std::process::id().to_string()])
        .args(["--lang", lang_tag(lang)]);
    if silent {
        command.arg(flags::SILENT);
    }
    command.spawn().map_err(|e| e.to_string())?;
    Ok(())
}

/// Stage two: removes the installation in `dir`. Returns the text for the user and whether
/// everything was removed.
pub fn finish_uninstall(dir: &Path, lang: Lang) -> (String, bool) {
    let locations = match Locations::for_current_user(Some(dir.to_owned())) {
        Ok(locations) => locations,
        Err(e) => return (describe(lang, &e.into()), false),
    };
    let report = uninstall(&locations, UNINSTALL_KEY);
    for (path, why) in &report.failures {
        log::line(&format!("uninstall: {}: {why}", path.display()));
    }
    if report.is_complete() {
        (tr(lang, Key::Uninstalled).to_owned(), true)
    } else {
        let list = report
            .failures
            .iter()
            .map(|(path, why)| format!("{}: {why}", path.display()))
            .collect::<Vec<_>>()
            .join("\n");
        (tr1(lang, Key::UninstallIncomplete, &list), false)
    }
}

/// Deletes this program's own file shortly after it has exited.
#[cfg(windows)]
pub fn delete_self_later() {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let Ok(me) = std::env::current_exe() else {
        return;
    };
    let path = me.display().to_string();
    if path.contains(['"', '%', '&', '^']) {
        return; // cannot be quoted safely for cmd.exe; a stray file in %TEMP% is harmless
    }
    let mut command = Command::new("cmd.exe");
    command
        .raw_arg(format!(
            "/c ping -n 4 127.0.0.1 >nul & del /f /q \"{path}\""
        ))
        .creation_flags(CREATE_NO_WINDOW);
    let _ = command.spawn();
}

#[cfg(not(windows))]
pub fn delete_self_later() {}
