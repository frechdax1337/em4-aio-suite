//! Directory-tree helpers: resource budget, recursive copy, validation, counting.

use std::fs::{self, Metadata};
use std::path::Path;

use crate::Error;

/// Most entries (files and folders) a source may contain.
pub const MAX_ENTRIES: usize = 200_000;
/// Most uncompressed bytes a source may contain (20 GiB).
pub const MAX_BYTES: u64 = 20 * 1024 * 1024 * 1024;

/// Tracks how much a source has produced so far, to stop archive bombs early.
#[derive(Debug)]
pub struct Budget {
    max_entries: usize,
    max_bytes: u64,
    entries: usize,
    bytes: u64,
}

impl Budget {
    pub fn new() -> Self {
        Self::with_limits(MAX_ENTRIES, MAX_BYTES)
    }

    pub fn with_limits(max_entries: usize, max_bytes: u64) -> Self {
        Self {
            max_entries,
            max_bytes,
            entries: 0,
            bytes: 0,
        }
    }

    /// Counts one more entry.
    pub fn entry(&mut self) -> Result<(), Error> {
        self.entries += 1;
        if self.entries > self.max_entries {
            return Err(Error::BadArchive(format!(
                "more than {} entries",
                self.max_entries
            )));
        }
        Ok(())
    }

    /// Counts `n` more bytes.
    pub fn bytes(&mut self, n: u64) -> Result<(), Error> {
        self.bytes = self.bytes.saturating_add(n);
        if self.bytes > self.max_bytes {
            return Err(Error::BadArchive(format!(
                "expands to more than {} GiB",
                self.max_bytes / (1024 * 1024 * 1024)
            )));
        }
        Ok(())
    }
}

impl Default for Budget {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether the entry is a symbolic link or junction, or (on Windows) any reparse point.
fn is_link(meta: &Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

fn link_error(path: &Path) -> Error {
    Error::BadArchive(format!(
        "links (symlinks/junctions) are not supported: {}",
        path.display()
    ))
}

/// Copies `src` into `dst` recursively without following links.
///
/// Links are rejected rather than skipped so that nothing is silently lost.
/// Returns the number of files copied.
pub fn copy_dir(src: &Path, dst: &Path, budget: &mut Budget) -> Result<usize, Error> {
    fs::create_dir_all(dst).map_err(|e| Error::io(dst, e))?;
    let mut files = 0;
    for entry in fs::read_dir(src).map_err(|e| Error::io(src, e))? {
        let entry = entry.map_err(|e| Error::io(src, e))?;
        let path = entry.path();
        let kind = entry.file_type().map_err(|e| Error::io(&path, e))?;
        budget.entry()?;
        if kind.is_symlink() {
            return Err(link_error(&path));
        }
        let target = dst.join(entry.file_name());
        if kind.is_dir() {
            files += copy_dir(&path, &target, budget)?;
        } else if kind.is_file() {
            let size = fs::copy(&path, &target).map_err(|e| Error::io(&path, e))?;
            budget.bytes(size)?;
            files += 1;
        }
    }
    Ok(files)
}

/// Verifies an extracted tree: no links of any kind, within the size limits.
///
/// Used on content produced by external tools, which is not trusted.
/// Returns the number of files.
pub fn validate_tree(root: &Path, budget: &mut Budget) -> Result<usize, Error> {
    let mut files = 0;
    for entry in fs::read_dir(root).map_err(|e| Error::io(root, e))? {
        let entry = entry.map_err(|e| Error::io(root, e))?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|e| Error::io(&path, e))?;
        budget.entry()?;
        if is_link(&meta) {
            return Err(link_error(&path));
        }
        if meta.is_dir() {
            files += validate_tree(&path, budget)?;
        } else {
            budget.bytes(meta.len())?;
            files += 1;
        }
    }
    Ok(files)
}

/// Number of regular files below `root` (unreadable parts count as zero).
pub fn count_files(root: &Path) -> usize {
    let Ok(entries) = fs::read_dir(root) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => count_files(&entry.path()),
            Ok(kind) if kind.is_file() => 1,
            _ => 0,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_enforces_both_limits() {
        let mut b = Budget::with_limits(2, 10);
        assert!(b.entry().is_ok());
        assert!(b.entry().is_ok());
        assert!(matches!(b.entry(), Err(Error::BadArchive(_))));
        let mut b = Budget::with_limits(10, 10);
        assert!(b.bytes(10).is_ok());
        assert!(matches!(b.bytes(1), Err(Error::BadArchive(_))));
        assert!(matches!(b.bytes(u64::MAX), Err(Error::BadArchive(_))));
    }

    #[test]
    fn copy_and_count() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        fs::create_dir_all(src.join("a/b")).unwrap();
        fs::write(src.join("x.txt"), b"x").unwrap();
        fs::write(src.join("a/b/y.txt"), b"yy").unwrap();
        let dst = dir.path().join("dst");
        let n = copy_dir(&src, &dst, &mut Budget::new()).unwrap();
        assert_eq!(n, 2);
        assert_eq!(count_files(&dst), 2);
        assert_eq!(fs::read(dst.join("a/b/y.txt")).unwrap(), b"yy");
        assert_eq!(validate_tree(&dst, &mut Budget::new()).unwrap(), 2);
    }

    #[test]
    fn copy_respects_budget() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("big"), vec![0u8; 100]).unwrap();
        let err = copy_dir(
            &src,
            &dir.path().join("dst"),
            &mut Budget::with_limits(10, 50),
        );
        assert!(matches!(err, Err(Error::BadArchive(_))));
    }
}
