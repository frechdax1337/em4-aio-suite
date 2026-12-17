//! Thin helpers around the native-windows-gui builders (plain system controls only).

use nwg::{ControlHandle, NwgError};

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

pub fn label(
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
        .build(out)
}

/// The body of a tab page is white, while static controls default to the dialog grey; text
/// placed directly on a page gets the page colour so it does not show up as grey strips.
const PAGE: Option<[u8; 3]> = Some([255, 255, 255]);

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

pub fn checkbox(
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
