//! The install window: logo, folder, two options, progress.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use em4_core::Lang;
use em4_install::{Locations, UNINSTALL_KEY, installed_dir, launch_gui};
use nwg::{ControlHandle, Event, EventData, NwgError};

use crate::ops::{self, Request, SetupError, VERSION};
use crate::strings::{Key, tr, tr1};

static LOGO_BMP: &[u8] = include_bytes!("../../../assets/setup-logo.bmp");
static ICON: &[u8] = include_bytes!("../../../assets/icon.ico");

/// What the install thread reports: where it installed and what went wrong on the side.
type Outcome = Result<(Locations, Vec<String>), SetupError>;

/// Progress and outcome of the install thread, read by the UI thread.
#[derive(Default)]
struct Shared {
    done: AtomicUsize,
    total: AtomicUsize,
    result: Mutex<Option<Outcome>>,
}

#[derive(Default)]
struct App {
    lang: Lang,
    existing: Option<PathBuf>,
    window: nwg::Window,
    notice: nwg::Notice,
    window_icon: nwg::Icon,
    logo_bitmap: nwg::Bitmap,
    logo: nwg::ImageFrame,
    title_font: nwg::Font,
    title: nwg::Label,
    version: nwg::Label,
    intro: nwg::Label,
    folder_label: nwg::Label,
    folder: nwg::TextInput,
    browse: nwg::Button,
    desktop: nwg::CheckBox,
    start_after: nwg::CheckBox,
    note: nwg::Label,
    progress: nwg::ProgressBar,
    status: nwg::Label,
    primary: nwg::Button,
    cancel: nwg::Button,
    folder_dialog: nwg::FileDialog,
    shared: Arc<Shared>,
    installing: Cell<bool>,
    finished: RefCell<Option<Locations>>,
}

/// Shows the wizard and returns when it is closed.
pub fn run(lang: Lang) -> Result<(), NwgError> {
    let app = App::build(lang)?;
    let weak = Rc::downgrade(&app);
    let handler = nwg::full_bind_event_handler(&app.window.handle, move |event, data, handle| {
        if let Some(app) = weak.upgrade() {
            app.on_event(event, &data, handle);
        }
    });
    nwg::dispatch_thread_events();
    nwg::unbind_event_handler(&handler);
    Ok(())
}

impl App {
    fn build(lang: Lang) -> Result<Rc<Self>, NwgError> {
        let mut app = App {
            lang,
            existing: installed_dir(UNINSTALL_KEY),
            ..App::default()
        };
        let updating = app.existing.is_some();
        let text = |key| tr(lang, key);

        // a failure here only costs the title-bar icon
        let icon = nwg::Icon::builder()
            .source_bin(Some(ICON))
            .size(Some((32, 32)))
            .build(&mut app.window_icon)
            .is_ok();
        nwg::Window::builder()
            .icon(icon.then_some(&app.window_icon))
            .flags(
                nwg::WindowFlags::WINDOW
                    | nwg::WindowFlags::MINIMIZE_BOX
                    | nwg::WindowFlags::VISIBLE,
            )
            .size((520, 392))
            .center(true)
            .title(text(Key::WindowTitle))
            .build(&mut app.window)?;
        nwg::Notice::builder()
            .parent(&app.window)
            .build(&mut app.notice)?;

        nwg::Bitmap::builder()
            .source_bin(Some(LOGO_BMP))
            .build(&mut app.logo_bitmap)?;
        nwg::ImageFrame::builder()
            .parent(&app.window)
            .position((20, 18))
            .size((96, 96))
            .bitmap(Some(&app.logo_bitmap))
            .build(&mut app.logo)?;

        nwg::Font::builder()
            .family("Segoe UI")
            .size_absolute(30)
            .weight(600)
            .build(&mut app.title_font)?;
        nwg::Label::builder()
            .parent(&app.window)
            .text(text(Key::Product))
            .font(Some(&app.title_font))
            .position((132, 22))
            .size((370, 40))
            .build(&mut app.title)?;
        nwg::Label::builder()
            .parent(&app.window)
            .text(&tr1(lang, Key::VersionLine, VERSION))
            .position((134, 64))
            .size((370, 20))
            .build(&mut app.version)?;
        nwg::Label::builder()
            .parent(&app.window)
            .text(text(Key::Intro))
            .position((134, 88))
            .size((370, 40))
            .build(&mut app.intro)?;

        nwg::Label::builder()
            .parent(&app.window)
            .text(text(Key::FolderLabel))
            .position((20, 140))
            .size((300, 20))
            .build(&mut app.folder_label)?;
        let default_dir = app
            .existing
            .clone()
            .or_else(em4_install::default_install_dir)
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        nwg::TextInput::builder()
            .parent(&app.window)
            .text(&default_dir)
            .position((20, 162))
            .size((384, 24))
            .build(&mut app.folder)?;
        nwg::Button::builder()
            .parent(&app.window)
            .text(text(Key::Browse))
            .position((412, 161))
            .size((88, 26))
            .build(&mut app.browse)?;

        nwg::CheckBox::builder()
            .parent(&app.window)
            .text(text(Key::DesktopShortcut))
            .position((20, 202))
            .size((480, 22))
            .build(&mut app.desktop)?;
        nwg::CheckBox::builder()
            .parent(&app.window)
            .text(text(Key::StartAfter))
            .position((20, 226))
            .size((480, 22))
            .check_state(nwg::CheckBoxState::Checked)
            .build(&mut app.start_after)?;
        nwg::Label::builder()
            .parent(&app.window)
            .text(text(Key::StartMenuNote))
            .position((20, 258))
            .size((480, 20))
            .build(&mut app.note)?;

        nwg::ProgressBar::builder()
            .parent(&app.window)
            .position((20, 296))
            .size((480, 18))
            .build(&mut app.progress)?;
        app.progress.set_visible(false);
        nwg::Label::builder()
            .parent(&app.window)
            .text("")
            .position((20, 318))
            .size((480, 20))
            .build(&mut app.status)?;

        let primary_text = if updating { Key::Update } else { Key::Install };
        nwg::Button::builder()
            .parent(&app.window)
            .text(text(primary_text))
            .position((312, 348))
            .size((90, 28))
            .build(&mut app.primary)?;
        nwg::Button::builder()
            .parent(&app.window)
            .text(text(Key::Cancel))
            .position((410, 348))
            .size((90, 28))
            .build(&mut app.cancel)?;

        nwg::FileDialog::builder()
            .title(text(Key::PickFolderTitle))
            .action(nwg::FileDialogAction::OpenDirectory)
            .build(&mut app.folder_dialog)?;
        Ok(Rc::new(app))
    }

