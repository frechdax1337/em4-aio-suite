//! Tab "Werkstatt" (workshop): the developer tools of the EM4 Modkit on the devkit plugin.
//!
//! Top row: the mod, developer mode (plugin installed or not), "play with devkit". Below, four
//! pages: the live list of script errors and log lines, a console, the object inspector and
//! test runs. The logic lives in `em4_suite::workshop`; this file builds the controls, reads
//! them on the UI thread and starts the background work.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use em4_core::{GameInstall, Lang};
use em4_suite::strings::{Key, tr, tr_args};
use em4_suite::workshop::console::{self, Mode};
use em4_suite::workshop::inspector::{self, Loaded};
use em4_suite::workshop::live::{self, Entry, Filter, LiveEvent};
use em4_suite::workshop::scenarios::{self, Listed, RunRequest, RunSummary};
use em4_suite::workshop::scriptbuild::{self, Layout};
use em4_suite::workshop::{self, BuildCheck, Event, ModEntry, PluginStatus};
use nwg::{ControlHandle, Event as UiEvent};

use super::theme::Fonts;
use super::widgets::{self, Built};
use super::worker::{self, Msg};
use super::{Action, App};

/// Everything a button of this tab can trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkshopAction {
    DevMode,
    Play,
    Clear,
    SendCommand,
    SendExpression,
    DumpFromGame,
    DumpOpen,
    RunStart,
    OpenScenarios,
    RefreshScenarios,
    OpenShot,
    OpenRun,
    BuildCheck,
    BuildWrite,
}

/// Rows of the object list at most (the search narrows it down).
const MAX_OBJECT_ROWS: usize = 3000;
/// Size of the screenshot preview.
const SHOT_SIZE: (i32, i32) = (232, 131);

/// What the tab knows besides its controls.
#[derive(Default)]
struct TabState {
    /// The mods in the drop-down, after the "base game" entry.
    mods: Vec<ModEntry>,
    plugin: Option<PluginStatus>,
    /// Stop flag of the live connection, while there is one.
    live: Option<Arc<AtomicBool>>,
    connected: bool,
    /// The last thing the live connection said.
    live_note: String,
    rows: Vec<Entry>,
    /// Index in `rows` of each row in the list.
    shown: Vec<usize>,
    filter: Option<Filter>,
    console_busy: bool,
    dumping: bool,
    dump: Option<Loaded>,
    /// The command names the last dump from the game checked.
    dump_commands: Vec<String>,
    /// Index in the dump of each row in the object list.
    shown_objects: Vec<usize>,
    scenarios: Vec<Listed>,
    last_run: Option<RunSummary>,
    /// The chosen mod's folder, if it has a build step.
    build_mod: Option<std::path::PathBuf>,
    build_busy: bool,
    game_root: Option<std::path::PathBuf>,
    has_game: bool,
    busy: bool,
}

#[derive(Default)]
pub struct WerkstattTab {
    tab: nwg::Tab,
    mod_label: nwg::Label,
    mods: nwg::ComboBox<String>,
    dev_mode: nwg::CheckBox,
    windowed: nwg::CheckBox,
    play: nwg::Button,
    status: nwg::Label,
    pages: nwg::TabsContainer,
    // errors and log
    live_page: nwg::Tab,
    filter: nwg::ComboBox<String>,
    live_count: nwg::Label,
    clear: nwg::Button,
    live_list: nwg::ListView,
    live_hint: nwg::Label,
    // console
    console_page: nwg::Tab,
    console_input: nwg::TextInput,
    send_command: nwg::Button,
    send_expression: nwg::Button,
    console_hint: nwg::Label,
    console_out: nwg::TextBox,
    // objects
    objects_page: nwg::Tab,
    dump_game: nwg::Button,
    dump_open: nwg::Button,
    commands_label: nwg::Label,
    commands: nwg::TextInput,
    search_label: nwg::Label,
    search: nwg::TextInput,
    objects_count: nwg::Label,
    objects_list: nwg::ListView,
    object_details: nwg::TextBox,
    // test runs
    runs_page: nwg::Tab,
    scenario_list: nwg::ListView,
    run_start: nwg::Button,
    open_scenarios: nwg::Button,
    refresh_scenarios: nwg::Button,
    scenario_text: nwg::Label,
    report_heading: nwg::Label,
    report: nwg::TextBox,
    shot_frame: nwg::ImageFrame,
    /// Must live as long as the frame shows it.
    shot: RefCell<Option<nwg::Bitmap>>,
    open_shot: nwg::Button,
    open_run: nwg::Button,
    // check/build
    build_page: nwg::Tab,
    build_text: nwg::Label,
    build_check: nwg::Button,
    build_write: nwg::Button,
    build_out: nwg::TextBox,
    dll_dialog: nwg::FileDialog,
    dump_dialog: nwg::FileDialog,
    /// Set while a list is refilled, so that its selection events are ignored.
    refilling: Cell<bool>,
    state: RefCell<TabState>,
}

impl WerkstattTab {
    /// Builds the tab page and its top row. The pages inside come from [`Self::build_pages`],
    /// which must run after every tab of the window exists (see there).
    pub fn build(&mut self, tabs: &nwg::TabsContainer, lang: Lang, fonts: &Fonts) -> Built {
        nwg::Tab::builder()
            .text(tr(lang, Key::TabWorkshop))
            .parent(tabs)
            .build(&mut self.tab)?;
        self.build_top(lang, fonts)
    }

