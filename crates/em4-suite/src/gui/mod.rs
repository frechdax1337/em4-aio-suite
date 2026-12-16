//! The plain Win32 window: game selection row, three tabs and a log box.

mod memory_tab;
mod mods_tab;
mod widescreen_tab;
mod widgets;
mod worker;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use em4_core::{GameInstall, Lang};
use em4_suite::strings::{Key, tr, tr_args};
use em4_suite::{elevate, ops, settings};
use nwg::{ControlHandle, Event, EventData, NwgError};

use memory_tab::MemoryTab;
use mods_tab::ModsTab;
use widescreen_tab::WidescreenTab;
use worker::{Msg, Queue, Reporter};

/// Everything a button can trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Browse,
    Detect,
    RestartAdmin,
    MemoryPatch,
    MemoryRestore,
    MemoryUnpatch,
    MemoryBackup,
    WidescreenInstall,
    WidescreenUninstall,
    WidescreenLog,
    WidescreenSave,
    WidescreenDesktopToggled,
    ModsInstall,
    ModsInstallFolder,
    ModsUninstall,
    ModsRefresh,
    ModsOpenFolder,
    ModsLaunch,
    ModsLaunchPlain,
    ModsShortcut,
}

#[derive(Default)]
struct State {
    game: Option<GameInstall>,
    detected: Vec<GameInstall>,
    busy: bool,
    /// A mod install hit an existing mod; ask once the worker has finished.
    pending_overwrite: Option<(PathBuf, String)>,
}

#[derive(Default)]
struct App {
    lang: Lang,
    window: nwg::Window,
    notice: nwg::Notice,
    game_label: nwg::Label,
    game_path: nwg::TextInput,
    browse: nwg::Button,
    detect: nwg::Button,
    detected: nwg::ComboBox<String>,
    restart_admin: nwg::Button,
    exe_dialog: nwg::FileDialog,
    tabs: nwg::TabsContainer,
    memory: MemoryTab,
    widescreen: WidescreenTab,
    mods: ModsTab,
    log: nwg::TextBox,
    queue: Queue,
    state: RefCell<State>,
    actions: Vec<(ControlHandle, Action)>,
}

/// Builds the window and runs the message loop until it is closed.
pub fn run(lang: Lang) -> Result<(), NwgError> {
    let app = App::build(lang)?;
    let weak = Rc::downgrade(&app);
    let handler = nwg::full_bind_event_handler(&app.window.handle, move |event, data, handle| {
        if let Some(app) = weak.upgrade() {
            app.on_event(event, &data, handle);
        }
    });
    app.startup();
    nwg::dispatch_thread_events();
    nwg::unbind_event_handler(&handler);
    Ok(())
}

impl App {
    fn build(lang: Lang) -> Result<Rc<Self>, NwgError> {
        let mut app = App {
            lang,
            ..App::default()
        };
        nwg::Window::builder()
            .flags(
                nwg::WindowFlags::WINDOW
                    | nwg::WindowFlags::MINIMIZE_BOX
                    | nwg::WindowFlags::VISIBLE,
            )
            .size((720, 600))
            .position((200, 100))
            .title(tr(lang, Key::AppTitle))
            .build(&mut app.window)?;
        nwg::Notice::builder()
            .parent(&app.window)
            .build(&mut app.notice)?;
        app.build_game_row()?;
        nwg::TabsContainer::builder()
            .parent(&app.window)
            .position((8, 74))
            .size((688, 352))
            .build(&mut app.tabs)?;
        app.memory.build(&app.tabs, lang)?;
        app.widescreen.build(&app.tabs, lang)?;
        app.mods.build(&app.tabs, lang)?;
        widgets::output_box(&mut app.log, &app.window, (8, 434), (688, 118))?;
        app.actions = app.collect_actions();
        Ok(Rc::new(app))
    }

    fn build_game_row(&mut self) -> Result<(), NwgError> {
        let lang = self.lang;
        let w = &self.window;
        widgets::label(
            &mut self.game_label,
            w,
            tr(lang, Key::GameExe),
            (8, 14),
            (115, 20),
        )?;
        widgets::text_input(&mut self.game_path, w, (145, 10), (350, 24), true)?;
        widgets::button(
            &mut self.browse,
            w,
            tr(lang, Key::Browse),
            (510, 9),
            (90, 26),
        )?;
        widgets::button(
            &mut self.detect,
            w,
            tr(lang, Key::Detect),
            (608, 9),
            (88, 26),
        )?;
        nwg::ComboBox::builder()
            .parent(w)
            .position((145, 40))
            .size((350, 200))
            .flags(nwg::ComboBoxFlags::VISIBLE)
            .build(&mut self.detected)?;
        self.detected.set_visible(false);
        widgets::button(
            &mut self.restart_admin,
            w,
            tr(lang, Key::RestartAdmin),
            (510, 40),
            (186, 26),
        )?;
        widgets::open_dialog(
            &mut self.exe_dialog,
            nwg::FileDialogAction::Open,
            tr(lang, Key::PickExeTitle),
            Some(tr(lang, Key::ExeFilter)),
        )
    }

