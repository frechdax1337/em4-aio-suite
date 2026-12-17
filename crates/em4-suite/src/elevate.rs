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

/// Does this process run with administrator rights (an elevated token)?
#[cfg(windows)]
pub fn is_elevated() -> bool {
    use std::mem::size_of;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let mut token = std::ptr::null_mut();
    // SAFETY: `token` is a valid out pointer; the handle is closed again below, and the
    // information buffer is a properly sized TOKEN_ELEVATION that outlives the call.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut returned = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        );
        CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

#[cfg(not(windows))]
pub fn is_elevated() -> bool {
    false
}

#[cfg(not(windows))]
pub fn restart_as_admin() -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "only available on Windows",
    ))
}