    /// Builds the four pages inside the tab. native-windows-gui numbers a new tab by counting
    /// every tab page below the container, nested ones included (`EnumChildWindows` is
    /// recursive), so a window tab created after these pages would get a wrong number and never
    /// show. Hence this runs once all window tabs are built.
    pub fn build_pages(&mut self, lang: Lang, fonts: &Fonts) -> Built {
        widgets::sub_tabs(&mut self.pages, &self.tab, (12, 68), (696, 356))?;
        widgets::sub_page(&mut self.live_page, &self.pages, tr(lang, Key::WkTabLive))?;
        widgets::sub_page(
            &mut self.console_page,
            &self.pages,
            tr(lang, Key::WkTabConsole),
        )?;
        widgets::sub_page(
            &mut self.objects_page,
            &self.pages,
            tr(lang, Key::WkTabObjects),
        )?;
        widgets::sub_page(&mut self.runs_page, &self.pages, tr(lang, Key::WkTabRuns))?;
        widgets::sub_page(&mut self.build_page, &self.pages, tr(lang, Key::WkTabBuild))?;
        self.build_live(lang)?;
        self.build_console(lang)?;
        self.build_objects(lang)?;
        self.build_runs(lang, fonts)?;
        self.build_build(lang)?;
        widgets::open_dialog(
            &mut self.dll_dialog,
            nwg::FileDialogAction::Open,
            tr(lang, Key::WkPickDll),
            Some(tr(lang, Key::WkDllFilter)),
        )?;
        widgets::open_dialog(
            &mut self.dump_dialog,
            nwg::FileDialogAction::Open,
            tr(lang, Key::WkPickDump),
            Some(tr(lang, Key::WkDumpFilter)),
        )?;
        self.show_status(lang);
        Ok(())
    }

    fn build_top(&mut self, lang: Lang, fonts: &Fonts) -> Built {
        let t = &self.tab;
        widgets::page_label(
            &mut self.mod_label,
            t,
            tr(lang, Key::WkMod),
            (12, 15),
            (36, 20),
        )?;
        widgets::combo_box(&mut self.mods, t, (50, 11), (250, 300))?;
        widgets::page_checkbox(
            &mut self.dev_mode,
            t,
            tr(lang, Key::WkDevMode),
            (314, 13),
            (150, 22),
        )?;
        widgets::page_checkbox(
            &mut self.windowed,
            t,
            tr(lang, Key::WkWindowed),
            (468, 13),
            (96, 22),
        )?;
        widgets::primary_button(
            &mut self.play,
            t,
            tr(lang, Key::WkPlay),
            (566, 8),
            (142, 32),
            &fonts.primary,
        )?;
        widgets::muted_label(&mut self.status, t, "", (12, 46), (696, 18))
    }

    fn build_live(&mut self, lang: Lang) -> Built {
        let p = &self.live_page;
        widgets::combo_box(&mut self.filter, p, (6, 6), (190, 200))?;
        self.filter.set_collection(
            Filter::ALL
                .iter()
                .map(|f| f.label(lang).to_owned())
                .collect(),
        );
        self.filter.set_selection(Some(Filter::DEFAULT.index()));
        widgets::muted_label(&mut self.live_count, p, "", (206, 10), (370, 18))?;
        widgets::button(
            &mut self.clear,
            p,
            tr(lang, Key::WkClear),
            (586, 4),
            (96, 26),
        )?;
        widgets::report_list(
            &mut self.live_list,
            p,
            (6, 36),
            (676, 262),
            &[
                (tr(lang, Key::WkColKind), 92),
                (tr(lang, Key::WkColFile), 170),
                (tr(lang, Key::WkColLine), 48),
                (tr(lang, Key::WkColMessage), 344),
            ],
        )?;
        widgets::muted_label(
            &mut self.live_hint,
            p,
            tr(lang, Key::WkLiveHint),
            (6, 302),
            (676, 18),
        )
    }

    fn build_console(&mut self, lang: Lang) -> Built {
        let p = &self.console_page;
        widgets::text_input(&mut self.console_input, p, (6, 6), (402, 24), false)?;
        widgets::button(
            &mut self.send_command,
            p,
            tr(lang, Key::WkSendCommand),
            (414, 4),
            (130, 28),
        )?;
        widgets::button(
            &mut self.send_expression,
            p,
            tr(lang, Key::WkSendExpr),
            (550, 4),
            (132, 28),
        )?;
        widgets::muted_label(
            &mut self.console_hint,
            p,
            tr(lang, Key::WkConsoleHint),
            (6, 38),
            (676, 32),
        )?;
        widgets::text_area(&mut self.console_out, p, (6, 72), (676, 248))
    }

    fn build_objects(&mut self, lang: Lang) -> Built {
        let p = &self.objects_page;
        widgets::button(
            &mut self.dump_game,
            p,
            tr(lang, Key::WkDumpGame),
            (6, 4),
            (140, 28),
        )?;
        widgets::button(
            &mut self.dump_open,
            p,
            tr(lang, Key::WkDumpOpen),
            (152, 4),
            (112, 28),
        )?;
        widgets::page_label(
            &mut self.commands_label,
            p,
            tr(lang, Key::WkCheckCommands),
            (276, 10),
            (100, 20),
        )?;
        widgets::text_input(&mut self.commands, p, (378, 6), (304, 24), false)?;
        widgets::page_label(
            &mut self.search_label,
            p,
            tr(lang, Key::WkSearch),
            (6, 42),
            (50, 20),
        )?;
        widgets::text_input(&mut self.search, p, (58, 38), (220, 24), false)?;
        widgets::muted_label(
            &mut self.objects_count,
            p,
            tr(lang, Key::WkObjNone),
            (288, 42),
            (394, 18),
        )?;
        widgets::report_list(
            &mut self.objects_list,
            p,
            (6, 68),
            (400, 252),
            &[
                (tr(lang, Key::WkColId), 58),
                (tr(lang, Key::WkColName), 150),
                (tr(lang, Key::WkColPrototype), 168),
            ],
        )?;
        widgets::text_area(&mut self.object_details, p, (412, 68), (270, 252))
    }