    fn collect_actions(&self) -> Vec<(ControlHandle, Action)> {
        let mut actions = vec![
            (self.browse.handle, Action::Browse),
            (self.detect.handle, Action::Detect),
            (self.restart_admin.handle, Action::RestartAdmin),
        ];
        actions.extend(self.memory.actions());
        actions.extend(self.widescreen.actions());
        actions.extend(self.mods.actions());
        actions
    }

    // ------------------------------------------------------------ events

    fn on_event(&self, event: Event, data: &EventData, handle: ControlHandle) {
        match event {
            Event::OnNotice => self.drain_queue(),
            Event::OnComboxBoxSelection if handle == self.detected.handle => {
                self.choose_detected();
            }
            Event::OnButtonClick => {
                if let Some(&(_, action)) = self.actions.iter().find(|(h, _)| *h == handle) {
                    self.perform(action);
                }
            }
            Event::OnWindowClose if handle == self.window.handle => self.on_close(data),
            _ => {}
        }
    }

    fn on_close(&self, data: &EventData) {
        let lang = self.lang;
        let quit = !self.state.borrow().busy
            || widgets::confirm(tr(lang, Key::AppTitle), tr(lang, Key::QuitBusy));
        if quit {
            nwg::stop_thread_dispatch();
        } else if let EventData::OnWindowClose(close) = data {
            close.close(false);
        }
    }

    fn perform(&self, action: Action) {
        match action {
            Action::Browse => self.browse_for_game(),
            Action::Detect => self.detect_games(),
            Action::RestartAdmin => self.restart_as_admin(),
            Action::WidescreenDesktopToggled => self.apply_enabled(),
            Action::ModsRefresh => self.refresh_all(),
            Action::WidescreenLog => self.show_widescreen_log(),
            Action::ModsOpenFolder => self.open_mods_folder(),
            Action::ModsLaunch => self.launch(true),
            Action::ModsLaunchPlain => self.launch(false),
            Action::ModsShortcut => self.create_shortcut(),
            other => self.perform_job(other),
        }
    }

    /// Actions that need a game and run on a worker thread.
    fn perform_job(&self, action: Action) {
        let Some(game) = self.require_game() else {
            return;
        };
        let lang = self.lang;
        match action {
            Action::MemoryPatch
            | Action::MemoryRestore
            | Action::MemoryUnpatch
            | Action::MemoryBackup => {
                self.run_job(self.memory.job(lang, game, action));
            }
            Action::WidescreenInstall => self.run_job(widescreen_tab::install_job(lang, game)),
            Action::WidescreenUninstall => self.run_job(widescreen_tab::uninstall_job(lang, game)),
            Action::WidescreenSave => self.save_widescreen(game),
            Action::ModsInstall => {
                if let Some(path) = self.mods.pick_archive(&self.window) {
                    self.run_job(mods_tab::install_job(lang, game, path, false));
                }
            }
            Action::ModsInstallFolder => {
                if let Some(path) = self.mods.pick_folder(&self.window) {
                    self.run_job(mods_tab::install_job(lang, game, path, false));
                }
            }
            Action::ModsUninstall => self.uninstall_selected_mod(game),
            _ => {}
        }
    }

    fn save_widescreen(&self, game: GameInstall) {
        match self.widescreen.read_config() {
            Some(config) => self.run_job(widescreen_tab::save_job(self.lang, game, config)),
            None => self.log_error(tr(self.lang, Key::WsBadNumber)),
        }
    }

    fn uninstall_selected_mod(&self, game: GameInstall) {
        let lang = self.lang;
        match self.mods.selected() {
            None => self.log(tr(lang, Key::ModsNoSelection)),
            Some(name) if self.mods.confirm_uninstall(lang, &name) => {
                self.run_job(mods_tab::uninstall_job(lang, game, name));
            }
            Some(_) => {}
        }
    }

    // ------------------------------------------------------------ game selection

    fn startup(&self) {
        match settings::load_last_game() {
            Some(game) => self.set_game(game),
            None => self.detect_games(),
        }
        self.refresh_all();
    }

    fn browse_for_game(&self) {
        let Some(path) = widgets::pick(&self.exe_dialog, &self.window) else {
            return;
        };
        match ops::game_from_path(&path) {
            Ok(game) => self.set_game(game),
            Err(err) => self.log_error(&err),
        }
    }

    fn detect_games(&self) {
        let lang = self.lang;
        let found = GameInstall::detect();
        self.detected.set_collection(
            found
                .iter()
                .map(|g| g.root().display().to_string())
                .collect(),
        );
        self.detected.set_visible(found.len() > 1);
        match found.first().cloned() {
            None => self.log(tr(lang, Key::DetectNone)),
            Some(first) => {
                if found.len() > 1 {
                    let count = found.len().to_string();
                    self.log(&tr_args(lang, Key::DetectSeveral, &[&count]));
                    self.detected.set_selection(Some(0));
                }
                self.state.borrow_mut().detected = found;
                self.set_game(first);
            }
        }
    }

    fn choose_detected(&self) {
        let chosen = self
            .detected
            .selection()
            .and_then(|i| self.state.borrow().detected.get(i).cloned());
        if let Some(game) = chosen {
            self.set_game(game);
        }
    }

