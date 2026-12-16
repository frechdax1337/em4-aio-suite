//! Restarting the suite with administrator rights (UAC prompt).

use std::io;

/// Starts the current executable again via the `runas` verb. The caller should exit afterwards.
/// Fails if the user declines the UAC prompt.
#[cfg(windows)]
pub fn restart_as_admin() -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
        s.as_ref().encode_wide().chain(Some(0)).collect()
    }

    let exe = wide(std::env::current_exe()?);
    let verb = wide("runas");
    // SAFETY: both strings are NUL-terminated UTF-16 buffers that outlive the call; all other
    // pointer arguments are documented as optional and passed as null.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            exe.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecuteW returns a value greater than 32 on success.
    if result as usize > 32 {
        Ok(())
    } else {
        Err(io::Error::other(
            "the elevation request was declined or failed",
        ))
    }
}

#[cfg(not(windows))]
pub fn restart_as_admin() -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "only available on Windows",
    ))
}