    fn build_runs(&mut self, lang: Lang, fonts: &Fonts) -> Built {
        let p = &self.runs_page;
        widgets::report_list(
            &mut self.scenario_list,
            p,
            (6, 6),
            (330, 204),
            &[
                (tr(lang, Key::WkColScenario), 136),
                (tr(lang, Key::WkColMod), 106),
                (tr(lang, Key::WkColOrigin), 66),
            ],
        )?;
        widgets::button(
            &mut self.run_start,
            p,
            tr(lang, Key::WkRunStart),
            (6, 216),
            (110, 30),
        )?;
        widgets::button(
            &mut self.open_scenarios,
            p,
            tr(lang, Key::WkOpenScenarios),
            (122, 216),
            (112, 30),
        )?;
        widgets::button(
            &mut self.refresh_scenarios,
            p,
            tr(lang, Key::ModsRefresh),
            (240, 216),
            (96, 30),
        )?;
        widgets::muted_label(&mut self.scenario_text, p, "", (6, 252), (330, 68))?;
        widgets::styled_label(
            &mut self.report_heading,
            p,
            tr(lang, Key::WkReport),
            (346, 4),
            (200, 22),
            &fonts.heading,
        )?;
        widgets::text_area(&mut self.report, p, (346, 30), (336, 140))?;
        self.report.set_text(tr(lang, Key::WkNoReport));
        widgets::image_frame(&mut self.shot_frame, p, (346, 176), SHOT_SIZE)?;
        widgets::button(
            &mut self.open_shot,
            p,
            tr(lang, Key::WkOpenShot),
            (586, 176),
            (96, 28),
        )?;
        widgets::button(
            &mut self.open_run,
            p,
            tr(lang, Key::WkOpenRun),
            (586, 210),
            (96, 28),
        )
    }

    fn build_build(&mut self, lang: Lang) -> Built {
        let p = &self.build_page;
        widgets::muted_label(&mut self.build_text, p, "", (6, 6), (676, 48))?;
        widgets::button(
            &mut self.build_check,
            p,
            tr(lang, Key::WkBuildCheck),
            (6, 58),
            (110, 30),
        )?;
        widgets::button(
            &mut self.build_write,
            p,
            tr(lang, Key::WkBuildWrite),
            (122, 58),
            (110, 30),
        )?;
        widgets::text_area(&mut self.build_out, p, (6, 96), (676, 224))
    }

    pub fn actions(&self) -> Vec<(ControlHandle, Action)> {
        use WorkshopAction as W;
        [
            (self.dev_mode.handle, W::DevMode),
            (self.play.handle, W::Play),
            (self.clear.handle, W::Clear),
            (self.send_command.handle, W::SendCommand),
            (self.send_expression.handle, W::SendExpression),
            (self.dump_game.handle, W::DumpFromGame),
            (self.dump_open.handle, W::DumpOpen),
            (self.run_start.handle, W::RunStart),
            (self.open_scenarios.handle, W::OpenScenarios),
            (self.refresh_scenarios.handle, W::RefreshScenarios),
            (self.open_shot.handle, W::OpenShot),
            (self.open_run.handle, W::OpenRun),
            (self.build_check.handle, W::BuildCheck),
            (self.build_write.handle, W::BuildWrite),
        ]
        .into_iter()
        .map(|(handle, action)| (handle, Action::Workshop(action)))
        .collect()
    }

    /// Enables what makes sense now; `has_game`/`busy` come from the window.
    pub fn set_enabled(&self, has_game: bool, busy: bool) {
        let mut state = self.state.borrow_mut();
        state.has_game = has_game;
        state.busy = busy;
        drop(state);
        self.apply_enabled();
    }

    fn apply_enabled(&self) {
        let state = self.state.borrow();
        let idle = state.has_game && !state.busy;
        let live = state.live.is_some();
        let installed = state.plugin.as_ref().is_some_and(|p| p.installed);
        self.mods.set_enabled(idle && !live);
        self.dev_mode.set_enabled(idle && !live);
        self.windowed.set_enabled(idle && !live);
        self.play.set_enabled(live || (idle && installed));
        let console = state.connected && !state.console_busy;
        self.send_command.set_enabled(console);
        self.send_expression.set_enabled(console);
        self.dump_game
            .set_enabled(state.connected && !state.dumping);
        self.dump_open.set_enabled(!state.dumping);
        self.run_start
            .set_enabled(idle && !live && installed && !state.scenarios.is_empty());
        let has_run = state.last_run.is_some();
        let has_shot = state
            .last_run
            .as_ref()
            .is_some_and(|r| r.screenshot.is_some());
        self.open_shot.set_enabled(has_shot);
        self.open_run.set_enabled(has_run);
        let buildable = state.build_mod.is_some() && !state.build_busy;
        self.build_check.set_enabled(buildable && !state.busy);
        self.build_write.set_enabled(buildable && idle && !live);
    }

