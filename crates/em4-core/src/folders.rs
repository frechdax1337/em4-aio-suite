//! Well-known per-user folders.

use std::ffi::OsString;
use std::path::PathBuf;

/// The Desktop folder: the shell's answer (follows OneDrive redirection), else `%USERPROFILE%\Desktop`.
pub fn desktop() -> Option<PathBuf> {
    known_desktop().or_else(|| below(std::env::var_os("USERPROFILE"), &["Desktop"]))
}

/// The per-user Start Menu "Programs" folder.
pub fn programs() -> Option<PathBuf> {
    known_programs().or_else(|| {
        below(
            std::env::var_os("APPDATA"),
            &["Microsoft", "Windows", "Start Menu", "Programs"],
        )
    })
}

/// `%LOCALAPPDATA%`.
pub fn local_app_data() -> Option<PathBuf> {
    known_local_app_data().or_else(|| below(std::env::var_os("LOCALAPPDATA"), &[]))
}

fn below(base: Option<OsString>, parts: &[&str]) -> Option<PathBuf> {
    base.filter(|p| !p.is_empty()).map(|base| {
        parts
            .iter()
            .fold(PathBuf::from(base), |p, part| p.join(part))
    })
}

#[cfg(windows)]
fn known(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;

    let mut raw: *mut u16 = std::ptr::null_mut();
    // SAFETY: `raw` is a valid out-pointer. On success the shell stores a NUL-terminated UTF-16
    // string allocated with CoTaskMemAlloc there; it is read once, within its length, and freed
    // with CoTaskMemFree below (also on failure, where freeing a null pointer is allowed).
    let path = unsafe {
        let hr = SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut raw);
        let path = (hr >= 0 && !raw.is_null()).then(|| {
            let len = (0..).take_while(|&i| *raw.add(i) != 0).count();
            OsString::from_wide(std::slice::from_raw_parts(raw, len))
        });
        CoTaskMemFree(raw.cast());
        path
    };
    path.map(PathBuf::from)
}

#[cfg(windows)]
fn known_desktop() -> Option<PathBuf> {
    known(&windows_sys::Win32::UI::Shell::FOLDERID_Desktop)
}

#[cfg(windows)]
fn known_programs() -> Option<PathBuf> {
    known(&windows_sys::Win32::UI::Shell::FOLDERID_Programs)
}

#[cfg(windows)]
fn known_local_app_data() -> Option<PathBuf> {
    known(&windows_sys::Win32::UI::Shell::FOLDERID_LocalAppData)
}

#[cfg(not(windows))]
fn known_desktop() -> Option<PathBuf> {
    None
}

#[cfg(not(windows))]
fn known_programs() -> Option<PathBuf> {
    None
}

#[cfg(not(windows))]
fn known_local_app_data() -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_to_environment_folders() {
        assert_eq!(
            below(Some("C:\\Users\\me".into()), &["Desktop"]),
            Some(PathBuf::from("C:\\Users\\me").join("Desktop"))
        );
        assert_eq!(below(Some(OsString::new()), &["Desktop"]), None);
        assert_eq!(below(None, &["Desktop"]), None);
    }

    #[cfg(windows)]
    #[test]
    fn the_shell_knows_these_folders() {
        for folder in [desktop(), programs(), local_app_data()] {
            let folder = folder.expect("known folder");
            assert!(folder.is_absolute(), "{}", folder.display());
        }
        assert!(programs().unwrap().ends_with("Programs"));
    }
}
