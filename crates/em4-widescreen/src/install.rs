//! Transactional installation and uninstallation of the embedded plugin DLL.
//!
//! The same DLL is installed in one of two ways (see [`Mode`]):
//! as `dinput8.dll` (proxy mode) when the game folder has no foreign
//! `dinput8.dll`, otherwise as `scripts/em4-widescreen.asi` for the existing ASI loader.

use std::fs;
use std::path::{Path, PathBuf};

use em4_core::GameInstall;
use sha2::{Digest, Sha256};

use crate::manifest::{self, Manifest};
use crate::{Error, InstallReport, Mode, UninstallReport, ini};

/// Paths relative to the game folder, `/`-separated.
pub const LOADER: &str = "dinput8.dll";
pub const ASI: &str = "scripts/em4-widescreen.asi";
pub const INI: &str = "scripts/Emergency4.WidescreenFix.ini";
pub const LOG: &str = "scripts/Emergency4.WidescreenFix.log";
/// The plugin of the original Emergency 4 Widescreen Fix; two patches must not run together.
const UPSTREAM_ASI: &str = "scripts/Emergency4.WidescreenFix.asi";

/// The plugin DLL, built from the `em4-asi` crate by `build.rs`.
pub const PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/em4_asi.dll"));

const FOREIGN_LOADER_WARNING: &str = "A dinput8.dll that was not installed by this suite already exists in the game folder \
and was left untouched. The plugin was installed as scripts/em4-widescreen.asi and only works \
if that dinput8.dll is an ASI loader that loads scripts/*.asi files.";
const UPSTREAM_WARNING: &str = "scripts/Emergency4.WidescreenFix.asi (the original widescreen fix) is installed too. \
Remove it, otherwise both plugins patch the game.";

/// Absolute path of a game-relative file.
pub fn game_path(game: &GameInstall, rel: &str) -> PathBuf {
    game.root().join(rel)
}

fn io_err(path: &Path) -> impl FnOnce(std::io::Error) -> Error + '_ {
    |source| Error::Io {
        path: path.to_owned(),
        source,
    }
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

