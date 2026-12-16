//! Installing and uninstalling.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{SystemTime, UNIX_EPOCH};

use em4_core::shortcut::{Lnk, create_lnk};

use crate::files::{PayloadFile, check_name, cleanup_leftovers, remove_file, replace_file};
use crate::locations::{Locations, same_folder};
use crate::registry::{self, UNINSTALL_KEY, UninstallEntry, quoted};
use crate::{CLI_EXE, Error, GUI_EXE, HOMEPAGE, PRODUCT, PUBLISHER, SETUP_EXE, flags};

/// Lists what an installation put into the install folder, so removal never touches
/// anything else (the user may have picked a folder that already holds other files).
const MANIFEST: &str = "install.manifest";

#[derive(Debug, Clone, Copy)]
pub struct InstallOptions<'a> {
    pub version: &'a str,
    pub desktop_shortcut: bool,
    /// Leave shortcuts that already exist alone (an update does not need to rewrite them).
    pub keep_shortcuts: bool,
    /// Registry key below `HKCU`; [`UNINSTALL_KEY`] unless a test wants its own.
    pub registry_key: &'a str,
}

impl<'a> InstallOptions<'a> {
    pub fn new(version: &'a str, desktop_shortcut: bool, keep_shortcuts: bool) -> Self {
        InstallOptions {
            version,
            desktop_shortcut,
            keep_shortcuts,
            registry_key: UNINSTALL_KEY,
        }
    }
}

#[derive(Debug)]
pub struct Installed {
    /// Problems that did not stop the installation (a shortcut that could not be created).
    pub warnings: Vec<String>,
}

/// Number of progress steps [`install`] reports for `file_count` payload files.
pub fn step_count(file_count: usize) -> usize {
    file_count + 4
}

/// Installs `files` and a copy of `setup_source` (the uninstaller) into
/// `locations.install_dir`, creates the shortcuts and the uninstall entry.
///
/// `progress` is called with (steps done, total steps). Existing files are replaced, also
/// running ones, so this doubles as the update. Files are only added, never deleted.
pub fn install(
    files: &[PayloadFile],
    setup_source: &Path,
    locations: &Locations,
    options: &InstallOptions<'_>,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Installed, Error> {
    let total = step_count(files.len());
    let mut done = 0;
    let mut step = |done: &mut usize| {
        *done += 1;
        progress(*done, total);
    };

    for file in files {
        check_name(&file.name)?;
    }
    let dir = &locations.install_dir;
    fs::create_dir_all(dir).map_err(|e| Error::io(dir, e))?;
    cleanup_leftovers(dir);
    step(&mut done);

    for file in files {
        replace_file(dir, &file.name, &file.data)?;
        step(&mut done);
    }

    let setup_target = locations.setup_exe();
    let setup_bytes = if same_file(setup_source, &setup_target) {
        None
    } else {
        let bytes = fs::read(setup_source).map_err(|e| Error::io(setup_source, e))?;
        replace_file(dir, SETUP_EXE, &bytes)?;
        Some(bytes.len())
    };
    write_manifest(dir, files)?;
    step(&mut done);

    let mut warnings = Vec::new();
    create_shortcuts(locations, options, &mut warnings);
    step(&mut done);

    let payload_bytes: usize = files.iter().map(|f| f.data.len()).sum();
    let size_kb = (payload_bytes + setup_bytes.unwrap_or(0)) / 1024;
    registry::write(
        options.registry_key,
        &uninstall_entry(locations, options, size_kb),
    )?;
    step(&mut done);
    Ok(Installed { warnings })
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.parent(), b.parent()) {
        (Some(pa), Some(pb)) => a.file_name() == b.file_name() && same_folder(pa, pb),
        _ => false,
    }
}

fn write_manifest(dir: &Path, files: &[PayloadFile]) -> Result<(), Error> {
    let mut names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
    names.push(SETUP_EXE);
    let path = dir.join(MANIFEST);
    fs::write(&path, names.join("\r\n")).map_err(|e| Error::io(&path, e))
}

fn create_shortcuts(
    locations: &Locations,
    options: &InstallOptions<'_>,
    warnings: &mut Vec<String>,
) {
    let exe = locations.gui_exe();
    let make = |link: &Path| {
        if options.keep_shortcuts && link.is_file() {
            return Ok(());
        }
        create_lnk(&Lnk {
            link,
            target: &exe,
            arguments: "",
            work_dir: &locations.install_dir,
            icon: &exe,
            description: PRODUCT,
        })
    };
    if let Err(e) = fs::create_dir_all(&locations.start_menu_dir) {
        warnings.push(format!("{}: {e}", locations.start_menu_dir.display()));
    } else if let Err(e) = make(&locations.start_menu_link()) {
        warnings.push(e.to_string());
    }
    if options.desktop_shortcut {
        match locations.desktop_link() {
            Some(link) => {
                if let Err(e) = make(&link) {
                    warnings.push(e.to_string());
                }
            }
            None => warnings.push(Error::NoFolder("Desktop").to_string()),
        }
    }
}

