//! Tab "Widescreen fix": install the ASI plugin and edit its settings.

use em4_core::{GameInstall, Lang};
use em4_suite::ops::Report;
use em4_suite::strings::{Key, tr, tr_args};
use em4_suite::widescreen::{self as ws, Config};
use nwg::ControlHandle;

use super::Action;
use super::widgets::{self, Built};
use super::worker::Reporter;

const LOG_LINES: usize = 50;

#[derive(Default)]
pub struct WidescreenTab {
    tab: nwg::Tab,
    status: nwg::Label,
    install: nwg::Button,
    uninstall: nwg::Button,
    view_log: nwg::Button,
    settings_title: nwg::Label,
    settings: nwg::Frame,
    enabled: nwg::CheckBox,
    desktop: nwg::CheckBox,
    res_x_label: nwg::Label,
    res_x: nwg::TextInput,
    res_y_label: nwg::Label,
    res_y: nwg::TextInput,
    windowed: nwg::CheckBox,
    keep_ui: nwg::CheckBox,
    fov_label: nwg::Label,
    fov: nwg::TextInput,
    save: nwg::Button,
    installed: std::cell::Cell<bool>,
}

impl WidescreenTab {
    pub fn build(&mut self, tabs: &nwg::TabsContainer, lang: Lang) -> Built {
        nwg::Tab::builder()
            .text(tr(lang, Key::TabWidescreen))
            .parent(tabs)
            .build(&mut self.tab)?;
        let t = &self.tab;
        widgets::label(&mut self.status, t, "", (10, 8), (660, 20))?;
        widgets::button(
            &mut self.install,
            t,
            tr(lang, Key::WsInstall),
            (10, 40),
            (150, 28),
        )?;
        widgets::button(
            &mut self.uninstall,
            t,
            tr(lang, Key::WsUninstall),
            (170, 40),
            (120, 28),
        )?;
        widgets::button(
            &mut self.view_log,
            t,
            tr(lang, Key::WsViewLog),
            (300, 40),
            (110, 28),
        )?;
        widgets::label(
            &mut self.settings_title,
            t,
            tr(lang, Key::WsSettings),
            (10, 90),
            (200, 18),
        )?;
        nwg::Frame::builder()
            .parent(t)
            .position((10, 110))
            .size((660, 190))
            .flags(nwg::FrameFlags::VISIBLE | nwg::FrameFlags::BORDER)
            .build(&mut self.settings)?;
        self.build_settings(lang)
    }

    fn build_settings(&mut self, lang: Lang) -> Built {
        let f = &self.settings;
        widgets::checkbox(
            &mut self.enabled,
            f,
            tr(lang, Key::WsEnabled),
            (15, 10),
            (250, 22),
        )?;
        widgets::checkbox(
            &mut self.desktop,
            f,
            tr(lang, Key::WsDesktopRes),
            (15, 36),
            (300, 22),
        )?;
        widgets::label(
            &mut self.res_x_label,
            f,
            tr(lang, Key::WsResX),
            (35, 68),
            (70, 20),
        )?;
        widgets::text_input(&mut self.res_x, f, (110, 64), (80, 24), false)?;
        widgets::label(
            &mut self.res_y_label,
            f,
            tr(lang, Key::WsResY),
            (220, 68),
            (70, 20),
        )?;
        widgets::text_input(&mut self.res_y, f, (295, 64), (80, 24), false)?;
        widgets::checkbox(
            &mut self.windowed,
            f,
            tr(lang, Key::WsWindowed),
            (15, 94),
            (250, 22),
        )?;
        widgets::checkbox(
            &mut self.keep_ui,
            f,
            tr(lang, Key::WsKeepUi),
            (15, 120),
            (300, 22),
        )?;
        widgets::label(
            &mut self.fov_label,
            f,
            tr(lang, Key::WsFov),
            (15, 152),
            (190, 20),
        )?;
        widgets::text_input(&mut self.fov, f, (210, 148), (80, 24), false)?;
        widgets::button(
            &mut self.save,
            f,
            tr(lang, Key::WsSave),
            (470, 146),
            (170, 28),
        )
    }

