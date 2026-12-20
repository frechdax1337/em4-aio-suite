//! Section "Memory patch" of the Patches tab: large-address-aware flag of the game executables.

use em4_core::{GameInstall, Lang};
use em4_memory::patcher::PatchOptions;
use em4_suite::ops::{self, MemoryAction};
use em4_suite::strings::{Key, tr};
use nwg::ControlHandle;

use super::Action;
use super::theme::Fonts;
use super::widgets::{self, Built};
use super::worker::Reporter;

/// Height of the section, so the next one can be placed below it.
pub const HEIGHT: i32 = 152;

#[derive(Default)]
pub struct MemorySection {
    title: nwg::Label,
    info: nwg::Label,
    status: nwg::Label,
    backup: nwg::CheckBox,
    patch: nwg::Button,
    restore: nwg::Button,
    unpatch: nwg::Button,
    backup_only: nwg::Button,
}

impl MemorySection {
    /// Builds the controls on `page`, starting `top` pixels from its upper edge.
    pub fn build(&mut self, page: &nwg::Tab, lang: Lang, fonts: &Fonts, top: i32) -> Built {
        widgets::styled_label(
            &mut self.title,
            page,
            tr(lang, Key::TabMemory),
            (12, top),
            (400, 24),
            &fonts.heading,
        )?;
        widgets::muted_label(
            &mut self.info,
            page,
            tr(lang, Key::MemInfo),
            (12, top + 26),
            (700, 18),
        )?;
        widgets::page_label(&mut self.status, page, "", (12, top + 52), (700, 40))?;
        widgets::page_checkbox(
            &mut self.backup,
            page,
            tr(lang, Key::MemBackup),
            (12, top + 96),
            (240, 22),
        )?;
        widgets::set_checked(&self.backup, true);
        let row = top + 124;
        widgets::button(
            &mut self.patch,
            page,
            tr(lang, Key::MemPatch),
            (12, row),
            (100, 28),
        )?;
        widgets::button(
            &mut self.restore,
            page,
            tr(lang, Key::MemRestore),
            (120, row),
            (210, 28),
        )?;
        widgets::button(
            &mut self.unpatch,
            page,
            tr(lang, Key::MemUnpatch),
            (338, row),
            (220, 28),
        )?;
        widgets::button(
            &mut self.backup_only,
            page,
            tr(lang, Key::MemBackupOnly),
            (566, row),
            (140, 28),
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
            Some(game) => ops::memory_status(lang, game).join("\n"),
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
