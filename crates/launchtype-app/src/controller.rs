//! ModeController — the Rust counterpart of `DataManager`'s per-mode item
//! dispatch: owns the data stores and answers "what does the list show for
//! this mode + search text", including the match/type sound cues.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use launchtype_core::alarms::AlarmEngine;
use launchtype_core::calendar::{self, Event, DAYS_AHEAD};
use launchtype_core::check::Checked;
use launchtype_core::chrome::Profile;
use launchtype_core::apps::{without_steam, AppTarget};
use launchtype_core::clipboard_history::ClipboardHistory;
use launchtype_core::clock::{Clock, SystemClock};
use launchtype_core::emoji;
use launchtype_core::i18n::{fold, format_args, tr, Arg};
use launchtype_core::mode::UiMode;
use launchtype_core::model::{commands_file_label, commands_files_in};
use launchtype_core::search::{exact_shortcut_match, fuzzy_search};
use launchtype_core::settings::Settings;
use launchtype_core::sort::SortOrder;
use launchtype_core::stats::stats_labels;
use launchtype_core::tasks::{group, sort_tasks, Process, Task, TaskSort};
use launchtype_core::uninstall::{sort_programs, InstalledProgram, UninstallSort, UninstallTarget};
use launchtype_core::units;
use launchtype_core::vault::{EntryInfo, EntryKind, VaultSession};
use launchtype_services::apps::scan_apps;
use launchtype_services::apps_cache::AppsCache;
use launchtype_services::audio_devices::{self, Direction};
use launchtype_core::placeholders::Placeholders;
use launchtype_services::snippets::{load_snippets, Snippet};
use launchtype_services::sounds::SoundPlayer;
use launchtype_services::steam::{installed_games_by_size, scan_games};
use launchtype_services::stores::{AlarmStore, AppShortcutsStore, CommandsStore, TimerStore};

/// How many emoji the list will show at once. There are close to two thousand,
/// and a single common letter matches most of them; past a couple of hundred
/// rows the list is neither navigable nor quick to redraw on every keystroke,
/// and the best matches are at the top anyway.
const EMOJI_LIMIT: usize = 200;

fn calendar_action_item(name: String, action: &'static str) -> Item {
    Item { name, shortcut: String::new(), id: String::new(), kind: ItemKind::CalendarAction { action } }
}

/// Where `%` mode's events stand. They come over the network, so the list has
/// something to say while they are on their way and when they never arrive.
#[derive(Debug, Clone, Default)]
pub enum CalendarState {
    /// No script to ask yet: the list offers to set one up.
    #[default]
    NotSetUp,
    Loading,
    Loaded(Vec<Event>),
    Failed(String),
}

fn steam_missing_action_item(name: String, action: &'static str) -> Item {
    Item {
        name,
        shortcut: String::new(),
        id: String::new(),
        kind: ItemKind::SteamMissingAction { action },
    }
}

/// Where `;` mode's games stand. Which ones the account owns comes over the
/// network, so like the calendar the list has something to say while it is
/// on its way and when it never arrives.
#[derive(Debug, Clone, Default)]
pub enum SteamMissingState {
    /// No Web API key yet: the list offers to enter one.
    #[default]
    NotSetUp,
    Loading,
    /// The owned games found in none of the libraries, alphabetically.
    Loaded(Vec<launchtype_core::steam::SteamGame>),
    Failed(String),
}

/// Where `(` mode's programs stand. Measuring the ones that never recorded
/// their size takes a second or so, so the list is loaded in the background
/// on entering the mode, and says so meanwhile.
#[derive(Debug, Clone, Default)]
pub enum UninstallState {
    #[default]
    NotLoaded,
    Loading,
    Loaded(Vec<InstalledProgram>),
}

fn uninstall_action_item(name: String, action: &'static str) -> Item {
    Item { name, shortcut: String::new(), id: String::new(), kind: ItemKind::UninstallAction { action } }
}

/// How the row for the one in use says so.
fn current_label(name: &str) -> String {
    format_args(&tr("{name}, current"), &[("name", Arg::Str(name))])
}

fn vault_action_item(name: String, action: &'static str) -> Item {
    Item { name, shortcut: String::new(), id: String::new(), kind: ItemKind::VaultAction { action } }
}

/// One row of the results list, carrying everything Run needs.
#[derive(Debug, Clone)]
pub struct Item {
    /// Display + search text (snippet items carry their contents here).
    pub name: String,
    pub shortcut: String,
    pub id: String,
    pub kind: ItemKind,
}

