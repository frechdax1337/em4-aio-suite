//! Tab "Memory patch": large-address-aware flag of the game executables.

use em4_core::{GameInstall, Lang};
use em4_memory::patcher::PatchOptions;
use em4_suite::ops::{self, MemoryAction};
use em4_suite::strings::{Key, tr};
use nwg::ControlHandle;

use super::Action;
use super::widgets::{self, Built};
use super::worker::Reporter;

#[derive(Default)]
pub struct MemoryTab {
    tab: nwg::Tab,
    status: nwg::TextBox,
    backup: nwg::CheckBox,
    patch: nwg::Button,
    restore: nwg::Button,
    unpatch: nwg::Button,
    backup_only: nwg::Button,
}

impl MemoryTab {
    pub fn build(&mut self, tabs: &nwg::TabsContainer, lang: Lang) -> Built {
        nwg::Tab::builder()
            .text(tr(lang, Key::TabMemory))
            .parent(tabs)
            .build(&mut self.tab)?;
        widgets::output_box(&mut self.status, &self.tab, (10, 10), (660, 150))?;
        widgets::page_checkbox(
            &mut self.backup,
            &self.tab,
            tr(lang, Key::MemBackup),
            (10, 172),
            (240, 22),
        )?;
        widgets::set_checked(&self.backup, true);
        widgets::button(
            &mut self.patch,
            &self.tab,
            tr(lang, Key::MemPatch),
            (10, 202),
            (150, 30),
        )?;
        widgets::button(
            &mut self.restore,
            &self.tab,
            tr(lang, Key::MemRestore),
            (170, 202),
            (210, 30),
        )?;
        widgets::button(
            &mut self.unpatch,
            &self.tab,
            tr(lang, Key::MemUnpatch),
            (390, 202),
            (230, 30),
        )?;
        widgets::button(
            &mut self.backup_only,
            &self.tab,
            tr(lang, Key::MemBackupOnly),
            (10, 242),
            (150, 30),
        )
    }

    pub fn actions(&self) -> Vec<(ControlHandle, Action)> {
        vec![
            (self.patch.handle, Action::MemoryPatch),
            (self.restore.handle, Action::MemoryRestore),
            (self.unpatch.handle, Action::MemoryUnpatch),
            (self.backup_only.handle, Action::MemoryBackup),
        ]
    }

    pub fn refresh(&self, lang: Lang, game: Option<&GameInstall>) {
        let text = match game {
            Some(game) => ops::memory_status(lang, game).join("\r\n"),
            None => tr(lang, Key::NoGameFolder).to_owned(),
        };
        self.status.set_text(&text);
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.backup.set_enabled(enabled);
        self.patch.set_enabled(enabled);
        self.restore.set_enabled(enabled);
        self.unpatch.set_enabled(enabled);
        self.backup_only.set_enabled(enabled);
    }

    /// Job for `action`; the backup option is read from the checkbox now (UI thread).
    pub fn job(
        &self,
        lang: Lang,
        game: GameInstall,
        action: Action,
    ) -> impl FnOnce(&Reporter) + Send + 'static {
        let options = PatchOptions {
            backup: widgets::is_checked(&self.backup),
            dry_run: false,
        };
        let action = match action {
            Action::MemoryRestore => MemoryAction::Restore,
            Action::MemoryUnpatch => MemoryAction::Unpatch,
            Action::MemoryBackup => MemoryAction::Backup,
            _ => MemoryAction::Patch(options),
        };
        move |reporter| reporter.report(&ops::run_memory(lang, &game, action))
    }
}