    /// Reloads the mod list, the plugin state and the scenario list.
    pub fn refresh(&self, lang: Lang, game: Option<&GameInstall>) {
        let previous = self.chosen_mod().or_else(workshop::load_last_mod);
        let mods = game
            .map(|g| workshop::list_mods(g).unwrap_or_default())
            .unwrap_or_default();
        let mut items = vec![tr(lang, Key::WkBaseGame).to_owned()];
        items.extend(mods.iter().map(ModEntry::label));
        self.mods.set_collection(items);
        let index = match previous.as_deref() {
            Some("") => Some(0),
            Some(name) => mods.iter().position(|m| m.name == name).map(|i| i + 1),
            None => None,
        }
        .or(if mods.is_empty() { Some(0) } else { Some(1) });
        self.mods.set_selection(index);
        let plugin = game.map(workshop::plugin_status);
        widgets::set_checked(&self.dev_mode, plugin.as_ref().is_some_and(|p| p.installed));
        {
            let mut state = self.state.borrow_mut();
            state.mods = mods;
            state.plugin = plugin;
            state.game_root = game.map(|g| g.root().to_owned());
        }
        self.refresh_build(lang);
        self.refresh_scenarios(lang);
        self.show_status(lang);
        self.apply_enabled();
    }

    /// The folder name of the chosen mod; `Some("")` for the base game, `None` if nothing is
    /// chosen yet.
    fn chosen_mod(&self) -> Option<String> {
        let index = self.mods.selection()?;
        if index == 0 {
            return Some(String::new());
        }
        self.state
            .borrow()
            .mods
            .get(index - 1)
            .map(|m| m.name.clone())
    }

    /// The chosen mod for `-mod` (`None` = base game).
    fn mod_for_launch(&self) -> Option<String> {
        self.chosen_mod().filter(|m| !m.is_empty())
    }

    fn show_status(&self, lang: Lang) {
        let state = self.state.borrow();
        let mut text = match &state.plugin {
            Some(plugin) => workshop::describe_plugin(lang, plugin),
            None => tr(lang, Key::NoGameFolder).to_owned(),
        };
        let note = if state.live_note.is_empty() {
            tr(lang, Key::WkNotConnected)
        } else {
            state.live_note.as_str()
        };
        text.push_str(" · ");
        text.push_str(note);
        self.status.set_text(&text);
        self.live_count
            .set_text(&live::count_text(lang, &state.rows));
    }

    /// Looks whether the chosen mod has a build step and says so on the page.
    fn refresh_build(&self, lang: Lang) {
        let chosen = self.mod_for_launch();
        let root = self.state.borrow().game_root.clone();
        let (text, build_mod) = match (chosen, root) {
            (Some(name), Some(root)) => {
                let dir = root.join("Mods").join(&name);
                if scriptbuild::has_build_step(&dir, &Layout::default()) {
                    (tr_args(lang, Key::WkBuildYes, &[&name]), Some(dir))
                } else {
                    (tr_args(lang, Key::WkBuildNo, &[&name]), None)
                }
            }
            _ => (tr(lang, Key::WkBuildNoMod).to_owned(), None),
        };
        self.build_text.set_text(&text);
        self.state.borrow_mut().build_mod = build_mod;
    }

    // ------------------------------------------------------------ live list

    fn current_filter(&self) -> Filter {
        self.filter
            .selection()
            .and_then(|i| Filter::ALL.get(i).copied())
            .unwrap_or(Filter::DEFAULT)
    }

    fn insert_row(&self, row: &Entry, lang: Lang) {
        let line = row.line.map(|l| l.to_string()).unwrap_or_default();
        let message: String = row.message.chars().take(400).collect();
        self.live_list.insert_items_row(
            None,
            &[
                row.kind.label(lang),
                row.file_name(),
                line.as_str(),
                message.as_str(),
            ],
        );
    }

    /// Fills the list again from all rows (after the filter changed or old rows were dropped).
    fn rebuild_live(&self, lang: Lang) {
        let filter = self.current_filter();
        let admitted: Vec<(usize, Entry)> = {
            let mut state = self.state.borrow_mut();
            state.filter = Some(filter);
            state.shown.clear();
            state
                .rows
                .iter()
                .enumerate()
                .filter(|(_, row)| filter.admits(row.kind))
                .map(|(index, row)| (index, row.clone()))
                .collect()
        };
        // no borrow of the state while the list works: it sends events synchronously
        self.refilling.set(true);
        self.live_list.set_redraw(false);
        self.live_list.clear();
        self.fill_live(lang, admitted);
    }

    fn add_rows(&self, lang: Lang, new_rows: Vec<Entry>) {
        let filter = self.current_filter();
        let (overflow, start) = {
            let mut state = self.state.borrow_mut();
            state.rows.extend(new_rows.iter().cloned());
            let excess = state.rows.len().saturating_sub(live::MAX_ROWS);
            if excess > 0 {
                // drop a tenth more than needed, so this does not happen on every batch
                let drop = (excess + live::MAX_ROWS / 10).min(state.rows.len());
                state.rows.drain(..drop);
            }
            let start = state.rows.len().saturating_sub(new_rows.len());
            (excess > 0 || state.filter != Some(filter), start)
        };
        if overflow {
            self.rebuild_live(lang);
            return;
        }
        let admitted: Vec<(usize, Entry)> = new_rows
            .into_iter()
            .enumerate()
            .filter(|(_, row)| filter.admits(row.kind))
            .map(|(offset, row)| (start + offset, row))
            .collect();
        self.refilling.set(true);
        self.live_list.set_redraw(false);
        self.fill_live(lang, admitted);
    }

    /// Appends `rows` (index in all rows, row) to the list and scrolls to the end.
    fn fill_live(&self, lang: Lang, rows: Vec<(usize, Entry)>) {
        for (_, row) in &rows {
            self.insert_row(row, lang);
        }
        self.live_list.set_redraw(true);
        self.refilling.set(false);
        let last = {
            let mut state = self.state.borrow_mut();
            state.shown.extend(rows.iter().map(|(index, _)| *index));
            state.shown.len().checked_sub(1)
        };
        if let Some(last) = last {
            widgets::scroll_to_row(&self.live_list, last);
        }
    }