#[derive(Debug, Clone)]
#[allow(dead_code)] // Region's box is consumed by the M8 crop flow.
pub enum ItemKind {
    Command { path: String, args: String, run_as_admin: bool },
    /// A commands file to switch to. The item's id is the file.
    CommandsFile,
    Snippet,
    /// One of the user's own `{{name}}` variables. Its `name` is the text it
    /// stands for and its `id` is the variable's name, the way the store
    /// knows it.
    Variable,
    Clip,
    Steam { appid: String },
    /// An owned Steam game that is not installed; Enter has Steam install it.
    SteamInstall { appid: String },
    /// An installed Steam game; Enter has Steam uninstall it, after Steam's
    /// own confirmation.
    SteamUninstall { appid: String },
    /// A `;` row that does something: set up, or reload.
    SteamMissingAction { action: &'static str },
    /// An installed application, launched through whatever listed it.
    App { target: AppTarget },
    /// An installed program in `(` mode; Enter starts its removal. The
    /// item's id is the program's name alone, without the size.
    UninstallApp { target: UninstallTarget },
    /// A `(` row that does something: say it is still loading, or reload.
    UninstallAction { action: &'static str },
    /// A running program in `<` mode; Enter ends every instance of it. The
    /// item's id is the program's file name.
    Task,
    /// A Chrome profile; Enter has commands use it. The item's id is the folder
    /// Chrome keeps it in and `profile` its name alone, for saying what was
    /// switched to; both are empty for the row that leaves it to Chrome.
    ChromeProfile { profile: String },
    Screenshot { action: &'static str },
    Timer,
    Alarm,
    Realtime { key: String },
    /// The characters to copy; the item's name is the emoji's spoken name.
    Emoji { emoji: &'static str },
    /// One unit conversion; the item's name is the whole sentence the list
    /// shows and `result` is the number alone, which is what Enter copies.
    /// `None` until a number has been typed.
    Conversion { result: Option<String> },
    Stat,
    Region { r#box: [f64; 4] },
    /// One line of SSH command output (or of the echoed command line).
    SshOutput,
    /// One entry of the encrypted vault, identified by `Item::id`. The secret
    /// is deliberately absent: rows are rebuilt on every keystroke and read
    /// out loud, so the secret is decrypted only when Enter copies it.
    VaultEntry,
    /// A vault row that does something rather than holding a secret: set up,
    /// unlock, lock, add, or change the master password.
    VaultAction { action: &'static str },
    /// One thing path mode can do to the files on the clipboard: convert,
    /// transcribe, ask Claude, open somewhere (see [`launchtype_core::paths`]).
    PathAction { action: &'static str },
    /// A sound device, identified by `Item::id` the way the OS knows it;
    /// Enter makes it the system default for its direction. The item's name
    /// is the device's, with "current" on the default one; `device` is the
    /// device's name alone, for saying what was switched to.
    AudioDevice { direction: Direction, device: String },
    /// A past check in `"` mode. The item's name is the result and its id the
    /// text as it was pasted, which Enter checks again.
    Checked,
    /// One event on the user's Google Calendar, carried whole so Edit can
    /// say what it is now and tell the calendar which one to change.
    CalendarEvent { event: Event },
    /// A calendar row that does something: set up, or reload.
    CalendarAction { action: &'static str },
}

/// How much of a long row the list shows, when the start of it is enough to
/// tell it from the others.
const CLIPPED_ROW: usize = 40;

impl ItemKind {
    /// Whether the row is shown whole rather than clipped, so that the screen
    /// reader announces all of it: full sentences, and rows where the part
    /// that matters comes last.
    fn shown_whole(&self) -> bool {
        matches!(
            self,
            ItemKind::Stat
                // Its state is last in the label.
                | ItemKind::Timer
                | ItemKind::Region { .. }
                | ItemKind::Conversion { .. }
                | ItemKind::PathAction { .. }
                | ItemKind::AudioDevice { .. }
                | ItemKind::CalendarEvent { .. }
                | ItemKind::CalendarAction { .. }
                | ItemKind::Checked
                // The size is last, and a long name would clip it away.
                | ItemKind::SteamUninstall { .. }
                | ItemKind::Task
                // "current" is last.
                | ItemKind::CommandsFile
                | ItemKind::ChromeProfile { .. }
                | ItemKind::UninstallApp { .. }
                | ItemKind::UninstallAction { .. }
                | ItemKind::SteamMissingAction { .. }
                // Game names run long, and the appid follows them.
                | ItemKind::Steam { .. }
                | ItemKind::SteamInstall { .. }
        )
    }
}

impl Item {
    /// The row as the list shows it and the screen reader says it: the name,
    /// the shortcut if it has one, and for a Steam game its app ID.
    pub fn list_label(&self) -> String {
        let mut label: String = if self.kind.shown_whole() {
            self.name.clone()
        } else {
            self.name.chars().take(CLIPPED_ROW).collect()
        };
        if !self.shortcut.is_empty() {
            label.push_str(&format!("({})", self.shortcut));
        }
        // Last, so the name is heard first and the number only by whoever
        // waits for it.
        if let ItemKind::Steam { appid } | ItemKind::SteamInstall { appid } | ItemKind::SteamUninstall { appid } =
            &self.kind
        {
            label.push_str(", ");
            label.push_str(&format_args(&tr("app ID {appid}"), &[("appid", Arg::Str(appid))]));
        }
        label
    }
}

pub struct ModeController {
    pub commands: CommandsStore,
    sort_by_uses: bool,
    pub snippets: Vec<Snippet>,
    /// The user's own `{{name}}` variables, reloaded on entering their mode
    /// so a hand-edited `placeholders.json` shows up without a restart.
    pub variables: Arc<Placeholders>,
    pub clipboard: Arc<Mutex<ClipboardHistory>>,
    /// Shared with the auto-lock thread, which wipes the key on idle.
    pub vault: Arc<Mutex<VaultSession>>,
    pub timers: TimerStore,
    pub alarms: AlarmStore,
    pub steam_library: PathBuf,
    steam_games: Vec<launchtype_core::steam::SteamGame>,
    /// The shortcuts the user has given some of those games, by appid.
    pub steam_shortcuts: AppShortcutsStore,
    /// The owned games `;` offers to install, fetched on entering the mode.
    pub steam_missing: SteamMissingState,
    /// The installed games `)` offers to uninstall, largest first, scanned
    /// on entering the mode.
    steam_uninstall: Vec<launchtype_core::steam::InstalledGame>,
    /// Every installed program `(` offers to uninstall, kept in `uninstall_sort`
    /// order. Loaded on the first visit and after an uninstall has run.
    pub uninstall: UninstallState,
    uninstall_sort: UninstallSort,
    /// An uninstaller has been started since the list was loaded, so the next
    /// visit loads it again.
    pub uninstall_stale: bool,
    /// What was running when `<` was entered, or when a task was last ended,
    /// kept in `task_sort` order.
    tasks: Vec<Task>,
    task_sort: TaskSort,
    /// The commands files `>` can switch to, the one in use left out. Read on
    /// entering the mode.
    pub other_commands_files: Vec<String>,
    /// Chrome's profiles and the folder of the chosen one, empty for none.
    /// Read on entering `&`.
    pub chrome_profiles: Vec<Profile>,
    chrome_profile: String,
    /// Everything the OS says is installed, less the Steam games `,` mode owns.
    /// Held between visits, and checked in the background on each one (see
    /// [`crate::app_flows`]).
    pub apps: AppsCache,
    /// The shortcuts the user has given some of those apps.
    pub app_shortcuts: AppShortcutsStore,
    pub sounds: Arc<SoundPlayer>,
    pub clock: Arc<dyn Clock>,
    /// Transient "explore regions" state: AI-space size + labeled boxes of
    /// the last capture (the full-res image itself lives in the shell).
    pub regions: Vec<(String, [f64; 4])>,
    /// SSH mode transcript: every echoed command and output line so far.
    pub ssh_output: Vec<String>,
    /// What was on the clipboard when `/` was last entered. Held rather than
    /// re-read on every keystroke: the list is rebuilt as you type, and going
    /// back to the clipboard each time would mean the rows could change out
    /// from under the arrow keys.
    pub paths: Vec<launchtype_core::paths::Target>,
    /// The sound devices `{` or `}` lists, read on entering the mode and
    /// again after a switch, for the same reason as `apps`.
    audio_devices: Vec<audio_devices::Device>,
    /// The next month of Google Calendar, fetched on entering `%`.
    pub calendar: CalendarState,
    /// The answers `"` mode has had so far, newest first.
    pub checks: Vec<Checked>,
}

impl ModeController {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        commands: CommandsStore,
        clipboard: Arc<Mutex<ClipboardHistory>>,
        vault: Arc<Mutex<VaultSession>>,
        timers: TimerStore,
        alarms: AlarmStore,
        steam_library: PathBuf,
        steam_shortcuts: AppShortcutsStore,
        app_shortcuts: AppShortcutsStore,
        sounds: Arc<SoundPlayer>,
    ) -> Self {
        ModeController {
            commands,
            sort_by_uses: false,
            snippets: Vec::new(),
            variables: Arc::new(Placeholders::default()),
            clipboard,
            vault,
            timers,
            alarms,
            steam_library,
            steam_games: Vec::new(),
            steam_shortcuts,
            steam_missing: SteamMissingState::NotSetUp,
            steam_uninstall: Vec::new(),
            uninstall: UninstallState::NotLoaded,
            uninstall_sort: UninstallSort::default(),
            uninstall_stale: false,
            tasks: Vec::new(),
            task_sort: TaskSort::default(),
            other_commands_files: Vec::new(),
            chrome_profiles: Vec::new(),
            chrome_profile: String::new(),
            apps: AppsCache::new(|| without_steam(scan_apps())),
            app_shortcuts,
            sounds,
            clock: Arc::new(SystemClock),
            regions: Vec::new(),
            ssh_output: Vec::new(),
            paths: Vec::new(),
            audio_devices: Vec::new(),
            calendar: CalendarState::NotSetUp,
            checks: Vec::new(),
        }
    }

    pub fn reload_snippets(&mut self) {
        self.snippets = load_snippets(std::path::Path::new("."));
    }

    pub fn reload_variables(&mut self) {
        launchtype_services::placeholders::reload();
        self.variables = launchtype_services::placeholders::current();
    }

    /// Read the clipboard again: what `/` shows is whatever is on it now.
    pub fn rescan_clipboard_paths(&mut self) {
        self.paths = launchtype_services::clipboard::targets();
    }

    pub fn rescan_steam(&mut self) {
        self.steam_games = scan_games(&self.steam_library);
    }

    /// Every library this time, not just the configured one: a game on a
    /// second drive takes space all the same.
    pub fn rescan_steam_uninstall(&mut self) {
        self.steam_uninstall = installed_games_by_size(&self.steam_library);
    }

    /// Where the shortcuts given to `mode`'s rows are kept: Steam games have a
    /// file of their own, and anything else is an installed app.
    pub fn launch_shortcuts(&mut self, mode: UiMode) -> &mut AppShortcutsStore {
        match mode {
            UiMode::Steam => &mut self.steam_shortcuts,
            _ => &mut self.app_shortcuts,
        }
    }

    /// Whether entering `(` has to load the programs: never loaded, or an
    /// uninstaller has run since. Not while a load is already on its way.
    pub fn uninstall_needs_load(&self) -> bool {
        match self.uninstall {
            UninstallState::NotLoaded => true,
            UninstallState::Loading => false,
            UninstallState::Loaded(_) => self.uninstall_stale,
        }
    }

    /// Hold a freshly loaded list, in the order the dropdown asks for.
    pub fn set_uninstall_programs(&mut self, mut programs: Vec<InstalledProgram>) {
        sort_programs(&mut programs, self.uninstall_sort);
        self.uninstall = UninstallState::Loaded(programs);
        self.uninstall_stale = false;
    }

    /// Put every list the user can sort in the order the settings ask for.
    pub fn apply_sort(&mut self, settings: &Settings) {
        self.sort_by_uses = settings.command_sort_by_uses;
        self.uninstall_sort = UninstallSort::from_key(&settings.uninstall_sort);
        if let UninstallState::Loaded(programs) = &mut self.uninstall {
            sort_programs(programs, self.uninstall_sort);
        }
        self.task_sort = TaskSort::from_key(&settings.task_sort);
        sort_tasks(&mut self.tasks, self.task_sort);
    }

    /// Read what is running. Takes a fifth of a second, which is how long CPU
    /// use is measured for.
    pub fn rescan_tasks(&mut self) {
        self.set_tasks(&launchtype_services::tasks::scan());
    }

    /// Hold what is running, in the order the dropdown asks for.
    pub fn set_tasks(&mut self, processes: &[Process]) {
        self.tasks = group(processes, &launchtype_services::tasks::own_name());
        sort_tasks(&mut self.tasks, self.task_sort);
    }

    /// Look for commands files next to the app.
    pub fn rescan_commands_files(&mut self) {
        let current = self.commands.name();
        self.other_commands_files = commands_files_in(std::path::Path::new("."));
        self.other_commands_files.retain(|file| *file != current);
    }

    /// Read Chrome's profiles. `chosen` is the one in the settings, which may
    /// have been deleted from Chrome since.
    pub fn rescan_chrome_profiles(&mut self, chosen: &str) {
        self.chrome_profiles = launchtype_services::chrome::profiles();
        self.chrome_profile = launchtype_services::chrome::existing(chosen).to_string();
    }

    /// Read the sound devices again: one may have been plugged in, or made
    /// the default from somewhere else, since the list was last shown.
    pub fn rescan_audio_devices(&mut self, direction: Direction) {
        self.audio_devices = audio_devices::list(direction);
    }

    pub fn items_for(&mut self, search: &str, mode: UiMode) -> Vec<Item> {
        match mode {
            UiMode::Commands => self.command_items(search),
            UiMode::CommandsFiles => self.commands_file_items(search),
            UiMode::Snippets => self.snippet_items(search),
            UiMode::Variables => self.variable_items(search),
            UiMode::Clipboard => self.clipboard_items(search),
            UiMode::Steam => self.steam_items(search),
            UiMode::SteamNotInstalled => self.steam_missing_items(search),
            UiMode::SteamUninstall => self.steam_uninstall_items(search),
            UiMode::Apps => self.app_items(search),
            UiMode::UninstallApps => self.uninstall_items(search),
            UiMode::Tasks => self.task_items(search),
            UiMode::ChromeProfiles => self.chrome_profile_items(search),
            UiMode::Screenshots => self.screenshot_items(search),
            UiMode::Timers => self.timer_items(search),
            UiMode::Alarms => self.alarm_items(search),
            // The note content is taken straight from the edit field on run.
            UiMode::Notebrook => Vec::new(),
            UiMode::Realtime => self.realtime_items(search),
            UiMode::Emoji => self.emoji_items(search),
            UiMode::Units => self.conversion_items(search),
            UiMode::Vault => self.vault_items(search),
            UiMode::Paths => self.path_items(search),
            UiMode::AudioInputs => self.audio_device_items(search, Direction::Input),
            UiMode::AudioOutputs => self.audio_device_items(search, Direction::Output),
            UiMode::GoogleCalendar => self.calendar_items(search),
            UiMode::Check => self.check_items(),
            UiMode::Stats => self.stats_items(),
            // The input field holds the command being typed, so it must not
            // filter the transcript away (same reasoning as screenshots mode).
            UiMode::Ssh => self.ssh_items(),
            UiMode::Regions => self.region_items(search),
        }
    }

    /// Exact-shortcut-match short-circuit (with "match" sound) then fuzzy
    /// search (with "type" sound), shared by most modes.
    fn shortcut_then_fuzzy(&self, search: &str, items: Vec<Item>, fuzzy_on_name: bool) -> Vec<Item> {
        if search.is_empty() {
            return items;
        }
        if let Some(index) = exact_shortcut_match(search, &items, |i| i.shortcut.clone()) {
            self.sounds.play("match");
            return vec![items[index].clone()];
        }
        let results = if fuzzy_on_name {
            fuzzy_search(search, items, |i| i.name.clone())
        } else {
            items
        };
        self.sounds.play("type");
        results
    }

    fn command_items(&self, search: &str) -> Vec<Item> {
        let items: Vec<Item> = self
            .commands
            .display_order(self.sort_by_uses)
            .into_iter()
            .map(|c| Item {
                name: c.name.clone(),
                shortcut: c.shortcut().to_string(),
                id: c.id.clone(),
                kind: ItemKind::Command {
                    path: c.path.clone(),
                    args: c.args().to_string(),
                    run_as_admin: c.run_as_admin(),
                },
            })
            .collect();
        self.shortcut_then_fuzzy(search, items, true)
    }

    fn snippet_items(&self, search: &str) -> Vec<Item> {
        let items: Vec<Item> = self
            .snippets
            .iter()
            .map(|s| Item {
                name: s.contents.clone(),
                shortcut: s.shortcut.clone(),
                id: String::new(),
                kind: ItemKind::Snippet,
            })
            .collect();
        if search.is_empty() {
            return items;
        }
        if let Some(index) = exact_shortcut_match(search, &items, |i| i.shortcut.clone()) {
            self.sounds.play("match");
            return vec![items[index].clone()];
        }
        // Fuzzy over "shortcut contents", like the Python snippet search.
        let results = fuzzy_search(search, items, |i| format!("{} {}", i.shortcut, i.name));
        self.sounds.play("type");
        results
    }

    /// The user's own variables, searched the way snippets are: an exact
    /// name wins outright, otherwise fuzzy over "name text" so you can find
    /// one by what it says as well as by what it is called.
    fn variable_items(&self, search: &str) -> Vec<Item> {
        let items: Vec<Item> = self
            .variables
            .entries()
            .iter()
            .map(|(name, text)| Item {
                name: text.clone(),
                shortcut: name.clone(),
                id: name.clone(),
                kind: ItemKind::Variable,
            })
            .collect();
        if search.is_empty() {
            return items;
        }
        if let Some(index) = exact_shortcut_match(search, &items, |i| i.shortcut.clone()) {
            self.sounds.play("match");
            return vec![items[index].clone()];
        }
        let results = fuzzy_search(search, items, |i| format!("{} {}", i.shortcut, i.name));
        self.sounds.play("type");
        results
    }

    fn clipboard_items(&self, search: &str) -> Vec<Item> {
        let items: Vec<Item> = self
            .clipboard
            .lock()
            .unwrap()
            .items()
            .iter()
            .enumerate()
            .map(|(index, text)| Item {
                name: text.clone(),
                shortcut: (index + 1).to_string(),
                id: uuid::Uuid::new_v4().to_string(),
                kind: ItemKind::Clip,
            })
            .collect();
        self.shortcut_then_fuzzy(search, items, true)
    }

    /// Installed Steam games. A shortcut the user has given a game wins
    /// outright, as in `@` mode; the row's id is its appid, which is what the
    /// shortcut is filed under.
    fn steam_items(&mut self, search: &str) -> Vec<Item> {
        if self.steam_games.is_empty() {
            self.rescan_steam();
        }
        let items: Vec<Item> = self
            .steam_games
            .iter()
            .map(|g| Item {
                name: g.name.clone(),
                shortcut: self.steam_shortcuts.shortcuts.get(&g.appid).to_string(),
                id: g.appid.clone(),
                kind: ItemKind::Steam { appid: g.appid.clone() },
            })
            .collect();
        if search.is_empty() {
            return items;
        }
        if let Some(index) = exact_shortcut_match(search, &items, |i| i.shortcut.clone()) {
            self.sounds.play("match");
            return vec![items[index].clone()];
        }
        let results = fuzzy_search(search, items, |i| i.name.clone());
        self.sounds.play("type");
        results
    }

    /// The owned Steam games that are not installed, alphabetically. As in
    /// `%`, a row saying how the fetch is going leads them when nothing is
    /// typed, and typing searches the games alone.
    fn steam_missing_items(&self, search: &str) -> Vec<Item> {
        let games: &[launchtype_core::steam::SteamGame] = match &self.steam_missing {
            SteamMissingState::NotSetUp => {
                return vec![steam_missing_action_item(tr("Enter a Steam Web API key"), "setup")]
            }
            SteamMissingState::Loaded(games) => games,
            SteamMissingState::Loading | SteamMissingState::Failed(_) => &[],
        };
        let items: Vec<Item> = games
            .iter()
            .map(|game| Item {
                name: game.name.clone(),
                shortcut: String::new(),
                id: game.appid.clone(),
                kind: ItemKind::SteamInstall { appid: game.appid.clone() },
            })
            .collect();
        if !search.is_empty() {
            let results = fuzzy_search(&fold(search), items, |item| fold(&item.name));
            self.sounds.play("type");
            return results;
        }
        let mut rows = Vec::new();
        match &self.steam_missing {
            SteamMissingState::Loading => {
                rows.push(steam_missing_action_item(tr("Asking Steam which games you own"), "loading"))
            }
            SteamMissingState::Loaded(games) if games.is_empty() => rows.push(
                steam_missing_action_item(tr("Every game you own is installed"), "refresh"),
            ),
            SteamMissingState::Failed(reason) => {
                rows.push(steam_missing_action_item(
                    format_args(
                        &tr("Could not get your Steam games: {reason} Press Enter to try again."),
                        &[("reason", Arg::Str(reason))],
                    ),
                    "refresh",
                ));
                rows.push(steam_missing_action_item(tr("Enter the Steam Web API key again"), "setup"));
            }
            _ => {}
        }
        rows.extend(items);
        rows
    }

    /// Installed Steam games with their sizes, largest first. Typing searches
    /// the names alone, so a digit typed never matches a size.
    fn steam_uninstall_items(&self, search: &str) -> Vec<Item> {
        let games: Vec<&launchtype_core::steam::InstalledGame> = self.steam_uninstall.iter().collect();
        let games = if search.is_empty() {
            games
        } else {
            let results = fuzzy_search(&fold(search), games, |installed| fold(&installed.game.name));
            self.sounds.play("type");
            results
        };
        games
            .into_iter()
            .map(|installed| Item {
                name: match installed.size {
                    Some(size) => format!(
                        "{}, {}",
                        installed.game.name,
                        launchtype_core::steam::format_size(size)
                    ),
                    None => installed.game.name.clone(),
                },
                shortcut: String::new(),
                id: installed.game.appid.clone(),
                kind: ItemKind::SteamUninstall { appid: installed.game.appid.clone() },
            })
            .collect()
    }

    /// Installed programs in the order the dropdown asks for, each with its
    /// size, and with the install date or publisher too when that is what
    /// the list is sorted by — the row should say why it is where it is.
    /// Typing searches the names alone, so a digit never matches a size.
    fn uninstall_items(&self, search: &str) -> Vec<Item> {
        let programs: &[InstalledProgram] = match &self.uninstall {
            UninstallState::Loaded(programs) => programs,
            UninstallState::NotLoaded | UninstallState::Loading => {
                return vec![uninstall_action_item(tr("Finding the installed apps"), "loading")];
            }
        };
        let today = self.clock.now().date_naive();
        let sort = self.uninstall_sort;
        let label = |program: &InstalledProgram| {
            let mut label = program.name.clone();
            if let Some(size) = program.size {
                label.push_str(", ");
                label.push_str(&launchtype_core::steam::format_size(size));
            }
            match sort {
                UninstallSort::InstallDate => {
                    if let Some(date) = program.installed {
                        label.push_str(", ");
                        label.push_str(&format_args(
                            &tr("installed {date}"),
                            &[("date", Arg::Str(&launchtype_core::calendar::day_label(date, today)))],
                        ));
                    }
                }
                UninstallSort::Publisher if !program.publisher.is_empty() => {
                    label.push_str(", ");
                    label.push_str(&program.publisher);
                }
                _ => {}
            }
            label
        };
        let row = |program: &InstalledProgram| Item {
            name: label(program),
            shortcut: String::new(),
            id: program.name.clone(),
            kind: ItemKind::UninstallApp { target: program.target.clone() },
        };
        if !search.is_empty() {
            let matches: Vec<&InstalledProgram> = programs.iter().collect();
            let results = fuzzy_search(&fold(search), matches, |program| fold(&program.name));
            self.sounds.play("type");
            return results.into_iter().map(row).collect();
        }
        let mut rows: Vec<Item> = programs.iter().map(row).collect();
        rows.push(uninstall_action_item(tr("Reload the list of installed apps"), "refresh"));
        rows
    }

    /// What is running, in the order the dropdown asks for. Typing searches
    /// the names alone, so a digit never matches a size or a count.
    fn task_items(&self, search: &str) -> Vec<Item> {
        let mut tasks: Vec<&Task> = self.tasks.iter().collect();
        if !search.is_empty() {
            tasks = fuzzy_search(&fold(search), tasks, |task| fold(task.display_name()));
            self.sounds.play("type");
        }
        tasks
            .into_iter()
            .map(|task| Item {
                name: task.label(self.task_sort),
                shortcut: String::new(),
                id: task.name.clone(),
                kind: ItemKind::Task,
            })
            .collect()
    }

    /// The commands files. The one in use goes last, so that with two of them
    /// Enter on arrival is a switch to the other.
    fn commands_file_items(&self, search: &str) -> Vec<Item> {
        let row = |file: &str, name: String| Item {
            name,
            shortcut: String::new(),
            id: file.to_string(),
            kind: ItemKind::CommandsFile,
        };
        let current = self.commands.name();
        let mut items: Vec<Item> = self
            .other_commands_files
            .iter()
            .map(|file| row(file, commands_file_label(file).to_string()))
            .collect();
        items.push(row(&current, current_label(commands_file_label(&current))));
        self.search_names(search, items)
    }

    /// Chrome's profiles, then the way back to letting Chrome choose. Empty
    /// without Chrome, which entering the mode has already said.
    fn chrome_profile_items(&self, search: &str) -> Vec<Item> {
        if self.chrome_profiles.is_empty() {
            return Vec::new();
        }
        let row = |directory: &str, profile: &str, label: String| Item {
            name: if directory == self.chrome_profile { current_label(&label) } else { label },
            shortcut: String::new(),
            id: directory.to_string(),
            kind: ItemKind::ChromeProfile { profile: profile.to_string() },
        };
        let mut items: Vec<Item> = self
            .chrome_profiles
            .iter()
            .map(|profile| row(&profile.directory, &profile.name, profile.label()))
            .collect();
        items.push(row("", "", tr("The profile Chrome used last")));
        self.search_names(search, items)
    }

    /// Fuzzy search by name with accents folded off, for lists whose names
    /// were written by somebody else.
    fn search_names(&self, search: &str, items: Vec<Item>) -> Vec<Item> {
        if search.is_empty() {
            return items;
        }
        let results = fuzzy_search(&fold(search), items, |item| fold(&item.name));
        self.sounds.play("type");
        results
    }

    fn app_items(&self, search: &str) -> Vec<Item> {
        let (items, sound) = self.matching_apps(search);
        if let Some(sound) = sound {
            self.sounds.play(sound);
        }
        items
    }

    /// Installed applications, and the sound that goes with finding them.
    ///
    /// Matching folds accents off both sides. These names come from the OS in
    /// the OS's language — a Spanish Windows lists "Administración de equipos"
    /// and "Álbumes compartidos en iCloud" — and nobody reaches for the accent
    /// keys while searching a launcher (same reasoning as emoji and units).
    ///
    /// A shortcut the user has given an app wins outright, as in commands
    /// mode: with hundreds of apps installed, a fuzzy search for a short name
    /// can keep a dozen rows above the one wanted. The row's id is its target,
    /// which is what the shortcut is filed under.
    pub fn matching_apps(&self, search: &str) -> (Vec<Item>, Option<&'static str>) {
        let items: Vec<Item> = self
            .apps
            .apps()
            .into_iter()
            .map(|app| Item {
                name: app.name,
                shortcut: self.app_shortcuts.shortcuts.get(app.target.as_str()).to_string(),
                id: app.target.as_str().to_string(),
                kind: ItemKind::App { target: app.target },
            })
            .collect();
        if search.is_empty() {
            return (items, None);
        }
        if let Some(index) = exact_shortcut_match(search, &items, |i| i.shortcut.clone()) {
            return (vec![items[index].clone()], Some("match"));
        }
        (fuzzy_search(&fold(search), items, |item| fold(&item.name)), Some("type"))
    }

    fn screenshot_items(&self, search: &str) -> Vec<Item> {
        let actions: [(&str, &'static str); 8] = [
            ("screenshot window to clipboard", "window"),
            ("screenshot entire screen to clipboard", "screen"),
            ("describe active window", "describe_window"),
            ("describe entire screen", "describe_screen"),
            ("explore regions of active window", "regions_window"),
            ("explore regions of entire screen", "regions_screen"),
            ("grab specific region of active window", "grab_window"),
            ("grab specific region of entire screen", "grab_screen"),
        ];
        let items: Vec<Item> = actions
            .iter()
            .enumerate()
            .map(|(index, (msgid, action))| Item {
                name: tr(msgid),
                shortcut: (index + 1).to_string(),
                id: String::new(),
                kind: ItemKind::Screenshot { action },
            })
            .collect();
        // A number key jumps straight to that action, and anything else is an
        // ordinary search. "Grab specific region" used to read the input field
        // as the element to find, so typed text could not be allowed to filter
        // the list; it asks in a dialog now, and this mode behaves like the
        // rest.
        self.shortcut_then_fuzzy(search, items, true)
    }

    fn timer_items(&self, search: &str) -> Vec<Item> {
        let now = self.clock.now();
        let engine = self.timers.engine.lock().unwrap();
        let items: Vec<Item> = engine
            .timers
            .iter()
            .map(|t| Item {
                name: engine.item_label(t, now),
                shortcut: String::new(),
                id: t.id.clone(),
                kind: ItemKind::Timer,
            })
            .collect();
        drop(engine);
        if search.is_empty() {
            return items;
        }
        let results = fuzzy_search(search, items, |i| i.name.clone());
        self.sounds.play("type");
        results
    }

    /// A timer's list label as of now, or `None` for an id that is not a timer.
    pub fn timer_label(&self, id: &str) -> Option<String> {
        let engine = self.timers.engine.lock().unwrap();
        let timer = engine.timers.iter().find(|t| t.id == id)?;
        Some(engine.item_label(timer, self.clock.now()))
    }

    fn alarm_items(&self, search: &str) -> Vec<Item> {
        let engine = self.alarms.engine.lock().unwrap();
        let items: Vec<Item> = engine
            .alarms
            .iter()
            .map(|a| Item {
                name: AlarmEngine::item_label(a),
                shortcut: String::new(),
                id: a.id.clone(),
                kind: ItemKind::Alarm,
            })
            .collect();
        drop(engine);
        if search.is_empty() {
            return items;
        }
        let results = fuzzy_search(search, items, |i| i.name.clone());
        self.sounds.play("type");
        results
    }

    fn realtime_items(&self, search: &str) -> Vec<Item> {
        let items: Vec<Item> = launchtype_core::realtime::realtime_items()
            .into_iter()
            .map(|item| Item {
                name: item.name,
                shortcut: item.shortcut.to_string(),
                id: item.id.to_string(),
                kind: ItemKind::Realtime { key: item.key.to_string() },
            })
            .collect();
        self.shortcut_then_fuzzy(search, items, true)
    }

    /// Emoji, searched by name *and* by CLDR's keywords ("laugh" finds "face
    /// with tears of joy") but listed by name alone.
    ///
    /// The glyph itself is deliberately not in the label: screen readers
    /// announce emoji by the very name next to it, so showing both means
    /// hearing "grinning face grinning face" on every arrow press.
    fn emoji_items(&self, search: &str) -> Vec<Item> {
        let matches = emoji::search(&launchtype_core::i18n::language(), search);
        if !search.is_empty() {
            self.sounds.play("type");
        }
        matches
            .into_iter()
            .take(EMOJI_LIMIT)
            .map(|e| Item {
                name: e.name.to_string(),
                shortcut: String::new(),
                id: String::new(),
                kind: ItemKind::Emoji { emoji: e.emoji },
            })
            .collect()
    }

    /// Unit conversions for the number (and the units) typed so far.
    ///
    /// The typed text is not a filter over a fixed list the way it is
    /// everywhere else: the number in front of it is what every row converts,
    /// and only the words after it narrow the list down.
    fn conversion_items(&self, search: &str) -> Vec<Item> {
        if !search.is_empty() {
            self.sounds.play("type");
        }
        units::rows(search)
            .into_iter()
            .map(|row| Item {
                name: row.label,
                shortcut: String::new(),
                id: row.id,
                kind: ItemKind::Conversion { result: row.result },
            })
            .collect()
    }

    /// The encrypted vault: a single "unlock" row while locked, the entry
    /// names once open.
    ///
    /// Entry rows carry names and shortcuts only — never a secret. Searching
    /// behaves like every other mode (exact shortcut wins, then fuzzy), and
    /// the action rows are appended only when nothing is typed so they never
    /// come between the user and the entry they are looking for.
    fn vault_items(&self, search: &str) -> Vec<Item> {
        let vault = self.vault.lock().unwrap();
        if !vault.is_unlocked() {
            // Nothing to search until the key is in memory, so the typed text
            // is ignored rather than filtering the one row away.
            let (name, action) = if vault.is_new() {
                (tr("Set up the vault: choose a master password"), "create")
            } else {
                (tr("Unlock the vault"), "unlock")
            };
            return vec![vault_action_item(name, action)];
        }
        // Files and folders say so: Enter saves them rather than copying, and
        // nothing else in a spoken list would tell them from a password.
        let label = |entry: &EntryInfo| match entry.kind {
            EntryKind::File => format_args(&tr("{name}, file"), &[("name", Arg::Str(&entry.name))]),
            EntryKind::Folder => format_args(&tr("{name}, folder"), &[("name", Arg::Str(&entry.name))]),
            EntryKind::Password | EntryKind::Totp => entry.name.clone(),
        };
        let label = |entry: &EntryInfo| {
            let name = label(entry);
            if entry.conflict {
                return format_args(&tr("{name} (conflict copy)"), &[("name", Arg::Str(&name))]);
            }
            name
        };
        let items: Vec<Item> = vault
            .entries()
            .iter()
            .map(|entry| Item {
                name: label(entry),
                // A conflict copy has the same shortcut as the entry, and the
                // shortcut means the entry.
                shortcut: if entry.conflict { String::new() } else { entry.shortcut.clone() },
                id: entry.id.clone(),
                kind: ItemKind::VaultEntry,
            })
            .collect();
        let empty = items.is_empty();
        let unreadable = vault.unreadable();
        drop(vault);

        let mut items = self.shortcut_then_fuzzy(search, items, true);
        if search.is_empty() {
            if unreadable > 0 {
                items.push(vault_action_item(
                    format_args(
                        &tr("Files in the vault folder that could not be opened: {count}"),
                        &[("count", Arg::Int(unreadable as i64))],
                    ),
                    "unreadable",
                ));
            } else if empty {
                items.push(vault_action_item(
                    tr("The vault is empty. Press Enter to put a secret in it."),
                    "add",
                ));
            }
            items.push(vault_action_item(tr("Lock the vault now"), "lock"));
            items.push(vault_action_item(tr("Change the master password"), "password"));
            items.push(vault_action_item(
                tr("Import a Bitwarden export file"),
                "import",
            ));
        }
        items
    }

    /// What can be done to the files on the clipboard. Like the screenshots
    /// list, these are actions rather than data: numbered so a digit runs one
    /// outright, and searchable by what they say they do.
    fn path_items(&self, search: &str) -> Vec<Item> {
        let items: Vec<Item> = launchtype_core::paths::rows(&self.paths)
            .into_iter()
            .enumerate()
            .map(|(index, row)| Item {
                name: row.label,
                shortcut: (index + 1).to_string(),
                id: String::new(),
                kind: ItemKind::PathAction { action: row.action },
            })
            .collect();
        self.shortcut_then_fuzzy(search, items, true)
    }

    /// Sound devices, matched like apps: by name with accents folded off,
    /// because the OS names them in its own language.
    fn audio_device_items(&self, search: &str, direction: Direction) -> Vec<Item> {
        let items: Vec<Item> = self
            .audio_devices
            .iter()
            .map(|device| Item {
                name: if device.is_default {
                    current_label(&device.name)
                } else {
                    device.name.clone()
                },
                shortcut: String::new(),
                id: device.id.clone(),
                kind: ItemKind::AudioDevice { direction, device: device.name.clone() },
            })
            .collect();
        self.search_names(search, items)
    }

    /// The calendar's events, soonest first. With nothing typed, a row saying
    /// how the fetch is going leads them, when there is anything to say.
    /// Typing searches the events alone. Adding is the Add button's job, and
    /// changing one is Edit's, as in every other mode.
    fn calendar_items(&self, search: &str) -> Vec<Item> {
        let today = self.clock.now().date_naive();
        let events: &[Event] = match &self.calendar {
            CalendarState::NotSetUp => {
                return vec![calendar_action_item(tr("Set up Google Calendar"), "setup")]
            }
            CalendarState::Loaded(events) => events,
            CalendarState::Loading | CalendarState::Failed(_) => &[],
        };
        let items: Vec<Item> = events
            .iter()
            .map(|event| Item {
                name: calendar::event_label(event, today),
                shortcut: String::new(),
                id: String::new(),
                kind: ItemKind::CalendarEvent { event: event.clone() },
            })
            .collect();
        if !search.is_empty() {
            let results = fuzzy_search(&fold(search), items, |item| fold(&item.name));
            self.sounds.play("type");
            return results;
        }
        let mut rows = Vec::new();
        match &self.calendar {
            CalendarState::Loading => {
                rows.push(calendar_action_item(tr("Loading the calendar"), "loading"))
            }
            CalendarState::Loaded(events) if events.is_empty() => rows.push(calendar_action_item(
                format_args(
                    &tr("Nothing on the calendar in the next {days} days"),
                    &[("days", Arg::Int(DAYS_AHEAD))],
                ),
                "refresh",
            )),
            CalendarState::Failed(reason) => {
                rows.push(calendar_action_item(
                    format_args(
                        &tr("Could not read the calendar: {reason} Press Enter to try again."),
                        &[("reason", Arg::Str(reason))],
                    ),
                    "refresh",
                ));
                rows.push(calendar_action_item(tr("Set up Google Calendar again"), "setup"));
            }
            _ => {}
        }
        rows.extend(items);
        rows
    }

    fn stats_items(&self) -> Vec<Item> {
        stats_labels(&self.commands.file)
            .into_iter()
            .map(|label| Item {
                name: label,
                shortcut: String::new(),
                id: String::new(),
                kind: ItemKind::Stat,
            })
            .collect()
    }

    /// Past checks. The input field holds the next thing to check rather than
    /// a search, so it does not filter them (same reasoning as SSH mode).
    fn check_items(&self) -> Vec<Item> {
        self.checks
            .iter()
            .map(|check| Item {
                name: format!("{} {}", check.outcome.sentence, check.text),
                shortcut: String::new(),
                id: check.text.clone(),
                kind: ItemKind::Checked,
            })
            .collect()
    }

    fn ssh_items(&self) -> Vec<Item> {
        self.ssh_output
            .iter()
            .map(|line| Item {
                name: line.clone(),
                shortcut: String::new(),
                id: String::new(),
                kind: ItemKind::SshOutput,
            })
            .collect()
    }

    fn region_items(&self, search: &str) -> Vec<Item> {
        let items: Vec<Item> = self
            .regions
            .iter()
            .map(|(label, r#box)| Item {
                name: label.clone(),
                shortcut: String::new(),
                id: String::new(),
                kind: ItemKind::Region { r#box: *r#box },
            })
            .collect();
        if search.is_empty() {
            return items;
        }
        let results = fuzzy_search(search, items, |i| i.name.clone());
        self.sounds.play("type");
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, shortcut: &str, kind: ItemKind) -> Item {
        Item { name: name.into(), shortcut: shortcut.into(), id: String::new(), kind }
    }

    #[test]
    fn long_names_are_clipped_and_keep_their_shortcut() {
        let long = "ñ".repeat(60);
        let label = item(&long, "s", ItemKind::Snippet).list_label();
        assert_eq!(label, format!("{}(s)", "ñ".repeat(40)));
        assert_eq!(item("short", "", ItemKind::Clip).list_label(), "short");
    }

    #[test]
    fn rows_that_end_in_what_matters_are_shown_whole() {
        let long = format!("{}, 8.3 GB", "x".repeat(60));
        let kinds = [
            ItemKind::Timer,
            ItemKind::Stat,
            ItemKind::Task,
            ItemKind::CommandsFile,
            ItemKind::ChromeProfile { profile: String::new() },
            ItemKind::UninstallApp {
                target: launchtype_core::uninstall::UninstallTarget::Command(String::new()),
            },
        ];
        for kind in kinds {
            assert_eq!(item(&long, "", kind).list_label(), long);
        }
    }

    fn controller(dir: &std::path::Path) -> ModeController {
        ModeController::new(
            CommandsStore::load(dir.join("work.json")),
            Arc::new(Mutex::new(ClipboardHistory::default())),
            Arc::new(Mutex::new(VaultSession::new(dir.join("vault"), 5))),
            TimerStore::load(dir.join("timers.json"), chrono::Local::now()),
            AlarmStore::load(dir.join("alarms.json")),
            dir.to_path_buf(),
            AppShortcutsStore::load(dir.join("steam.json")),
            AppShortcutsStore::load(dir.join("apps.json")),
            Arc::new(SoundPlayer::new(dir.join("sounds"), false)),
        )
    }

    fn rows(items: Vec<Item>) -> Vec<(String, String)> {
        items.into_iter().map(|item| (item.list_label(), item.id)).collect()
    }

    /// Enter on arrival has to be a switch, so the file in use is never first.
    #[test]
    fn the_commands_file_in_use_is_listed_last() {
        let dir = tempfile::tempdir().unwrap();
        let mut controller = controller(dir.path());
        let current = controller.commands.name();
        controller.other_commands_files = vec!["commands.json".into(), "game.json".into()];
        let row = |label: &str, file: &str| (label.to_string(), file.to_string());
        assert_eq!(
            rows(controller.items_for("", UiMode::CommandsFiles)),
            [
                row("commands", "commands.json"),
                row("game", "game.json"),
                row(&format!("{}, current", current.trim_end_matches(".json")), &current),
            ]
        );
        assert_eq!(rows(controller.items_for("gam", UiMode::CommandsFiles))[0].1, "game.json");
    }

    #[test]
    fn chrome_profiles_end_in_the_way_back_to_chromes_own_choice() {
        let dir = tempfile::tempdir().unwrap();
        let mut controller = controller(dir.path());
        assert!(controller.items_for("", UiMode::ChromeProfiles).is_empty(), "no Chrome, no rows");

        controller.chrome_profiles = vec![
            Profile { directory: "Default".into(), name: "Home".into(), account: String::new() },
            Profile { directory: "Profile 1".into(), name: "Work".into(), account: "me@example.com".into() },
        ];
        let labels = |controller: &mut ModeController| -> Vec<String> {
            rows(controller.items_for("", UiMode::ChromeProfiles)).into_iter().map(|row| row.0).collect()
        };
        assert_eq!(
            labels(&mut controller),
            ["Home", "Work, me@example.com", "The profile Chrome used last, current"]
        );
        controller.chrome_profile = "Profile 1".into();
        assert_eq!(
            labels(&mut controller),
            ["Home", "Work, me@example.com, current", "The profile Chrome used last"]
        );
    }

    #[test]
    fn apps_are_found_by_shortcut_or_by_name_without_the_accents() {
        use launchtype_core::apps::App;
        let dir = tempfile::tempdir().unwrap();
        let mut controller = controller(dir.path());
        controller.apps = AppsCache::new(|| {
            ["Administración de equipos", "Firefox", "Zoom"]
                .map(|name| App { name: name.into(), target: AppTarget::Path(name.into()) })
                .to_vec()
        });
        controller.app_shortcuts.set("Zoom", "f").unwrap();
        let names = |search: &str| -> (Vec<String>, Option<&'static str>) {
            let (items, sound) = controller.matching_apps(search);
            (items.into_iter().map(|item| item.id).collect(), sound)
        };
        assert_eq!(names("").0, ["Administración de equipos", "Firefox", "Zoom"]);
        assert_eq!(names("").1, None);
        assert_eq!(names("f"), (vec!["Zoom".to_string()], Some("match")));
        let (found, sound) = names("administracion");
        assert_eq!(found[0], "Administración de equipos");
        assert_eq!(sound, Some("type"));
    }

    #[test]
    fn steam_games_end_in_their_app_id() {
        let game = item("Portal 2", "p2", ItemKind::Steam { appid: "620".into() });
        assert_eq!(game.list_label(), "Portal 2(p2), app ID 620");
        let game = item("Portal 2, 12.5 GB", "", ItemKind::SteamUninstall { appid: "620".into() });
        assert_eq!(game.list_label(), "Portal 2, 12.5 GB, app ID 620");
    }
}
