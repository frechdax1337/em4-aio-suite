//! Waiting for the program that started the updater to quit.

use std::time::Duration;

/// Waits until process `pid` has exited, at most `timeout`. Returns `true` when it is gone
/// (or cannot be watched, e.g. because it is already gone), `false` on timeout.
#[cfg(windows)]
pub fn wait_for_exit(pid: u32, timeout: Duration) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };

    // SAFETY: plain Win32 calls. The handle is only used while valid and closed exactly once.
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            return true;
        }
        let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX - 1);
        let result = WaitForSingleObject(handle, millis);
        CloseHandle(handle);
        result != WAIT_TIMEOUT
    }
}

#[cfg(not(windows))]
pub fn wait_for_exit(_pid: u32, _timeout: Duration) -> bool {
    true
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::process::Command;
    use std::time::Instant;

    #[test]
    fn returns_once_the_process_has_ended() {
        let mut child = Command::new("cmd")
            .args(["/c", "ping -n 2 127.0.0.1 >nul"])
            .spawn()
            .unwrap();
        let start = Instant::now();
        assert!(wait_for_exit(child.id(), Duration::from_secs(20)));
        assert!(start.elapsed() < Duration::from_secs(19));
        child.wait().unwrap();
    }

    #[test]
    fn times_out_for_a_running_process() {
        let mut child = Command::new("cmd")
            .args(["/c", "ping -n 6 127.0.0.1 >nul"])
            .spawn()
            .unwrap();
        assert!(!wait_for_exit(child.id(), Duration::from_millis(200)));
        child.kill().unwrap();
        child.wait().unwrap();
    }

    #[test]
    fn a_missing_process_counts_as_gone() {
        assert!(wait_for_exit(u32::MAX - 7, Duration::from_millis(100)));
    }
}
