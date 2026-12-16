//! EM4 AIO Suite setup: installer, updater and uninstaller in one program.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod args;
mod log;
mod ops;
mod payload;
mod strings;

#[cfg(windows)]
mod gui;

#[cfg(windows)]
mod app {
    use std::process::ExitCode;

    use em4_core::Lang;

    use crate::args::{Args, Mode};
    use crate::ops::{self, Request};
    use crate::strings::{Key, tr, tr1};
    use crate::{gui, log};

    fn show(lang: Lang, text: &str, icon: nwg::MessageIcons) {
        let params = nwg::MessageParams {
            title: tr(lang, Key::WindowTitle),
            content: text,
            buttons: nwg::MessageButtons::Ok,
            icons: icon,
        };
        nwg::message(&params);
    }

    fn confirm(lang: Lang, text: &str) -> bool {
        let params = nwg::MessageParams {
            title: tr(lang, Key::WindowTitle),
            content: text,
            buttons: nwg::MessageButtons::YesNo,
            icons: nwg::MessageIcons::Question,
        };
        nwg::message(&params) == nwg::MessageChoice::Yes
    }

    /// Segoe UI 9 pt, the standard Windows UI font.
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

    pub fn main() -> ExitCode {
        let _ = nwg::init();
        use_system_font();
        let args = match Args::parse(std::env::args().skip(1)) {
            Ok(args) => args,
            Err(why) => {
                let lang = Lang::from_environment();
                show(
                    lang,
                    &tr1(lang, Key::BadOption, &why),
                    nwg::MessageIcons::Error,
                );
                return ExitCode::from(2);
            }
        };
        let lang = args.lang.unwrap_or_else(Lang::from_environment);
        log::line(&format!("start: {:?}", args.mode));
        let ok = match &args.mode {
            Mode::Install if args.silent => silent_install(&args, lang),
            Mode::Install => match gui::run(lang) {
                Ok(()) => true,
                Err(e) => {
                    show(lang, &e.to_string(), nwg::MessageIcons::Error);
                    false
                }
            },
            Mode::Update => update(&args, lang),
            Mode::Uninstall => uninstall(&args, lang),
            Mode::UninstallStage2(dir) => uninstall_stage2(&args, lang, dir),
        };
        if ok {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }

    fn silent_install(args: &Args, lang: Lang) -> bool {
        let request = Request {
            dir: args.dir.clone(),
            desktop_shortcut: args.desktop_shortcut,
            keep_shortcuts: false,
        };
        match ops::install(&request, &mut |_, _| {}) {
            Ok(_) => true,
            Err(e) => {
                log::line(&format!("install failed: {e:?}"));
                // silent means no window
                let _ = lang;
                false
            }
        }
    }

    fn update(args: &Args, lang: Lang) -> bool {
        match ops::update(args.wait_pid, args.restart) {
            Ok(()) => true,
            Err(e) => {
                log::line(&format!("update failed: {e:?}"));
                let text = tr1(lang, Key::UpdateFailed, &ops::describe(lang, &e));
                show(lang, &text, nwg::MessageIcons::Error);
                false
            }
        }
    }

    fn uninstall(args: &Args, lang: Lang) -> bool {
        let Some(dir) = ops::uninstall_target() else {
            if !args.silent {
                show(lang, tr(lang, Key::NotInstalled), nwg::MessageIcons::Info);
            }
            return false;
        };
        if !args.silent
            && !confirm(
                lang,
                &tr1(lang, Key::ConfirmUninstall, &dir.display().to_string()),
            )
        {
            return true;
        }
        match ops::start_uninstall_stage2(&dir, args.silent, lang) {
            Ok(()) => true,
            Err(why) => {
                log::line(&format!("uninstall stage 1 failed: {why}"));
                if !args.silent {
                    show(lang, &why, nwg::MessageIcons::Error);
                }
                false
            }
        }
    }

    fn uninstall_stage2(args: &Args, lang: Lang, dir: &std::path::Path) -> bool {
        // the first stage's process must be gone before its file can be deleted
        if let Some(pid) = args.wait_pid {
            em4_install::wait_for_exit(pid, std::time::Duration::from_secs(30));
        }
        let (text, complete) = ops::finish_uninstall(dir, lang);
        if !args.silent {
            let icon = if complete {
                nwg::MessageIcons::Info
            } else {
                nwg::MessageIcons::Warning
            };
            show(lang, &text, icon);
        }
        ops::delete_self_later();
        complete
    }
}

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    app::main()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("The EM4 AIO Suite setup is only available on Windows.");
}
