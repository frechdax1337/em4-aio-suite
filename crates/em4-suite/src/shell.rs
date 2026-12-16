//! Locating the user's Desktop folder.

use std::ffi::OsString;
use std::path::PathBuf;

/// The Desktop folder: the shell's answer (follows OneDrive redirection), else `%USERPROFILE%\Desktop`.
pub fn desktop_dir() -> Option<PathBuf> {
    known_desktop().or_else(|| desktop_below(std::env::var_os("USERPROFILE")))
}

fn desktop_below(user_profile: Option<OsString>) -> Option<PathBuf> {
    user_profile
        .filter(|p| !p.is_empty())
        .map(|p| PathBuf::from(p).join("Desktop"))
}

#[cfg(windows)]
fn known_desktop() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, SHGetKnownFolderPath};

    let mut raw: *mut u16 = std::ptr::null_mut();
    // SAFETY: `raw` is a valid out-pointer. On success the shell stores a NUL-terminated UTF-16
    // string allocated with CoTaskMemAlloc there; it is read once, within its length, and freed
    // with CoTaskMemFree below (also on failure, where freeing a null pointer is allowed).
    let path = unsafe {
        let hr = SHGetKnownFolderPath(&FOLDERID_Desktop, 0, std::ptr::null_mut(), &mut raw);
        let path = (hr >= 0 && !raw.is_null()).then(|| {
            let len = (0..).take_while(|&i| *raw.add(i) != 0).count();
            OsString::from_wide(std::slice::from_raw_parts(raw, len))
        });
        CoTaskMemFree(raw.cast());
        path
    };
    path.map(PathBuf::from)
}

#[cfg(not(windows))]
fn known_desktop() -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_to_user_profile() {
        assert_eq!(
            desktop_below(Some(OsString::from(r"C:\Users\x"))),
            Some(PathBuf::from(r"C:\Users\x").join("Desktop"))
        );
        assert_eq!(desktop_below(Some(OsString::new())), None);
        assert_eq!(desktop_below(None), None);
    }
}
