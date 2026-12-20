//! Tab "Mods": the installed mods, what to do with the selected one, and installing new ones.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::process::Command;

use em4_core::{GameInstall, Lang};
use em4_mods::{self as mods, FolderStats};
use em4_suite::display::{format_date, format_size, shorten_path};
use em4_suite::ops::{self, ModInstall};
use em4_suite::strings::{Key, tr, tr_args};
use nwg::ControlHandle;

use super::Action;
use super::theme::Fonts;
use super::widgets::{self, Built};
use super::worker::{Msg, Reporter};

/// Left column: list and install buttons. Right column: the selected mod.
const LEFT: i32 = 12;
const LIST_WIDTH: i32 = 440;
const RIGHT: i32 = 474;
const RIGHT_WIDTH: i32 = 234;

struct Row {
    name: String,
    path: PathBuf,
}

#[derive(Default)]
pub struct ModsTab {
    tab: nwg::Tab,
    heading: nwg::Label,
    list: nwg::ListView,
    /// Only here to make the list rows taller.
    row_height: nwg::ImageList,
    install: nwg::Button,
    install_folder: nwg::Button,
    open: nwg::Button,
    refresh: nwg::Button,
    drop_hint: nwg::Label,
    title: nwg::Label,
    details: nwg::Label,
    start: nwg::Button,
    shortcut: nwg::Button,
    uninstall: nwg::Button,
    launch_plain: nwg::Button,
    note: nwg::Label,
    archive_dialog: nwg::FileDialog,
    folder_dialog: nwg::FileDialog,
    /// The mods shown, in list order.
    rows: RefCell<Vec<Row>>,
    /// Name of the selected mod as far as the buttons and the details panel know.
    selected_name: RefCell<Option<String>>,
    /// Set while the list is being refilled, so that its selection events are ignored.
    refilling: Cell<bool>,
    /// Can anything be done right now (a game is chosen, no job is running)?
    enabled: Cell<bool>,
}

impl ModsTab {
    pub fn build(&mut self, tabs: &nwg::TabsContainer, lang: Lang, fonts: &Fonts) -> Built {
        nwg::Tab::builder()
            .text(tr(lang, Key::TabMods))
            .parent(tabs)
            .build(&mut self.tab)?;
        self.build_list(lang)?;
        let t = &self.tab;
        widgets::styled_label(
            &mut self.heading,
            t,
            tr(lang, Key::ModsHeading),
            (LEFT, 10),
            (LIST_WIDTH, 24),
            &fonts.heading,
        )?;
        let row = 352;
        widgets::button(
            &mut self.install,
            t,
            tr(lang, Key::ModsInstall),
            (LEFT, row),
            (140, 30),
        )?;
        widgets::button(
            &mut self.install_folder,
            t,
            tr(lang, Key::ModsInstallFolder),
            (LEFT + 148, row),
            (130, 30),
        )?;
        widgets::button(
            &mut self.open,
            t,
            tr(lang, Key::ModsOpen),
            (LEFT + 286, row),
            (154, 30),
        )?;
        widgets::button(
            &mut self.refresh,
            t,
            tr(lang, Key::ModsRefresh),
            (LEFT + 286, row + 38),
            (154, 30),
        )?;
        widgets::muted_label(
            &mut self.drop_hint,
            t,
            tr(lang, Key::ModsDropHint),
            (LEFT, row + 42),
            (270, 40),
        )?;

        widgets::styled_label(
            &mut self.title,
            t,
            "",
            (RIGHT, 10),
            (RIGHT_WIDTH, 24),
            &fonts.heading,
        )?;
        widgets::muted_label(&mut self.details, t, "", (RIGHT, 40), (RIGHT_WIDTH, 76))?;
        widgets::primary_button(
            &mut self.start,
            t,
            tr(lang, Key::ModsStartSelected),
            (RIGHT, 126),
            (RIGHT_WIDTH, 52),
            &fonts.primary,
        )?;
        widgets::button(
            &mut self.shortcut,
            t,
            tr(lang, Key::ModsShortcut),
            (RIGHT, 190),
            (RIGHT_WIDTH, 30),
        )?;
        widgets::button(
            &mut self.uninstall,
            t,
            tr(lang, Key::ModsUninstall),
            (RIGHT, 228),
            (RIGHT_WIDTH, 30),
        )?;
        widgets::button(
            &mut self.launch_plain,
            t,
            tr(lang, Key::ModsLaunchPlain),
            (RIGHT, 284),
            (RIGHT_WIDTH, 30),
        )?;
        widgets::muted_label(&mut self.note, t, "", (RIGHT, 322), (RIGHT_WIDTH, 80))?;
        self.build_dialogs(lang)?;
        self.show_selection(lang);
        Ok(())
    }

