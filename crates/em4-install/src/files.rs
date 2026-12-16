//! Writing program files so that a running copy never blocks an update.
//!
//! Windows refuses to overwrite or delete a running executable but allows renaming it.
//! So an existing file is renamed to `<name>.old`, the new one takes its place, and the old
//! one is deleted (right away if possible, otherwise on the next install or uninstall).

use std::fs;
use std::io;
use std::path::Path;

use crate::Error;

const OLD_SUFFIX: &str = ".old";
const NEW_SUFFIX: &str = ".new";

/// A file the setup carries.
#[derive(Debug, Clone)]
pub struct PayloadFile {
    pub name: String,
    pub data: Vec<u8>,
}

/// A plain file name: no separators, no drive, not `.`/`..`.
pub(crate) fn check_name(name: &str) -> Result<(), Error> {
    let bad = name.is_empty()
        || name == "."
        || name == ".."
        || name.contains(['/', '\\', ':', '\0'])
        || name.ends_with(OLD_SUFFIX)
        || name.ends_with(NEW_SUFFIX);
    if bad {
        Err(Error::BadPayloadName(name.to_owned()))
    } else {
        Ok(())
    }
}

/// Puts `data` at `dir/name`, replacing an existing file even if it is running.
pub fn replace_file(dir: &Path, name: &str, data: &[u8]) -> Result<(), Error> {
    check_name(name)?;
    let target = dir.join(name);
    let fresh = dir.join(format!("{name}{NEW_SUFFIX}"));
    let aside = dir.join(format!("{name}{OLD_SUFFIX}"));

    fs::write(&fresh, data).map_err(|e| Error::io(&fresh, e))?;
    let moved_aside = if target.exists() {
        // An older leftover may itself still be locked; only the rename below matters.
        let _ = fs::remove_file(&aside);
        fs::rename(&target, &aside).map_err(|e| {
            let _ = fs::remove_file(&fresh);
            Error::io(&target, e)
        })?;
        true
    } else {
        false
    };
    if let Err(e) = fs::rename(&fresh, &target) {
        if moved_aside {
            let _ = fs::rename(&aside, &target);
        }
        let _ = fs::remove_file(&fresh);
        return Err(Error::io(&target, e));
    }
    if moved_aside {
        let _ = fs::remove_file(&aside);
    }
    Ok(())
}

/// Deletes `*.old` and `*.new` leftovers of earlier installs; whatever is still locked stays.
pub fn cleanup_leftovers(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(OLD_SUFFIX) || name.ends_with(NEW_SUFFIX) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Removes `path`; a file that is already gone counts as removed.
pub(crate) fn remove_file(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_new_and_replaces_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        replace_file(dir.path(), "a.exe", b"one").unwrap();
        assert_eq!(fs::read(dir.path().join("a.exe")).unwrap(), b"one");
        replace_file(dir.path(), "a.exe", b"two").unwrap();
        assert_eq!(fs::read(dir.path().join("a.exe")).unwrap(), b"two");
        let names: Vec<_> = fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(names.len(), 1, "no .old or .new left");
    }

    #[cfg(windows)]
    #[test]
    fn replaces_an_executable_that_is_running() {
        use std::process::{Command, Stdio};
        let system = std::env::var_os("SystemRoot").map_or_else(
            || std::path::PathBuf::from(r"C:\Windows"),
            std::path::PathBuf::from,
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("running.exe");
        fs::copy(system.join("System32").join("cmd.exe"), &path).unwrap();
        let mut child = Command::new(&path)
            .args(["/c", "ping -n 30 127.0.0.1 >nul"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(
            fs::remove_file(&path).is_err() && fs::write(&path, b"x").is_err(),
            "precondition: Windows locks a running executable"
        );

        let result = replace_file(dir.path(), "running.exe", b"new");
        child.kill().unwrap();
        child.wait().unwrap();
        result.unwrap();

        assert_eq!(fs::read(&path).unwrap(), b"new");
        // The old image stays as .old until its process has ended, then it can go.
        cleanup_leftovers(dir.path());
        assert!(!dir.path().join("running.exe.old").exists());
    }

    #[test]
    fn refuses_names_that_could_leave_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        for bad in [
            "",
            ".",
            "..",
            "..\\x.exe",
            "a/b",
            "C:evil",
            "x.old",
            "y.new",
        ] {
            assert!(
                matches!(
                    replace_file(dir.path(), bad, b"x"),
                    Err(Error::BadPayloadName(_))
                ),
                "{bad:?}"
            );
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
