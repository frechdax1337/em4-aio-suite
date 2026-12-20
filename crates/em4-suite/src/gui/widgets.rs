//! Thin helpers around the native-windows-gui builders (plain system controls only).

use std::sync::OnceLock;

use nwg::{ControlHandle, NwgError};
use windows_sys::Win32::Graphics::Gdi::{CreateSolidBrush, SetBkColor, SetTextColor};

use super::theme::{self, MUTED, WHITE};

pub type Pos = (i32, i32);
pub type Size = (i32, i32);
pub type Built = Result<(), NwgError>;

pub fn button(
    out: &mut nwg::Button,
    parent: impl Into<ControlHandle>,
    text: &str,
    pos: Pos,
    size: Size,
) -> Built {
    nwg::Button::builder()
        .parent(parent)
        .text(text)
        .position(pos)
        .size(size)
        .build(out)
}

/// The body of a tab page is white, while static controls default to the dialog grey; text
/// placed directly on a page gets the page colour so it does not show up as grey strips.
const PAGE: Option<[u8; 3]> = Some(WHITE);

/// A label directly on a tab page (not inside a grey frame).
pub fn page_label(
    out: &mut nwg::Label,
    parent: impl Into<ControlHandle>,
    text: &str,
    pos: Pos,
    size: Size,
) -> Built {
    nwg::Label::builder()
        .parent(parent)
        .text(text)
        .position(pos)
        .size(size)
        .background_color(PAGE)
        .build(out)
}

/// A label in a different font (headings, the program name).
pub fn styled_label(
    out: &mut nwg::Label,
    parent: impl Into<ControlHandle>,
    text: &str,
    pos: Pos,
    size: Size,
    font: &nwg::Font,
) -> Built {
    nwg::Label::builder()
        .parent(parent)
        .text(text)
        .position(pos)
        .size(size)
        .font(Some(font))
        .background_color(PAGE)
        .build(out)
}

/// A label in grey, for hints and details.
pub fn muted_label(
    out: &mut nwg::Label,
    parent: impl Into<ControlHandle>,
    text: &str,
    pos: Pos,
    size: Size,
) -> Built {
    let parent: ControlHandle = parent.into();
    page_label(out, parent, text, pos, size)?;
    if let (Some(child), true) = (out.handle.hwnd(), parent.hwnd().is_some()) {
        let child = child as usize;
        // Bound after the label's own background handler, so it answers first. The id differs
        // from the one the label uses for itself (the child's handle).
        let bound =
            nwg::bind_raw_event_handler(&parent, child ^ (1 << 40), move |_, msg, hdc, from| {
                const WM_CTLCOLORSTATIC: u32 = 0x0138;
                if msg != WM_CTLCOLORSTATIC || from as usize != child {
                    return None;
                }
                // SAFETY: for WM_CTLCOLORSTATIC `hdc` is the device context the control is about to
                // draw into; the brush is a process-wide white one that is never freed.
                unsafe {
                    SetTextColor(hdc as _, theme::rgb(MUTED));
                    SetBkColor(hdc as _, theme::rgb(WHITE));
                }
                Some(white_brush() as isize)
            });
        // the handler lives as long as the window; a failure only costs the grey colour
        drop(bound);
    }
    Ok(())
}

/// One white brush for the whole process.
fn white_brush() -> usize {
    static BRUSH: OnceLock<usize> = OnceLock::new();
    // SAFETY: plain GDI call without pointers; the brush is never deleted.
    *BRUSH.get_or_init(|| unsafe { CreateSolidBrush(theme::rgb(WHITE)) } as usize)
}

/// The button that matters on a page: bigger text.
pub fn primary_button(
    out: &mut nwg::Button,
    parent: impl Into<ControlHandle>,
    text: &str,
    pos: Pos,
    size: Size,
    font: &nwg::Font,
) -> Built {
    nwg::Button::builder()
        .parent(parent)
        .text(text)
        .position(pos)
        .size(size)
        .font(Some(font))
        .build(out)
}

/// A thin grey line.
pub fn divider(
    out: &mut nwg::Label,
    parent: impl Into<ControlHandle>,
    pos: Pos,
    width: i32,
) -> Built {
    nwg::Label::builder()
        .parent(parent)
        .position(pos)
        .size((width, 1))
        .background_color(Some([222, 222, 222]))
        .build(out)
}

/// A check box directly on a tab page (not inside a grey frame).
pub fn page_checkbox(
    out: &mut nwg::CheckBox,
    parent: impl Into<ControlHandle>,
    text: &str,
    pos: Pos,
    size: Size,
) -> Built {
    nwg::CheckBox::builder()
        .parent(parent)
        .text(text)
        .position(pos)
        .size(size)
        .background_color(PAGE)
        .build(out)
}

pub fn text_input(
    out: &mut nwg::TextInput,
    parent: impl Into<ControlHandle>,
    pos: Pos,
    size: Size,
    readonly: bool,
) -> Built {
    nwg::TextInput::builder()
        .parent(parent)
        .position(pos)
        .size(size)
        .readonly(readonly)
        .build(out)
}

/// A read-only, scrolling, multi-line text box.
pub fn output_box(
    out: &mut nwg::TextBox,
    parent: impl Into<ControlHandle>,
    pos: Pos,
    size: Size,
) -> Built {
    nwg::TextBox::builder()
        .parent(parent)
        .position(pos)
        .size(size)
        .readonly(true)
        .flags(
            nwg::TextBoxFlags::VISIBLE
                | nwg::TextBoxFlags::VSCROLL
                | nwg::TextBoxFlags::AUTOVSCROLL,
        )
        .build(out)
}

pub fn set_checked(checkbox: &nwg::CheckBox, checked: bool) {
    checkbox.set_check_state(if checked {
        nwg::CheckBoxState::Checked
    } else {
        nwg::CheckBoxState::Unchecked
    });
}

pub fn is_checked(checkbox: &nwg::CheckBox) -> bool {
    checkbox.check_state() == nwg::CheckBoxState::Checked
}

/// Converts any line ending to the CR LF that edit controls need.
pub fn to_crlf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

pub fn open_dialog(
    out: &mut nwg::FileDialog,
    action: nwg::FileDialogAction,
    title: &str,
    filters: Option<&str>,
) -> Built {
    let mut builder = nwg::FileDialog::builder().title(title).action(action);
    if let Some(filters) = filters {
        builder = builder.filters(filters);
    }
    builder.build(out)
}

/// Shows `dialog` and returns the chosen path.
pub fn pick(dialog: &nwg::FileDialog, parent: &nwg::Window) -> Option<std::path::PathBuf> {
    if !dialog.run(Some(parent)) {
        return None;
    }
    dialog
        .get_selected_item()
        .ok()
        .map(std::path::PathBuf::from)
}

pub fn confirm(title: &str, text: &str) -> bool {
    let params = nwg::MessageParams {
        title,
        content: text,
        buttons: nwg::MessageButtons::YesNo,
        icons: nwg::MessageIcons::Question,
    };
    nwg::message(&params) == nwg::MessageChoice::Yes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises_line_endings() {
        assert_eq!(to_crlf("a\nb\r\nc"), "a\r\nb\r\nc");
    }
}