    fn build_list(&mut self, lang: Lang) -> Built {
        nwg::ListView::builder()
            .parent(&self.tab)
            .position((LEFT, 40))
            .size((LIST_WIDTH, 300))
            .list_style(nwg::ListViewStyle::Detailed)
            .flags(
                nwg::ListViewFlags::VISIBLE
                    | nwg::ListViewFlags::SINGLE_SELECTION
                    | nwg::ListViewFlags::ALWAYS_SHOW_SELECTION
                    | nwg::ListViewFlags::TAB_STOP,
            )
            .ex_flags(nwg::ListViewExFlags::FULL_ROW_SELECT)
            .build(&mut self.list)?;
        self.list.set_headers_enabled(true);
        self.list.insert_column(nwg::InsertListViewColumn {
            index: Some(0),
            fmt: None,
            width: Some(LIST_WIDTH - 130 - 22),
            text: Some(tr(lang, Key::ModsColName).to_owned()),
        });
        self.list.insert_column(nwg::InsertListViewColumn {
            index: Some(1),
            fmt: None,
            width: Some(130),
            text: Some(tr(lang, Key::ModsColDate).to_owned()),
        });
        // an image list that is one pixel wide and 26 high: the rows get that height and no
        // icon is shown
        if nwg::ImageList::builder()
            .size((1, 26))
            .initial(1)
            .build(&mut self.row_height)
            .is_ok()
        {
            self.list
                .set_image_list(Some(&self.row_height), nwg::ListViewImageListType::Small);
        }
        Ok(())
    }