    fn set_game(&self, game: GameInstall) {
        settings::save_last_game(&game);
        let shown = game.launch_exe().unwrap_or_else(|| game.root().to_owned());
        self.game_path.set_text(&shown.display().to_string());
        let folder = game.root().display().to_string();
        self.state.borrow_mut().game = Some(game);
        self.log(&tr_args(self.lang, Key::GameSelected, &[&folder]));
        self.refresh_all();
    }

    fn game(&self) -> Option<GameInstall> {
        self.state.borrow().game.clone()
    }

    fn require_game(&self) -> Option<GameInstall> {
        let game = self.game();
        if game.is_none() {
            self.log_error(tr(self.lang, Key::NoGame));
        }
        game
    }

    // ------------------------------------------------------------ jobs and refresh

    fn run_job(&self, job: impl FnOnce(&Reporter) + Send + 'static) {
        if self.state.borrow().busy {
            self.log(tr(self.lang, Key::Busy));
            return;
        }
        self.state.borrow_mut().busy = true;
        self.apply_enabled();
        let reporter = self.queue.reporter(self.notice.sender(), self.lang);
        worker::spawn(reporter, job);
    }

    fn drain_queue(&self) {
        for msg in self.queue.drain() {
            match msg {
                Msg::Log(text) => self.log(&text),
                Msg::AskOverwrite { source, name } => {
                    self.state.borrow_mut().pending_overwrite = Some((source, name));
                }
                Msg::Finished => self.on_job_finished(),
            }
        }
    }

    fn on_job_finished(&self) {
        self.state.borrow_mut().busy = false;
        self.refresh_all();
        let pending = self.state.borrow_mut().pending_overwrite.take();
        let (Some((source, name)), Some(game)) = (pending, self.game()) else {
            return;
        };
        if self.mods.confirm_overwrite(self.lang, &name) {
            self.run_job(mods_tab::install_job(self.lang, game, source, true));
        }
    }

    fn refresh_all(&self) {
        let lang = self.lang;
        let game = self.game();
        self.memory.refresh(lang, game.as_ref());
        if let Some(message) = self.widescreen.refresh(lang, game.as_ref()) {
            self.log_error(&message);
        }
        if let Err(err) = self.mods.refresh(lang, game.as_ref()) {
            self.log_error(&format!("{}: {err}", tr(lang, Key::CtxMods)));
        }
        self.apply_enabled();
    }

    fn apply_enabled(&self) {
        let (has_game, busy) = {
            let state = self.state.borrow();
            (state.game.is_some(), state.busy)
        };
        let idle = has_game && !busy;
        self.memory.set_enabled(idle);
        self.mods.set_enabled(idle);
        self.widescreen.apply_enabled(has_game, busy);
        self.browse.set_enabled(!busy);
        self.detect.set_enabled(!busy);
        self.detected.set_enabled(!busy);
    }

    // ------------------------------------------------------------ small UI-thread actions

    fn show_widescreen_log(&self) {
        if let Some(game) = self.require_game() {
            let report = widescreen_tab::log_report(self.lang, &game);
            worker::format_report(self.lang, &report)
                .iter()
                .for_each(|line| self.log(line));
        }
    }

    fn launch(&self, with_selected_mod: bool) {
        let Some(game) = self.require_game() else {
            return;
        };
        let name = if with_selected_mod {
            let Some(name) = self.mods.selected() else {
                self.log(tr(self.lang, Key::ModsNoSelection));
                return;
            };
            Some(name)
        } else {
            None
        };
        let report = ops::launch_game(self.lang, &game, name.as_deref());
        worker::format_report(self.lang, &report)
            .iter()
            .for_each(|line| self.log(line));
    }

    fn create_shortcut(&self) {
        let Some(game) = self.require_game() else {
            return;
        };
        let Some(name) = self.mods.selected() else {
            self.log(tr(self.lang, Key::ModsNoSelection));
            return;
        };
        let report = ops::create_shortcut(self.lang, &game, &name, None);
        worker::format_report(self.lang, &report)
            .iter()
            .for_each(|line| self.log(line));
    }

    fn open_mods_folder(&self) {
        if let Some(game) = self.require_game() {
            if let Err(err) = mods_tab::open_mods_folder(&game) {
                self.log_error(&tr_args(self.lang, Key::ModsOpenFailed, &[&err]));
            }
        }
    }

    fn restart_as_admin(&self) {
        match elevate::restart_as_admin() {
            Ok(()) => nwg::stop_thread_dispatch(),
            Err(err) => {
                let text = tr_args(self.lang, Key::AdminRestartFailed, &[&err.to_string()]);
                self.log_error(&text);
            }
        }
    }

    // ------------------------------------------------------------ log

    fn log(&self, text: &str) {
        self.log.append(&format!("{}\r\n", widgets::to_crlf(text)));
        self.log.scroll_lastline();
    }

    fn log_error(&self, text: &str) {
        self.log(&format!("{}{text}", tr(self.lang, Key::ErrorPrefix)));
    }
}