/// True if `dinput8.dll` exists and is byte-identical to the one this suite installed.
pub fn loader_is_ours(game: &GameInstall) -> bool {
    let Some(hash) = manifest::read(game).and_then(|m| m.loader_sha256) else {
        return false;
    };
    fs::read(game_path(game, LOADER)).is_ok_and(|b| sha256_hex(&b) == hash)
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
// Install
// ---------------------------------------------------------------------------

/// Installs `payload` (normally [`PAYLOAD`]) into the game folder.
///
/// * No `dinput8.dll`, or ours: install it as `dinput8.dll` and drop a stale `.asi`.
/// * Foreign `dinput8.dll`: leave it alone, install as `scripts/em4-widescreen.asi`.
/// * The INI is written only if absent, so user settings survive reinstalls.
pub fn install_payload(game: &GameInstall, payload: &[u8]) -> Result<InstallReport, Error> {
    if !payload.starts_with(b"MZ") {
        return Err(Error::PayloadMissing);
    }
    let scripts = game.scripts_dir();
    fs::create_dir_all(&scripts).map_err(io_err(&scripts))?;

    let proxy = !game_path(game, LOADER).exists() || loader_is_ours(game);
    let mut ops: Vec<Op> = Vec::new();
    let mut report = InstallReport::default();
    let mut installed_files = Vec::new();

    if proxy {
        ops.push(Op::write(game_path(game, LOADER), payload));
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

    let manifest = Manifest {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        loader_sha256: proxy.then(|| sha256_hex(payload)),
        files: installed_files.into_iter().map(str::to_owned).collect(),
    };
    apply_ops(&ops, || manifest::write(game, &manifest))?;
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

/// Applies all `ops` as one unit, then runs `finish`.
///
/// New files are first written to temp files; old files are moved aside and the
/// new ones renamed into place. If anything (including `finish`) fails, the
/// previous state is restored as far as possible.
fn apply_ops(ops: &[Op], finish: impl FnOnce() -> Result<(), Error>) -> Result<(), Error> {
    let mut steps: Vec<Step> = Vec::new();
    let result = stage_all(ops, &mut steps)
        .and_then(|()| swap_all(&mut steps))
        .and_then(|()| finish());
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

fn stage_all(ops: &[Op], steps: &mut Vec<Step>) -> Result<(), Error> {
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
            fs::write(tmp, data).map_err(io_err(tmp))?;
        }
    }
    Ok(())
}

fn swap_all(steps: &mut [Step]) -> Result<(), Error> {
    for step in steps {
        if step.dest.exists() {
            let _ = fs::remove_file(&step.backup);
            fs::rename(&step.dest, &step.backup).map_err(io_err(&step.dest))?;
            step.backed_up = true;
        }
        if let Some(tmp) = &step.tmp {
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

/// Removes the plugin files; `dinput8.dll` only if it is still the one we installed.
pub fn uninstall(game: &GameInstall) -> Result<UninstallReport, Error> {
    let mut report = UninstallReport::default();
    let ours = loader_is_ours(game);
    let manifest_rel = format!("scripts/{}", manifest::FILE_NAME);

    let mut targets = vec![ASI, INI, LOG];
    if ours {
        targets.insert(0, LOADER);
    }
    targets.push(&manifest_rel);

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

    fn leftovers(game: &GameInstall) -> Vec<String> {
        let mut names = Vec::new();
        for dir in [game.root().to_owned(), game.scripts_dir()] {
            for e in fs::read_dir(dir).into_iter().flatten().flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if n.ends_with(".em4.tmp") || n.ends_with(".em4.bak") {
                    names.push(n);
                }
            }
        }
        names
    }

    /// Makes the next manifest write fail (its path becomes a directory).
    fn break_manifest(game: &GameInstall) {
        let path = manifest::path(game);
        let _ = fs::remove_file(&path);
        fs::create_dir(&path).unwrap();
    }

    #[test]
    fn embedded_payload_is_a_32_bit_dll() {
        let p = PAYLOAD;
        assert!(p.len() > 1024, "payload suspiciously small: {}", p.len());
        assert_eq!(&p[..2], b"MZ");
        let u16_at = |o: usize| u16::from_le_bytes([p[o], p[o + 1]]);
        let pe = u32::from_le_bytes([p[0x3c], p[0x3d], p[0x3e], p[0x3f]]) as usize;
        assert_eq!(&p[pe..pe + 4], b"PE\0\0");
        assert_eq!(u16_at(pe + 4), 0x014C, "machine must be i386");
        assert_ne!(u16_at(pe + 22) & 0x2000, 0, "IMAGE_FILE_DLL flag");
        assert_eq!(u16_at(pe + 24), 0x010B, "PE32 (not PE32+) optional header");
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
        assert_eq!(m.loader_sha256.unwrap(), sha256_hex(P1));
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
        assert_eq!(m.loader_sha256, None);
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
        assert_eq!(manifest::read(&game).unwrap().files, [LOADER, INI]);
        assert!(leftovers(&game).is_empty());

        // And again with identical content: idempotent.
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

        // The user removes their own loader; the next install becomes the proxy.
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
        fs::write(game_path(&game, LOG), b"log").unwrap();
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

    #[test]
    fn failed_install_restores_previous_files() {
        let (_d, game) = game();
        install_payload(&game, P1).unwrap();
        // Loader is not ours any more (manifest unreadable) -> ASI mode; manifest write fails.
        break_manifest(&game);
        fs::write(game_path(&game, LOADER), b"previous loader").unwrap();
        fs::write(game_path(&game, ASI), b"previous asi").unwrap();

        let err = install_payload(&game, P2).unwrap_err();
        assert!(matches!(err, Error::Io { .. }), "{err}");
        assert_eq!(read(&game, ASI), b"previous asi");
        assert_eq!(read(&game, LOADER), b"previous loader");
        assert!(leftovers(&game).is_empty());
    }

    #[test]
    fn failed_proxy_install_restores_stale_asi_and_loader() {
        let (_d, game) = game();
        install_payload(&game, P1).unwrap();
        // Proxy mode again (loader ours), a stale asi exists, then the manifest write fails.
        fs::write(game_path(&game, ASI), b"stale asi").unwrap();
        let manifest_text = fs::read(manifest::path(&game)).unwrap();
        // Make the manifest unwritable *after* the loader check by replacing the file
        // with a directory only for the write: simulate by locking the temp name.
        fs::create_dir(sibling(&manifest::path(&game), ".em4.tmp")).unwrap();

        assert!(install_payload(&game, P2).is_err());
        assert_eq!(read(&game, LOADER), P1, "new loader rolled back");
        assert_eq!(read(&game, ASI), b"stale asi", "removal rolled back");
        assert_eq!(fs::read(manifest::path(&game)).unwrap(), manifest_text);
        assert!(!sibling(&game_path(&game, LOADER), ".em4.tmp").exists());
    }
}