fn uninstall_entry(
    locations: &Locations,
    options: &InstallOptions<'_>,
    size_kb: usize,
) -> UninstallEntry {
    let setup = quoted(&locations.setup_exe());
    UninstallEntry {
        display_name: PRODUCT.to_owned(),
        version: options.version.to_owned(),
        publisher: PUBLISHER.to_owned(),
        install_location: locations.install_dir.clone(),
        display_icon: locations.gui_exe(),
        uninstall_command: format!("{setup} {}", flags::UNINSTALL),
        quiet_uninstall_command: format!("{setup} {} {}", flags::UNINSTALL, flags::SILENT),
        homepage: HOMEPAGE.to_owned(),
        estimated_size_kb: u32::try_from(size_kb).unwrap_or(u32::MAX),
        install_date: yyyymmdd(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
        ),
    }
}

/// `YYYYMMDD` (UTC) for a Unix timestamp.
fn yyyymmdd(unix_seconds: u64) -> String {
    // Howard Hinnant's civil-from-days algorithm.
    let days = (unix_seconds / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}{month:02}{day:02}")
}

// ------------------------------------------------------------------ uninstall

#[derive(Debug, Default)]
pub struct UninstallReport {
    /// Everything that could not be removed, with the reason.
    pub failures: Vec<(PathBuf, String)>,
}

impl UninstallReport {
    pub fn is_complete(&self) -> bool {
        self.failures.is_empty()
    }
}