    fn on_event(&self, event: Event, data: &EventData, handle: ControlHandle) {
        match event {
            Event::OnButtonClick if handle == self.primary.handle => {
                if self.finished.borrow().is_some() {
                    self.finish();
                } else {
                    self.start_install();
                }
            }
            Event::OnButtonClick if handle == self.cancel.handle => {
                if !self.installing.get() {
                    nwg::stop_thread_dispatch();
                }
            }
            Event::OnButtonClick if handle == self.browse.handle => self.browse_folder(),
            Event::OnNotice => self.poll_install(),
            Event::OnWindowClose if handle == self.window.handle => {
                if self.installing.get() {
                    if let EventData::OnWindowClose(close) = data {
                        close.close(false);
                    }
                } else {
                    nwg::stop_thread_dispatch();
                }
            }
            _ => {}
        }
    }

    fn browse_folder(&self) {
        if !self.folder_dialog.run(Some(&self.window)) {
            return;
        }
        if let Ok(path) = self.folder_dialog.get_selected_item() {
            self.folder.set_text(&path.to_string_lossy());
        }
    }

    fn start_install(&self) {
        let lang = self.lang;
        let text = self.folder.text();
        let dir = PathBuf::from(text.trim());
        if !dir.is_absolute() || dir.file_name().is_none() {
            self.status.set_text(tr(lang, Key::BadFolder));
            return;
        }
        let request = Request {
            dir: Some(dir),
            desktop_shortcut: self.desktop.check_state() == nwg::CheckBoxState::Checked,
            keep_shortcuts: false,
        };

        self.installing.set(true);
        self.set_inputs_enabled(false);
        self.status.set_text(tr(lang, Key::Installing));
        self.progress.set_range(0..100);
        self.progress.set_pos(0);
        self.progress.set_visible(true);

        let shared = self.shared.clone();
        let sender = self.notice.sender();
        thread::spawn(move || {
            let result = ops::install(&request, &mut |done, total| {
                shared.done.store(done, Ordering::SeqCst);
                shared.total.store(total, Ordering::SeqCst);
                sender.notice();
            });
            let result = result.map(|(locations, installed)| (locations, installed.warnings));
            *shared.result.lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
            sender.notice();
        });
    }

    fn poll_install(&self) {
        let total = self.shared.total.load(Ordering::SeqCst).max(1);
        let done = self.shared.done.load(Ordering::SeqCst);
        self.progress
            .set_pos(u32::try_from(done * 100 / total).unwrap_or(100));

        let result = self
            .shared
            .result
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let Some(result) = result else {
            return;
        };
        self.installing.set(false);
        let lang = self.lang;
        match result {
            Ok((locations, warnings)) => {
                let dir = locations.install_dir.display().to_string();
                let message = if warnings.is_empty() {
                    tr1(lang, Key::Done, &dir)
                } else {
                    tr1(lang, Key::DoneWithWarnings, &warnings.join("\n"))
                };
                self.status.set_text(&message.replace('\n', " "));
                self.progress.set_pos(100);
                self.cancel.set_visible(false);
                self.primary.set_text(tr(lang, Key::Finish));
                self.primary.set_enabled(true);
                *self.finished.borrow_mut() = Some(locations);
            }
            Err(error) => {
                let text = tr1(lang, Key::InstallFailed, &ops::describe(lang, &error));
                self.progress.set_visible(false);
                self.status.set_text(&text.replace('\n', " "));
                nwg::modal_error_message(&self.window, tr(lang, Key::WindowTitle), &text);
                self.set_inputs_enabled(true);
            }
        }
    }

    /// Everything the user can change or press; off while installing.
    fn set_inputs_enabled(&self, enabled: bool) {
        self.primary.set_enabled(enabled);
        self.cancel.set_enabled(enabled);
        self.browse.set_enabled(enabled);
        self.folder.set_enabled(enabled);
        self.desktop.set_enabled(enabled);
        self.start_after.set_enabled(enabled);
    }

    fn finish(&self) {
        let locations = self.finished.borrow_mut().take();
        if let Some(locations) = locations {
            if self.start_after.check_state() == nwg::CheckBoxState::Checked {
                let _ = launch_gui(&locations);
            }
        }
        nwg::stop_thread_dispatch();
    }
}
