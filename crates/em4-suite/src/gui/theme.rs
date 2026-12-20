//! Look of the window: fonts and the white page colour.
//!
//! Everything still is a plain Windows control; this only picks the fonts and makes the
//! window background match the white body of the tab pages.

use std::ptr::null;

use nwg::NwgError;
use windows_sys::Win32::Graphics::Gdi::{CreateSolidBrush, InvalidateRect};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, GCLP_HBRBACKGROUND, MSGFLT_ALLOW, SetClassLongPtrW,
};

/// Background of the window and of the tab pages.
pub const WHITE: [u8; 3] = [255, 255, 255];

/// Secondary text (hints, details).
pub const MUTED: [u8; 3] = [105, 105, 105];

/// The few fonts beyond the default one. They must outlive the controls that use them.
#[derive(Default)]
pub struct Fonts {
    /// Program name in the header.
    pub title: nwg::Font,
    /// Section headings.
    pub heading: nwg::Font,
    /// The one button that matters on a page.
    pub primary: nwg::Font,
}

impl Fonts {
    pub fn build() -> Result<Self, NwgError> {
        let mut fonts = Self::default();
        let semibold = |px: u32, out: &mut nwg::Font| {
            nwg::Font::builder()
                .family("Segoe UI")
                .size_absolute(px)
                .weight(600)
                .build(out)
        };
        semibold(26, &mut fonts.title)?;
        semibold(16, &mut fonts.heading)?;
        semibold(14, &mut fonts.primary)?;
        Ok(fonts)
    }
}

/// Makes the background of the main window white, like the body of the tab pages.
pub fn paint_window_white(window: &nwg::Window) {
    let Some(hwnd) = window.handle.hwnd() else {
        return;
    };
    // SAFETY: `hwnd` is the live main window; the brush is owned by the window class from now
    // on and lives as long as the process, so it is deliberately never deleted.
    unsafe {
        let brush = CreateSolidBrush(rgb(WHITE));
        SetClassLongPtrW(hwnd.cast(), GCLP_HBRBACKGROUND, brush as isize);
        InvalidateRect(hwnd.cast(), null(), 1);
    }
}

/// Lets Explorer drop files onto the window even when the suite runs as administrator (Windows
/// blocks drag and drop between different rights otherwise). Harmless for a normal window.
pub fn allow_drops_from_explorer(window: &nwg::Window) {
    const WM_DROPFILES: u32 = 0x0233;
    const WM_COPYGLOBALDATA: u32 = 0x0049;
    let Some(hwnd) = window.handle.hwnd() else {
        return;
    };
    for message in [WM_DROPFILES, WM_COPYGLOBALDATA] {
        // SAFETY: `hwnd` is the live main window; the optional out parameter is passed as null.
        unsafe {
            ChangeWindowMessageFilterEx(hwnd.cast(), message, MSGFLT_ALLOW, std::ptr::null_mut());
        }
    }
}

/// A GDI colour value (0x00BBGGRR).
pub const fn rgb([r, g, b]: [u8; 3]) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_values_are_blue_green_red() {
        assert_eq!(rgb([0x11, 0x22, 0x33]), 0x0033_2211);
        assert_eq!(rgb(WHITE), 0x00FF_FFFF);
    }
}