    fn clear_rows(&self) {
        {
            let mut state = self.state.borrow_mut();
            state.rows.clear();
            state.shown.clear();
        }
        self.refilling.set(true);
        self.live_list.clear();
        self.refilling.set(false);
    }

    /// The row under the selection of the live list.
    fn selected_row(&self) -> Option<Entry> {
        let index = self.live_list.selected_item()?;
        let state = self.state.borrow();
        state
            .shown
            .get(index)
            .and_then(|&i| state.rows.get(i))
            .cloned()
    }

    // ------------------------------------------------------------ objects

    fn show_objects(&self, lang: Lang) {
        let query = self.search.text();
        let found = {
            let state = self.state.borrow();
            state.dump.as_ref().map(|dump| {
                let (shown, total) = inspector::search(&dump.objects, &query, MAX_OBJECT_ROWS);
                let rows: Vec<[String; 3]> = shown
                    .iter()
                    .map(|&index| {
                        let o = &dump.objects[index];
                        let prototype = o.prototype.rsplit(['/', '\\']).next().unwrap_or("");
                        [o.id.to_string(), o.name.clone(), prototype.to_owned()]
                    })
                    .collect();
                (shown, total, dump.objects.len(), rows)
            })
        };
        let Some((shown, total, all, rows)) = found else {
            self.objects_count.set_text(tr(lang, Key::WkObjNone));
            return;
        };
        let all = all.to_string();
        self.objects_count.set_text(&if total > shown.len() {
            tr_args(
                lang,
                Key::WkObjCountLimited,
                &[&total.to_string(), &all, &shown.len().to_string()],
            )
        } else {
            tr_args(lang, Key::WkObjCount, &[&total.to_string(), &all])
        });
        self.state.borrow_mut().shown_objects = shown;
        self.refilling.set(true);
        self.objects_list.set_redraw(false);
        self.objects_list.clear();
        for row in &rows {
            self.objects_list.insert_items_row(None, row);
        }
        self.objects_list.set_redraw(true);
        self.refilling.set(false);
        self.object_details.set_text("");
    }

    fn show_object_details(&self, lang: Lang) {
        let Some(row) = self.objects_list.selected_item() else {
            return;
        };
        let state = self.state.borrow();
        let (Some(dump), Some(&index)) = (&state.dump, state.shown_objects.get(row)) else {
            return;
        };
        let checked = inspector::checked_commands(dump, &state.dump_commands);
        let text = inspector::details(lang, &dump.objects[index], checked);
        self.object_details.set_text(&widgets::to_crlf(&text));
    }

    // ------------------------------------------------------------ scenarios

    fn refresh_scenarios(&self, lang: Lang) {
        let previous = self
            .scenario_list
            .selected_item()
            .and_then(|i| self.state.borrow().scenarios.get(i).map(|s| s.name.clone()));
        let dir = workshop::data_dir().map(|d| workshop::scenarios_dir(&d));
        let listed = scenarios::list(lang, dir.as_deref());
        self.refilling.set(true);
        self.scenario_list.set_redraw(false);
        self.scenario_list.clear();
        for scn in &listed {
            self.scenario_list.insert_items_row(
                None,
                &[
                    scn.name.as_str(),
                    scn.mod_label(lang).as_str(),
                    scn.origin_label(lang),
                ],
            );
        }
        let restore = previous
            .and_then(|name| listed.iter().position(|s| s.name == name))
            .unwrap_or(0);
        if !listed.is_empty() {
            self.scenario_list.select_item(restore, true);
        }
        self.scenario_list.set_redraw(true);
        self.refilling.set(false);
        self.state.borrow_mut().scenarios = listed;
        self.show_scenario_text();
    }

    fn selected_scenario(&self) -> Option<Listed> {
        let index = self.scenario_list.selected_item()?;
        self.state.borrow().scenarios.get(index).cloned()
    }

    fn show_scenario_text(&self) {
        let text = self
            .selected_scenario()
            .map(|s| s.problem.clone().unwrap_or(s.description))
            .unwrap_or_default();
        self.scenario_text.set_text(&text);
    }

    fn show_run(&self, lang: Lang, run: &RunSummary) {
        self.report
            .set_text(&widgets::to_crlf(&scenarios::summary_text(lang, run)));
        self.report.scroll_lastline();
        *self.shot.borrow_mut() = None;
        self.shot_frame.set_bitmap(None);
        if let Some(bitmap) = run.screenshot.as_deref().and_then(preview_bitmap) {
            self.shot_frame.set_bitmap(Some(&bitmap));
            *self.shot.borrow_mut() = Some(bitmap);
        }
    }
}

/// The screenshot scaled into the preview frame (aspect ratio kept).
fn preview_bitmap(path: &Path) -> Option<nwg::Bitmap> {
    let decoder = nwg::ImageDecoder::new().ok()?;
    let frame = decoder.from_filename(path.to_str()?).ok()?.frame(0).ok()?;
    let (w, h) = frame.size();
    if w == 0 || h == 0 {
        return None;
    }
    let scale = f64::min(
        f64::from(SHOT_SIZE.0) / f64::from(w),
        f64::from(SHOT_SIZE.1) / f64::from(h),
    );
    let size = [
        ((f64::from(w) * scale) as u32).max(1),
        ((f64::from(h) * scale) as u32).max(1),
    ];
    decoder.resize_image(&frame, size).ok()?.as_bitmap().ok()
}

