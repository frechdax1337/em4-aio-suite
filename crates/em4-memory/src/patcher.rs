//! File-level operations: inspect, patch, unpatch and restore.
//!
//! Every write goes through [`write_atomic`] (temp file + rename), so a crash
//! or a locked file can never leave a half-written executable behind.

use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::pe::{PeError, PeFormat, PeImage};

#[derive(Debug)]
pub enum Error {
    Io {
        path: PathBuf,
        source: io::Error,
    },
    InvalidPe {
        path: PathBuf,
        reason: PeError,
    },
    /// The image is not a 32-bit x86 executable, so there is nothing to patch.
    Not32BitX86(PathBuf),
    /// The executable is wrapped by Steam's copy protection, which rejects any header change.
    SteamStub(PathBuf),
    /// `restore` was asked for, but no backup file exists.
    NoBackup(PathBuf),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::InvalidPe { path, reason } => write!(f, "{}: {reason}", path.display()),
            Self::SteamStub(path) => {
                write!(
                    f,
                    "{}: Steam-protected executable, cannot be patched",
                    path.display()
                )
            }
            Self::Not32BitX86(path) => {
                write!(f, "{}: not a 32-bit x86 executable", path.display())
            }
            Self::NoBackup(path) => write!(f, "no backup found at {}", path.display()),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::InvalidPe { reason, .. } => Some(reason),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PatchOptions {
    /// Keep a copy of the untouched executable next to it (never overwritten).
    pub backup: bool,
    /// Report what would happen without writing anything.
    pub dry_run: bool,
}

impl Default for PatchOptions {
    fn default() -> Self {
        Self {
            backup: true,
            dry_run: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupStatus {
    Created(PathBuf),
    /// A backup from an earlier run exists and is deliberately left untouched.
    AlreadyExists(PathBuf),
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchOutcome {
    Patched { backup: BackupStatus },
    AlreadyPatched,
    WouldPatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnpatchOutcome {
    Unpatched,
    NotPatched,
}

#[derive(Debug, Clone)]
pub struct Inspection {
    pub size: usize,
    pub format: PeFormat,
    pub machine: u16,
    pub is_x86_32bit: bool,
    /// Wrapped by Steam's copy protection: patching would stop the game from starting.
    pub steam_stub: bool,
    pub large_address_aware: bool,
    pub checksum_stored: u32,
    pub checksum_computed: u32,
    pub backup: Option<PathBuf>,
}

/// `em4.exe` -> `em4_backup.exe`, in the same directory.
pub fn backup_path(path: &Path) -> PathBuf {
    let mut name: OsString = path.file_stem().unwrap_or_default().to_os_string();
    name.push("_backup");
    if let Some(ext) = path.extension() {
        name.push(".");
        name.push(ext);
    }
    path.with_file_name(name)
}

pub fn inspect(path: &Path) -> Result<Inspection, Error> {
    let image = load(path)?;
    let backup = backup_path(path);
    Ok(Inspection {
        size: image.len(),
        format: image.format(),
        machine: image.machine(),
        is_x86_32bit: image.is_x86_32bit(),
        steam_stub: image.has_steam_stub(),
        large_address_aware: image.is_large_address_aware(),
        checksum_stored: image.stored_checksum(),
        checksum_computed: image.computed_checksum(),
        backup: backup.is_file().then_some(backup),
    })
}

/// Sets the Large Address Aware flag. Idempotent.
pub fn patch(path: &Path, options: &PatchOptions) -> Result<PatchOutcome, Error> {
    let mut image = load_x86(path)?;
    if image.has_steam_stub() {
        return Err(Error::SteamStub(path.to_owned()));
    }
    if image.is_large_address_aware() {
        return Ok(PatchOutcome::AlreadyPatched);
    }
    if options.dry_run {
        return Ok(PatchOutcome::WouldPatch);
    }

    let backup = if options.backup {
        create_backup(path)?
    } else {
        BackupStatus::Skipped
    };

    image.set_large_address_aware(true);
    image.refresh_checksum();
    write_atomic(path, image.bytes())?;
    Ok(PatchOutcome::Patched { backup })
}

/// Clears the Large Address Aware flag again. Useful when no backup exists.
pub fn unpatch(path: &Path) -> Result<UnpatchOutcome, Error> {
    let mut image = load_x86(path)?;
    if !image.is_large_address_aware() {
        return Ok(UnpatchOutcome::NotPatched);
    }
    image.set_large_address_aware(false);
    image.refresh_checksum();
    write_atomic(path, image.bytes())?;
    Ok(UnpatchOutcome::Unpatched)
}

/// Replaces the executable with its `_backup` copy. Returns the backup used.
pub fn restore(path: &Path) -> Result<PathBuf, Error> {
    let backup = backup_path(path);
    if !backup.is_file() {
        return Err(Error::NoBackup(backup));
    }
    // Validate first: never "restore" something that is not an executable.
    let image = load(&backup)?;
    write_atomic(path, image.bytes())?;
    Ok(backup)
}

/// Backs up just the executable as `<name>_backup.exe` without changing anything else.
///
/// The source must be a valid PE file. An existing backup is never overwritten, and a
/// fresh copy is verified byte for byte (a bad copy is deleted and reported).
pub fn backup(path: &Path) -> Result<BackupStatus, Error> {
    load(path)?;
    create_backup(path)
}

fn create_backup(path: &Path) -> Result<BackupStatus, Error> {
    let backup = backup_path(path);
    if backup.exists() {
        return Ok(BackupStatus::AlreadyExists(backup));
    }
    let io_err = |source| Error::Io {
        path: backup.clone(),
        source,
    };
    fs::copy(path, &backup).map_err(io_err)?;
    if !same_content(path, &backup).map_err(io_err)? {
        let _ = fs::remove_file(&backup);
        return Err(io_err(io::Error::other(
            "backup differs from the original, copy removed",
        )));
    }
    Ok(BackupStatus::Created(backup))
}

fn same_content(a: &Path, b: &Path) -> io::Result<bool> {
    Ok(fs::metadata(a)?.len() == fs::metadata(b)?.len() && fs::read(a)? == fs::read(b)?)
}

fn load(path: &Path) -> Result<PeImage, Error> {
    let data = fs::read(path).map_err(|source| Error::Io {
        path: path.to_owned(),
        source,
    })?;
    PeImage::parse(data).map_err(|reason| Error::InvalidPe {
        path: path.to_owned(),
        reason,
    })
}

fn load_x86(path: &Path) -> Result<PeImage, Error> {
    let image = load(path)?;
    if image.is_x86_32bit() {
        Ok(image)
    } else {
        Err(Error::Not32BitX86(path.to_owned()))
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    em4_core::fsutil::write_atomic(path, bytes).map_err(|source| Error::Io {
        path: path.to_owned(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::PeBuilder;
    use tempfile::TempDir;

    fn exe(dir: &TempDir, name: &str, bytes: Vec<u8>) -> PathBuf {
        let path = dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn backup_naming() {
        assert_eq!(
            backup_path(Path::new("C:/g/em4.exe")),
            Path::new("C:/g/em4_backup.exe")
        );
        assert_eq!(
            backup_path(Path::new("Em4Deluxe.exe")),
            Path::new("Em4Deluxe_backup.exe")
        );
        assert_eq!(backup_path(Path::new("noext")), Path::new("noext_backup"));
    }

    #[test]
    fn patch_sets_flag_and_creates_backup() {
        let dir = TempDir::new().unwrap();
        let original = PeBuilder::new().build();
        let path = exe(&dir, "em4.exe", original.clone());

        let outcome = patch(&path, &PatchOptions::default()).unwrap();
        let backup = dir.path().join("em4_backup.exe");
        assert_eq!(
            outcome,
            PatchOutcome::Patched {
                backup: BackupStatus::Created(backup.clone())
            }
        );
        assert!(inspect(&path).unwrap().large_address_aware);
        assert_eq!(fs::read(&backup).unwrap(), original);
        assert!(!dir.path().join("em4.exe.em4.tmp").exists());
    }

    #[test]
    fn patch_is_idempotent_and_keeps_the_first_backup() {
        let dir = TempDir::new().unwrap();
        let original = PeBuilder::new().build();
        let path = exe(&dir, "em4.exe", original.clone());

        patch(&path, &PatchOptions::default()).unwrap();
        let patched = fs::read(&path).unwrap();
        assert_eq!(
            patch(&path, &PatchOptions::default()).unwrap(),
            PatchOutcome::AlreadyPatched
        );
        assert_eq!(fs::read(&path).unwrap(), patched);
        assert_eq!(
            fs::read(dir.path().join("em4_backup.exe")).unwrap(),
            original
        );
    }

    #[test]
    fn existing_backup_is_never_overwritten() {
        let dir = TempDir::new().unwrap();
        let path = exe(&dir, "em4.exe", PeBuilder::new().build());
        let backup = exe(&dir, "em4_backup.exe", b"precious".to_vec());

        let outcome = patch(&path, &PatchOptions::default()).unwrap();
        assert_eq!(
            outcome,
            PatchOutcome::Patched {
                backup: BackupStatus::AlreadyExists(backup.clone())
            }
        );
        assert_eq!(fs::read(&backup).unwrap(), b"precious");
    }

    #[test]
    fn dry_run_and_no_backup() {
        let dir = TempDir::new().unwrap();
        let original = PeBuilder::new().build();
        let path = exe(&dir, "em4.exe", original.clone());

        let dry = PatchOptions {
            dry_run: true,
            ..Default::default()
        };
        assert_eq!(patch(&path, &dry).unwrap(), PatchOutcome::WouldPatch);
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(!dir.path().join("em4_backup.exe").exists());

        let no_backup = PatchOptions {
            backup: false,
            ..Default::default()
        };
        assert_eq!(
            patch(&path, &no_backup).unwrap(),
            PatchOutcome::Patched {
                backup: BackupStatus::Skipped
            }
        );
        assert!(!dir.path().join("em4_backup.exe").exists());
    }

    #[test]
    fn checksum_stays_valid() {
        let dir = TempDir::new().unwrap();
        let path = exe(
            &dir,
            "em4.exe",
            PeBuilder::new().with_valid_checksum().build(),
        );
        patch(&path, &PatchOptions::default()).unwrap();
        let info = inspect(&path).unwrap();
        assert_eq!(info.checksum_stored, info.checksum_computed);
    }

    #[test]
    fn refuses_64bit_and_garbage() {
        let dir = TempDir::new().unwrap();
        let x64 = exe(&dir, "x64.exe", PeBuilder::new().x64().build());
        assert!(matches!(
            patch(&x64, &PatchOptions::default()),
            Err(Error::Not32BitX86(_))
        ));

        let junk = exe(&dir, "junk.exe", vec![1, 2, 3]);
        assert!(matches!(
            patch(&junk, &PatchOptions::default()),
            Err(Error::InvalidPe {
                reason: PeError::Truncated,
                ..
            })
        ));
        assert!(matches!(
            patch(&dir.path().join("missing.exe"), &PatchOptions::default()),
            Err(Error::Io { .. })
        ));
    }

    #[test]
    fn steam_wrapped_executables_are_refused_untouched() {
        let dir = TempDir::new().unwrap();
        let original = PeBuilder::new().steam_stub().build();
        let path = exe(&dir, "em4.exe", original.clone());
        assert!(matches!(
            patch(&path, &PatchOptions::default()),
            Err(Error::SteamStub(_))
        ));
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(!dir.path().join("em4_backup.exe").exists());
        assert!(inspect(&path).unwrap().steam_stub);
    }

    #[test]
    fn backup_only_copies_the_exe_and_never_overwrites() {
        let dir = TempDir::new().unwrap();
        let original = PeBuilder::new().steam_stub().build();
        let path = exe(&dir, "em4.exe", original.clone());

        let backup_file = dir.path().join("em4_backup.exe");
        assert_eq!(
            backup(&path).unwrap(),
            BackupStatus::Created(backup_file.clone())
        );
        assert_eq!(fs::read(&backup_file).unwrap(), original);
        assert_eq!(fs::read(&path).unwrap(), original, "original untouched");

        fs::write(&backup_file, b"older backup").unwrap();
        assert_eq!(
            backup(&path).unwrap(),
            BackupStatus::AlreadyExists(backup_file.clone())
        );
        assert_eq!(fs::read(&backup_file).unwrap(), b"older backup");
    }

    #[test]
    fn backup_refuses_non_executables() {
        let dir = TempDir::new().unwrap();
        let path = exe(&dir, "em4.exe", b"junk".to_vec());
        assert!(matches!(backup(&path), Err(Error::InvalidPe { .. })));
        assert!(!dir.path().join("em4_backup.exe").exists());
    }

    #[test]
    fn restore_brings_back_the_original() {
        let dir = TempDir::new().unwrap();
        let original = PeBuilder::new().build();
        let path = exe(&dir, "em4.exe", original.clone());

        patch(&path, &PatchOptions::default()).unwrap();
        assert_ne!(fs::read(&path).unwrap(), original);
        restore(&path).unwrap();
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(dir.path().join("em4_backup.exe").exists(), "backup is kept");
    }

    #[test]
    fn restore_without_backup_fails_and_rejects_non_pe_backups() {
        let dir = TempDir::new().unwrap();
        let original = PeBuilder::new().build();
        let path = exe(&dir, "em4.exe", original.clone());
        assert!(matches!(restore(&path), Err(Error::NoBackup(_))));

        exe(&dir, "em4_backup.exe", b"not an exe".to_vec());
        assert!(matches!(restore(&path), Err(Error::InvalidPe { .. })));
        assert_eq!(fs::read(&path).unwrap(), original);
    }

    #[test]
    fn unpatch_reverts_the_flag_only() {
        let dir = TempDir::new().unwrap();
        let original = PeBuilder::new().build();
        let path = exe(&dir, "em4.exe", original.clone());

        assert_eq!(unpatch(&path).unwrap(), UnpatchOutcome::NotPatched);
        patch(
            &path,
            &PatchOptions {
                backup: false,
                dry_run: false,
            },
        )
        .unwrap();
        assert_eq!(unpatch(&path).unwrap(), UnpatchOutcome::Unpatched);
        assert_eq!(fs::read(&path).unwrap(), original);
    }

    #[test]
    fn already_patched_input_is_left_alone() {
        let dir = TempDir::new().unwrap();
        let path = exe(&dir, "em4.exe", PeBuilder::new().already_patched().build());
        assert_eq!(
            patch(&path, &PatchOptions::default()).unwrap(),
            PatchOutcome::AlreadyPatched
        );
        assert!(!dir.path().join("em4_backup.exe").exists());
    }
}
