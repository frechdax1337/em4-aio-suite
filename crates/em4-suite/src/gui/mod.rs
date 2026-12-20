//! The plain Win32 window: game selection row, four tabs and a log box.

mod memory_tab;
mod mods_tab;
mod patches_tab;
mod theme;
mod update_tab;
mod werkstatt_tab;
mod widescreen_tab;
mod widgets;
mod worker;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;

use em4_core::{GameInstall, Lang};
use em4_suite::display::shorten_path;
use em4_suite::strings::{Key, tr, tr_args};
use em4_suite::updates::{self, UpdateSettings};
use em4_suite::{elevate, ops, settings};
use em4_update::Update;
use nwg::{ControlHandle, Event, EventData, NwgError};

use memory_tab::MemorySection;
use mods_tab::ModsTab;
use patches_tab::PatchesTab;
use theme::Fonts;
use update_tab::UpdateTab;
use werkstatt_tab::{WerkstattTab, WorkshopAction};
use widescreen_tab::WidescreenSection;
use worker::{Msg, Queue, Reporter};

static ICON: &[u8] = include_bytes!("../../../../assets/icon.ico");
static HEADER_LOGO: &[u8] = include_bytes!("../../../../assets/header-logo.bmp");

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
    UpdateCheck,
    UpdateInstall,
    UpdateAutoToggled,
    /// A button of the workshop tab.
    Workshop(WorkshopAction),
}

#[derive(Default)]
struct State {
    game: Option<GameInstall>,
    detected: Vec<GameInstall>,
    busy: bool,
    /// A mod install hit an existing mod; ask once the worker has finished.
    pending_overwrite: Option<(PathBuf, String)>,
    /// The newer release found by the last update check.
    update: Option<Update>,
    /// An update check is running in the background.
    checking: bool,
    /// Mods dropped onto the window that wait for their turn.
    drops: VecDeque<PathBuf>,
}

#[derive(Default)]
struct App {
    lang: Lang,
    fonts: Fonts,
    icon: nwg::Icon,
    logo: nwg::Bitmap,
    window: nwg::Window,
    notice: nwg::Notice,
    logo_frame: nwg::ImageFrame,
    title: nwg::Label,
    game_path: nwg::Label,
    header_line: nwg::Label,
    browse: nwg::Button,
    detect: nwg::Button,
    detected: nwg::ComboBox<String>,
    restart_admin: nwg::Button,
    exe_dialog: nwg::FileDialog,
    tabs: nwg::TabsContainer,
    mods: ModsTab,
    patches: PatchesTab,
    memory: MemorySection,
    widescreen: WidescreenSection,
    werkstatt: WerkstattTab,
    update: UpdateTab,
    /// Was this copy installed with the setup (so it can update itself)?
    installed: bool,
    update_settings: RefCell<UpdateSettings>,
    log: nwg::TextBox,
    queue: Queue,
    state: RefCell<State>,
    actions: Vec<(ControlHandle, Action)>,
}

const WINDOW_SIZE: (i32, i32) = (760, 664);

/// "EM4 AIO Suite 0.3.0 (Administrator)": name, version and whether the rights are elevated.
fn window_title(lang: Lang) -> String {
    let mut title = format!("{} {}", tr(lang, Key::AppTitle), updates::current_version());
    if elevate::is_elevated() {
        title.push_str(" (Administrator)");
    }
    title
}

