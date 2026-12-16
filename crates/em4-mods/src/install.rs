//! The install pipeline: stage, detect layout, validate, then swap into `Mods/`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use em4_core::GameInstall;

use crate::archive::Format;
use crate::layout::{self, PlannedMod};
use crate::tree::{Budget, copy_dir, count_files};
use crate::{Error, InstallOptions, InstallReport};

/// Prefix of the temporary folders created inside `Mods/` while installing.
pub const STAGING_PREFIX: &str = ".em4suite-staging-";

/// How often a rename is retried when antivirus or an indexer briefly holds a file.
const RENAME_ATTEMPTS: u32 = 5;
const RENAME_DELAY: Duration = Duration::from_millis(100);

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// What the user pointed us at.
#[derive(Debug, Clone, Copy)]
enum Source {
    Folder,
    Archive(Format),
}

impl Source {
    fn detect(path: &Path) -> Result<Self, Error> {
        let meta = fs::metadata(path).map_err(|e| Error::io(path, e))?;
        if meta.is_dir() {
            Ok(Self::Folder)
        } else {
            Format::from_path(path).map(Self::Archive)
        }
    }

    /// Name used for a mod made of loose files: archive stem or folder name.
    fn fallback_name(self, path: &Path) -> String {
        let name = match self {
            Self::Folder => path.file_name(),
            Self::Archive(_) => path.file_stem(),
        };
        name.map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Fills the empty folder `dest` with the source's content.
    fn extract(self, path: &Path, dest: &Path) -> Result<(), Error> {
        match self {
            Self::Folder => copy_dir(path, dest, &mut Budget::new()).map(drop),
            Self::Archive(format) => format.extract(path, dest).map(drop),
        }
    }
}

/// A temporary folder inside `Mods/`, deleted again when dropped.
///
/// Living on the same volume as the final location makes the last step a rename.
struct Staging {
    root: PathBuf,
}

impl Staging {
    fn create(mods_dir: &Path) -> Result<Self, Error> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = mods_dir.join(format!(
            "{STAGING_PREFIX}{}-{nanos:x}-{unique}",
            process::id()
        ));
        fs::create_dir(&root).map_err(|e| Error::io(&root, e))?;
        Ok(Self { root })
    }

    /// Where the source is unpacked.
    fn content_dir(&self) -> PathBuf {
        self.root.join("content")
    }

    /// Where replaced mod folders wait until the install succeeded.
    fn aside_dir(&self) -> PathBuf {
        self.root.join("old")
    }

    /// Where freshly placed folders go if the install is rolled back.
    fn failed_dir(&self) -> PathBuf {
        self.root.join("failed")
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        // Best effort: a locked file must not turn a finished install into an error.
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Renames, retrying briefly on `PermissionDenied` (transient scanner locks).
fn rename_retry(from: &Path, to: &Path) -> io::Result<()> {
    let mut attempt = 1;
    loop {
        match fs::rename(from, to) {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied && attempt < RENAME_ATTEMPTS => {
                attempt += 1;
                thread::sleep(RENAME_DELAY);
            }
            other => return other,
        }
    }
}

fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Moves staged mods into place; undoes everything if one step fails.
struct Swap<'a> {
    staging: &'a Staging,
    /// `(mods target, parked old folder)` for every replaced mod.
    parked: Vec<(PathBuf, PathBuf)>,
    /// Targets that now hold new content.
    placed: Vec<PathBuf>,
}

impl<'a> Swap<'a> {
    fn new(staging: &'a Staging) -> Self {
        Self {
            staging,
            parked: Vec::new(),
            placed: Vec::new(),
        }
    }

    /// Moves a possibly existing `target` aside, then moves `src` to `target`.
    fn place(&mut self, index: usize, src: &Path, target: &Path) -> Result<(), Error> {
        if exists(target) {
            let aside_dir = self.staging.aside_dir();
            fs::create_dir_all(&aside_dir).map_err(|e| Error::io(&aside_dir, e))?;
            let aside = aside_dir.join(index.to_string());
            rename_retry(target, &aside).map_err(|e| Error::io(target, e))?;
            self.parked.push((target.to_owned(), aside));
        }
        rename_retry(src, target).map_err(|e| Error::io(target, e))?;
        self.placed.push(target.to_owned());
        Ok(())
    }

    /// Removes the new content again and puts the old folders back.
    fn roll_back(self) {
        let failed_dir = self.staging.failed_dir();
        let _ = fs::create_dir_all(&failed_dir);
        for (i, target) in self.placed.iter().enumerate().rev() {
            let stash = failed_dir.join(i.to_string());
            if rename_retry(target, &stash).is_err() {
                let _ = fs::remove_dir_all(target);
            }
        }
        for (target, aside) in self.parked.iter().rev() {
            let _ = rename_retry(aside, target);
        }
    }
}

/// Places every planned mod below `mods_dir`, all or nothing.
fn commit(
    mods_dir: &Path,
    staging: &Staging,
    mods: &[PlannedMod],
    overwrite: bool,
) -> Result<(), Error> {
    let targets: Vec<PathBuf> = mods.iter().map(|m| mods_dir.join(&m.name)).collect();
    if !overwrite {
        if let Some(clash) = mods.iter().zip(&targets).find(|(_, t)| exists(t)) {
            return Err(Error::AlreadyInstalled(clash.0.name.clone()));
        }
    }
    let mut swap = Swap::new(staging);
    for (index, (planned, target)) in mods.iter().zip(&targets).enumerate() {
        if let Err(err) = swap.place(index, &planned.dir, target) {
            swap.roll_back();
            return Err(err);
        }
    }
    Ok(())
}

/// A source folder must not contain the game folder (it would copy the game into itself).
fn ensure_not_game_ancestor(source: &Path, game: &GameInstall) -> Result<(), Error> {
    let (Ok(src), Ok(root)) = (source.canonicalize(), game.root().canonicalize()) else {
        return Ok(());
    };
    if root.starts_with(&src) {
        return Err(Error::BadArchive(
            "the source folder contains the game folder".to_owned(),
        ));
    }
    Ok(())
}

pub fn install(
    game: &GameInstall,
    source: &Path,
    options: InstallOptions,
) -> Result<InstallReport, Error> {
    let kind = Source::detect(source)?;
    let mods_dir = game.mods_dir();
    fs::create_dir_all(&mods_dir).map_err(|e| Error::io(&mods_dir, e))?;
    if matches!(kind, Source::Folder) {
        ensure_not_game_ancestor(source, game)?;
    }

    let staging = Staging::create(&mods_dir)?;
    let content = staging.content_dir();
    fs::create_dir(&content).map_err(|e| Error::io(&content, e))?;
    kind.extract(source, &content)?;

    let plan = layout::plan(&content, &kind.fallback_name(source))?;
    let files = plan.mods.iter().map(|m| count_files(&m.dir)).sum();
    commit(&mods_dir, &staging, &plan.mods, options.overwrite)?;

    let mut installed: Vec<String> = plan.mods.into_iter().map(|m| m.name).collect();
    installed.sort_by_key(|n| n.to_lowercase());
    Ok(InstallReport {
        installed,
        layout: plan.layout,
        files,
        warnings: plan.warnings,
    })
}
