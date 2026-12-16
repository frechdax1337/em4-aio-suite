//! The entry in Windows' "Installed apps" list (per user, `HKCU`).

use std::path::{Path, PathBuf};

use crate::Error;

/// Key below `HKCU` that Windows lists as an installed app.
pub const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\EM4AIOSuite";

/// What Windows shows about the installation.
#[derive(Debug, Clone)]
pub struct UninstallEntry {
    pub display_name: String,
    pub version: String,
    pub publisher: String,
    pub install_location: PathBuf,
    pub display_icon: PathBuf,
    pub uninstall_command: String,
    pub quiet_uninstall_command: String,
    pub homepage: String,
    pub estimated_size_kb: u32,
    /// `YYYYMMDD`.
    pub install_date: String,
}

#[cfg(windows)]
mod imp {
    use super::*;
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};

    fn err(e: std::io::Error) -> Error {
        Error::Registry(e.to_string())
    }

    pub fn write(key: &str, entry: &UninstallEntry) -> Result<(), Error> {
        let (reg, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(key)
            .map_err(err)?;
        let set = |name: &str, value: &str| reg.set_value(name, &value).map_err(err);
        set("DisplayName", &entry.display_name)?;
        set("DisplayVersion", &entry.version)?;
        set("Publisher", &entry.publisher)?;
        set(
            "InstallLocation",
            &entry.install_location.display().to_string(),
        )?;
        set("DisplayIcon", &entry.display_icon.display().to_string())?;
        set("UninstallString", &entry.uninstall_command)?;
        set("QuietUninstallString", &entry.quiet_uninstall_command)?;
        set("URLInfoAbout", &entry.homepage)?;
        set("InstallDate", &entry.install_date)?;
        reg.set_value("EstimatedSize", &entry.estimated_size_kb)
            .map_err(err)?;
        reg.set_value("NoModify", &1u32).map_err(err)?;
        reg.set_value("NoRepair", &1u32).map_err(err)?;
        Ok(())
    }

    pub fn install_location(key: &str) -> Option<PathBuf> {
        let reg = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(key, KEY_READ)
            .ok()?;
        let location: String = reg.get_value("InstallLocation").ok()?;
        (!location.is_empty()).then(|| PathBuf::from(location))
    }

    pub fn remove(key: &str) -> Result<(), Error> {
        match RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(key) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(err(e)),
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;

    pub fn write(_: &str, _: &UninstallEntry) -> Result<(), Error> {
        Err(Error::Registry("only available on Windows".into()))
    }
    pub fn install_location(_: &str) -> Option<PathBuf> {
        None
    }
    pub fn remove(_: &str) -> Result<(), Error> {
        Ok(())
    }
}

pub(crate) use imp::{install_location, remove, write};

/// Quotes a path for use inside a command line.
pub(crate) fn quoted(path: &Path) -> String {
    format!("\"{}\"", path.display())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn entry(dir: &Path) -> UninstallEntry {
        UninstallEntry {
            display_name: "Test App".into(),
            version: "1.2.3".into(),
            publisher: "me".into(),
            install_location: dir.to_owned(),
            display_icon: dir.join("a.exe"),
            uninstall_command: format!("{} --uninstall", quoted(&dir.join("s.exe"))),
            quiet_uninstall_command: format!("{} --uninstall --silent", quoted(&dir.join("s.exe"))),
            homepage: "https://example.invalid".into(),
            estimated_size_kb: 1234,
            install_date: "20261216".into(),
        }
    }

    #[test]
    fn write_read_remove_round_trip_in_a_scratch_key() {
        let key = format!(
            r"Software\em4-aio-suite-test-{}-registry",
            std::process::id()
        );
        let dir = PathBuf::from(r"C:\Some Where\App");
        assert_eq!(install_location(&key), None);
        write(&key, &entry(&dir)).unwrap();
        assert_eq!(install_location(&key), Some(dir));
        remove(&key).unwrap();
        assert_eq!(install_location(&key), None);
        remove(&key).unwrap(); // removing twice is fine
    }
}