/// Top-left corner that centres the window on the primary monitor (frame included, roughly).
fn centered_position() -> (i32, i32) {
    let (width, height) = (WINDOW_SIZE.0 + 16, WINDOW_SIZE.1 + 39);
    (
        ((nwg::Monitor::width() - width) / 2).max(0),
        ((nwg::Monitor::height() - height) / 2).max(0),
    )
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
        // a failure here only costs the title-bar icon
        let has_icon = nwg::Icon::builder()
            .source_bin(Some(ICON))
            .size(Some((32, 32)))
            .build(&mut app.icon)
            .is_ok();
        app.fonts = Fonts::build()?;
        let title = window_title(lang);
        nwg::Window::builder()
            .icon(has_icon.then_some(&app.icon))
            .flags(
                nwg::WindowFlags::WINDOW
                    | nwg::WindowFlags::MINIMIZE_BOX
                    | nwg::WindowFlags::VISIBLE,
            )
            .size(WINDOW_SIZE)
            .position(centered_position())
            .title(&title)
            .accept_files(true)
            .build(&mut app.window)?;
        theme::paint_window_white(&app.window);
        theme::allow_drops_from_explorer(&app.window);
        nwg::Notice::builder()
            .parent(&app.window)
            .build(&mut app.notice)?;
        app.build_header()?;
        nwg::TabsContainer::builder()
            .parent(&app.window)
            .position((8, 84))
            .size((744, 468))
            .build(&mut app.tabs)?;
        app.mods.build(&app.tabs, lang, &app.fonts)?;
        app.patches.build(
            &app.tabs,
            lang,
            &app.fonts,
            &mut app.memory,
            &mut app.widescreen,
        )?;
        app.werkstatt.build(&app.tabs, lang, &app.fonts)?;
        app.installed = updates::is_installed();
        *app.update_settings.borrow_mut() = UpdateSettings::load();
        let auto_check = app.update_settings.borrow().auto_check;
        app.update
            .build(&app.tabs, lang, app.installed, auto_check)?;
        // after the last window tab: see `WerkstattTab::build_pages`
        app.werkstatt.build_pages(lang, &app.fonts)?;
        widgets::output_box(&mut app.log, &app.window, (8, 560), (744, 94))?;
        app.actions = app.collect_actions();
        Ok(Rc::new(app))
    }

    /// Logo, program name, the chosen game and the buttons to change it.
    fn build_header(&mut self) -> Result<(), NwgError> {
        let lang = self.lang;
        let w = &self.window;
        if nwg::Bitmap::builder()
            .source_bin(Some(HEADER_LOGO))
            .build(&mut self.logo)
            .is_ok()
        {
            nwg::ImageFrame::builder()
                .parent(w)
                .position((18, 14))
                .size((48, 48))
                .bitmap(Some(&self.logo))
                .build(&mut self.logo_frame)?;
        }
        widgets::styled_label(
            &mut self.title,
            w,
            tr(lang, Key::AppTitle),
            (80, 10),
            (380, 34),
            &self.fonts.title,
        )?;
        widgets::muted_label(
            &mut self.game_path,
            w,
            tr(lang, Key::HeaderNoGame),
            (82, 46),
            (450, 20),
        )?;
        nwg::ComboBox::builder()
            .parent(w)
            .position((80, 44))
            .size((450, 200))
            .flags(nwg::ComboBoxFlags::VISIBLE)
            .build(&mut self.detected)?;
        self.detected.set_visible(false);
        widgets::button(
            &mut self.browse,
            w,
            tr(lang, Key::Browse),
            (552, 14),
            (100, 28),
        )?;
        widgets::button(
            &mut self.detect,
            w,
            tr(lang, Key::Detect),
            (660, 14),
            (88, 28),
        )?;
        widgets::button(
            &mut self.restart_admin,
            w,
            tr(lang, Key::RestartAdmin),
            (552, 46),
            (196, 26),
        )?;
        // nothing to restart into when the rights are already there
        self.restart_admin.set_visible(!elevate::is_elevated());
        widgets::divider(&mut self.header_line, w, (0, 78), WINDOW_SIZE.0)?;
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
        actions.extend(self.werkstatt.actions());
        actions.extend(self.update.actions());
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
            Event::OnListViewItemChanged
                if handle == self.mods.list_handle() && !self.mods.is_refilling() =>
            {
                self.on_mod_selection();
            }
            Event::OnListViewDoubleClick if handle == self.mods.list_handle() => {
                if !self.state.borrow().busy && self.mods.selected().is_some() {
                    self.launch(true);
                }
            }
            Event::OnFileDrop if handle == self.window.handle => {
                if let EventData::OnFileDrop(dropped) = data {
                    self.on_files_dropped(dropped.files());
                }
            }
            Event::OnWindowClose if handle == self.window.handle => self.on_close(data),
            _ => self.workshop_event(event, handle),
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
            Action::WidescreenDesktopToggled => {
                self.widescreen.desktop_toggled();
                self.apply_enabled();
            }
            Action::ModsRefresh => self.refresh_all(),
            Action::WidescreenLog => self.show_widescreen_log(),
            Action::ModsOpenFolder => self.open_mods_folder(),
            Action::ModsLaunch => self.launch(true),
            Action::ModsLaunchPlain => self.launch(false),
            Action::ModsShortcut => self.create_shortcut(),
            Action::UpdateCheck => self.start_update_check(true),
            Action::UpdateInstall => self.install_update(),
            Action::UpdateAutoToggled => self.save_auto_check(),
            Action::Workshop(action) => self.workshop_action(action),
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
        updates::cleanup_downloads();
        match settings::load_last_game() {
            Some(game) => self.set_game(game),
            None => self.detect_games(),
        }
        self.refresh_all();
        if self.update_settings.borrow().due(updates::unix_now()) {
            self.start_update_check(false);
        }
    }

    fn browse_for_game(&self) {
        let Some(path) = widgets::pick(&self.exe_dialog, &self.window) else {
            return;
        };
        match ops::game_from_path(&path) {
            Ok(game) => {
                self.detected.set_visible(false);
                self.game_path.set_visible(true);
                self.set_game(game);
            }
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
        // with several installations the list takes the place of the path
        self.detected.set_visible(found.len() > 1);
        self.game_path.set_visible(found.len() <= 1);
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
        self.game_path
            .set_text(&shorten_path(&shown.display().to_string(), 66));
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
                Msg::UpdateChecked { result, manual } => self.on_update_checked(result, manual),
                Msg::UpdateReady(path) => self.on_update_ready(&path),
                Msg::ModStats { name, stats } => self.mods.show_stats(self.lang, &name, stats),
                Msg::Workshop(event) => self.on_workshop_event(event),
                Msg::Finished => self.on_job_finished(),
            }
        }
    }

    fn on_job_finished(&self) {
        self.state.borrow_mut().busy = false;
        self.refresh_all();
        let pending = self.state.borrow_mut().pending_overwrite.take();
        if let (Some((source, name)), Some(game)) = (pending, self.game()) {
            if self.mods.confirm_overwrite(self.lang, &name) {
                self.run_job(mods_tab::install_job(self.lang, game, source, true));
            }
        }
        self.install_next_drop();
    }

    // ------------------------------------------------------------ mods

    /// The selection in the mod list changed: update the details and count the files.
    fn on_mod_selection(&self) {
        let Some((name, path)) = self.mods.selection_changed(self.lang) else {
            return;
        };
        let reporter = self.queue.reporter(self.notice.sender(), self.lang);
        let on_panic = Msg::ModStats {
            name: name.clone(),
            stats: None,
        };
        worker::spawn_detached(reporter, on_panic, mods_tab::stats_job(name, path));
    }

    /// Mods dropped onto the window are installed one after the other.
    fn on_files_dropped(&self, files: Vec<String>) {
        if self.require_game().is_none() {
            return;
        }
        self.state
            .borrow_mut()
            .drops
            .extend(files.into_iter().map(PathBuf::from));
        self.install_next_drop();
    }

    fn install_next_drop(&self) {
        if self.state.borrow().busy {
            return;
        }
        let next = self.state.borrow_mut().drops.pop_front();
        if let (Some(source), Some(game)) = (next, self.game()) {
            self.run_job(mods_tab::install_job(self.lang, game, source, false));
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
        self.werkstatt.refresh(lang, game.as_ref());
        self.on_mod_selection();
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
        self.werkstatt.set_enabled(has_game, busy);
        self.browse.set_enabled(!busy);
        self.detect.set_enabled(!busy);
        self.detected.set_enabled(!busy);
        let (update_available, checking) = {
            let state = self.state.borrow();
            (state.update.is_some(), state.checking)
        };
        self.update
            .set_enabled(!busy && !checking, update_available);
    }

    // ------------------------------------------------------------ updates

    fn start_update_check(&self, manual: bool) {
        let lang = self.lang;
        if self.state.borrow().checking {
            return;
        }
        self.state.borrow_mut().checking = true;
        self.update.set_status(tr(lang, Key::UpdChecking));
        self.apply_enabled();
        let reporter = self.queue.reporter(self.notice.sender(), lang);
        let on_panic = Msg::UpdateChecked {
            result: Err(tr(lang, Key::InternalError).to_owned()),
            manual,
        };
        worker::spawn_detached(reporter, on_panic, move |reporter| {
            let result = updates::updater(false)
                .check()
                .map_err(|err| updates::describe_error(lang, &err));
            reporter.send(Msg::UpdateChecked { result, manual });
        });
    }

    fn on_update_checked(&self, result: Result<Option<Update>, String>, manual: bool) {
        let lang = self.lang;
        self.state.borrow_mut().checking = false;
        match result {
            Err(why) => {
                let line = tr_args(lang, Key::UpdCheckFailed, &[&why]);
                self.update.set_status(&line);
                if manual {
                    self.log_error(&line);
                }
            }
            Ok(None) => {
                self.record_check();
                self.state.borrow_mut().update = None;
                let current = updates::current_version().to_string();
                self.update
                    .set_status(&tr_args(lang, Key::UpdUpToDate, &[&current]));
            }
            Ok(Some(update)) => {
                self.record_check();
                self.update.set_status(&UpdateTab::describe(lang, &update));
                self.state.borrow_mut().update = Some(update.clone());
                if !manual {
                    self.offer_update(&update);
                }
            }
        }
        self.apply_enabled();
    }

    fn record_check(&self) {
        let mut settings = self.update_settings.borrow_mut();
        settings.last_check = updates::unix_now();
        settings.save();
    }

    fn save_auto_check(&self) {
        let mut settings = self.update_settings.borrow_mut();
        settings.auto_check = self.update.auto_check();
        settings.save();
    }

    /// The question after the automatic check at program start.
    fn offer_update(&self, update: &Update) {
        let lang = self.lang;
        let key = if self.installed && update.installer.is_some() {
            Key::UpdAsk
        } else {
            Key::UpdAskPortable
        };
        let current = updates::current_version().to_string();
        let text = tr_args(lang, key, &[&update.version.to_string(), &current]);
        if widgets::confirm(tr(lang, Key::AppTitle), &text) {
            self.install_update();
        }
    }

    fn install_update(&self) {
        let lang = self.lang;
        let Some(update) = self.state.borrow().update.clone() else {
            return;
        };
        if self.installed && update.installer.is_some() {
            self.run_job(update_tab::download_job(lang, update));
            return;
        }
        if self.installed {
            self.log(tr(lang, Key::UpdNoInstaller));
        }
        if let Err(err) = updates::open_release_page(&update) {
            self.log_error(&tr_args(lang, Key::UpdPageFailed, &[&err.to_string()]));
        }
    }

    fn on_update_ready(&self, setup: &std::path::Path) {
        match updates::start_installer(setup, true) {
            Ok(()) => nwg::stop_thread_dispatch(),
            Err(err) => {
                let text = tr_args(self.lang, Key::UpdStartFailed, &[&err.to_string()]);
                self.log_error(&text);
            }
        }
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
