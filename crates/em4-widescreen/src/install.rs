//! Transactional installation and uninstallation of the embedded plugin DLL.
//!
//! The same DLL is installed in one of two ways (see [`Mode`]):
//! as `dinput8.dll` (proxy mode) when the game folder has no foreign
//! `dinput8.dll`, otherwise as `scripts/em4-widescreen.asi` for the existing ASI loader.
//! The plugin's own files are `scripts/em4-widescreen.ini` and `.log` in both modes;
//! the upstream fix's `Emergency4.WidescreenFix.*` files are never touched.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use em4_core::GameInstall;
use sha2::{Digest, Sha256};

use crate::manifest::{self, Manifest};
use crate::{Error, InstallReport, Mode, UninstallReport, ini};

/// Paths relative to the game folder, `/`-separated.
pub const LOADER: &str = "dinput8.dll";
pub const ASI: &str = "scripts/em4-widescreen.asi";
pub const INI: &str = "scripts/em4-widescreen.ini";
pub const LOG: &str = "scripts/em4-widescreen.log";
/// The plugin of the original Emergency 4 Widescreen Fix; two patches must not run together.
const UPSTREAM_ASI: &str = "scripts/Emergency4.WidescreenFix.asi";

/// The plugin DLL, built from the `em4-asi` crate by `build.rs`.
pub const PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/em4_asi.dll"));

const FOREIGN_LOADER_WARNING: &str = "A dinput8.dll that was not installed by this suite already exists in the game folder \
and was left untouched. The plugin was installed as scripts/em4-widescreen.asi and only works \
if that dinput8.dll is an ASI loader that loads scripts/*.asi files.";
const UPSTREAM_WARNING: &str = "scripts/Emergency4.WidescreenFix.asi (the original widescreen fix) is installed too. \
Remove it, otherwise both plugins patch the game.";

/// Called before every filesystem change of a transaction; an error aborts it
/// (used by tests to inject failures at every step).
type Hook<'a> = &'a mut dyn FnMut() -> io::Result<()>;

/// Absolute path of a game-relative file.
pub fn game_path(game: &GameInstall, rel: &str) -> PathBuf {
    game.root().join(rel)
}

/// An I/O error for `path`. Sharing/access violations get a hint, because the
/// usual cause is a running game that has the plugin loaded.
fn file_err(path: &Path, source: io::Error) -> Error {
    const ACCESS_DENIED: i32 = 5;
    const SHARING_VIOLATION: i32 = 32;
    const LOCK_VIOLATION: i32 = 33;
    let locked = matches!(
        source.raw_os_error(),
        Some(ACCESS_DENIED | SHARING_VIOLATION | LOCK_VIOLATION)
    );
    let source = if locked {
        io::Error::new(
            source.kind(),
            format!("{source} - the file is in use or protected; close Emergency 4 and try again"),
        )
    } else {
        source
    };
    Error::Io {
        path: path.to_owned(),
        source,
    }
}

fn io_err(path: &Path) -> impl FnOnce(io::Error) -> Error + '_ {
    move |source| file_err(path, source)
}

/// Lowercase hex SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// ---------------------------------------------------------------------------
// State queries
// ---------------------------------------------------------------------------

/// True if `dinput8.dll` exists and is byte-identical to a loader this suite installed.
pub fn loader_is_ours(game: &GameInstall) -> bool {
    let Some(manifest) = manifest::read(game) else {
        return false;
    };
    fs::read(game_path(game, LOADER)).is_ok_and(|b| manifest.owns_loader(&sha256_hex(&b)))
}