fn installed_names(dir: &Path) -> Vec<String> {
    let listed: Vec<String> = fs::read_to_string(dir.join(MANIFEST))
        .map(|text| {
            text.lines()
                .map(str::trim)
                .filter(|name| !name.is_empty() && check_name(name).is_ok())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if listed.is_empty() {
        [GUI_EXE, CLI_EXE, SETUP_EXE].map(str::to_owned).to_vec()
    } else {
        listed
    }
}

/// Removes shortcuts, program files and the uninstall entry.
///
/// Only files the installation recorded are deleted; the install folder itself goes away
/// when nothing else is left in it. The uninstall entry stays when something could not be
/// removed, so the user can try again from "Installed apps".
///
/// The running program must not be one of the installed files; the setup runs this from a
/// temporary copy of itself.
pub fn uninstall(locations: &Locations, registry_key: &str) -> UninstallReport {
    let mut report = UninstallReport::default();
    let mut fail =
        |path: &Path, e: io::Error| report.failures.push((path.to_owned(), e.to_string()));

    for link in [Some(locations.start_menu_link()), locations.desktop_link()]
        .into_iter()
        .flatten()
    {
        if let Err(e) = remove_file(&link) {
            fail(&link, e);
        }
    }
    remove_empty_dir(&locations.start_menu_dir);

    let dir = &locations.install_dir;
    for name in installed_names(dir) {
        for candidate in [name.clone(), format!("{name}.old"), format!("{name}.new")] {
            let path = dir.join(candidate);
            if let Err(e) = remove_file(&path) {
                fail(&path, e);
            }
        }
    }
    if report.failures.is_empty() {
        let _ = remove_file(&dir.join(MANIFEST));
        remove_empty_dir(dir);
        if let Err(e) = registry::remove(registry_key) {
            report
                .failures
                .push((PathBuf::from(registry_key), e.to_string()));
        }
    }
    report
}

fn remove_empty_dir(dir: &Path) {
    // Fails (and that is fine) when the folder still holds something.
    let _ = fs::remove_dir(dir);
}

/// The folder of the current installation, if one is registered and still has the program.
pub fn installed_dir(registry_key: &str) -> Option<PathBuf> {
    registry::install_location(registry_key).filter(|dir| dir.join(GUI_EXE).is_file())
}

/// Starts the installed suite.
pub fn launch_gui(locations: &Locations) -> io::Result<Child> {
    Command::new(locations.gui_exe())
        .current_dir(&locations.install_dir)
        .spawn()
}

/// Starts `setup` as the in-place updater, waiting for process `pid` to quit first.
pub fn spawn_update(setup: &Path, pid: u32, restart: bool) -> io::Result<Child> {
    let mut command = Command::new(setup);
    command.args([flags::UPDATE, flags::WAIT_PID, &pid.to_string()]);
    if restart {
        command.arg(flags::RESTART);
    }
    command.spawn()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch {
        _root: tempfile::TempDir,
        locations: Locations,
        setup: PathBuf,
        key: String,
    }

    fn scratch(name: &str) -> Scratch {
        let root = tempfile::tempdir().unwrap();
        let locations = Locations {
            install_dir: root.path().join("Programs").join(PRODUCT),
            start_menu_dir: root.path().join("Start").join(PRODUCT),
            desktop_dir: Some(root.path().join("Desktop")),
        };
        fs::create_dir_all(locations.desktop_dir.as_ref().unwrap()).unwrap();
        let setup = root.path().join("download").join("em4-aio-suite-setup.exe");
        fs::create_dir_all(setup.parent().unwrap()).unwrap();
        fs::write(&setup, b"SETUP-BINARY").unwrap();
        Scratch {
            key: format!(r"Software\em4-aio-suite-test-{}-{name}", std::process::id()),
            _root: root,
            locations,
            setup,
        }
    }

    fn payload(version: &str) -> Vec<PayloadFile> {
        [GUI_EXE, CLI_EXE, "LICENSE"]
            .iter()
            .map(|name| PayloadFile {
                name: (*name).to_owned(),
                data: format!("{name} {version}").into_bytes(),
            })
            .collect()
    }

    fn do_install(s: &Scratch, version: &str, desktop: bool) -> Installed {
        let options = InstallOptions {
            version,
            desktop_shortcut: desktop,
            keep_shortcuts: false,
            registry_key: &s.key,
        };
        install(
            &payload(version),
            &s.setup,
            &s.locations,
            &options,
            &mut |_, _| {},
        )
        .unwrap()
    }

    fn cleanup(s: &Scratch) {
        let _ = registry::remove(&s.key);
    }

    #[test]
    fn dates_are_formatted_from_unix_time() {
        assert_eq!(yyyymmdd(0), "19700101");
        assert_eq!(yyyymmdd(951_782_400), "20000229"); // leap day
        assert_eq!(yyyymmdd(1_797_379_200), "20261216");
    }

    #[test]
    fn install_creates_everything() {
        let s = scratch("install");
        let mut seen = Vec::new();
        let options = InstallOptions {
            version: "1.0.0",
            desktop_shortcut: true,
            keep_shortcuts: false,
            registry_key: &s.key,
        };
        let result = install(
            &payload("1.0.0"),
            &s.setup,
            &s.locations,
            &options,
            &mut |done, total| seen.push((done, total)),
        )
        .unwrap();
        assert!(result.warnings.is_empty(), "{:?}", result.warnings);

        let dir = &s.locations.install_dir;
        assert_eq!(fs::read(dir.join(GUI_EXE)).unwrap(), b"em4-suite.exe 1.0.0");
        assert_eq!(fs::read(dir.join(SETUP_EXE)).unwrap(), b"SETUP-BINARY");
        assert!(s.locations.start_menu_link().is_file());
        assert!(s.locations.desktop_link().unwrap().is_file());
        assert_eq!(installed_dir_in(&s), Some(dir.clone()));
        assert_eq!(seen.last(), Some(&(step_count(3), step_count(3))));
        assert!(
            seen.windows(2).all(|w| w[0].0 < w[1].0),
            "monotonic progress"
        );
        cleanup(&s);
    }

    fn installed_dir_in(s: &Scratch) -> Option<PathBuf> {
        installed_dir(&s.key)
    }

    #[test]
    fn desktop_shortcut_is_optional() {
        let s = scratch("nodesk");
        do_install(&s, "1.0.0", false);
        assert!(s.locations.start_menu_link().is_file());
        assert!(!s.locations.desktop_link().unwrap().exists());
        cleanup(&s);
    }

    #[test]
    fn an_update_leaves_existing_shortcuts_alone() {
        let s = scratch("keeplinks");
        do_install(&s, "1.0.0", true);
        let start_menu = s.locations.start_menu_link();
        fs::write(&start_menu, b"user edited").unwrap();

        let options = InstallOptions {
            version: "1.0.1",
            desktop_shortcut: true,
            keep_shortcuts: true,
            registry_key: &s.key,
        };
        install(
            &payload("1.0.1"),
            &s.setup,
            &s.locations,
            &options,
            &mut |_, _| {},
        )
        .unwrap();
        assert_eq!(fs::read(&start_menu).unwrap(), b"user edited");

        fs::remove_file(&start_menu).unwrap();
        install(
            &payload("1.0.1"),
            &s.setup,
            &s.locations,
            &options,
            &mut |_, _| {},
        )
        .unwrap();
        assert!(start_menu.is_file(), "a missing shortcut is created again");
        cleanup(&s);
    }

    #[test]
    fn installing_again_updates_in_place() {
        let s = scratch("update");
        do_install(&s, "1.0.0", false);
        do_install(&s, "2.0.0", false);
        let dir = &s.locations.install_dir;
        assert_eq!(fs::read(dir.join(GUI_EXE)).unwrap(), b"em4-suite.exe 2.0.0");
        assert!(
            fs::read_dir(dir)
                .unwrap()
                .flatten()
                .all(|e| !e.file_name().to_string_lossy().ends_with(".old")),
            "no leftovers"
        );
        cleanup(&s);
    }

    #[test]
    fn running_the_setup_from_the_install_folder_does_not_copy_it_onto_itself() {
        let s = scratch("self");
        do_install(&s, "1.0.0", false);
        let options = InstallOptions {
            version: "1.0.1",
            desktop_shortcut: false,
            keep_shortcuts: false,
            registry_key: &s.key,
        };
        install(
            &payload("1.0.1"),
            &s.locations.setup_exe(),
            &s.locations,
            &options,
            &mut |_, _| {},
        )
        .unwrap();
        assert_eq!(fs::read(s.locations.setup_exe()).unwrap(), b"SETUP-BINARY");
        cleanup(&s);
    }

    #[test]
    fn uninstall_removes_only_what_was_installed() {
        let s = scratch("uninstall");
        do_install(&s, "1.0.0", true);
        let foreign = s.locations.install_dir.join("my-notes.txt");
        fs::write(&foreign, b"keep me").unwrap();

        let report = uninstall(&s.locations, &s.key);
        assert!(report.is_complete(), "{:?}", report.failures);
        assert!(foreign.exists(), "foreign file survives");
        assert!(!s.locations.gui_exe().exists());
        assert!(!s.locations.start_menu_link().exists());
        assert!(!s.locations.start_menu_dir.exists());
        assert!(!s.locations.desktop_link().unwrap().exists());
        assert_eq!(installed_dir_in(&s), None);
        assert!(s.locations.install_dir.exists(), "non-empty folder stays");

        fs::remove_file(foreign).unwrap();
        do_install(&s, "1.0.0", false);
        assert!(uninstall(&s.locations, &s.key).is_complete());
        assert!(!s.locations.install_dir.exists(), "empty folder goes away");
        cleanup(&s);
    }

    #[cfg(windows)]
    #[test]
    fn uninstall_keeps_the_entry_when_a_file_is_locked() {
        use std::os::windows::fs::OpenOptionsExt;
        let s = scratch("locked");
        do_install(&s, "1.0.0", false);
        let _held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(s.locations.gui_exe())
            .unwrap();

        let report = uninstall(&s.locations, &s.key);
        assert!(!report.is_complete());
        assert!(report.failures.iter().any(|(p, _)| p.ends_with(GUI_EXE)));
        assert!(installed_dir_in(&s).is_some(), "entry stays for a retry");

        drop(_held);
        assert!(uninstall(&s.locations, &s.key).is_complete());
        cleanup(&s);
    }

    #[test]
    fn uninstall_without_a_manifest_falls_back_to_the_known_names() {
        let s = scratch("nomanifest");
        do_install(&s, "1.0.0", false);
        fs::remove_file(s.locations.install_dir.join(MANIFEST)).unwrap();
        assert!(uninstall(&s.locations, &s.key).is_complete());
        assert!(!s.locations.gui_exe().exists());
        cleanup(&s);
    }

    #[test]
    fn a_manifest_cannot_point_outside_the_folder() {
        let s = scratch("evil");
        do_install(&s, "1.0.0", false);
        let outside = s
            .locations
            .install_dir
            .parent()
            .unwrap()
            .join("outside.txt");
        fs::write(&outside, b"precious").unwrap();
        fs::write(
            s.locations.install_dir.join(MANIFEST),
            format!("..\\outside.txt\r\n{GUI_EXE}\r\n"),
        )
        .unwrap();
        uninstall(&s.locations, &s.key);
        assert!(outside.exists());
        cleanup(&s);
    }

    #[test]
    fn invalid_payload_names_stop_the_install_before_anything_is_written() {
        let s = scratch("badname");
        let files = vec![PayloadFile {
            name: "..\\evil.exe".into(),
            data: vec![1],
        }];
        let options = InstallOptions {
            version: "1",
            desktop_shortcut: false,
            keep_shortcuts: false,
            registry_key: &s.key,
        };
        assert!(matches!(
            install(&files, &s.setup, &s.locations, &options, &mut |_, _| {}),
            Err(Error::BadPayloadName(_))
        ));
        assert!(!s.locations.install_dir.exists());
        cleanup(&s);
    }
}