    pub fn actions(&self) -> Vec<(ControlHandle, Action)> {
        vec![
            (self.install.handle, Action::WidescreenInstall),
            (self.uninstall.handle, Action::WidescreenUninstall),
            (self.view_log.handle, Action::WidescreenLog),
            (self.save.handle, Action::WidescreenSave),
            (self.desktop.handle, Action::WidescreenDesktopToggled),
        ]
    }

    /// Updates status text and, if installed, the settings controls. Returns a log line on failure.
    pub fn refresh(&self, lang: Lang, game: Option<&GameInstall>) -> Option<String> {
        let Some(game) = game else {
            self.installed.set(false);
            self.status.set_text(tr(lang, Key::WsStatusNone));
            return None;
        };
        let state = ws::state(lang, game);
        self.status.set_text(&state.text);
        self.installed.set(state.installed);
        if !state.installed {
            return None;
        }
        match ws::read_config(game) {
            Ok(config) => {
                self.show_config(&config);
                None
            }
            Err(err) => Some(tr_args(lang, Key::WsConfigLoadFailed, &[&err])),
        }
    }

    fn show_config(&self, config: &Config) {
        widgets::set_checked(&self.enabled, config.enabled);
        widgets::set_checked(&self.desktop, config.res_x == 0 && config.res_y == 0);
        self.res_x.set_text(&config.res_x.to_string());
        self.res_y.set_text(&config.res_y.to_string());
        widgets::set_checked(&self.windowed, config.windowed);
        widgets::set_checked(&self.keep_ui, config.keep_ui_aspect_ratio);
        self.fov.set_text(&config.base_fov.to_string());
    }

    /// The settings as typed; `None` if a number field is invalid.
    pub fn read_config(&self) -> Option<Config> {
        let (res_x, res_y) = if widgets::is_checked(&self.desktop) {
            (0, 0)
        } else {
            (parse(&self.res_x)?, parse(&self.res_y)?)
        };
        Some(Config {
            enabled: widgets::is_checked(&self.enabled),
            res_x,
            res_y,
            windowed: widgets::is_checked(&self.windowed),
            keep_ui_aspect_ratio: widgets::is_checked(&self.keep_ui),
            base_fov: parse(&self.fov)?,
        })
    }

    /// Enables the controls that make sense for the current state.
    pub fn apply_enabled(&self, has_game: bool, busy: bool) {
        let idle = has_game && !busy;
        let settings = idle && self.installed.get();
        self.install.set_enabled(idle);
        self.uninstall.set_enabled(settings);
        self.view_log.set_enabled(idle);
        for control in [&self.enabled, &self.desktop, &self.windowed, &self.keep_ui] {
            control.set_enabled(settings);
        }
        self.fov.set_enabled(settings);
        self.save.set_enabled(settings);
        let manual = settings && !widgets::is_checked(&self.desktop);
        self.res_x.set_enabled(manual);
        self.res_y.set_enabled(manual);
    }
}

fn parse(input: &nwg::TextInput) -> Option<u32> {
    input.text().trim().parse().ok()
}

/// Installs the embedded plugin on a worker thread.
pub fn install_job(lang: Lang, game: GameInstall) -> impl FnOnce(&Reporter) + Send + 'static {
    move |reporter| reporter.report(&ws::install(lang, &game))
}

pub fn uninstall_job(lang: Lang, game: GameInstall) -> impl FnOnce(&Reporter) + Send + 'static {
    move |reporter| reporter.report(&ws::uninstall(lang, &game))
}

pub fn save_job(
    lang: Lang,
    game: GameInstall,
    config: Config,
) -> impl FnOnce(&Reporter) + Send + 'static {
    move |reporter| reporter.report(&ws::save(lang, &game, &config))
}

/// The plugin's log tail as a report (read directly; the file is small).
pub fn log_report(lang: Lang, game: &GameInstall) -> Report {
    ws::log(lang, game, LOG_LINES)
}
