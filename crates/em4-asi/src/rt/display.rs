//! Desktop resolution of the monitor under the mouse pointer.

use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::Graphics::Gdi::{
    DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, GetMonitorInfoW,
    MONITOR_DEFAULTTOPRIMARY, MONITORINFOEXW, MonitorFromPoint,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

/// Physical pixel size of the current display mode of the monitor under the
/// cursor (primary monitor if the cursor position is unavailable).
/// `EnumDisplaySettings` is used instead of window metrics so DPI
/// virtualisation of this (DPI-unaware) process cannot shrink the answer.
pub fn desktop_resolution() -> Option<(u32, u32)> {
    // SAFETY: all out-structures are zero-initialised with their size fields set as the API requires.
    unsafe {
        let mut point = POINT { x: 0, y: 0 };
        GetCursorPos(&mut point);
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTOPRIMARY);
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(monitor, &mut info as *mut _ as *mut _) == 0 {
            return None;
        }
        let mut mode: DEVMODEW = std::mem::zeroed();
        mode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        if EnumDisplaySettingsW(info.szDevice.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode) == 0 {
            return None;
        }
        Some((mode.dmPelsWidth, mode.dmPelsHeight))
    }
}
