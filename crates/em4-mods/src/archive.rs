//! Extraction of mod archives into a staging folder.
//!
//! `.zip` is read in-process with strict path validation; `.7z` and `.rar` are
//! delegated to the `tar.exe` (libarchive) shipped with Windows 10/11, and the
//! result is re-validated because it is not trusted.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use zip::ZipArchive;
use zip::result::ZipError;

use crate::Error;
use crate::names::safe_relative_path;
use crate::tree::{Budget, validate_tree};

/// Longest stderr tail included in an error message.
const STDERR_TAIL_CHARS: usize = 300;
/// Unix file-type bits of a symbolic link in a zip entry's external attributes.
const S_IFMT: u32 = 0o170_000;
const S_IFLNK: u32 = 0o120_000;

/// How a source file is unpacked, chosen by its extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Zip,
    /// `.7z` / `.rar`, extracted through the system `tar.exe`.
    Tar,
}

impl Format {
    /// Picks the extraction method from the file extension (case-insensitive).
    pub fn from_path(path: &Path) -> Result<Self, Error> {
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase());
        match ext.as_deref() {
            Some("zip") => Ok(Self::Zip),
            Some("7z" | "rar") => Ok(Self::Tar),
            _ => Err(Error::BadArchive("unsupported archive type".to_owned())),
        }
    }

    /// Extracts `archive` into the existing folder `dest`; returns the file count.
    pub fn extract(self, archive: &Path, dest: &Path) -> Result<usize, Error> {
        match self {
            Self::Zip => extract_zip(archive, dest),
            Self::Tar => extract_tar(archive, dest),
        }
    }
}

fn bad_zip(err: ZipError) -> Error {
    match err {
        ZipError::Io(source) => Error::BadArchive(format!("cannot read zip: {source}")),
        ZipError::UnsupportedArchive(msg) => Error::BadArchive(format!("unsupported zip: {msg}")),
        other => Error::BadArchive(format!("cannot read zip: {other}")),
    }
}

/// A validated zip entry, ready to extract.
struct PlannedEntry {
    index: usize,
    rel: PathBuf,
    is_dir: bool,
}

/// Extracts a zip archive. Validates every entry before writing anything.
pub fn extract_zip(archive: &Path, dest: &Path) -> Result<usize, Error> {
    let file = File::open(archive).map_err(|e| Error::io(archive, e))?;
    let mut zip = ZipArchive::new(BufReader::new(file)).map_err(bad_zip)?;
    let entries = plan_zip_entries(&mut zip)?;
    extract_zip_entries(&mut zip, &entries, dest)
}

fn plan_zip_entries<R: Read + io::Seek>(
    zip: &mut ZipArchive<R>,
) -> Result<Vec<PlannedEntry>, Error> {
    let mut declared = Budget::new();
    let mut planned = Vec::with_capacity(zip.len());
    for index in 0..zip.len() {
        declared.entry()?;
        let entry = zip.by_index_raw(index).map_err(bad_zip)?;
        let raw = entry.name().to_owned();
        declared.bytes(entry.size())?;
        if entry.encrypted() {
            return Err(Error::BadArchive(
                "password-protected archives are not supported".to_owned(),
            ));
        }
        if entry.unix_mode().is_some_and(|m| m & S_IFMT == S_IFLNK) {
            return Err(Error::BadArchive(format!("symbolic link entry `{raw}`")));
        }
        let is_dir = entry.is_dir() || raw.ends_with(['/', '\\']);
        let rel = safe_relative_path(&raw)
            .map_err(|why| Error::BadArchive(format!("unsafe entry: {why}")))?;
        if let Some(rel) = rel {
            planned.push(PlannedEntry { index, rel, is_dir });
        }
    }
    Ok(planned)
}

