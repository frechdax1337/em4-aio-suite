//! Tab "Update": version, check, install, automatic check.

use em4_core::Lang;
use em4_suite::strings::{Key, tr, tr_args};
use em4_suite::updates;
use em4_update::Update;
use nwg::ControlHandle;

use super::Action;
use super::widgets::{self, Built};
use super::worker::{Msg, Reporter};

#[derive(Default)]
pub struct UpdateTab {
    tab: nwg::Tab,
    version: nwg::Label,
    status: nwg::TextBox,
    check: nwg::Button,
    install: nwg::Button,
    auto: nwg::CheckBox,
    hint: nwg::Label,
}

impl UpdateTab {
    pub fn build(
        &mut self,
        tabs: &nwg::TabsContainer,
        lang: Lang,
        installed: bool,
        auto_check: bool,
    ) -> Built {
        nwg::Tab::builder()
            .text(tr(lang, Key::TabUpdate))
            .parent(tabs)
            .build(&mut self.tab)?;
        let mode = tr(
            lang,
            if installed {
                Key::UpdInstalledMode
            } else {
                Key::UpdPortableMode
            },
        );
        let version = updates::current_version().to_string();
        widgets::page_label(
            &mut self.version,
            &self.tab,
            &tr_args(lang, Key::UpdVersion, &[&version, mode]),
            (12, 14),
            (696, 20),
        )?;
        widgets::output_box(&mut self.status, &self.tab, (12, 44), (696, 150))?;
        widgets::button(
            &mut self.check,
            &self.tab,
            tr(lang, Key::UpdCheckNow),
            (12, 208),
            (150, 30),
        )?;
        let install_key = if installed {
            Key::UpdInstallNow
        } else {
            Key::UpdOpenPage
        };
        widgets::button(
            &mut self.install,
            &self.tab,
            tr(lang, install_key),
            (172, 208),
            (210, 30),
        )?;
        self.install.set_enabled(false);
        widgets::page_checkbox(
            &mut self.auto,
            &self.tab,
            tr(lang, Key::UpdAuto),
            (12, 252),
            (696, 22),
        )?;
        widgets::set_checked(&self.auto, auto_check);
        let hint = if installed {
            ""
        } else {
            tr(lang, Key::UpdPortableHint)
        };
        widgets::muted_label(&mut self.hint, &self.tab, hint, (12, 282), (696, 44))?;
        self.hint.set_visible(!installed);
        Ok(())
    }

    pub fn actions(&self) -> Vec<(ControlHandle, Action)> {
        vec![
            (self.check.handle, Action::UpdateCheck),
            (self.install.handle, Action::UpdateInstall),
            (self.auto.handle, Action::UpdateAutoToggled),
        ]
    }

    pub fn set_status(&self, text: &str) {
        self.status.set_text(&widgets::to_crlf(text));
    }

    pub fn auto_check(&self) -> bool {
        widgets::is_checked(&self.auto)
    }

    /// The buttons follow what is possible right now.
    pub fn set_enabled(&self, idle: bool, update_available: bool) {
        self.check.set_enabled(idle);
        self.install.set_enabled(idle && update_available);
        self.auto.set_enabled(true);
    }

    /// The text for an update that was found, including a notes excerpt.
    pub fn describe(lang: Lang, update: &Update) -> String {
        let current = updates::current_version().to_string();
        let mut text = tr_args(
            lang,
            Key::UpdAvailable,
            &[&update.version.to_string(), &current],
        );
        if update.prerelease {
            text.push(' ');
            text.push_str(tr(lang, Key::UpdPrerelease));
        }
        if !update.notes.is_empty() {
            text.push_str(&format!(
                "\n\n{}\n{}",
                tr(lang, Key::UpdNotes),
                update.notes
            ));
        }
        text
    }
}

/// Worker job: download and verify the installer, then hand it to the UI thread.
pub fn download_job(lang: Lang, update: Update) -> impl FnOnce(&Reporter) + Send + 'static {
    move |reporter| {
        let name = update
            .installer
            .as_ref()
            .map_or_else(|| update.tag.clone(), |a| a.name.clone());
        reporter.log(tr_args(lang, Key::UpdDownloading, &[&name]));
        let mut next_mark = 25;
        let result = updates::download(&update, &mut |done, total| {
            if total == 0 {
                return;
            }
            let percent = done * 100 / total;
            while percent >= next_mark && next_mark <= 100 {
                reporter.log(tr_args(lang, Key::UpdProgress, &[&next_mark.to_string()]));
                next_mark += 25;
            }
        });
        match result {
            Ok(path) => {
                reporter.log(tr(lang, Key::UpdVerified));
                reporter.send(Msg::UpdateReady(path));
            }
            Err(err) => {
                let text = tr_args(
                    lang,
                    Key::UpdDownloadFailed,
                    &[&updates::describe_error(lang, &err)],
                );
                reporter.log(format!("{}{text}", tr(lang, Key::ErrorPrefix)));
            }
        }
    }
}