    fn build_dialogs(&mut self, lang: Lang) -> Built {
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
            (self.start.handle, Action::ModsLaunch),
            (self.launch_plain.handle, Action::ModsLaunchPlain),
            (self.shortcut.handle, Action::ModsShortcut),
        ]
    }

    /// The list, to tell its events from those of other controls.
    pub fn list_handle(&self) -> ControlHandle {
        self.list.handle
    }

    pub fn is_refilling(&self) -> bool {
        self.refilling.get()
    }

    /// Enables the controls that make sense: everything while idle, the buttons about the
    /// selected mod only if one is selected.
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.set(enabled);
        let has_selection = self.selected_name.borrow().is_some();
        self.list.set_enabled(enabled);
        for button in [
            &self.install,
            &self.install_folder,
            &self.open,
            &self.refresh,
            &self.launch_plain,
        ] {
            button.set_enabled(enabled);
        }
        for button in [&self.start, &self.shortcut, &self.uninstall] {
            button.set_enabled(enabled && has_selection);
        }
    }

    /// Reloads the list and keeps the selection if the mod still exists. Returns an error text.
    pub fn refresh(&self, lang: Lang, game: Option<&GameInstall>) -> Result<(), String> {
        let previous = self.selected();
        self.note.set_text(
            game.and_then(|g| ops::launch_note(lang, g))
                .unwrap_or_default(),
        );
        let listed = match game {
            Some(game) => mods::list(game).map_err(|e| e.to_string()),
            None => Ok(Vec::new()),
        };
        let (found, outcome) = match listed {
            Ok(found) => (found, Ok(())),
            Err(why) => (Vec::new(), Err(why)),
        };
        self.refilling.set(true);
        self.list.set_redraw(false);
        self.list.clear();
        let mut rows = Vec::with_capacity(found.len());
        for info in found {
            let modified = std::fs::metadata(&info.path)
                .and_then(|m| m.modified())
                .map(|time| format_date(lang, time))
                .unwrap_or_default();
            self.list
                .insert_items_row(None, &[info.name.as_str(), modified.as_str()]);
            rows.push(Row {
                name: info.name,
                path: info.path,
            });
        }
        let restore = previous.and_then(|name| rows.iter().position(|row| row.name == name));
        let count = rows.len();
        *self.rows.borrow_mut() = rows;
        if let Some(index) = restore {
            self.list.select_item(index, true);
        }
        self.list.set_redraw(true);
        self.refilling.set(false);
        // the caller asks `selection_changed` next, which then starts from a clean slate
        *self.selected_name.borrow_mut() = None;
        self.show_selection(lang);
        self.heading.set_text(&if count == 0 {
            tr(lang, Key::ModsHeading).to_owned()
        } else {
            tr_args(lang, Key::ModsHeadingCount, &[&count.to_string()])
        });
        outcome
    }

    /// Name of the mod selected in the list.
    pub fn selected(&self) -> Option<String> {
        let index = self.list.selected_item()?;
        self.rows.borrow().get(index).map(|row| row.name.clone())
    }

    /// Looks at the list again. If the selection changed, the details and buttons follow and
    /// the new mod's name and folder are returned (to count its files in the background).
    pub fn selection_changed(&self, lang: Lang) -> Option<(String, PathBuf)> {
        let now = self.selected();
        if *self.selected_name.borrow() == now {
            return None;
        }
        *self.selected_name.borrow_mut() = now.clone();
        self.show_selection(lang);
        self.set_enabled(self.enabled.get());
        let name = now?;
        let path = self
            .rows
            .borrow()
            .iter()
            .find(|row| row.name == name)
            .map(|row| row.path.clone())?;
        Some((name, path))
    }

    /// Title and text of the right-hand panel for the current selection.
    fn show_selection(&self, lang: Lang) {
        let name = self.selected_name.borrow().clone();
        match name {
            Some(name) => {
                self.title.set_text(&name);
                self.details.set_text(tr(lang, Key::ModsCounting));
            }
            None if self.rows.borrow().is_empty() => {
                self.title.set_text(tr(lang, Key::ModsEmptyTitle));
                self.details.set_text(tr(lang, Key::ModsEmptyHint));
            }
            None => {
                self.title.set_text(tr(lang, Key::ModsNoneTitle));
                self.details.set_text(tr(lang, Key::ModsNoneHint));
            }
        }
    }

    /// Shows the result of counting a mod's files, if that mod is still the selected one.
    pub fn show_stats(&self, lang: Lang, name: &str, stats: Option<FolderStats>) {
        if self.selected_name.borrow().as_deref() != Some(name) {
            return;
        }
        let path = self
            .rows
            .borrow()
            .iter()
            .find(|row| row.name == name)
            .map(|row| shorten_path(&row.path.display().to_string(), 38))
            .unwrap_or_default();
        let counted = stats
            .map(|stats| {
                tr_args(
                    lang,
                    Key::ModsStats,
                    &[&stats.files.to_string(), &format_size(lang, stats.bytes)],
                )
            })
            .unwrap_or_default();
        self.details.set_text(&format!("{counted}\n{path}"));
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

/// Counts the files of one mod on a worker thread.
pub fn stats_job(name: String, path: PathBuf) -> impl FnOnce(&Reporter) + Send + 'static {
    move |reporter| {
        let stats = mods::folder_stats(&path);
        reporter.send(Msg::ModStats {
            name,
            stats: Some(stats),
        });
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