fn extract_zip_entries<R: Read + io::Seek>(
    zip: &mut ZipArchive<R>,
    entries: &[PlannedEntry],
    dest: &Path,
) -> Result<usize, Error> {
    let mut written = Budget::new();
    let mut files = 0;
    for planned in entries {
        let target = dest.join(&planned.rel);
        if planned.is_dir {
            fs::create_dir_all(&target).map_err(|e| Error::io(&target, e))?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| Error::io(parent, e))?;
        }
        let mut entry = zip.by_index(planned.index).map_err(bad_zip)?;
        let name = entry.name().to_owned();
        let out = File::create(&target).map_err(|e| Error::io(&target, e))?;
        let mut out = BufWriter::new(out);
        copy_limited(&mut entry, &mut out, &mut written, &name, &target)?;
        out.flush().map_err(|e| Error::io(&target, e))?;
        files += 1;
    }
    Ok(files)
}

/// Copies `reader` to `writer`, charging every byte to `budget`.
///
/// Read failures mean a corrupt archive; write failures are I/O errors.
fn copy_limited(
    reader: &mut impl Read,
    writer: &mut impl Write,
    budget: &mut Budget,
    entry_name: &str,
    target: &Path,
) -> Result<(), Error> {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => {
                return Err(Error::BadArchive(format!(
                    "corrupt entry `{entry_name}`: {e}"
                )));
            }
        };
        budget.bytes(n as u64)?;
        writer
            .write_all(&buf[..n])
            .map_err(|e| Error::io(target, e))?;
    }
}

/// Location of `tar.exe`: the System32 copy on Windows, plain `tar` elsewhere.
fn tar_program() -> OsString {
    #[cfg(windows)]
    {
        if let Some(root) = std::env::var_os("SystemRoot") {
            let candidate = Path::new(&root).join("System32").join("tar.exe");
            if candidate.is_file() {
                return candidate.into_os_string();
            }
        }
        OsString::from("tar.exe")
    }
    #[cfg(not(windows))]
    {
        OsString::from("tar")
    }
}

/// The command that unpacks `archive` into `dest`; no shell is involved.
fn tar_command(archive: &Path, dest: &Path) -> Command {
    let mut cmd = Command::new(tar_program());
    cmd.arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(dest)
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn stderr_tail(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim();
    let count = text.chars().count();
    let tail: String = text
        .chars()
        .skip(count.saturating_sub(STDERR_TAIL_CHARS))
        .collect();
    tail.trim().to_owned()
}

/// Extracts a `.7z` / `.rar` archive with `tar.exe`, then validates the result.
pub fn extract_tar(archive: &Path, dest: &Path) -> Result<usize, Error> {
    let abs_archive = std::path::absolute(archive).map_err(|e| Error::io(archive, e))?;
    let abs_dest = std::path::absolute(dest).map_err(|e| Error::io(dest, e))?;
    let output = tar_command(&abs_archive, &abs_dest).output().map_err(|e| {
        Error::BadArchive(format!(
            "could not run tar.exe ({e}); it is needed to open 7z and rar archives"
        ))
    })?;
    if !output.status.success() {
        return Err(Error::BadArchive(format!(
            "tar.exe could not extract the archive ({}): {}. \
             The archive may be corrupt or its format unsupported; try a zip instead",
            output.status,
            stderr_tail(&output.stderr)
        )));
    }
    validate_tree(dest, &mut Budget::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_by_extension() {
        assert_eq!(Format::from_path(Path::new("a.ZIP")).unwrap(), Format::Zip);
        assert_eq!(Format::from_path(Path::new("a.7z")).unwrap(), Format::Tar);
        assert_eq!(Format::from_path(Path::new("a.Rar")).unwrap(), Format::Tar);
        for bad in ["a.exe", "a", "a.tar.gz", "zip"] {
            assert!(
                matches!(Format::from_path(Path::new(bad)), Err(Error::BadArchive(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn tail_keeps_the_end_only() {
        let long = "x".repeat(1000) + "END";
        let tail = stderr_tail(long.as_bytes());
        assert!(tail.ends_with("END"));
        assert!(tail.chars().count() <= STDERR_TAIL_CHARS);
        assert_eq!(stderr_tail(b"  \n"), "");
    }

    #[test]
    fn tar_command_has_plain_args() {
        let cmd = tar_command(Path::new("C:\\x y\\a.7z"), Path::new("C:\\out"));
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args[0], "-xf");
        assert_eq!(args[1], "C:\\x y\\a.7z");
        assert_eq!(args[2], "-C");
        assert_eq!(args.len(), 4);
    }
}
