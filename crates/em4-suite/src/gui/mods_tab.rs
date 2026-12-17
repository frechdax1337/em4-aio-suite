//! Tab "Mods": install, remove and launch mods.

use std::path::PathBuf;
use std::process::Command;

use em4_core::{GameInstall, Lang};
use em4_mods as mods;
use em4_suite::ops::{self, ModInstall};
use em4_suite::strings::{Key, tr, tr_args};
use nwg::ControlHandle;

use super::Action;
use super::widgets::{self, Built};
use super::worker::{Msg, Reporter};

#[derive(Default)]
pub struct ModsTab {
    tab: nwg::Tab,
    list: nwg::ListBox<String>,
    install: nwg::Button,
    install_folder: nwg::Button,
    uninstall: nwg::Button,
    refresh: nwg::Button,
    open: nwg::Button,
    launch: nwg::Button,
    launch_plain: nwg::Button,
    shortcut: nwg::Button,
    note: nwg::Label,
    archive_dialog: nwg::FileDialog,
    folder_dialog: nwg::FileDialog,
}

impl ModsTab {
    pub fn build(&mut self, tabs: &nwg::TabsContainer, lang: Lang) -> Built {
        nwg::Tab::builder()
            .text(tr(lang, Key::TabMods))
            .parent(tabs)
            .build(&mut self.tab)?;
        nwg::ListBox::builder()
            .parent(&self.tab)
            .position((10, 10))
            .size((660, 200))
            .build(&mut self.list)?;
        let t = &self.tab;
        widgets::button(
            &mut self.install,
            t,
            tr(lang, Key::ModsInstall),
            (10, 222),
            (140, 28),
        )?;
        widgets::button(
            &mut self.install_folder,
            t,
            tr(lang, Key::ModsInstallFolder),
            (160, 222),
            (140, 28),
        )?;
        widgets::button(
            &mut self.uninstall,
            t,
            tr(lang, Key::ModsUninstall),
            (310, 222),
            (120, 28),
        )?;
        widgets::button(
            &mut self.refresh,
            t,
            tr(lang, Key::ModsRefresh),
            (440, 222),
            (100, 28),
        )?;
        widgets::button(
            &mut self.open,
            t,
            tr(lang, Key::ModsOpen),
            (550, 222),
            (120, 28),
        )?;
        widgets::button(
            &mut self.launch,
            t,
            tr(lang, Key::ModsLaunch),
            (10, 260),
            (270, 30),
        )?;
        widgets::button(
            &mut self.launch_plain,
            t,
            tr(lang, Key::ModsLaunchPlain),
            (290, 260),
            (220, 30),
        )?;
        widgets::button(
            &mut self.shortcut,
            t,
            tr(lang, Key::ModsShortcut),
            (520, 260),
            (150, 30),
        )?;
        widgets::page_label(&mut self.note, t, "", (10, 296), (660, 32))?;
        widgets::open_dialog(
            &mut self.archive_dialog,
            nwg::FileDialogAction::Open,
            tr(lang, Key::ModsPickArchive),
            Some(tr(lang, Key::ModsArchiveFilter)),
        )?;
        widgets::open_dialog(
            &mut self.folder_dialog,
            nwg::FileDialogAction::OpenDirectory,
            tr(lang, Key::ModsPickFolder),
            None,
        )
    }

    pub fn actions(&self) -> Vec<(ControlHandle, Action)> {
        vec![
            (self.install.handle, Action::ModsInstall),
            (self.install_folder.handle, Action::ModsInstallFolder),
            (self.uninstall.handle, Action::ModsUninstall),
            (self.refresh.handle, Action::ModsRefresh),
            (self.open.handle, Action::ModsOpenFolder),
            (self.launch.handle, Action::ModsLaunch),
            (self.launch_plain.handle, Action::ModsLaunchPlain),
            (self.shortcut.handle, Action::ModsShortcut),
        ]
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.list.set_enabled(enabled);
        for button in [
            &self.install,
            &self.install_folder,
            &self.uninstall,
            &self.refresh,
            &self.open,
            &self.launch,
            &self.launch_plain,
            &self.shortcut,
        ] {
            button.set_enabled(enabled);
        }
    }

    /// Reloads the list, keeping the selection if the mod still exists. Returns an error text.
    pub fn refresh(&self, lang: Lang, game: Option<&GameInstall>) -> Result<(), String> {
        let previous = self.selected();
        let note = game
            .and_then(|g| ops::launch_note(lang, g))
            .unwrap_or_default();
        self.note.set_text(note);
        let names = match game {
            Some(game) => mods::list(game)
                .map_err(|e| e.to_string())?
                .into_iter()
                .map(|m| m.name)
                .collect(),
            None => Vec::new(),
        };
        self.list.set_collection(names);
        if let Some(name) = previous {
            self.list.set_selection_string(&name);
        }
        Ok(())
    }

    pub fn selected(&self) -> Option<String> {
        self.list.selection_string()
    }

    pub fn pick_archive(&self, parent: &nwg::Window) -> Option<PathBuf> {
        widgets::pick(&self.archive_dialog, parent)
    }

    pub fn pick_folder(&self, parent: &nwg::Window) -> Option<PathBuf> {
        widgets::pick(&self.folder_dialog, parent)
    }

    pub fn confirm_uninstall(&self, lang: Lang, name: &str) -> bool {
        widgets::confirm(
            tr(lang, Key::ModsConfirmTitle),
            &tr_args(lang, Key::ModsConfirmText, &[name]),
        )
    }

    pub fn confirm_overwrite(&self, lang: Lang, name: &str) -> bool {
        widgets::confirm(
            tr(lang, Key::ModsOverwriteTitle),
            &tr_args(lang, Key::ModsOverwriteText, &[name]),
        )
    }
}

/// Install job; asks the UI to confirm if the mod exists and `overwrite` is not set.
pub fn install_job(
    lang: Lang,
    game: GameInstall,
    source: PathBuf,
    overwrite: bool,
) -> impl FnOnce(&Reporter) + Send + 'static {
    move |reporter| match ops::mods_install(lang, &game, &source, overwrite) {
        ModInstall::Done(report) => reporter.report(&report),
        ModInstall::AlreadyInstalled(name) => reporter.send(Msg::AskOverwrite { source, name }),
    }
}

pub fn uninstall_job(
    lang: Lang,
    game: GameInstall,
    name: String,
) -> impl FnOnce(&Reporter) + Send + 'static {
    move |reporter| reporter.report(&ops::mods_uninstall(lang, &game, &name))
}

/// Opens the Mods folder (created if missing) in the file explorer.
pub fn open_mods_folder(game: &GameInstall) -> Result<(), String> {
    let dir = game.mods_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Command::new("explorer")
        .arg(&dir)
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}
