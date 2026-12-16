//! Interpreting an extracted tree: which folders become mods.

use std::fs;
use std::path::{Path, PathBuf};

use crate::names::validate_name;
use crate::{Error, Layout};

/// Top-level clutter that archivers add and that is never part of a mod.
const JUNK: &[&str] = &["__macosx", ".ds_store", "thumbs.db", "desktop.ini"];

/// One folder to install as `Mods/<name>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedMod {
    pub name: String,
    /// Folder inside the staging area holding the mod's content.
    pub dir: PathBuf,
}

/// The result of layout detection.
#[derive(Debug)]
pub struct Plan {
    pub layout: Layout,
    /// Sorted by name (case-insensitive).
    pub mods: Vec<PlannedMod>,
    pub warnings: Vec<String>,
}

struct Entry {
    name: String,
    path: PathBuf,
    is_dir: bool,
}

fn read_entries(dir: &Path) -> Result<Vec<Entry>, Error> {
    let mut entries = Vec::new();
    for item in fs::read_dir(dir).map_err(|e| Error::io(dir, e))? {
        let item = item.map_err(|e| Error::io(dir, e))?;
        let kind = item.file_type().map_err(|e| Error::io(item.path(), e))?;
        entries.push(Entry {
            name: item.file_name().to_string_lossy().into_owned(),
            path: item.path(),
            is_dir: kind.is_dir(),
        });
    }
    entries.sort_by_key(|e| e.name.to_lowercase());
    Ok(entries)
}

fn remove_junk(root: &Path) -> Result<(), Error> {
    for entry in read_entries(root)? {
        if JUNK.contains(&entry.name.to_lowercase().as_str()) {
            let result = if entry.is_dir {
                fs::remove_dir_all(&entry.path)
            } else {
                fs::remove_file(&entry.path)
            };
            result.map_err(|e| Error::io(&entry.path, e))?;
        }
    }
    Ok(())
}

fn find_mods_folder(entries: &[Entry]) -> Option<&Entry> {
    entries
        .iter()
        .find(|e| e.is_dir && e.name.eq_ignore_ascii_case("mods"))
}

fn skipped(prefix: &str, entry: &Entry) -> String {
    let slash = if entry.is_dir { "/" } else { "" };
    format!("skipped outside Mods/: {prefix}{}{slash}", entry.name)
}

/// Decides how the extracted tree at `content` maps onto `Mods/`.
///
/// `fallback_name` names the mod for loose files (archive stem or folder name).
/// Names are validated; junk entries at the top level are deleted first.
pub fn plan(content: &Path, fallback_name: &str) -> Result<Plan, Error> {
    remove_junk(content)?;
    let top = read_entries(content)?;
    if top.is_empty() {
        return Err(Error::BadArchive("archive is empty".to_owned()));
    }
    let plan = detect(content, &top, fallback_name)?;
    for planned in &plan.mods {
        validate_name(&planned.name)?;
    }
    Ok(plan)
}

fn detect(content: &Path, top: &[Entry], fallback_name: &str) -> Result<Plan, Error> {
    if let Some(mods) = find_mods_folder(top) {
        let outside = top
            .iter()
            .filter(|e| e.path != mods.path)
            .map(|e| skipped("", e))
            .collect();
        return mods_folder_plan(mods, outside);
    }
    let dirs: Vec<&Entry> = top.iter().filter(|e| e.is_dir).collect();
    if let [wrapper] = dirs[..] {
        let inner = read_entries(&wrapper.path)?;
        if let Some(mods) = find_mods_folder(&inner) {
            let prefix = format!("{}/", wrapper.name);
            let outside = top
                .iter()
                .filter(|e| e.path != wrapper.path)
                .map(|e| skipped("", e))
                .chain(
                    inner
                        .iter()
                        .filter(|e| e.path != mods.path)
                        .map(|e| skipped(&prefix, e)),
                )
                .collect();
            return mods_folder_plan(mods, outside);
        }
        if top.len() == 1 {
            return Ok(Plan {
                layout: Layout::SingleFolder,
                mods: vec![PlannedMod {
                    name: wrapper.name.clone(),
                    dir: wrapper.path.clone(),
                }],
                warnings: Vec::new(),
            });
        }
    }
    Ok(Plan {
        layout: Layout::LooseFiles,
        mods: vec![PlannedMod {
            name: fallback_name.trim().to_owned(),
            dir: content.to_owned(),
        }],
        warnings: Vec::new(),
    })
}

/// Every child folder of the archive's `Mods` folder is a mod.
fn mods_folder_plan(mods: &Entry, mut warnings: Vec<String>) -> Result<Plan, Error> {
    let mut planned = Vec::new();
    for child in read_entries(&mods.path)? {
        if !child.is_dir {
            warnings.push(format!(
                "skipped file directly inside Mods/: {}",
                child.name
            ));
        } else if child.name.starts_with('.') {
            warnings.push(format!(
                "skipped hidden folder inside Mods/: {}",
                child.name
            ));
        } else {
            planned.push(PlannedMod {
                name: child.name,
                dir: child.path,
            });
        }
    }
    if planned.is_empty() {
        return Err(Error::BadArchive(
            "the Mods folder in the archive contains no mod folders".to_owned(),
        ));
    }
    Ok(Plan {
        layout: Layout::ModsFolder,
        mods: planned,
        warnings,
    })
}
