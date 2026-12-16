//! EM4 AIO Suite: plain Windows GUI.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod gui;

#[cfg(windows)]
fn main() {
    use em4_core::Lang;

    if nwg::init().is_err() {
        return;
    }
    use_system_font();
    if let Err(err) = gui::run(Lang::from_environment()) {
        let params = nwg::MessageParams {
            title: "EM4 AIO Suite",
            content: &err.to_string(),
            buttons: nwg::MessageButtons::Ok,
            icons: nwg::MessageIcons::Error,
        };
        nwg::message(&params);
    }
}

/// Segoe UI 9 pt, the standard Windows UI font, instead of the legacy dialog font.
#[cfg(windows)]
fn use_system_font() {
    let mut font = nwg::Font::default();
    let built = nwg::Font::builder()
        .family("Segoe UI")
        .size_absolute(12)
        .build(&mut font);
    if built.is_ok() {
        nwg::Font::set_global_default(Some(font));
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("The EM4 AIO Suite GUI is only available on Windows; use em4-suite-cli.");
}