/// How the plugin is currently installed, if at all.
pub fn current_mode(game: &GameInstall) -> Option<Mode> {
    if loader_is_ours(game) {
        Some(Mode::Proxy)
    } else if game_path(game, ASI).is_file() {
        Some(Mode::Asi)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Crash leftovers and lock checks
// ---------------------------------------------------------------------------

/// Files this module swaps; the leftovers of an interrupted run live next to them.
fn managed_paths(game: &GameInstall) -> [PathBuf; 4] {
    [
        game_path(game, LOADER),
        game_path(game, ASI),
        game_path(game, INI),
        manifest::path(game),
    ]
}

/// Cleans up after an interrupted run: temp files are deleted; a backup whose
/// original is gone is moved back, any other backup is deleted.
fn recover_stale(game: &GameInstall) {
    for path in managed_paths(game) {
        let _ = fs::remove_file(sibling(&path, ".em4.tmp"));
        let backup = sibling(&path, ".em4.bak");
        if !backup.exists() {
            continue;
        }
        if path.exists() {
            let _ = fs::remove_file(&backup);
        } else {
            let _ = fs::rename(&backup, &path);
        }
    }
}

/// Fails early if `path` exists but cannot be opened for writing (or is not a file), which is what a
/// DLL loaded by a running game looks like. Nothing is modified.
fn ensure_unlocked(path: &Path) -> Result<(), Error> {
    if !path.exists() {
        return Ok(());
    }
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .map(drop)
        .map_err(io_err(path))
}

// ---------------------------------------------------------------------------
// Install
// ---------------------------------------------------------------------------

/// Installs `payload` (normally [`PAYLOAD`]) into the game folder.
///
/// * No `dinput8.dll`, or ours: install it as `dinput8.dll` and drop a stale `.asi`.
/// * Foreign `dinput8.dll`: leave it alone, install as `scripts/em4-widescreen.asi`.
/// * The INI is written only if absent, so user settings survive reinstalls.
pub fn install_payload(game: &GameInstall, payload: &[u8]) -> Result<InstallReport, Error> {
    install_payload_hooked(game, payload, &mut || Ok(()))
}

fn install_payload_hooked(
    game: &GameInstall,
    payload: &[u8],
    hook: Hook,
) -> Result<InstallReport, Error> {
    if !payload.starts_with(b"MZ") {
        return Err(Error::PayloadMissing);
    }
    let scripts = game.scripts_dir();
    fs::create_dir_all(&scripts).map_err(io_err(&scripts))?;
    recover_stale(game);

    let loader = game_path(game, LOADER);
    let current_hash = fs::read(&loader).ok().map(|b| sha256_hex(&b));
    let ours = loader_is_ours(game);
    let proxy = !loader.exists() || ours;
    let new_hash = sha256_hex(payload);

    let mut ops: Vec<Op> = Vec::new();
    let mut report = InstallReport::default();
    let mut installed_files = Vec::new();

    if proxy {
        ops.push(Op::write(loader, payload));
        report.files.push(PathBuf::from(LOADER));
        installed_files.push(LOADER);
        if game_path(game, ASI).exists() {
            ops.push(Op::remove(game_path(game, ASI)));
        }
    } else {
        ops.push(Op::write(game_path(game, ASI), payload));
        report.files.push(PathBuf::from(ASI));
        installed_files.push(ASI);
        report.warnings.push(FOREIGN_LOADER_WARNING.to_owned());
    }
    if !game_path(game, INI).exists() {
        ops.push(Op::write(game_path(game, INI), ini::TEMPLATE.as_bytes()));
        report.files.push(PathBuf::from(INI));
    }
    installed_files.push(INI);
    if game_path(game, UPSTREAM_ASI).exists() {
        report.warnings.push(UPSTREAM_WARNING.to_owned());
    }

    let final_manifest = Manifest {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        loader_sha256: if proxy {
            vec![new_hash.clone()]
        } else {
            Vec::new()
        },
        files: installed_files.into_iter().map(str::to_owned).collect(),
    };
    // While the loader is being swapped the manifest vouches for both the old and
    // the new file, so an interruption can never make our own loader look foreign.
    let mut interim = final_manifest.clone();
    if let Some(old) = current_hash.filter(|_| ours && proxy) {
        if old != new_hash {
            interim.loader_sha256.insert(0, old);
        }
    }
    let interim_bytes = interim.serialize().into_bytes();
    // The manifest goes first: it is swapped in before any file it describes.
    ops.insert(0, Op::write(manifest::path(game), &interim_bytes));

    apply_ops(&ops, || manifest::write(game, &final_manifest), hook)?;
    Ok(report)
}

/// One change to the game folder: write `data` to `dest`, or remove `dest` if `None`.
struct Op<'a> {
    dest: PathBuf,
    data: Option<&'a [u8]>,
}

impl<'a> Op<'a> {
    fn write(dest: PathBuf, data: &'a [u8]) -> Self {
        Self {
            dest,
            data: Some(data),
        }
    }

    fn remove(dest: PathBuf) -> Self {
        Self { dest, data: None }
    }
}

/// An [`Op`] in progress: new content in `tmp`, the old file moved to `backup`.
struct Step {
    dest: PathBuf,
    tmp: Option<PathBuf>,
    backup: PathBuf,
    backed_up: bool,
    placed: bool,
}

/// `<path><suffix>` next to `path`.
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

/// Runs the hook; its error is reported against `path`.
fn tick(hook: &mut dyn FnMut() -> io::Result<()>, path: &Path) -> Result<(), Error> {
    hook().map_err(io_err(path))
}

/// Applies all `ops` as one unit, then runs `finish`.
///
/// Locked files are detected before anything changes. New files are first written
/// to temp files; old files are moved aside and the new ones renamed into place.
/// If anything (including `finish`) fails, the previous state is restored.
fn apply_ops(
    ops: &[Op],
    finish: impl FnOnce() -> Result<(), Error>,
    hook: Hook,
) -> Result<(), Error> {
    for op in ops {
        ensure_unlocked(&op.dest)?;
    }
    let mut steps: Vec<Step> = Vec::new();
    let result = stage_all(ops, &mut steps, hook)
        .and_then(|()| swap_all(&mut steps, hook))
        .and_then(|()| {
            tick(hook, &ops[0].dest)?;
            finish()
        });
    match result {
        Ok(()) => {
            for step in &steps {
                let _ = fs::remove_file(&step.backup);
            }
            Ok(())
        }
        Err(e) => {
            rollback(&steps);
            Err(e)
        }
    }
}

fn stage_all(ops: &[Op], steps: &mut Vec<Step>, hook: Hook) -> Result<(), Error> {
    for op in ops {
        steps.push(Step {
            dest: op.dest.clone(),
            tmp: op.data.map(|_| sibling(&op.dest, ".em4.tmp")),
            backup: sibling(&op.dest, ".em4.bak"),
            backed_up: false,
            placed: false,
        });
        // The step is registered first so a failed write still gets cleaned up.
        if let (Some(data), Some(Step { tmp: Some(tmp), .. })) = (op.data, steps.last()) {
            tick(hook, tmp)?;
            fs::write(tmp, data).map_err(io_err(tmp))?;
        }
    }
    Ok(())
}

fn swap_all(steps: &mut [Step], hook: Hook) -> Result<(), Error> {
    for step in steps {
        if step.dest.exists() {
            tick(hook, &step.dest)?;
            let _ = fs::remove_file(&step.backup);
            fs::rename(&step.dest, &step.backup).map_err(io_err(&step.dest))?;
            step.backed_up = true;
        }
        if let Some(tmp) = &step.tmp {
            tick(hook, &step.dest)?;
            fs::rename(tmp, &step.dest).map_err(io_err(&step.dest))?;
            step.placed = true;
        }
    }
    Ok(())
}

/// Best-effort undo of [`stage_all`]/[`swap_all`].
fn rollback(steps: &[Step]) {
    for step in steps.iter().rev() {
        if step.placed {
            let _ = fs::remove_file(&step.dest);
        }
        if step.backed_up {
            let _ = fs::rename(&step.backup, &step.dest);
        }
        if let Some(tmp) = &step.tmp {
            let _ = fs::remove_file(tmp);
        }
    }
}

// ---------------------------------------------------------------------------
// Uninstall
// ---------------------------------------------------------------------------

/// Removes the plugin files; `dinput8.dll` only if it is still one we installed.
///
/// Only files this suite owns are deleted: our `.asi`, `em4-widescreen.ini/.log`,
/// the manifest, and `dinput8.dll` if its hash is in the manifest.
pub fn uninstall(game: &GameInstall) -> Result<UninstallReport, Error> {
    let mut report = UninstallReport::default();
    recover_stale(game);
    let ours = loader_is_ours(game);
    let manifest_rel = format!("scripts/{}", manifest::FILE_NAME);

    let mut targets = vec![ASI, INI, LOG];
    if ours {
        targets.insert(0, LOADER);
    }
    targets.push(&manifest_rel);

    // Check every file first so a running game cannot leave a half-removed install.
    for rel in &targets {
        ensure_unlocked(&game_path(game, rel))?;
    }
    for rel in targets {
        let path = game_path(game, rel);
        if path.is_file() {
            fs::remove_file(&path).map_err(io_err(&path))?;
            report.removed.push(PathBuf::from(rel));
        }
    }
    if report.removed.is_empty() {
        return Err(Error::NotInstalled);
    }
    if !ours && game_path(game, LOADER).is_file() {
        report
            .warnings
            .push("dinput8.dll was not installed by this suite and was left in place.".to_owned());
    }
    // Only succeeds if the folder is empty; a non-empty one belongs to other plugins.
    let _ = fs::remove_dir(game.scripts_dir());
    Ok(report)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::BTreeMap;

    pub const P1: &[u8] = b"MZ-payload-one";
    pub const P2: &[u8] = b"MZ-payload-two";
    const FOREIGN: &[u8] = b"someone else's dinput8";

    pub fn game() -> (tempfile::TempDir, GameInstall) {
        let dir = tempfile::tempdir().unwrap();
        let game = GameInstall::from_root(dir.path());
        (dir, game)
    }

    fn read(game: &GameInstall, rel: &str) -> Vec<u8> {
        fs::read(game_path(game, rel)).unwrap()
    }

    fn exists(game: &GameInstall, rel: &str) -> bool {
        game_path(game, rel).exists()
    }

    /// Every file below the game folder with its content.
    fn snapshot(game: &GameInstall) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, out);
                } else {
                    out.insert(path.clone(), fs::read(&path).unwrap_or_default());
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(game.root(), &mut out);
        out
    }

    fn leftovers(game: &GameInstall) -> Vec<PathBuf> {
        snapshot(game)
            .into_keys()
            .filter(|p| {
                let n = p.to_string_lossy();
                n.ends_with(".em4.tmp") || n.ends_with(".em4.bak")
            })
            .collect()
    }

    /// Makes the manifest unwritable (its path becomes a directory).
    fn break_manifest(game: &GameInstall) {
        let path = manifest::path(game);
        let _ = fs::remove_file(&path);
        fs::create_dir(&path).unwrap();
    }

    #[test]
    fn embedded_payload_is_a_valid_plugin_dll() {
        crate::pe::check_plugin_dll(PAYLOAD).unwrap();
        assert!(PAYLOAD.len() > 1024);
    }

    #[test]
    fn fresh_install_is_proxy_mode() {
        let (_d, game) = game();
        let report = install_payload(&game, P1).unwrap();
        assert_eq!(report.files, [PathBuf::from(LOADER), PathBuf::from(INI)]);
        assert!(report.warnings.is_empty());
        assert_eq!(read(&game, LOADER), P1);
        assert!(!exists(&game, ASI));
        assert_eq!(read(&game, INI), ini::TEMPLATE.as_bytes());
        assert_eq!(current_mode(&game), Some(Mode::Proxy));

        let m = manifest::read(&game).unwrap();
        assert_eq!(m.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(m.loader_sha256, [sha256_hex(P1)]);
        assert_eq!(m.files, [LOADER, INI]);
        assert!(leftovers(&game).is_empty());
    }

    #[test]
    fn real_payload_installs() {
        let (_d, game) = game();
        install_payload(&game, PAYLOAD).unwrap();
        assert_eq!(read(&game, LOADER), PAYLOAD);
    }

    #[test]
    fn never_touches_upstream_files() {
        let (_d, game) = game();
        fs::create_dir_all(game.scripts_dir()).unwrap();
        for name in [
            "Emergency4.WidescreenFix.ini",
            "Emergency4.WidescreenFix.log",
        ] {
            fs::write(game.scripts_dir().join(name), b"upstream").unwrap();
        }
        install_payload(&game, P1).unwrap();
        write_log(&game);
        uninstall(&game).unwrap();
        for name in [
            "Emergency4.WidescreenFix.ini",
            "Emergency4.WidescreenFix.log",
        ] {
            assert_eq!(
                fs::read(game.scripts_dir().join(name)).unwrap(),
                b"upstream"
            );
        }
    }

    fn write_log(game: &GameInstall) {
        fs::write(game_path(game, LOG), b"log").unwrap();
    }

    #[test]
    fn foreign_loader_gets_asi_mode_and_is_never_touched() {
        let (_d, game) = game();
        fs::write(game.root().join(LOADER), FOREIGN).unwrap();
        let report = install_payload(&game, P1).unwrap();
        assert_eq!(report.files, [PathBuf::from(ASI), PathBuf::from(INI)]);
        assert_eq!(report.warnings.len(), 1);
        assert!(report.warnings[0].contains("ASI loader"));
        assert_eq!(read(&game, LOADER), FOREIGN);
        assert_eq!(read(&game, ASI), P1);
        assert_eq!(current_mode(&game), Some(Mode::Asi));
        assert!(!loader_is_ours(&game));
        let m = manifest::read(&game).unwrap();
        assert!(m.loader_sha256.is_empty());
        assert_eq!(m.files, [ASI, INI]);
    }

    #[test]
    fn reinstall_updates_payload_and_keeps_user_ini() {
        let (_d, game) = game();
        install_payload(&game, P1).unwrap();
        fs::write(game_path(&game, INI), b"[MAIN]\nResX = 1\n").unwrap();

        let report = install_payload(&game, P2).unwrap();
        assert_eq!(report.files, [PathBuf::from(LOADER)]);
        assert_eq!(read(&game, LOADER), P2);
        assert_eq!(read(&game, INI), b"[MAIN]\nResX = 1\n");
        assert!(loader_is_ours(&game), "still ours after update");
        let m = manifest::read(&game).unwrap();
        assert_eq!(
            m.loader_sha256,
            [sha256_hex(P2)],
            "only the new hash remains"
        );
        assert!(leftovers(&game).is_empty());

        install_payload(&game, P2).unwrap();
        assert_eq!(read(&game, LOADER), P2);
    }

    #[test]
    fn missing_ini_is_restored() {
        let (_d, game) = game();
        install_payload(&game, P1).unwrap();
        fs::remove_file(game_path(&game, INI)).unwrap();
        install_payload(&game, P1).unwrap();
        assert_eq!(read(&game, INI), ini::TEMPLATE.as_bytes());
    }

    #[test]
    fn switching_asi_to_proxy_removes_the_stale_asi() {
        let (_d, game) = game();
        fs::write(game.root().join(LOADER), FOREIGN).unwrap();
        install_payload(&game, P1).unwrap();
        assert!(exists(&game, ASI));

        fs::remove_file(game.root().join(LOADER)).unwrap();
        let report = install_payload(&game, P1).unwrap();
        assert!(report.warnings.is_empty());
        assert_eq!(read(&game, LOADER), P1);
        assert!(!exists(&game, ASI), "never both active");
        assert_eq!(current_mode(&game), Some(Mode::Proxy));
        assert!(leftovers(&game).is_empty());
    }

    #[test]
    fn switching_proxy_to_asi_when_the_loader_was_replaced() {
        let (_d, game) = game();
        install_payload(&game, P1).unwrap();
        fs::write(game_path(&game, LOADER), FOREIGN).unwrap();
        assert!(!loader_is_ours(&game));

        install_payload(&game, P2).unwrap();
        assert_eq!(read(&game, LOADER), FOREIGN);
        assert_eq!(read(&game, ASI), P2);
        assert_eq!(current_mode(&game), Some(Mode::Asi));
    }

    #[test]
    fn rejects_payload_that_is_not_an_executable() {
        let (_d, game) = game();
        assert!(matches!(
            install_payload(&game, b""),
            Err(Error::PayloadMissing)
        ));
        assert!(matches!(
            install_payload(&game, b"hello"),
            Err(Error::PayloadMissing)
        ));
        assert!(!game.scripts_dir().exists());
    }

    #[test]
    fn warns_about_the_original_plugin() {
        let (_d, game) = game();
        fs::create_dir_all(game.scripts_dir()).unwrap();
        fs::write(game_path(&game, UPSTREAM_ASI), b"x").unwrap();
        let report = install_payload(&game, P1).unwrap();
        assert_eq!(report.warnings.len(), 1);
        assert!(report.warnings[0].contains("original"));
        assert!(exists(&game, UPSTREAM_ASI), "never deleted");
    }

    #[test]
    fn uninstall_proxy_removes_everything_ours() {
        let (_d, game) = game();
        install_payload(&game, P1).unwrap();
        write_log(&game);
        let un = uninstall(&game).unwrap();
        assert_eq!(un.removed.len(), 4, "{:?}", un.removed);
        assert!(un.warnings.is_empty());
        assert!(!exists(&game, LOADER));
        assert!(!game.scripts_dir().exists(), "empty scripts dir is removed");
        assert!(matches!(uninstall(&game), Err(Error::NotInstalled)));
    }

    #[test]
    fn uninstall_asi_mode_leaves_foreign_loader() {
        let (_d, game) = game();
        fs::write(game.root().join(LOADER), FOREIGN).unwrap();
        install_payload(&game, P1).unwrap();
        let un = uninstall(&game).unwrap();
        assert!(un.removed.contains(&PathBuf::from(ASI)));
        assert!(!un.removed.contains(&PathBuf::from(LOADER)));
        assert_eq!(un.warnings.len(), 1);
        assert_eq!(read(&game, LOADER), FOREIGN);
        assert!(!exists(&game, ASI) && !exists(&game, INI));
    }

    #[test]
    fn uninstall_keeps_a_loader_the_user_replaced() {
        let (_d, game) = game();
        install_payload(&game, P1).unwrap();
        fs::write(game_path(&game, LOADER), b"user replaced it").unwrap();
        let un = uninstall(&game).unwrap();
        assert!(!un.removed.contains(&PathBuf::from(LOADER)));
        assert_eq!(read(&game, LOADER), b"user replaced it");
    }

    #[test]
    fn uninstall_without_manifest_keeps_loader() {
        let (_d, game) = game();
        install_payload(&game, P1).unwrap();
        fs::remove_file(manifest::path(&game)).unwrap();
        uninstall(&game).unwrap();
        assert!(exists(&game, LOADER));
    }

    #[test]
    fn uninstall_of_unrelated_dinput8_is_not_installed() {
        let (_d, game) = game();
        fs::write(game.root().join(LOADER), FOREIGN).unwrap();
        assert!(matches!(uninstall(&game), Err(Error::NotInstalled)));
        assert_eq!(read(&game, LOADER), FOREIGN);
    }

    #[test]
    fn uninstall_keeps_scripts_dir_with_other_plugins() {
        let (_d, game) = game();
        install_payload(&game, P1).unwrap();
        fs::write(game.scripts_dir().join("Other.asi"), b"x").unwrap();
        uninstall(&game).unwrap();
        assert!(game.scripts_dir().join("Other.asi").exists());
    }

    // ----- failure injection ------------------------------------------------

    /// Runs `install_payload_hooked` with a failure injected at every step in turn;
    /// every failed run must leave the folder byte-identical to its start.
    fn sweep_failures(setup: impl Fn(&GameInstall), payload: &[u8]) -> usize {
        for fail_at in 0..100 {
            let (_d, game) = game();
            setup(&game);
            let before = snapshot(&game);
            let mut calls = 0;
            let result = install_payload_hooked(&game, payload, &mut || {
                calls += 1;
                if calls == fail_at + 1 {
                    Err(io::Error::other("injected"))
                } else {
                    Ok(())
                }
            });
            if result.is_ok() {
                assert!(calls <= fail_at, "hook point {fail_at} was never reached");
                assert!(leftovers(&game).is_empty());
                return fail_at;
            }
            assert_eq!(
                snapshot(&game),
                before,
                "state changed after failure at step {fail_at}"
            );
        }
        panic!("install never succeeded");
    }

    #[test]
    fn failure_at_any_step_restores_a_fresh_folder() {
        assert!(sweep_failures(|_| {}, P1) >= 4);
    }

    #[test]
    fn failure_at_any_step_restores_an_update_with_stale_asi() {
        let n = sweep_failures(
            |g| {
                install_payload(g, P1).unwrap();
                fs::write(game_path(g, ASI), b"stale asi").unwrap();
                fs::write(game_path(g, INI), b"[MAIN]\nResX = 1\n").unwrap();
            },
            P2,
        );
        assert!(n >= 4);
    }

    #[test]
    fn failure_at_any_step_restores_asi_mode_update() {
        let n = sweep_failures(
            |g| {
                fs::write(game_path(g, LOADER), FOREIGN).unwrap();
                install_payload(g, P1).unwrap();
            },
            P2,
        );
        assert!(n >= 3);
    }

    #[test]
    fn unwritable_manifest_fails_before_anything_changes() {
        let (_d, game) = game();
        install_payload(&game, P1).unwrap();
        break_manifest(&game);
        fs::write(game_path(&game, ASI), b"previous asi").unwrap();
        fs::write(game_path(&game, LOADER), b"previous loader").unwrap();
        let before = snapshot(&game);
        assert!(matches!(install_payload(&game, P2), Err(Error::Io { .. })));
        assert_eq!(snapshot(&game), before);
    }

    #[test]
    fn interrupted_update_never_makes_our_loader_foreign() {
        let (_d, game) = game();
        install_payload(&game, P1).unwrap();
        // Crash after the interim manifest was swapped in, before the loader was.
        let interim = Manifest {
            version: "x".into(),
            loader_sha256: vec![sha256_hex(P1), sha256_hex(P2)],
            files: vec![LOADER.into(), INI.into()],
        };
        fs::write(manifest::path(&game), interim.serialize()).unwrap();
        assert!(loader_is_ours(&game), "old loader still ours");
        // Crash after the loader was swapped, before the final manifest.
        fs::write(game_path(&game, LOADER), P2).unwrap();
        assert!(loader_is_ours(&game), "new loader already ours");
        assert_eq!(current_mode(&game), Some(Mode::Proxy));
        // The next install finishes the job.
        install_payload(&game, P2).unwrap();
        assert_eq!(
            manifest::read(&game).unwrap().loader_sha256,
            [sha256_hex(P2)]
        );
    }

    #[test]
    fn leftovers_of_a_crash_are_cleaned_up_by_the_next_install() {
        let (_d, game) = game();
        install_payload(&game, P1).unwrap();
        // Crash left: loader moved to .bak, a half-written tmp, and a stale .bak.
        fs::rename(
            game_path(&game, LOADER),
            sibling(&game_path(&game, LOADER), ".em4.bak"),
        )
        .unwrap();
        fs::write(sibling(&game_path(&game, LOADER), ".em4.tmp"), b"half").unwrap();
        fs::write(sibling(&game_path(&game, INI), ".em4.bak"), b"old ini").unwrap();

        install_payload(&game, P2).unwrap();
        assert_eq!(read(&game, LOADER), P2);
        assert!(leftovers(&game).is_empty(), "{:?}", leftovers(&game));
        assert_eq!(
            read(&game, INI),
            ini::TEMPLATE.as_bytes(),
            "present ini wins over stale bak"
        );
    }

    #[cfg(windows)]
    mod locked {
        use super::*;
        use std::os::windows::fs::OpenOptionsExt;

        /// Holds `path` open for reading only (no write/delete sharing), which is how
        /// a DLL loaded by a running process behaves: readable, but not replaceable.
        fn lock(path: &Path) -> fs::File {
            fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(path)
                .unwrap()
        }

        #[test]
        fn install_over_a_locked_loader_fails_cleanly() {
            let (_d, game) = game();
            install_payload(&game, P1).unwrap();
            let before = snapshot(&game);
            let held = lock(&game_path(&game, LOADER));
            let err = install_payload(&game, P2).unwrap_err();
            drop(held);
            assert!(matches!(err, Error::Io { .. }));
            assert!(err.to_string().contains("close Emergency 4"), "{err}");
            assert_eq!(snapshot(&game), before);
            assert!(leftovers(&game).is_empty());
            // And it works once the game is closed.
            install_payload(&game, P2).unwrap();
            assert_eq!(read(&game, LOADER), P2);
        }

        #[test]
        fn install_over_a_locked_asi_fails_cleanly() {
            let (_d, game) = game();
            fs::write(game_path(&game, LOADER), FOREIGN).unwrap();
            install_payload(&game, P1).unwrap();
            let before = snapshot(&game);
            let held = lock(&game_path(&game, ASI));
            let err = install_payload(&game, P2).unwrap_err();
            drop(held);
            assert!(err.to_string().contains("close Emergency 4"), "{err}");
            assert_eq!(snapshot(&game), before);
        }

        #[test]
        fn uninstall_with_a_locked_loader_removes_nothing() {
            let (_d, game) = game();
            install_payload(&game, P1).unwrap();
            let before = snapshot(&game);
            let held = lock(&game_path(&game, LOADER));
            let err = uninstall(&game).unwrap_err();
            drop(held);
            assert!(err.to_string().contains("close Emergency 4"), "{err}");
            assert_eq!(snapshot(&game), before);
        }
    }
}