/// Opens a file or folder with its default program.
fn open_path(path: &Path) -> Result<(), String> {
    Command::new("explorer")
        .arg(path)
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- the window's side

impl App {
    pub(super) fn workshop_action(&self, action: WorkshopAction) {
        let lang = self.lang;
        let tab = &self.werkstatt;
        match action {
            WorkshopAction::DevMode => self.toggle_dev_mode(),
            WorkshopAction::Play => self.play_with_devkit(),
            WorkshopAction::Clear => {
                tab.clear_rows();
                tab.show_status(lang);
            }
            WorkshopAction::SendCommand => self.send_console(Mode::Command),
            WorkshopAction::SendExpression => self.send_console(Mode::Expression),
            WorkshopAction::DumpFromGame => self.dump_from_game(),
            WorkshopAction::DumpOpen => self.dump_open(),
            WorkshopAction::RunStart => self.start_run(),
            WorkshopAction::OpenScenarios => match workshop::data_dir() {
                Some(data) => {
                    let dir = workshop::scenarios_dir(&data);
                    let opened = std::fs::create_dir_all(&dir)
                        .map_err(|e| e.to_string())
                        .and_then(|()| open_path(&dir));
                    if let Err(err) = opened {
                        self.log_error(&tr_args(lang, Key::WkOpenFailed, &[&err]));
                    }
                }
                None => self.log_error(tr(lang, Key::WkNoDataDir)),
            },
            WorkshopAction::RefreshScenarios => {
                tab.refresh_scenarios(lang);
                tab.apply_enabled();
            }
            WorkshopAction::BuildCheck => self.start_build(false),
            WorkshopAction::BuildWrite => self.start_build(true),
            WorkshopAction::OpenShot | WorkshopAction::OpenRun => {
                let target = tab.state.borrow().last_run.as_ref().and_then(|run| {
                    if action == WorkshopAction::OpenShot {
                        run.screenshot.clone()
                    } else {
                        Some(run.out_dir.clone())
                    }
                });
                if let Some(path) = target {
                    if let Err(err) = open_path(&path) {
                        self.log_error(&tr_args(lang, Key::WkOpenFailed, &[&err]));
                    }
                }
            }
        }
    }

    /// Events of this tab's controls that are not button clicks.
    pub(super) fn workshop_event(&self, event: UiEvent, handle: ControlHandle) {
        let lang = self.lang;
        let tab = &self.werkstatt;
        if tab.refilling.get() {
            return;
        }
        match event {
            UiEvent::OnComboxBoxSelection if handle == tab.mods.handle => {
                if let Some(name) = tab.chosen_mod() {
                    workshop::save_last_mod(&name);
                }
                tab.refresh_build(lang);
                tab.apply_enabled();
            }
            UiEvent::OnComboxBoxSelection if handle == tab.filter.handle => tab.rebuild_live(lang),
            UiEvent::OnListViewDoubleClick if handle == tab.live_list.handle => {
                if let Some(row) = tab.selected_row() {
                    self.log(&row.describe(lang));
                }
            }
            UiEvent::OnListViewItemChanged if handle == tab.objects_list.handle => {
                tab.show_object_details(lang);
            }
            UiEvent::OnListViewItemChanged if handle == tab.scenario_list.handle => {
                tab.show_scenario_text();
            }
            UiEvent::OnTextInput if handle == tab.search.handle => tab.show_objects(lang),
            _ => {}
        }
    }

    /// Results of this tab's background work.
    pub(super) fn on_workshop_event(&self, event: Event) {
        let lang = self.lang;
        let tab = &self.werkstatt;
        match event {
            Event::Live(LiveEvent::Started(note)) => {
                self.log(&tr_args(lang, Key::WkLiveEnded, &[&note]));
                tab.state.borrow_mut().live_note = note;
                tab.show_status(lang);
            }
            Event::Live(LiveEvent::Connected(note)) => {
                {
                    let mut state = tab.state.borrow_mut();
                    state.connected = true;
                    state.live_note = note.clone();
                }
                self.log(&tr_args(lang, Key::WkLiveEnded, &[&note]));
                tab.show_status(lang);
            }
            Event::Live(LiveEvent::Rows(rows)) => {
                tab.add_rows(lang, rows);
                tab.show_status(lang);
            }
            Event::Live(LiveEvent::Ended(note)) => {
                {
                    let mut state = tab.state.borrow_mut();
                    state.connected = false;
                    state.live = None;
                    state.live_note = note.clone();
                }
                tab.play.set_text(tr(lang, Key::WkPlay));
                self.log(&tr_args(lang, Key::WkLiveEnded, &[&note]));
                tab.show_status(lang);
                // the plugin file may be removable again
                self.refresh_all();
            }
            Event::Console(text) => {
                tab.state.borrow_mut().console_busy = false;
                tab.console_out
                    .append(&format!("{}\r\n\r\n", widgets::to_crlf(&text)));
                tab.console_out.scroll_lastline();
            }
            Event::Dump(result) => {
                tab.state.borrow_mut().dumping = false;
                match result {
                    Ok(loaded) => {
                        self.log(&tr_args(
                            lang,
                            Key::WkDumpLoaded,
                            &[
                                &loaded.objects.len().to_string(),
                                &loaded.path.display().to_string(),
                            ],
                        ));
                        if !loaded.complete {
                            self.log_error(tr(lang, Key::WkDumpIncomplete));
                        }
                        tab.state.borrow_mut().dump = Some(loaded);
                        tab.show_objects(lang);
                    }
                    Err(why) => self.log_error(&tr_args(lang, Key::WkDumpFailed, &[&why])),
                }
            }
            Event::RunProgress(line) => self.log(&line),
            Event::RunDone(result) => match result {
                Ok(run) => {
                    let verdict = tr(
                        lang,
                        if run.ok {
                            Key::WkRunPassed
                        } else {
                            Key::WkRunFailed
                        },
                    );
                    let line = tr_args(
                        lang,
                        Key::WkRunDone,
                        &[
                            verdict,
                            &run.out_dir.join("report.md").display().to_string(),
                        ],
                    );
                    if run.ok {
                        self.log(&line);
                    } else {
                        self.log_error(&line);
                    }
                    tab.show_run(lang, &run);
                    tab.state.borrow_mut().last_run = Some(run);
                }
                Err(why) => self.log_error(&tr_args(lang, Key::WkRunError, &[&why])),
            },
            Event::BuildChecked(result) => {
                tab.state.borrow_mut().build_busy = false;
                match result {
                    Ok(check) => self.on_build_checked(check),
                    Err(why) => {
                        let line = tr_args(lang, Key::WkBuildFailed, &[&why]);
                        tab.build_out.set_text(&widgets::to_crlf(&line));
                        self.log_error(&line);
                    }
                }
            }
            Event::BuildWritten(result) => match result {
                Ok(written) => {
                    let mut lines = vec![tr_args(
                        lang,
                        Key::WkBuildWritten,
                        &[&written.written.len().to_string()],
                    )];
                    lines.extend(written.written.iter().map(|w| format!("  {w}")));
                    if let Some(backup) = &written.backup {
                        lines.push(tr_args(
                            lang,
                            Key::WkBuildBackup,
                            &[&backup.display().to_string()],
                        ));
                    }
                    let text = lines.join("\n");
                    tab.build_out.set_text(&widgets::to_crlf(&text));
                    self.log(&lines[0]);
                }
                Err(why) => self.log_error(&tr_args(lang, Key::WkBuildFailed, &[&why])),
            },
        }
        tab.apply_enabled();
    }

    /// "Check" or "build": builds the chosen mod's scripts in memory and compares them.
    fn start_build(&self, then_write: bool) {
        let lang = self.lang;
        let tab = &self.werkstatt;
        let (Some(mod_dir), Some(mod_name)) =
            (tab.state.borrow().build_mod.clone(), tab.mod_for_launch())
        else {
            return;
        };
        tab.state.borrow_mut().build_busy = true;
        tab.apply_enabled();
        tab.build_out
            .set_text(&tr_args(lang, Key::WkBuildRunning, &[&mod_name]));
        let reporter = self.queue.reporter(self.notice.sender(), lang);
        let on_panic = Msg::Workshop(Event::BuildChecked(Err(
            tr(lang, Key::InternalError).to_owned()
        )));
        worker::spawn_detached(reporter, on_panic, move |reporter| {
            let result = scriptbuild::check(&mod_dir, &Layout::default())
                .map(|(report, built)| BuildCheck {
                    mod_name,
                    mod_dir,
                    report,
                    built,
                    then_write,
                })
                .map_err(|e| e.to_string());
            reporter.send(Msg::Workshop(Event::BuildChecked(result)));
        });
    }

    fn on_build_checked(&self, check: BuildCheck) {
        let lang = self.lang;
        let tab = &self.werkstatt;
        let text = scriptbuild::describe_check(lang, &check.report);
        tab.build_out.set_text(&widgets::to_crlf(&text));
        self.log(&format!(
            "{}: {}",
            check.mod_name,
            text.lines().next().unwrap_or("")
        ));
        if !check.then_write {
            return;
        }
        let changed = check.report.changes.len();
        if changed == 0 {
            self.log(tr(lang, Key::WkBuildNothing));
            return;
        }
        let Some(data) = workshop::data_dir() else {
            self.log_error(tr(lang, Key::WkNoDataDir));
            return;
        };
        let backup = workshop::builds_dir(&data).join(format!(
            "{}-{}",
            workshop::file_label(&check.mod_name),
            workshop::unix_stamp()
        ));
        let target = check.mod_dir.join(&Layout::default().target);
        let question = tr_args(
            lang,
            Key::WkBuildConfirm,
            &[
                &changed.to_string(),
                &target.display().to_string(),
                &backup.display().to_string(),
            ],
        );
        if !widgets::confirm(tr(lang, Key::AppTitle), &question) {
            return;
        }
        self.run_job(move |reporter| {
            if workshop::game_is_running() {
                let why = tr(lang, Key::WkGameRunning).to_owned();
                reporter.send(Msg::Workshop(Event::BuildWritten(Err(why))));
                return;
            }
            let result = scriptbuild::write_changed(
                &check.mod_dir,
                &Layout::default(),
                &check.built,
                &backup,
            )
            .map_err(|e| e.to_string());
            reporter.send(Msg::Workshop(Event::BuildWritten(result)));
        });
    }

    fn toggle_dev_mode(&self) {
        let lang = self.lang;
        let tab = &self.werkstatt;
        let Some(game) = self.require_game() else {
            return;
        };
        if !widgets::is_checked(&tab.dev_mode) {
            self.run_job(move |reporter| {
                reporter.report(&workshop::uninstall_plugin(lang, &game));
            });
            return;
        }
        let dll = workshop::find_plugin_dll().or_else(|| {
            if widgets::confirm(tr(lang, Key::AppTitle), tr(lang, Key::WkNoDll)) {
                widgets::pick(&tab.dll_dialog, &self.window)
            } else {
                None
            }
        });
        match dll {
            Some(dll) => self.run_job(move |reporter| {
                reporter.report(&workshop::install_plugin(lang, &game, &dll));
            }),
            // nothing installed: show the real state again
            None => widgets::set_checked(&tab.dev_mode, false),
        }
    }

    fn play_with_devkit(&self) {
        let lang = self.lang;
        let tab = &self.werkstatt;
        if let Some(stop) = tab.state.borrow().live.clone() {
            stop.store(true, Ordering::Relaxed);
            return;
        }
        let Some(game) = self.require_game() else {
            return;
        };
        let installed = tab
            .state
            .borrow()
            .plugin
            .as_ref()
            .is_some_and(|p| p.installed);
        if !installed {
            self.log_error(tr(lang, Key::WkNeedDevMode));
            return;
        }
        let mod_name = tab.mod_for_launch();
        let opts = live::PlayOptions {
            game_dir: game.root().to_owned(),
            mod_name: mod_name.clone(),
            windowed: widgets::is_checked(&tab.windowed),
        };
        let shown = mod_name.unwrap_or_else(|| tr(lang, Key::WkBaseGame).to_owned());
        self.log(&tr_args(lang, Key::WkStarting, &[&shown]));
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut state = tab.state.borrow_mut();
            state.live = Some(stop.clone());
            state.connected = false;
            state.live_note.clear();
        }
        tab.clear_rows();
        tab.play.set_text(tr(lang, Key::WkDisconnect));
        tab.show_status(lang);
        tab.apply_enabled();
        let reporter = self.queue.reporter(self.notice.sender(), lang);
        let on_panic = Msg::Workshop(Event::Live(LiveEvent::Ended(
            tr(lang, Key::InternalError).to_owned(),
        )));
        worker::spawn_detached(reporter, on_panic, move |reporter| {
            live::play(lang, &opts, &stop, |event| {
                reporter.send(Msg::Workshop(Event::Live(event)));
            });
        });
    }

    fn send_console(&self, mode: Mode) {
        let lang = self.lang;
        let tab = &self.werkstatt;
        let text = tab.console_input.text().trim().to_owned();
        if text.is_empty() || tab.state.borrow().console_busy {
            return;
        }
        tab.state.borrow_mut().console_busy = true;
        tab.apply_enabled();
        let reporter = self.queue.reporter(self.notice.sender(), lang);
        let on_panic = Msg::Workshop(Event::Console(console::format_failure(
            lang,
            &text,
            tr(lang, Key::InternalError),
        )));
        worker::spawn_detached(reporter, on_panic, move |reporter| {
            let answer = console::send(lang, mode, &text);
            reporter.send(Msg::Workshop(Event::Console(answer)));
        });
    }

    fn dump_from_game(&self) {
        let lang = self.lang;
        let tab = &self.werkstatt;
        let commands = match inspector::parse_commands(&tab.commands.text()) {
            Ok(commands) => commands,
            Err(bad) => {
                self.log_error(&tr_args(lang, Key::WkBadCommand, &[&bad]));
                return;
            }
        };
        let Some(data) = workshop::data_dir() else {
            self.log_error(tr(lang, Key::WkNoDataDir));
            return;
        };
        let out =
            workshop::dumps_dir(&data).join(format!("objects-{}.json", workshop::unix_stamp()));
        {
            let mut state = tab.state.borrow_mut();
            state.dumping = true;
            state.dump_commands = commands.clone();
        }
        tab.apply_enabled();
        self.log(tr(lang, Key::WkDumping));
        self.spawn_dump(move || inspector::dump_from_game(lang, &out, &commands));
    }

    fn dump_open(&self) {
        let tab = &self.werkstatt;
        let Some(path) = widgets::pick(&tab.dump_dialog, &self.window) else {
            return;
        };
        {
            let mut state = tab.state.borrow_mut();
            state.dumping = true;
            state.dump_commands.clear();
        }
        tab.apply_enabled();
        self.spawn_dump(move || inspector::load(&path));
    }

    fn spawn_dump(&self, job: impl FnOnce() -> Result<Loaded, String> + Send + 'static) {
        let lang = self.lang;
        let reporter = self.queue.reporter(self.notice.sender(), lang);
        let on_panic = Msg::Workshop(Event::Dump(Err(tr(lang, Key::InternalError).to_owned())));
        worker::spawn_detached(reporter, on_panic, move |reporter| {
            reporter.send(Msg::Workshop(Event::Dump(job())));
        });
    }

    fn start_run(&self) {
        let lang = self.lang;
        let tab = &self.werkstatt;
        let Some(game) = self.require_game() else {
            return;
        };
        let Some(scenario) = tab.selected_scenario() else {
            self.log(tr(lang, Key::WkNoScenario));
            return;
        };
        let Some(data) = workshop::data_dir() else {
            self.log_error(tr(lang, Key::WkNoDataDir));
            return;
        };
        let chosen_mod = tab.mod_for_launch();
        let mod_shown = scenario
            .mod_name
            .clone()
            .or_else(|| chosen_mod.clone())
            .unwrap_or_else(|| tr(lang, Key::WkBaseGame).to_owned());
        self.log(&tr_args(
            lang,
            Key::WkRunStarting,
            &[&scenario.name, &mod_shown],
        ));
        let request = RunRequest {
            game_dir: game.root().to_owned(),
            scenario,
            chosen_mod,
            runs_dir: workshop::runs_dir(&data),
        };
        self.run_job(move |reporter| {
            let result = scenarios::run(lang, &request, |line| {
                reporter.send(Msg::Workshop(Event::RunProgress(line)));
            });
            reporter.send(Msg::Workshop(Event::RunDone(result)));
        });
    }
}
