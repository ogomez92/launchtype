//! The main window — port of `managers/ui_manager.py`: input field, results
//! list, button row, mode switching by trigger character, spoken result
//! announcements, and the Run dispatch.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use launchtype_core::apps::AppTarget;
use launchtype_core::i18n::{format_args, tr, Arg};
use launchtype_core::mode::UiMode;
use launchtype_core::model::commands_file_label;
use launchtype_core::query;
use launchtype_core::settings::SettingsStore;
use launchtype_core::snippet_vars::{self, Ask};
use launchtype_core::sort::{self, SortMenu};
use launchtype_services::poller::ClipboardPoller;
use launchtype_services::runner::run_command;
use launchtype_services::scheduler::Scheduler;
use launchtype_services::sounds::SoundPlayer;
use launchtype_services::ssh::SshSession;
use launchtype_services::stores::CommandsStore;
use launchtype_services::vault::VaultLocker;
use launchtype_services::audio_devices::{self, Direction};
use launchtype_services::{apps, clipboard, notebrook, steam};
use wxdragon::dialogs::file_dialog::{FileDialog, FileDialogStyle};
use wxdragon::prelude::*;
use wxdragon::timer::Timer;

use crate::controller::{Item, ItemKind, ModeController};
use crate::speech::speak_now;

/// Notes are always posted to this channel (created on demand).
const NOTEBROOK_CHANNEL: &str = "feeds";

/// A command or a snippet holding placeholders, waiting for the user to type
/// what goes in them. Enter answers one and asks for the next; the last one
/// launches, or copies (see [`start_query`]).
pub struct PendingQuery {
    /// The item as the list held it, kept whole so the run is still recorded
    /// against the right id once the answers are in.
    item: Item,
    /// What is still being asked for, in the order it will be asked. A
    /// command's are every `{{query}}` in its path and arguments; a snippet's
    /// may be named (see [`launchtype_core::snippet_vars`]).
    asks: Vec<Ask>,
    /// Answers given so far, in the order they were asked for.
    answers: Vec<String>,
}

pub struct Shell {
    pub frame: Frame,
    pub panel: Panel,
    pub edit: TextCtrl,
    /// The sort dropdown and the label that names what it sorts. One pair for
    /// every mode, refilled as the mode changes (see [`refill_sort_dropdown`]).
    sort_label: StaticText,
    sort_choice: Choice,
    /// The mode the dropdown was last filled for.
    sort_filled_for: Option<UiMode>,
    /// Commands-mode only: opens a terminal at the folder the focused
    /// command's arguments point at.
    terminal_button: Button,
    /// Copy a command or its arguments, or an app's program file — kept here
    /// so their labels can say which (see [`update_list`]).
    copy_button: Button,
    copy_args_button: Button,
    pub list: ListBox,
    pub mode: UiMode,
    pub items: Vec<Item>,
    pub controller: ModeController,
    pub settings: SettingsStore,
    pub sounds: Arc<SoundPlayer>,
    cli_snippets_on_invoke: bool,
    pub cli_quiet: bool,
    /// `-c/--commands` was given, so the Settings commands-file picker must
    /// not fight the command line for the rest of this run.
    pub commands_file_from_cli: bool,
    /// The commands files [`check_commands_file`] has looked over in this run.
    checked_files: Vec<String>,
    /// Set while the input field is collecting a command's `{{query}}`
    /// parameters instead of searching. `None` the rest of the time.
    pub pending_query: Option<PendingQuery>,
    /// Live SSH connection for `$` mode, kept between commands.
    pub ssh: Option<SshSession>,
    /// A command is in flight; the next Enter is ignored rather than queued.
    pub ssh_busy: bool,
    /// A path-mode action is running on a background thread. Conversions and
    /// transcriptions take real time, and the window stays up while they do,
    /// so the next Enter is refused rather than starting a second one over the
    /// same files.
    pub path_busy: bool,
    pub poller: Option<ClipboardPoller>,
    pub scheduler: Option<Scheduler>,
    /// Wipes the vault key once it has gone unused for the configured time.
    pub vault_locker: Option<VaultLocker>,
    /// Keeps the times in timer mode's list current while the window is up.
    timer_list_clock: Option<Timer<Frame>>,
    /// Transient "explore regions" state: the full-resolution capture and
    /// the size it was sent to the AI at (region boxes are in that space).
    pub screenshot_image: Option<launchtype_services::screenshot::RgbaImage>,
    pub screenshot_sent_size: Option<(u32, u32)>,
}

pub type SharedShell = Rc<RefCell<Shell>>;

thread_local! {
    static ACTIVE_SHELL: RefCell<Option<SharedShell>> = const { RefCell::new(None) };
}

/// Register the shell for cross-thread completions (main thread only).
/// Background workers marshal back with `wxdragon::call_after` and reach the
/// shell through [`with_shell`], because `Rc` handles cannot cross threads.
pub fn set_active_shell(shell: &SharedShell) {
    ACTIVE_SHELL.with(|slot| *slot.borrow_mut() = Some(shell.clone()));
}

pub fn with_shell(f: impl FnOnce(&SharedShell)) {
    ACTIVE_SHELL.with(|slot| {
        if let Some(shell) = slot.borrow().clone() {
            f(&shell);
        }
    });
}

impl Shell {
    fn snippets_on_invoke(&self) -> bool {
        self.cli_snippets_on_invoke || self.settings.settings.snippets_on_invoke
    }
}

pub fn build_shell(
    controller: ModeController,
    settings: SettingsStore,
    sounds: Arc<SoundPlayer>,
    cli_snippets_on_invoke: bool,
    cli_quiet: bool,
    commands_file_from_cli: bool,
) -> SharedShell {
    let frame = Frame::builder().with_title("Launchtype").build();
    let panel = Panel::builder(&frame).build();

    let sizer = BoxSizer::builder(Orientation::Vertical).build();

    let edit_sizer = BoxSizer::builder(Orientation::Horizontal).build();
    let edit_label = StaticText::builder(&panel).with_label(&tr("Input Field")).build();
    let edit = TextCtrl::builder(&panel).build();
    // wxUSE_ACCESSIBILITY makes the generic accessible report the control's type
    // name ("text") instead of this label, so name it explicitly.
    edit.set_name(&tr("Input Field"));
    edit_sizer.add(&edit_label, 0, SizerFlag::All, 0);
    edit_sizer.add(&edit, 0, SizerFlag::All, 0);
    sizer.add_sizer(&edit_sizer, 0, SizerFlag::All, 0);

    // Deliberately unlabelled: a name here only made the screen reader say
    // "Results" before every item, which slows down arrowing through the list.
    // wxUSE_ACCESSIBILITY falls back to the control's type name, not to a
    // neighbouring static text, so dropping the label is safe.
    let list = ListBox::builder(&panel).build();
    sizer.add(&list, 0, SizerFlag::All, 0);

    // Placed after the list. What it says and offers is filled in per mode, by
    // `refill_sort_dropdown`.
    let sort_sizer = BoxSizer::builder(Orientation::Horizontal).build();
    let sort_label = StaticText::builder(&panel).build();
    let sort_choice = Choice::builder(&panel).build();
    sort_sizer.add(&sort_label, 0, SizerFlag::All, 0);
    sort_sizer.add(&sort_choice, 0, SizerFlag::All, 0);
    sizer.add_sizer(&sort_sizer, 0, SizerFlag::All, 0);

    let button_sizer = BoxSizer::builder(Orientation::Horizontal).build();
    let add_button = Button::builder(&panel).with_label(&tr("&Add...")).build();
    let edit_button = Button::builder(&panel).with_label(&tr("&Edit...")).build();
    let copy_button =
        Button::builder(&panel).with_label(&copy_label(UiMode::Commands)).build();
    let delete_button = Button::builder(&panel).with_label(&tr("&Delete")).build();
    let copy_args_button =
        Button::builder(&panel).with_label(&copy_args_label(UiMode::Commands)).build();
    let terminal_button =
        Button::builder(&panel).with_label(&tr("Open in &Terminal (Alt+T)")).build();
    let snippets_button = Button::builder(&panel).with_label(&tr("Open &Snippets folder")).build();
    let run_button = Button::builder(&panel).with_label(&tr("&Run")).build();
    let modes_button = Button::builder(&panel).with_label(&tr("&Modes (Alt+M)")).build();
    let help_button = Button::builder(&panel).with_label(&tr("&Help")).build();
    // "Sett&ings", not "Se&ttings": Alt+T belongs to the terminal button.
    let settings_button = Button::builder(&panel).with_label(&tr("Sett&ings...")).build();
    let merge_button = Button::builder(&panel).with_label(&tr("Mer&ge in...")).build();
    let exit_button = Button::builder(&panel).with_label(&tr("E&xit")).build();
    for b in [
        &add_button, &edit_button, &copy_button, &delete_button, &copy_args_button,
        &terminal_button, &snippets_button, &run_button, &modes_button, &help_button,
        &settings_button, &merge_button, &exit_button,
    ] {
        button_sizer.add(b, 0, SizerFlag::All, 0);
    }
    run_button.set_default();
    sizer.add_sizer(&button_sizer, 0, SizerFlag::All, 0);

    panel.set_sizer(sizer, true);

    let shell: SharedShell = Rc::new(RefCell::new(Shell {
        frame,
        panel,
        edit,
        sort_label,
        sort_choice,
        sort_filled_for: None,
        terminal_button,
        copy_button,
        copy_args_button,
        list,
        mode: UiMode::Commands,
        items: Vec::new(),
        controller,
        settings,
        sounds,
        cli_snippets_on_invoke,
        cli_quiet,
        commands_file_from_cli,
        checked_files: Vec::new(),
        pending_query: None,
        ssh: None,
        ssh_busy: false,
        path_busy: false,
        poller: None,
        scheduler: None,
        vault_locker: None,
        timer_list_clock: None,
        screenshot_image: None,
        screenshot_sent_size: None,
    }));

    bind_events(
        &shell,
        [
            add_button, edit_button, copy_button, delete_button, copy_args_button,
            terminal_button, snippets_button, run_button, modes_button, help_button,
            settings_button, merge_button, exit_button,
        ],
    );
    refill_sort_dropdown(&mut shell.borrow_mut());
    shell
}

fn bind_events(shell: &SharedShell, buttons: [Button; 13]) {
    let [add_button, edit_button, copy_button, delete_button, copy_args_button, terminal_button, snippets_button, run_button, modes_button, help_button, settings_button, merge_button, exit_button] =
        buttons;
    let (frame, edit, list, panel, sort_choice) = {
        let s = shell.borrow();
        (s.frame, s.edit, s.list, s.panel, s.sort_choice)
    };

    {
        let shell = shell.clone();
        edit.on_text_changed(move |_| update_list(&shell));
    }
    // Down/Up in the input field jump straight into the results: focus the
    // list on the entry after (Down) or before (Up) the selected one, so the
    // second result is one keystroke away instead of Tab-then-arrow.
    {
        let shell = shell.clone();
        edit.on_key_down(move |event| {
            // Note: an arrow handled here still reaches the text field, because
            // consuming a key means calling `skip(false)` — see the comment on
            // `bind_hide_on_escape`. Left as it was: the caret moving to the
            // start or end of the text is what has always happened here.
            let key = match &event {
                WindowEventData::Keyboard(key_event) => key_event.get_key_code(),
                _ => None,
            };
            let step: i64 = match key {
                Some(WXK_UP) => -1,
                Some(WXK_DOWN) => 1,
                _ => {
                    event.skip(true);
                    return;
                }
            };
            let s = shell.borrow();
            let count = s.list.get_count() as i64;
            if count == 0 {
                return;
            }
            let current = s.list.get_selection().map_or(-1, |index| index as i64);
            let target = (current + step).clamp(0, count - 1);
            s.list.set_selection(target as u32, true);
            s.list.set_focus();
            preview_audio_output(&s);
        });
    }
    // Arrowing through the outputs list sounds each one as it is reached.
    {
        let shell = shell.clone();
        list.on_selection_changed(move |_| preview_audio_output(&shell.borrow()));
    }
    {
        let shell = shell.clone();
        sort_choice.on_selection_changed(move |_| sort_chosen(&shell));
    }
    {
        let shell = shell.clone();
        run_button.on_click(move |_| run_clicked(&shell));
    }
    {
        let shell = shell.clone();
        add_button.on_click(move |_| add_clicked(&shell));
    }
    {
        let shell = shell.clone();
        edit_button.on_click(move |_| edit_clicked(&shell));
    }
    {
        let shell = shell.clone();
        copy_button.on_click(move |_| copy_clicked(&shell));
    }
    {
        let shell = shell.clone();
        settings_button.on_click(move |_| settings_clicked(&shell));
    }
    {
        let shell = shell.clone();
        delete_button.on_click(move |_| delete_clicked(&shell));
    }
    {
        let shell = shell.clone();
        copy_args_button.on_click(move |_| copy_args_clicked(&shell));
    }
    {
        let shell = shell.clone();
        terminal_button.on_click(move |_| open_in_terminal(&shell));
    }
    {
        let shell = shell.clone();
        snippets_button.on_click(move |_| {
            toggle_visibility(&shell);
            let _ = open::that_detached(std::env::current_dir().unwrap_or_default().join("snippets"));
        });
    }
    {
        let shell = shell.clone();
        help_button.on_click(move |_| {
            show_alert(
                &shell.borrow().frame,
                &tr("information"),
                &tr("The documentation will now open in your web browser."),
            );
            let _ = open::that_detached(tr("https://github.com/ogomez92/launchtype/blob/main/README.md"));
        });
    }
    {
        let shell = shell.clone();
        modes_button.on_click(move |_| show_modes_menu(&shell));
    }
    // The modes menu posts a wxEVT_MENU to the frame; route the selected id
    // back to its mode. Bound once, it also serves any future frame menus.
    {
        let shell = shell.clone();
        frame.on_menu(move |event| {
            let id = event.get_id();
            if let Some(index) = id.checked_sub(MODE_MENU_BASE_ID) {
                if let Some(&mode) = UiMode::MENU_MODES.get(index as usize) {
                    switch_to_mode(&shell, mode);
                }
            }
        });
    }
    {
        let shell = shell.clone();
        merge_button.on_click(move |_| merge_clicked(&shell));
    }
    {
        let shell = shell.clone();
        exit_button.on_click(move |_| exit_app(&shell));
    }

    // Escape hides the window instead of closing the app. wxWidgets does not
    // bubble key events up to parent windows, and wxdragon exposes neither an
    // accelerator table nor CHAR_HOOK, so the handler has to sit on every
    // control that can hold the focus — otherwise Escape is ignored (and the
    // native control beeps) whenever focus isn't in the input field.
    bind_hide_on_escape(shell, &frame);
    bind_hide_on_escape(shell, &panel);
    bind_hide_on_escape(shell, &edit);
    bind_hide_on_escape(shell, &list);
    bind_hide_on_escape(shell, &sort_choice);
    for button in [
        &add_button, &edit_button, &copy_button, &delete_button, &copy_args_button,
        &terminal_button, &snippets_button, &run_button, &modes_button, &help_button,
        &settings_button, &merge_button, &exit_button,
    ] {
        bind_hide_on_escape(shell, button);
    }

    // Alt+F4 and the title-bar close box send a vetoable close event; hide the
    // window instead of quitting. A genuine exit (exit_app) forces the close
    // with `close(true)`, which is not vetoable, so it falls through.
    {
        let shell = shell.clone();
        frame.on_close(move |event| {
            if let WindowEventData::General(close_event) = &event {
                if close_event.can_veto() {
                    close_event.veto();
                    let s = shell.borrow();
                    s.sounds.play("hide");
                    dismiss(&s.frame);
                    return;
                }
            }
            event.skip(true);
        });
    }
}

/// The row the list is on.
fn selected_item(shell: &SharedShell) -> Option<Item> {
    let s = shell.borrow();
    let index = s.list.get_selection()?;
    s.items.get(index as usize).cloned()
}

/// Fill the sort dropdown with the orders the current mode has, or hide it in
/// a mode that has none. Its label changes with it, because that is what a
/// screen reader reads out to say what is being sorted.
fn refill_sort_dropdown(s: &mut Shell) {
    if s.sort_filled_for == Some(s.mode) {
        return;
    }
    s.sort_filled_for = Some(s.mode);
    let menu = SortMenu::for_mode(s.mode, &s.settings.settings);
    if let Some(menu) = &menu {
        s.sort_label.set_label(&menu.label);
        s.sort_choice.set_name(&menu.label);
        s.sort_choice.clear();
        for option in &menu.options {
            s.sort_choice.append(option);
        }
        s.sort_choice.set_selection(menu.selected as u32);
    }
    s.sort_label.show(menu.is_some());
    s.sort_choice.show(menu.is_some());
    s.panel.layout();
}

/// An order was picked in the dropdown: remember it, and re-sort the list.
fn sort_chosen(shell: &SharedShell) {
    {
        let mut s = shell.borrow_mut();
        let s = &mut *s;
        let Some(index) = s.sort_choice.get_selection() else { return };
        sort::choose(s.mode, index as usize, &mut s.settings.settings);
        s.controller.apply_sort(&s.settings.settings);
        let _ = s.settings.save();
    }
    update_list(shell);
}

/// Add means "add one of these": what it adds depends on the mode.
fn add_clicked(shell: &SharedShell) {
    // The vault's dialogs borrow the shell for themselves, so that
    // branch has to run before the borrow below is taken.
    if shell.borrow().mode == UiMode::Vault {
        shell.borrow().edit.change_value("");
        crate::vault_flows::add_entry(shell);
        update_list(shell);
        return;
    }
    // An event is added by answering questions in the input field,
    // not in a dialog.
    if shell.borrow().mode == UiMode::GoogleCalendar {
        crate::calendar_flows::start_adding(shell);
        return;
    }
    {
        let mut s = shell.borrow_mut();
        let frame = s.frame;
        match s.mode {
            UiMode::Timers => {
                crate::dialogs::timer_dialog(&frame, &mut s.controller, None);
            }
            UiMode::Alarms => {
                crate::dialogs::alarm_dialog(&frame, &mut s.controller, None);
            }
            // Add means "add one of these", so in snippets and
            // variables modes it adds a snippet and a variable. That
            // is what lets the button row hold one Add rather than one
            // per kind of thing.
            UiMode::Snippets => {
                if crate::dialogs::snippet_dialog(&frame, None) {
                    s.controller.reload_snippets();
                }
            }
            UiMode::Variables => {
                if crate::dialogs::variable_dialog(&frame, None) {
                    s.controller.reload_variables();
                }
            }
            _ => {
                crate::dialogs::command_edition_dialog(&frame, &mut s.controller, None);
            }
        }
        s.edit.change_value("");
    }
    update_list(shell);
}

/// Edit the selected row, in whatever dialog its kind has.
fn edit_clicked(shell: &SharedShell) {
    let Some(item) = selected_item(shell) else { return };
    // An event is changed by answering questions in the input field,
    // like adding one.
    if let ItemKind::CalendarEvent { event } = item.kind {
        crate::calendar_flows::start_editing(shell, event);
        return;
    }
    // As with Add: the vault opens its own dialogs and borrows the
    // shell to do it.
    if matches!(item.kind, ItemKind::VaultEntry) {
        shell.borrow().edit.change_value("");
        crate::vault_flows::edit_entry(shell, &item.id);
        update_list(shell);
        return;
    }
    {
        let mut s = shell.borrow_mut();
        let frame = s.frame;
        match &item.kind {
            // An installed app's or Steam game's shortcut is the one
            // thing about it the user can change.
            ItemKind::App { .. } | ItemKind::Steam { .. } => {
                let mode = match item.kind {
                    ItemKind::Steam { .. } => UiMode::Steam,
                    _ => UiMode::Apps,
                };
                crate::dialogs::app_shortcut_dialog(
                    &frame,
                    &mut s.controller,
                    mode,
                    &item.name,
                    &item.id,
                );
            }
            ItemKind::Snippet => {
                if crate::dialogs::snippet_dialog(
                    &frame,
                    Some((item.shortcut.clone(), item.name.clone())),
                ) {
                    s.controller.reload_snippets();
                }
            }
            ItemKind::Variable => {
                if crate::dialogs::variable_dialog(
                    &frame,
                    Some((item.shortcut.clone(), item.name.clone())),
                ) {
                    s.controller.reload_variables();
                }
            }
            // Timers and alarms live in their own stores, not in
            // commands.json; the engine lock is released with the
            // `let` so the dialog can take it again to save.
            ItemKind::Timer => {
                let seed = s
                    .controller
                    .timers
                    .engine
                    .lock()
                    .unwrap()
                    .timers
                    .iter()
                    .find(|t| t.id == item.id)
                    .cloned();
                if let Some(seed) = seed {
                    crate::dialogs::timer_dialog(&frame, &mut s.controller, Some(seed));
                }
            }
            ItemKind::Alarm => {
                let seed = s
                    .controller
                    .alarms
                    .engine
                    .lock()
                    .unwrap()
                    .alarms
                    .iter()
                    .find(|a| a.id == item.id)
                    .cloned();
                if let Some(seed) = seed {
                    crate::dialogs::alarm_dialog(&frame, &mut s.controller, Some(seed));
                }
            }
            _ => {
                let seed = s
                    .controller
                    .commands
                    .file
                    .commands
                    .iter()
                    .find(|c| c.id == item.id)
                    .cloned();
                if let Some(seed) = seed {
                    crate::dialogs::command_edition_dialog(&frame, &mut s.controller, Some(seed));
                }
            }
        }
        s.edit.change_value("");
    }
    update_list(shell);
}

/// Start a new command from the selected one, or copy the path of an installed
/// app's program file: an app is not ours to duplicate.
fn copy_clicked(shell: &SharedShell) {
    let Some(item) = selected_item(shell) else { return };
    if let ItemKind::App { target } = &item.kind {
        copy_program_file(&shell.borrow(), target);
        return;
    }
    {
        let mut s = shell.borrow_mut();
        let frame = s.frame;
        let seed = s
            .controller
            .commands
            .file
            .commands
            .iter()
            .find(|c| c.id == item.id)
            .cloned();
        if let Some(mut seed) = seed {
            // A copy starts without the display name and the shortcut.
            seed.name = String::new();
            seed.shortcut = Some(String::new());
            crate::dialogs::command_edition_dialog(&frame, &mut s.controller, Some(seed));
        }
        s.edit.change_value("");
    }
    update_list(shell);
}

/// Open Settings, and apply what changed to the running app.
fn settings_clicked(shell: &SharedShell) {
    let switched = {
        let mut s = shell.borrow_mut();
        let frame = s.frame;
        let before = s.settings.settings.clone();
        if !crate::dialogs::settings_dialog(&frame, &mut s.settings) {
            return;
        }
        let after = s.settings.settings.clone();
        s.sounds.set_enabled(after.enable_sounds && !s.cli_quiet);
        // A shorter vault timeout has to bind to a session that is
        // already unlocked, not just to the next one.
        s.controller
            .vault
            .lock()
            .unwrap()
            .set_lock_after_minutes(after.vault_lock_minutes);
        // A different commands file takes effect immediately, unless
        // -c pinned one for this run.
        let switched =
            after.commands_file != before.commands_file && !s.commands_file_from_cli;
        if switched {
            s.controller.commands = CommandsStore::load(&after.commands_file);
            speak_now(&now_using(&after.commands_file), true);
        }
        // Re-point SSH mode at the new server on its next use.
        if crate::ssh_flows::config_changed(&before, &after) {
            s.ssh = None;
            s.ssh_busy = false;
            s.controller.ssh_output.clear();
        }
        switched
    };
    update_list(shell);
    if switched {
        check_commands_file(shell);
    }
}

fn now_using(file: &str) -> String {
    format_args(&tr("Now using {file}"), &[("file", Arg::Str(commands_file_label(file)))])
}

/// Enter on a commands file: use it from now on, and go back to commands mode
/// with it, since running something out of it is what comes next.
fn switch_commands_file(shell: &SharedShell, file: &str) {
    {
        let mut s = shell.borrow_mut();
        s.controller.commands = CommandsStore::load(file);
        // A run started with -c is a detour: switching within it is part of
        // the detour, not a new choice for the next run.
        if !s.commands_file_from_cli {
            s.settings.settings.commands_file = file.to_string();
            let _ = s.settings.save();
        }
    }
    back_to_commands(shell, &now_using(file));
    check_commands_file(shell);
}

/// Enter on a Chrome profile: have commands that open Chrome open it in this
/// one from now on. Chrome itself is left alone until one does.
fn switch_chrome_profile(shell: &SharedShell, directory: &str, profile: &str) {
    {
        let mut s = shell.borrow_mut();
        s.settings.settings.chrome_profile = directory.to_string();
        let _ = s.settings.save();
    }
    let done = if profile.is_empty() {
        tr("Commands will open Chrome in the profile it used last")
    } else {
        format_args(
            &tr("Commands will open Chrome in the profile {name}"),
            &[("name", Arg::Str(profile))],
        )
    };
    back_to_commands(shell, &done);
}

/// Return to commands mode saying what was just done, in place of the mode's
/// own announcement.
fn back_to_commands(shell: &SharedShell, done: &str) {
    switch_to_mode(shell, UiMode::Commands);
    let s = shell.borrow();
    s.edit.set_focus();
    s.sounds.play("match");
    speak_now(done, true);
}

/// Delete the selected row, or the shortcut of one that is not ours to delete.
fn delete_clicked(shell: &SharedShell) {
    let Some(item) = selected_item(shell) else { return };
    // Deleting a secret is the one deletion here that asks first, and
    // it opens a dialog to do it.
    if matches!(item.kind, ItemKind::VaultEntry) {
        crate::vault_flows::delete_entry(shell, &item.id, &item.name);
        return;
    }
    // An app or Steam game cannot be deleted from here, only its
    // shortcut; one without a shortcut has nothing to delete.
    if matches!(item.kind, ItemKind::App { .. } | ItemKind::Steam { .. }) {
        if item.shortcut.is_empty() {
            return;
        }
        let mode = match item.kind {
            ItemKind::Steam { .. } => UiMode::Steam,
            _ => UiMode::Apps,
        };
        let mut s = shell.borrow_mut();
        match s.controller.launch_shortcuts(mode).set(&item.id, "") {
            Ok(()) => speak_now(&tr("Shortcut removed"), true),
            Err(error) => log::warn!("shortcut delete failed: {error}"),
        }
        drop(s);
        update_list(shell);
        return;
    }
    // A variable lives in its own file, and its id is its name.
    if matches!(item.kind, ItemKind::Variable) {
        let mut s = shell.borrow_mut();
        match launchtype_services::placeholders::forget(&item.id) {
            Ok(_) => s.controller.reload_variables(),
            Err(error) => log::warn!("variable delete failed: {error}"),
        }
        drop(s);
        update_list(shell);
        return;
    }
    {
        let mut s = shell.borrow_mut();
        // The id may belong to a command, a timer or an alarm.
        if !s.controller.commands.pop_by_uuid(&item.id) {
            s.controller.timers.remove(&item.id);
            s.controller.alarms.remove(&item.id);
        }
    }
    update_list(shell);
}

/// Copy a command's arguments, or an installed app's program file.
fn copy_args_clicked(shell: &SharedShell) {
    let Some(item) = selected_item(shell) else { return };
    let s = shell.borrow();
    match &item.kind {
        ItemKind::Command { args, .. } if !args.is_empty() => {
            clipboard::set_text(args);
            s.sounds.play("copy");
            speak_now(&tr("Arguments copied"), true);
        }
        // An installed app has no arguments to copy, but it does have
        // the thing this button is reached for in commands mode: a
        // path worth pasting somewhere.
        ItemKind::App { target } => copy_program_file(&s, target),
        _ => speak_now(&tr("No arguments"), true),
    }
}

/// Copy the path of an installed app's own program file, not of the shortcut
/// that lists it. Speak it as well as copying it — the point is usually to
/// check what it is.
fn copy_program_file(s: &Shell, target: &AppTarget) {
    match apps::executable_path(target) {
        Some(path) => {
            clipboard::set_text(&path);
            s.sounds.play("copy");
            speak_now(&format_args(&tr("{path} copied"), &[("path", Arg::Str(&path))]), true);
        }
        None => speak_now(&tr("This app has no program file to copy"), true),
    }
}

/// Escape backs out of a query prompt if one is up, and otherwise hides the
/// window. Its beep is silenced either way.
///
/// Handling only KEY_DOWN is not enough: Windows translates the key press into
/// a WM_CHAR regardless, and a native control that cannot use Escape — the edit
/// and every button — answers it with a MessageBeep. Both events have to be
/// eaten, on every window that can hold the focus, which is why this is bound
/// to the frame, the panel, the edit and the list alike.
///
/// And eating one means calling `skip(false)` and nothing else: wxdragon marks
/// every event as skipped *before* handing it to the closure (its
/// `cpp/src/event.cpp` does `event.Skip(true)` on each call and only treats the
/// event as consumed if the closure clears it), so a handler that merely
/// returns lets the key through. That is what kept the beep alive: the Escape
/// reached the native control anyway. It still beeps from a button, where
/// Windows does it inside IsDialogMessage() before the app sees the key; the
/// only way out of that one is wxWANTS_CHARS, which costs Tab navigation.
fn bind_hide_on_escape<W: WindowEvents>(shell: &SharedShell, target: &W) {
    let shell = shell.clone();
    target.on_key_down(move |event| {
        if is_escape(&event) {
            event.skip(false);
            // A prompt takes the first Escape and the window the second: with
            // both on the same press there was no way to abandon a prompt
            // entered by mistake without losing the window too. Ending the
            // prompt is what stops the next Enter from launching the command
            // you walked away from.
            let cancelled = {
                let mut s = shell.borrow_mut();
                let cancelled = end_query(&mut s);
                if cancelled.is_none() {
                    s.sounds.play("hide");
                    dismiss(&s.frame);
                }
                cancelled
            };
            if cancelled.is_some() {
                // The prompt emptied the list on the way in, and the window is
                // staying up now, so it has to be filled back in — otherwise
                // cancelling leaves you looking at nothing.
                update_list(&shell);
            }
            match cancelled {
                Some(ItemKind::Snippet) => speak_now(&tr("Substitution cancelled"), true),
                Some(ItemKind::CalendarAction { .. }) => speak_now(&tr("Event not added"), true),
                Some(ItemKind::CalendarEvent { .. }) => speak_now(&tr("Event not changed"), true),
                Some(_) => speak_now(&tr("Command cancelled"), true),
                None => {}
            }
            return;
        }
        event.skip(true);
    });
    target.on_char(|event| {
        if is_escape(&event) {
            event.skip(false);
            return;
        }
        event.skip(true);
    });
}

fn is_escape(event: &WindowEventData) -> bool {
    match event {
        WindowEventData::Keyboard(key_event) => key_event.get_key_code() == Some(27),
        _ => false,
    }
}

/// wxWidgets key codes (wxdragon exposes none): WXK_UP / WXK_DOWN.
const WXK_UP: i32 = 315;
const WXK_DOWN: i32 = 317;

/// Hide the window and, on macOS, hand the keyboard back to the app the user
/// summoned Launchtype from. Windows does that by itself when a window hides;
/// an accessory app on macOS just stays active with nothing to type into.
///
/// Only for hides where nothing else takes the foreground next: running a
/// command or opening a terminal hides with a plain `show(false)` and lets the
/// launched app claim the keyboard.
pub fn dismiss(frame: &Frame) {
    frame.show(false);
    #[cfg(target_os = "macos")]
    crate::macos::return_to_previous_app();
}

pub fn toggle_visibility(shell: &SharedShell) {
    let visible = {
        let s = shell.borrow();
        s.frame.is_shown()
    };
    if visible {
        let mut s = shell.borrow_mut();
        end_query(&mut s);
        dismiss(&s.frame);
        s.sounds.play("hide");
    } else {
        {
            let mut s = shell.borrow_mut();
            end_query(&mut s);
            s.frame.show(true);
            s.sounds.play("show");
            s.frame.raise();
            // Raise only reorders the window, and within an app that is already
            // frontmost. The hotkey arrives while another app is active, so
            // without this the frame appears with no keyboard: typing still
            // goes to the app the user came from, and VoiceOver — which only
            // announces for the frontmost app — stays silent too.
            #[cfg(target_os = "macos")]
            unsafe {
                crate::macos::activate_window(s.frame.get_handle())
            };
            s.edit.set_focus();
            #[cfg(target_os = "macos")]
            unsafe {
                crate::macos::log_activation_state(s.frame.get_handle())
            };
            s.edit.change_value("");
            s.mode = if s.snippets_on_invoke() { UiMode::Snippets } else { UiMode::Commands };
        }
        update_list(shell);
    }
}

/// Start the clock that keeps the times in timer mode's list current. Lives on
/// the shell for the rest of the run.
pub fn start_timer_list_clock(shell: &SharedShell) {
    let timer = Timer::new(&shell.borrow().frame);
    let ticking = shell.clone();
    timer.on_tick(move |_| refresh_timer_labels(&ticking));
    timer.start(1000, false);
    shell.borrow_mut().timer_list_clock = Some(timer);
}

/// Rewrite the rows of timer mode's list whose time has moved on.
///
/// Not while the list has the keyboard: rewriting a row means deleting and
/// reinserting it, under the screen reader's feet, once a second. The times are
/// current as of the moment focus reaches the list, and the next rebuild.
fn refresh_timer_labels(shell: &SharedShell) {
    let changed: Vec<(u32, String)> = {
        // Borrowed means a modal dialog is up, and the list can wait for it.
        let Ok(mut s) = shell.try_borrow_mut() else {
            return;
        };
        if s.mode != UiMode::Timers || !s.frame.is_shown() || s.list.has_focus() {
            return;
        }
        let s = &mut *s;
        let mut changed = Vec::new();
        for (row, item) in s.items.iter_mut().enumerate() {
            if let Some(label) = s.controller.timer_label(&item.id) {
                if label != item.name {
                    item.name.clone_from(&label);
                    changed.push((row as u32, label));
                }
            }
        }
        changed
    };
    // Shared, not exclusive: the list's selection handler borrows the shell.
    let s = shell.borrow();
    for (row, label) in changed {
        s.list.set_string(row, &label);
    }
}

pub fn update_list(shell: &SharedShell) {
    let mut s = shell.borrow_mut();

    // A `{{query}}` parameter is being typed, not a search. Nothing about the
    // normal keystroke handling applies: the text is an answer, so it must not
    // filter the list, and its first character must not be read as a mode
    // trigger — plenty of searches start with `?` or `@`. Its own sound says
    // which of the two the input field is doing.
    if let Some(pending) = &s.pending_query {
        s.sounds.play("typequery");
        // A calendar day says its weekday as soon as what is typed makes one.
        if crate::calendar_flows::is_calendar_query(&pending.item.kind) {
            let day_first = s.settings.settings.day_first();
            if let Some(weekday) = crate::calendar_flows::typed_weekday(
                pending.answers.len(),
                &s.edit.get_value(),
                day_first,
            ) {
                speak_now(&weekday, true);
            }
        }
        return;
    }

    // Connecting, and asking for the vault's master password, need the shell
    // unborrowed, so they wait until the end.
    let mut entry = ModeEntry::Nothing;

    // Trigger characters switch modes and are consumed.
    let value = s.edit.get_value();
    if value.len() == 1 {
        if let Some(new_mode) = UiMode::from_trigger_char(value.chars().next().unwrap()) {
            entry = apply_mode_switch(&mut s, new_mode);
        }
    }

    refill_sort_dropdown(&mut s);

    // The terminal button only applies to commands mode; hide it elsewhere
    // (a hidden button also gives its Alt+T mnemonic back).
    let show_terminal = s.mode == UiMode::Commands;
    if s.terminal_button.is_shown() != show_terminal {
        s.terminal_button.show(show_terminal);
        s.panel.layout();
    }

    // Same buttons, two jobs: the command or its arguments in commands mode,
    // the program file in apps mode. A screen reader reads the label before
    // the press, so it has to name the one that will actually happen.
    for (button, label) in [
        (s.copy_button, copy_label(s.mode)),
        (s.copy_args_button, copy_args_label(s.mode)),
    ] {
        if button.get_label() != label {
            button.set_label(&label);
            s.panel.layout();
        }
    }

    let value = s.edit.get_value();
    let search = value.to_lowercase();
    let mode = s.mode;
    s.items = s.controller.items_for(&search, mode);
    s.list.clear();
    for item in &s.items {
        s.list.append(&item.list_label());
    }

    // In SSH mode the input field holds the command being typed, not a
    // search: jumping the selection back to the top of the transcript and
    // reading it out on every keystroke would be useless noise.
    if !s.items.is_empty() && mode != UiMode::Ssh {
        s.list.set_selection(0, true);
        // In `"` mode the field holds the next thing to check, and the list is
        // past answers, so typing has no result to read out.
        if !value.is_empty() && mode != UiMode::Check {
            preview_audio_output(&s);
            let count = s.items.len();
            let first = s.list.get_string(0).unwrap_or_default();
            if count == 1 {
                speak_now(&first, true);
            } else {
                let msg = tr("{}, {} search results shown, use down arrow to access more results")
                    .replacen("{}", &first, 1)
                    .replacen("{}", &count.to_string(), 1);
                speak_now(&msg, true);
            }
        }
    }

    drop(s);
    finish_entry(shell, entry);
}

/// The first menu item id used by the modes menu; each mode takes the id
/// `MODE_MENU_BASE_ID + its index in UiMode::MENU_MODES`.
const MODE_MENU_BASE_ID: i32 = 6100;

/// Work that entering a mode leaves for the caller to do once the shell is no
/// longer borrowed, because it opens a connection or a modal dialog.
#[derive(PartialEq, Eq, Clone, Copy)]
enum ModeEntry {
    Nothing,
    Ssh,
    Vault,
    GoogleCalendar,
    SteamNotInstalled,
    UninstallApps,
}

/// Apply a mode change on an already-borrowed shell: announce it, run the
/// mode's one-time setup, select it and clear the input. Returns what the
/// caller still has to do once it has dropped the borrow (see [`finish_entry`]).
fn apply_mode_switch(s: &mut Shell, new_mode: UiMode) -> ModeEntry {
    // Leaving for another mode abandons whatever command was mid-question.
    end_query(s);
    // These modes' announcements report something they had to go and find, so
    // the look happens before the sentence rather than after it. Everywhere
    // else the setup below runs while the announcement is still being spoken.
    let announcement = match new_mode {
        UiMode::Paths => {
            s.controller.rescan_clipboard_paths();
            path_announcement(&s.controller.paths)
        }
        UiMode::CommandsFiles => {
            s.controller.rescan_commands_files();
            commands_files_announcement(
                &s.controller.commands.name(),
                s.controller.other_commands_files.first(),
            )
        }
        UiMode::ChromeProfiles => {
            s.controller.rescan_chrome_profiles(&s.settings.settings.chrome_profile);
            if s.controller.chrome_profiles.is_empty() {
                tr("Chrome profiles mode, no Chrome profiles found on this computer")
            } else {
                mode_announcement(new_mode)
            }
        }
        _ => mode_announcement(new_mode),
    };
    speak_now(&announcement, true);
    let mut entry = ModeEntry::Nothing;
    match new_mode {
        UiMode::Snippets => s.controller.reload_snippets(),
        UiMode::Variables => s.controller.reload_variables(),
        UiMode::Steam => s.controller.rescan_steam(),
        UiMode::SteamUninstall => s.controller.rescan_steam_uninstall(),
        // The list from last time goes up now. Programs get installed while
        // the launcher sits in the tray, so it is checked on every entry, and
        // redrawn if there turns out to be something new.
        UiMode::Apps => crate::app_flows::refresh(&s.controller),
        UiMode::Tasks => s.controller.rescan_tasks(),
        UiMode::AudioInputs => s.controller.rescan_audio_devices(Direction::Input),
        UiMode::AudioOutputs => s.controller.rescan_audio_devices(Direction::Output),
        UiMode::Ssh => entry = ModeEntry::Ssh,
        UiMode::Vault => entry = ModeEntry::Vault,
        UiMode::GoogleCalendar => entry = ModeEntry::GoogleCalendar,
        UiMode::SteamNotInstalled => entry = ModeEntry::SteamNotInstalled,
        // Loaded on a background thread, and only when there is nothing
        // current to show: the first visit, or after an uninstall has run.
        // The "finding" row goes up now, with the rest of the switch.
        UiMode::UninstallApps if s.controller.uninstall_needs_load() => {
            s.controller.uninstall = crate::controller::UninstallState::Loading;
            entry = ModeEntry::UninstallApps;
        }
        _ => {}
    }
    s.mode = new_mode;
    s.edit.change_value("");
    entry
}

/// Run the deferred half of a mode switch. Must be called with the shell
/// unborrowed: all of these open something modal, or may.
fn finish_entry(shell: &SharedShell, entry: ModeEntry) {
    match entry {
        ModeEntry::Nothing => {}
        ModeEntry::Ssh => crate::ssh_flows::enter_ssh_mode(shell),
        ModeEntry::Vault => crate::vault_flows::enter_vault_mode(shell),
        ModeEntry::GoogleCalendar => crate::calendar_flows::enter_calendar_mode(shell),
        ModeEntry::SteamNotInstalled => crate::steam_flows::enter_mode(shell),
        ModeEntry::UninstallApps => crate::uninstall_flows::enter_mode(shell),
    }
}

/// Switch to `new_mode` from outside `update_list` (the modes menu). Mirrors
/// the trigger-character path: apply the switch, refresh the list, and finish
/// entry once the shell is unborrowed.
pub fn switch_to_mode(shell: &SharedShell, new_mode: UiMode) {
    let entry = {
        let mut s = shell.borrow_mut();
        apply_mode_switch(&mut s, new_mode)
    };
    update_list(shell);
    finish_entry(shell, entry);
}

/// What the copy button says it will do in `mode`. Alt+C works under both.
fn copy_label(mode: UiMode) -> String {
    match mode {
        UiMode::Apps => tr("&Copy path"),
        _ => tr("&COPY..."),
    }
}

/// What the copy-args button says it will do in `mode`. Both labels keep the
/// same mnemonic, so Alt+O works wherever the button is.
fn copy_args_label(mode: UiMode) -> String {
    match mode {
        UiMode::Apps => tr("C&opy program file (Alt+O)"),
        _ => tr("C&opy Args (Alt+O)"),
    }
}

/// The spoken sentence announced on entering a mode.
fn mode_announcement(mode: UiMode) -> String {
    match mode {
        UiMode::Snippets => tr("snippet mode"),
        UiMode::Clipboard => tr("Clipboard history mode"),
        UiMode::Commands => tr("commands mode"),
        // Entering `>` always says which file is in use; see
        // [`commands_files_announcement`].
        UiMode::CommandsFiles => tr("commands files mode"),
        UiMode::Steam => tr("Steam games mode"),
        UiMode::SteamNotInstalled => {
            tr("not installed Steam games mode, press enter on a game to install it")
        }
        UiMode::SteamUninstall => {
            tr("uninstall Steam games mode, largest first, press enter on a game to uninstall it")
        }
        UiMode::Apps => tr("applications mode, type the name of a program to launch it"),
        UiMode::UninstallApps => tr("uninstall apps mode, press enter on an app to uninstall it"),
        UiMode::Tasks => tr("task manager mode, press enter on a task to end it"),
        UiMode::ChromeProfiles => tr("Chrome profiles mode, press enter on a profile to switch to it"),
        UiMode::Screenshots => tr("screenshots mode"),
        UiMode::Timers => tr("timers mode"),
        UiMode::Alarms => tr("alarms mode"),
        UiMode::Notebrook => tr("Notebrook new note mode, type your note and press enter"),
        UiMode::Realtime => tr("realtime data mode"),
        UiMode::Stats => tr("statistics mode"),
        UiMode::Ssh => tr("SSH mode, type a command and press enter"),
        UiMode::Emoji => tr("emoji mode, type a description and press enter to copy"),
        UiMode::Units => tr("unit conversion mode, type a number and choose a conversion"),
        UiMode::Vault => tr("encrypted vault mode"),
        UiMode::Variables => tr("substitution variables mode"),
        // Entering `/` always reports what it found; see [`path_announcement`].
        UiMode::Paths => tr("path mode"),
        UiMode::AudioInputs => {
            tr("audio input mode, choose a device and press enter to make it the default")
        }
        UiMode::AudioOutputs => tr(
            "audio output mode, each device plays a tone as you select it, press enter to make it the default"
        ),
        UiMode::GoogleCalendar => tr("Google Calendar mode"),
        UiMode::Check => {
            tr("does it work mode, paste a link, an email address or a file path and press enter")
        }
        UiMode::Regions => unreachable!("no trigger char"),
    }
}

/// What entering `>` says: which file is in use, and which one Enter would
/// switch to, since the first row is not read out on arrival.
fn commands_files_announcement(current: &str, next: Option<&String>) -> String {
    let message = match next {
        Some(_) => tr("{mode}, using {current}, press enter for {next}"),
        None => tr("{mode}, {current} is the only one"),
    };
    format_args(
        &message,
        &[
            ("mode", Arg::Str(&mode_announcement(UiMode::CommandsFiles))),
            ("current", Arg::Str(commands_file_label(current))),
            ("next", Arg::Str(next.map_or("", |file| commands_file_label(file)))),
        ],
    )
}

/// What entering path mode says out loud.
///
/// The whole mode is about files the user cannot see listed anywhere, so the
/// one thing worth saying on the way in is what was actually found — a name
/// when there is one file, a count when there are several, and the way to fix
/// it when there are none.
fn path_announcement(targets: &[launchtype_core::paths::Target]) -> String {
    let mode = mode_announcement(UiMode::Paths);
    match targets.len() {
        0 => format_args(
            &tr("{mode}. Nothing on the clipboard."),
            &[("mode", Arg::Str(&mode))],
        ),
        1 => format_args(
            &tr("{mode}. {name}"),
            &[("mode", Arg::Str(&mode)), ("name", Arg::Str(targets[0].name()))],
        ),
        count => format_args(
            &tr("{mode}. {count} files on the clipboard"),
            &[("mode", Arg::Str(&mode)), ("count", Arg::Int(count as i64))],
        ),
    }
}

/// The short, human name of a mode, used as the modes-menu item label.
fn mode_name(mode: UiMode) -> String {
    match mode {
        UiMode::Commands => tr("Commands"),
        UiMode::CommandsFiles => tr("Commands files"),
        UiMode::Snippets => tr("Snippets"),
        UiMode::Variables => tr("Substitution variables"),
        UiMode::Paths => tr("Paths on the clipboard"),
        UiMode::AudioInputs => tr("Audio input devices"),
        UiMode::AudioOutputs => tr("Audio output devices"),
        UiMode::Clipboard => tr("Clipboard history"),
        UiMode::Steam => tr("Steam games"),
        UiMode::SteamNotInstalled => tr("Steam games not installed"),
        UiMode::SteamUninstall => tr("Uninstall Steam games"),
        UiMode::Apps => tr("Applications"),
        UiMode::UninstallApps => tr("Uninstall apps"),
        UiMode::Tasks => tr("Task manager"),
        UiMode::ChromeProfiles => tr("Chrome profiles"),
        UiMode::Screenshots => tr("Screenshots"),
        UiMode::Timers => tr("Timers"),
        UiMode::Alarms => tr("Alarms"),
        UiMode::Notebrook => tr("Notebrook"),
        UiMode::Realtime => tr("Realtime data"),
        UiMode::Stats => tr("Statistics"),
        UiMode::Ssh => tr("SSH"),
        UiMode::Emoji => tr("Emoji"),
        UiMode::Units => tr("Unit conversion"),
        UiMode::Vault => tr("Encrypted vault"),
        UiMode::GoogleCalendar => tr("Google Calendar"),
        UiMode::Check => tr("Does it work?"),
        UiMode::Regions => tr("Regions"),
    }
}

/// Pop up the accessible modes menu: every mode with its trigger character,
/// with the current one checked. Selecting an item routes through the frame's
/// menu handler (see `bind_events`) into [`switch_to_mode`].
fn show_modes_menu(shell: &SharedShell) {
    let (frame, current) = {
        let s = shell.borrow();
        (s.frame, s.mode)
    };
    let mut builder = Menu::builder();
    for (index, &mode) in UiMode::MENU_MODES.iter().enumerate() {
        // A lone `&` marks a menu mnemonic; doubled, it is the character.
        let trigger = mode.trigger_char().unwrap_or(' ').to_string().replace('&', "&&");
        let label = format!("{} ({})", mode_name(mode), trigger);
        builder = builder.append_check_item(MODE_MENU_BASE_ID + index as i32, &label, "");
    }
    let mut menu = builder.build();
    if let Some(index) = UiMode::MENU_MODES.iter().position(|&m| m == current) {
        menu.check_item(MODE_MENU_BASE_ID + index as i32, true);
    }
    frame.popup_menu(&mut menu, None);
}

pub fn run_clicked(shell: &SharedShell) {
    // Mid-conversation with a command that wants `{{query}}` parameters:
    // Enter answers the question rather than running whatever is selected.
    if shell.borrow().pending_query.is_some() {
        answer_query(shell);
        return;
    }

    let mode = shell.borrow().mode;
    if mode == UiMode::Notebrook {
        send_notebrook_note(shell);
        return;
    }
    if mode == UiMode::Ssh {
        crate::ssh_flows::run_ssh_command(shell);
        return;
    }
    if mode == UiMode::Check {
        crate::check_flows::run(shell);
        return;
    }

    let Some(item) = selected_item(shell) else { return };

    // A command written with `{{query}}`, or a snippet written with `{{any
    // name}}`, is a template rather than something that can be used as it
    // stands: ask for the missing text first.
    match &item.kind {
        ItemKind::Command { path, args, .. } => {
            let count = query::count(path, args);
            if count > 0 {
                start_query(shell, item, vec![Ask::Positional; count]);
                return;
            }
        }
        // Enter on a variable edits it. There is nothing to launch and nothing
        // worth copying — a variable is used by *naming* it from a snippet or
        // a command — so the useful thing to do with the one you have arrowed
        // to is change what it says.
        ItemKind::Variable => {
            {
                let mut s = shell.borrow_mut();
                let frame = s.frame;
                if crate::dialogs::variable_dialog(
                    &frame,
                    Some((item.shortcut.clone(), item.name.clone())),
                ) {
                    s.controller.reload_variables();
                }
                s.edit.change_value("");
            }
            update_list(shell);
            return;
        }
        ItemKind::Snippet => {
            let asks =
                snippet_vars::questions(&item.name, &launchtype_services::portable::vars());
            if asks.is_empty() {
                // Nothing to ask, but there may still be a `{{fecha}}` for the
                // computer to answer on the way to the clipboard.
                copy_snippet(shell, &item, &[]);
            } else {
                start_query(shell, item, asks);
            }
            return;
        }
        _ => {}
    }

    match item.kind.clone() {
        // Timers and alarms are toggled in place; keep the window open.
        ItemKind::Timer => {
            {
                let s = shell.borrow_mut();
                let now = s.controller.clock.now();
                let enabled = s.controller.timers.toggle(&item.id, now);
                let stopwatch = {
                    let engine = s.controller.timers.engine.lock().unwrap();
                    engine.timers.iter().any(|t| t.id == item.id && t.is_stopwatch())
                };
                s.sounds.play("match");
                let state = if enabled == Some(true) { tr("started") } else { tr("stopped") };
                let template = if stopwatch { tr("Stopwatch {state}") } else { tr("Timer {state}") };
                speak_now(&format_args(&template, &[("state", Arg::Str(&state))]), true);
            }
            update_list(shell);
        }
        ItemKind::Alarm => {
            {
                let s = shell.borrow_mut();
                let enabled = s.controller.alarms.toggle(&item.id);
                s.sounds.play("match");
                let state = if enabled == Some(true) { tr("on") } else { tr("off") };
                speak_now(&format_args(&tr("Alarm {state}"), &[("state", Arg::Str(&state))]), true);
            }
            update_list(shell);
        }
        // Realtime lookups fetch in the background and announce the value
        // when it arrives; the window stays open so the user can query
        // several values in a row.
        ItemKind::Realtime { key } => {
            let Some(api_key) = ensure_realtime_api_key(shell, &key) else {
                return;
            };
            let sounds = shell.borrow().sounds.clone();
            sounds.play("run");
            speak_now(
                &format_args(&tr("Fetching {name}"), &[("name", Arg::Str(&item.name))]),
                true,
            );
            let name = item.name.clone();
            std::thread::spawn(move || {
                let result = launchtype_services::realtime::fetch_value(&key, &api_key);
                wxdragon::call_after(Box::new(move || match result {
                    Ok(announcement) => {
                        sounds.play("match");
                        speak_now(&announcement, true);
                    }
                    Err(error) => {
                        // A rejected key is forgotten so the next query asks
                        // for a fresh one instead of failing the same way.
                        if error.is_rejected_api_key() {
                            with_shell(|shell| forget_realtime_api_key(shell, &key));
                        }
                        speak_now(
                            &format_args(
                                &tr("Could not fetch {name}: {reason}"),
                                &[("name", Arg::Str(&name)), ("reason", Arg::Str(&error.message()))],
                            ),
                            true,
                        )
                    }
                }));
            });
        }
        // Stats lines are informational; re-speak on enter, keep the window.
        ItemKind::Stat => speak_now(&item.name, true),
        // A conversion copies the number on its own — the sentence around it
        // has already been read out — and keeps the window open, because one
        // conversion is usually followed by another.
        ItemKind::Conversion { result } => match result {
            Some(result) => {
                let s = shell.borrow();
                clipboard::set_text(&result);
                s.sounds.play("copy");
                speak_now(
                    &format_args(&tr("{value} copied"), &[("value", Arg::Str(&result))]),
                    true,
                );
            }
            None => speak_now(&tr("Type a number to convert first"), true),
        },
        // The vault decrypts and copies (and hides the window) itself, because
        // it has clipboard hygiene to arrange around the copy; its action rows
        // open dialogs and so must keep the window up.
        ItemKind::VaultEntry => crate::vault_flows::copy_secret(shell, &item.id, &item.name),
        ItemKind::VaultAction { action } => crate::vault_flows::run_action(shell, action),
        // Path actions run over files rather than over a selection, report
        // their own progress, and mostly finish long after this returns — so
        // like the screenshot ones they keep the window and handle themselves.
        ItemKind::PathAction { action } => crate::path_flows::run_action(shell, action),
        ItemKind::AudioDevice { direction, device } => {
            switch_audio_device(shell, &item.id, &device, direction)
        }
        // An event has nothing to run; Enter reads it again, like a stat.
        ItemKind::CalendarEvent { .. } => speak_now(&item.name, true),
        ItemKind::CalendarAction { action } => crate::calendar_flows::run_action(shell, action),
        ItemKind::SteamMissingAction { action } => crate::steam_flows::run_action(shell, action),
        ItemKind::UninstallAction { action } => crate::uninstall_flows::run_action(shell, action),
        ItemKind::Task => crate::task_flows::end_task(shell, &item.id),
        ItemKind::CommandsFile => switch_commands_file(shell, &item.id),
        ItemKind::ChromeProfile { profile } => switch_chrome_profile(shell, &item.id, &profile),
        // A Store app or a bundle goes without the program asking, so it is
        // asked about here, and the window stays up to hear how it went.
        ItemKind::UninstallApp { target } if target.needs_confirmation() => {
            crate::uninstall_flows::remove_after_asking(shell, &item.id, target)
        }
        // A region: crop it out of the last screenshot, copy the crop, and
        // describe it. Keep the window open so more regions can be chosen.
        ItemKind::Region { r#box } => crate::ai_flows::crop_and_describe_region(shell, r#box),
        // Screenshot actions hide the window themselves rather than being
        // hidden by the arm below: "grab specific region" asks what to crop
        // first, and a modal parented to an already-hidden frame never comes
        // to the foreground. They report their own failures too, because they
        // finish long after this call returns.
        ItemKind::Screenshot { action } => {
            crate::ai_flows::handle_screenshot_action(shell, action)
        }
        other => run_and_report(shell, &item, other),
    }
}

/// Sound the test tone through the selected device, if it is an output. Called
/// wherever the selection moves — arrows in the list or the input field, and
/// typing — since a programmatic selection raises no event of its own.
fn preview_audio_output(s: &Shell) {
    let Some(index) = s.list.get_selection() else { return };
    if let Some(Item { id, kind: ItemKind::AudioDevice { direction: Direction::Output, .. }, .. }) =
        s.items.get(index as usize)
    {
        audio_devices::play_tone(id);
    }
}

/// Make the selected device the system default, and keep the window up with
/// the selection on it, so the list's "current" can be heard to have moved.
fn switch_audio_device(shell: &SharedShell, id: &str, name: &str, direction: Direction) {
    if let Err(error) = audio_devices::set_default(direction, id) {
        speak_now(
            &format_args(
                &tr("Could not switch to {name}: {reason}"),
                &[("name", Arg::Str(name)), ("reason", Arg::Str(&error))],
            ),
            true,
        );
        return;
    }
    {
        let mut s = shell.borrow_mut();
        s.sounds.play("match");
        s.controller.rescan_audio_devices(direction);
        s.edit.change_value("");
    }
    update_list(shell);
    let s = shell.borrow();
    if let Some(index) = s.items.iter().position(|other| other.id == id) {
        s.list.set_selection(index as u32, true);
    }
    let message = match direction {
        Direction::Input => tr("{name} is now the default input"),
        Direction::Output => tr("{name} is now the default output"),
    };
    speak_now(&format_args(&message, &[("name", Arg::Str(name))]), true);
}

/// Hide the window and run, reporting a failure once it is back up.
fn run_and_report(shell: &SharedShell, item: &Item, kind: ItemKind) {
    // A copy is meant to be pasted where the user came from; anything else
    // launches something that takes the foreground itself.
    let frame = shell.borrow().frame;
    if matches!(kind, ItemKind::Snippet | ItemKind::Emoji { .. } | ItemKind::Clip) {
        dismiss(&frame);
    } else {
        frame.show(false);
    }
    if let Err(message) = run_hidden_action(shell, item, kind) {
        shell.borrow().sounds.play("error");
        let text =
            format_args(&tr("This could not be run: {reason}"), &[("reason", Arg::Str(&message))]);
        // The window was hidden above, and an error over a hidden window never
        // comes to the front to be read out.
        report_error(shell, &tr("Oops..."), &text);
    }
}

/// Begin asking for an item's parameters. The window stays up — there is a
/// question on screen — and every keystroke from here until the last answer
/// goes to [`answer_query`] rather than to the search.
pub(crate) fn start_query(shell: &SharedShell, item: Item, asks: Vec<Ask>) {
    shell.borrow_mut().pending_query = Some(PendingQuery { item, asks, answers: Vec::new() });
    ask_for_query(shell);
}

/// Empty the field and the list, then ask for the next parameter.
///
/// The list is cleared rather than left showing the command: the text being
/// typed is not a filter, so a list that reacted to it would be lying, and one
/// that sat there unchanged would be read out on every arrow press.
fn ask_for_query(shell: &SharedShell) {
    let mut s = shell.borrow_mut();
    let Some(pending) = &s.pending_query else { return };
    // Numbered even when there is only one, so "parameter 2" never arrives
    // without a "parameter 1" having been heard first. A snippet's named
    // placeholder leads with its name — that is the part that says what to
    // type — and keeps the number behind it, so the two kinds of prompt are
    // still recognisably the same conversation.
    let number = pending.answers.len() + 1;
    let day_first = s.settings.settings.day_first();
    let prefill = crate::calendar_flows::prefill(&pending.item.kind, pending.answers.len(), day_first);
    let prompt = match pending.asks.get(pending.answers.len()).and_then(Ask::name) {
        // A calendar event's questions are always the same two, and say what
        // they want better than a number does.
        _ if crate::calendar_flows::is_calendar_query(&pending.item.kind) => {
            crate::calendar_flows::prompt(&pending.item.kind, pending.answers.len(), day_first)
        }
        Some(name) => format_args(
            &tr("{name}, query parameter {number}"),
            &[("name", Arg::Str(name)), ("number", Arg::Int(number as i64))],
        ),
        None => format_args(&tr("Query parameter {number}"), &[("number", Arg::Int(number as i64))]),
    };
    s.edit.change_value("");
    // Changing a calendar event starts each answer out as what it is now.
    if let Some(text) = prefill {
        s.edit.change_value(&text);
        s.edit.select_all();
    }
    // The field is asking a different question now, so it has to answer to a
    // different name: this is what a screen reader reads when focus returns.
    s.edit.set_name(&prompt);
    s.list.clear();
    s.items.clear();
    // The question and the answering are two different sounds: "askquery" is
    // the field turning into a prompt, "typequery" is you filling it in.
    s.sounds.play("askquery");
    speak_now(&prompt, true);
}

/// Take the typed text as the answer to the question on screen. Asks the next
/// question, or launches once the last one is in.
fn answer_query(shell: &SharedShell) {
    // A calendar answer that will not do is said so and left in the field to
    // be corrected, rather than carried through to a failed request; one for a
    // day already gone is asked about first, in a dialog that needs the shell
    // unborrowed.
    let past_day = {
        let s = shell.borrow();
        let answer = s.edit.get_value();
        let day_first = s.settings.settings.day_first();
        let Some(pending) = s.pending_query.as_ref() else { return };
        let index = pending.answers.len();
        if !crate::calendar_flows::is_calendar_query(&pending.item.kind) {
            None
        } else if let Some(problem) =
            crate::calendar_flows::check_answer(index, &answer, day_first)
        {
            s.sounds.play("error");
            speak_now(&problem, true);
            return;
        } else {
            crate::calendar_flows::past_day(index, &answer, day_first).map(|day| {
                (day, crate::calendar_flows::prompt(&pending.item.kind, index, day_first))
            })
        }
    };
    if let Some((day, prompt)) = past_day {
        if !crate::calendar_flows::confirm_past_day(shell, &day, &prompt) {
            return;
        }
    }
    let ready = {
        let mut s = shell.borrow_mut();
        let answer = s.edit.get_value();
        let Some(pending) = s.pending_query.as_mut() else { return };
        pending.answers.push(answer);
        pending.answers.len() >= pending.asks.len()
    };
    if !ready {
        ask_for_query(shell);
        return;
    }

    let pending = {
        let mut s = shell.borrow_mut();
        let pending = s.pending_query.take();
        restore_input_field(&mut s);
        pending
    };
    let Some(pending) = pending else { return };
    match &pending.item.kind {
        ItemKind::Command { path, args, run_as_admin } => {
            let (path, args) = query::fill(path, args, &pending.answers);
            run_and_report(
                shell,
                &pending.item,
                ItemKind::Command { path, args, run_as_admin: *run_as_admin },
            );
        }
        ItemKind::Snippet => copy_snippet(shell, &pending.item, &pending.answers),
        ItemKind::CalendarAction { .. } | ItemKind::CalendarEvent { .. } => {
            crate::calendar_flows::finish(shell, &pending.item.kind, &pending.answers)
        }
        _ => {}
    }
}

/// Fill a snippet in and put it on the clipboard. `answers` lines up with
/// `snippet_vars::questions`, and is empty for a snippet that asked nothing.
///
/// Filling happens here rather than at the copy itself so that it happens
/// exactly once: an answer that contains `{{braces}}` is somebody's text, not
/// another round of substitution.
fn copy_snippet(shell: &SharedShell, item: &Item, answers: &[String]) {
    let contents =
        snippet_vars::fill(&item.name, answers, &launchtype_services::portable::vars());
    run_and_report(shell, &Item { name: contents, ..item.clone() }, ItemKind::Snippet);
}

/// Abandon a half-answered query prompt, if there is one, and hand back what
/// it was asking for so the caller can say what it just cancelled.
fn end_query(s: &mut Shell) -> Option<ItemKind> {
    let pending = s.pending_query.take()?;
    restore_input_field(s);
    Some(pending.item.kind)
}

/// Put the input field back to being a search box after a query prompt.
fn restore_input_field(s: &mut Shell) {
    s.edit.set_name(&tr("Input Field"));
    s.edit.change_value("");
}

fn run_hidden_action(shell: &SharedShell, item: &Item, kind: ItemKind) -> Result<(), String> {
    match kind {
        ItemKind::Command { path, args, run_as_admin } => {
            let (result, id) = {
                let s = shell.borrow();
                (
                    run_command(
                        &path,
                        &args,
                        run_as_admin,
                        &s.sounds,
                        &launchtype_services::portable::vars(),
                        launchtype_services::chrome::existing(&s.settings.settings.chrome_profile),
                    ),
                    item.id.clone(),
                )
            };
            result.map_err(|e| e.to_string())?;
            shell.borrow_mut().controller.commands.record_run(&id);
        }
        ItemKind::Snippet => {
            clipboard::set_text(&item.name);
            shell.borrow().sounds.play("copy");
        }
        // The name is what the list showed; the glyph rides along in the kind.
        ItemKind::Emoji { emoji } => {
            clipboard::set_text(emoji);
            shell.borrow().sounds.play("copy");
        }
        ItemKind::Clip => {
            let s = shell.borrow();
            let mut history = s.controller.clipboard.lock().unwrap();
            history.delete_by_text(&item.name);
            history.forget_last_value();
            drop(history);
            s.sounds.play("copy");
            clipboard::set_text(&item.name);
        }
        ItemKind::Steam { appid } => {
            open::that_detached(steam::rungameid_url(&appid)).map_err(|e| e.to_string())?;
            shell.borrow().sounds.play("run");
        }
        // Steam's own install dialog takes it from here: drive, shortcuts,
        // and the download itself.
        ItemKind::SteamInstall { appid } => {
            open::that_detached(steam::install_url(&appid)).map_err(|e| e.to_string())?;
            shell.borrow().sounds.play("run");
        }
        // Steam asks for confirmation itself before deleting anything.
        ItemKind::SteamUninstall { appid } => {
            open::that_detached(steam::uninstall_url(&appid)).map_err(|e| e.to_string())?;
            shell.borrow().sounds.play("run");
        }
        ItemKind::App { target } => {
            apps::launch(&target).map_err(|e| e.to_string())?;
            shell.borrow().sounds.play("run");
        }
        // The program's own uninstaller asks for confirmation before
        // removing anything, and goes on after the launcher has hidden.
        ItemKind::UninstallApp { target } => {
            launchtype_services::uninstall::uninstall(&target).map_err(|e| e.to_string())?;
            shell.borrow().sounds.play("run");
            crate::uninstall_flows::mark_stale(shell);
        }
        _ => {}
    }
    Ok(())
}

/// Open a terminal window at the folder the focused command's arguments point
/// at: a folder argument opens itself, a file argument opens its containing
/// folder. The command's `path` (the executable) is deliberately ignored —
/// the folder worth a shell is the one the command acts on, not the one the
/// program is installed in.
fn open_in_terminal(shell: &SharedShell) {
    let folder = {
        let s = shell.borrow();
        let Some(index) = s.list.get_selection() else { return };
        let Some(item) = s.items.get(index as usize) else { return };
        let ItemKind::Command { args, .. } = &item.kind else { return };
        let vars = launchtype_services::portable::vars();
        launchtype_core::portable::arg_segments(args)
            .iter()
            .map(|segment| launchtype_core::portable::expand(segment, &vars))
            .find_map(|expanded| {
                let path = std::path::Path::new(&expanded);
                if path.is_dir() {
                    Some(path.to_path_buf())
                } else if path.is_file() {
                    path.parent().map(|parent| parent.to_path_buf())
                } else {
                    None
                }
            })
    };
    let Some(folder) = folder else {
        speak_now(&tr("No folder in this command's arguments"), true);
        return;
    };
    match launchtype_services::runner::open_terminal_at(&folder) {
        Ok(()) => {
            let s = shell.borrow();
            s.sounds.play("run");
            s.frame.show(false);
        }
        Err(error) => {
            let frame = shell.borrow().frame;
            show_error(&frame, &tr("Cannot open terminal"), &error.to_string());
        }
    }
}

/// The API key a realtime item needs: the stored one, or the one the user
/// types now (persisted at once). Empty for an item that needs none, `None`
/// when the dialog is cancelled.
fn ensure_realtime_api_key(shell: &SharedShell, item: &str) -> Option<String> {
    let (stored, frame) = {
        let mut s = shell.borrow_mut();
        let stored = s.settings.settings.realtime_api_key_mut(item).map(|key| key.trim().to_string());
        (stored, s.frame)
    };
    match stored {
        None => return Some(String::new()),
        Some(api_key) if !api_key.is_empty() => return Some(api_key),
        Some(_) => {}
    }
    let api_key = crate::dialogs::realtime_api_key_dialog(&frame, item)?;
    store_realtime_api_key(shell, item, &api_key);
    Some(api_key)
}

fn forget_realtime_api_key(shell: &SharedShell, item: &str) {
    store_realtime_api_key(shell, item, "");
}

fn store_realtime_api_key(shell: &SharedShell, item: &str, api_key: &str) {
    let mut s = shell.borrow_mut();
    if let Some(stored) = s.settings.settings.realtime_api_key_mut(item) {
        *stored = api_key.to_string();
        let _ = s.settings.save();
    }
}

fn send_notebrook_note(shell: &SharedShell) {
    let (note, mut url, mut token, frame) = {
        let s = shell.borrow();
        (
            s.edit.get_value().trim().to_string(),
            s.settings.settings.notebrook_url.clone(),
            s.settings.settings.notebrook_token.clone(),
            s.frame,
        )
    };
    if note.is_empty() {
        speak_now(&tr("No note entered"), true);
        return;
    }
    if url.is_empty() || token.is_empty() {
        // Prompt once and persist; cancelling aborts the send.
        let Some((new_url, new_token)) =
            crate::dialogs::notebrook_credentials_dialog(&frame, &url, &token)
        else {
            return;
        };
        url = new_url;
        token = new_token;
        let mut s = shell.borrow_mut();
        s.settings.settings.notebrook_url = url.clone();
        s.settings.settings.notebrook_token = token.clone();
        let _ = s.settings.save();
    }
    match notebrook::send_note(&url, &token, NOTEBROOK_CHANNEL, &note) {
        Ok(()) => {
            let mut s = shell.borrow_mut();
            s.sounds.play("run");
            speak_now(&tr("Note sent to {}").replacen("{}", NOTEBROOK_CHANNEL, 1), true);
            s.mode = UiMode::Commands;
            s.edit.change_value("");
            dismiss(&s.frame);
        }
        Err(e) => {
            if e.unauthorized {
                // Forget the rejected credentials so we ask again next time.
                let mut s = shell.borrow_mut();
                s.settings.settings.notebrook_url.clear();
                s.settings.settings.notebrook_token.clear();
                let _ = s.settings.save();
            }
            speak_now(&tr("Note not sent"), true);
            show_error(&shell.borrow().frame, &tr("Note not sent"), &e.message);
        }
    }
}

/// Merge another commands file into this one.
///
/// Additive from end to end: pick a file, work out what in it is genuinely new
/// (see [`launchtype_core::merge`]), let the user tick what to keep, and append
/// that. Commands already here are never listed, never changed and never
/// removed, so there is no replace question to answer anywhere in the flow.
fn merge_clicked(shell: &SharedShell) {
    let frame = shell.borrow().frame;
    let file_dialog = FileDialog::builder(&frame)
        .with_message(&tr("Choose a commands file to merge in"))
        .with_default_dir(&std::env::current_dir().unwrap_or_default().to_string_lossy())
        .with_wildcard(&tr("Command files (*.json)|*.json|All files (*.*)|*.*"))
        .with_style(FileDialogStyle::Open | FileDialogStyle::FileMustExist)
        .build();
    if file_dialog.show_modal() != wxdragon::id::ID_OK {
        return;
    }
    let Some(path) = file_dialog.get_path() else { return };

    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) => {
            show_error(&frame, &tr("Cannot merge"), &error.to_string());
            return;
        }
    };
    let incoming = match launchtype_core::merge::parse(&text) {
        Ok(file) => file,
        Err(_) => {
            // Both failures land the user in the same place — pick another
            // file — so they read as one message rather than a diagnosis.
            show_error(
                &frame,
                &tr("Cannot merge"),
                &tr("That file is not a Launchtype commands file."),
            );
            return;
        }
    };

    let plan = {
        let s = shell.borrow();
        launchtype_core::merge::plan(
            &s.controller.commands.file,
            &incoming,
            &launchtype_services::portable::vars(),
            &|path| std::path::Path::new(path).exists(),
        )
    };
    if plan.candidates.is_empty() {
        // An empty commands.json is easy to end up with (the Settings dropdown
        // creates one from a typed name), and "already in your list" would be
        // a puzzling thing to say about a file holding nothing.
        let reason = if incoming.commands.is_empty() {
            tr("That file has no commands in it.")
        } else {
            tr("Every command in that file is already in your list.")
        };
        show_alert(&frame, &tr("Nothing to merge"), &reason);
        return;
    }

    let file_name = std::path::Path::new(&path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or(path);
    let selected = crate::dialogs::merge_dialog(&frame, &file_name, &plan);
    if selected.is_empty() {
        return;
    }

    let added = shell.borrow_mut().controller.commands.merge_commands(&selected);
    update_list(shell);
    shell.borrow().sounds.play("match");
    speak_now(
        &format_args(&tr("{count} commands merged"), &[("count", Arg::Int(added as i64))]),
        true,
    );
}

pub fn exit_app(shell: &SharedShell) {
    let mut s = shell.borrow_mut();
    if let Some(mut poller) = s.poller.take() {
        poller.stop();
    }
    if let Some(mut scheduler) = s.scheduler.take() {
        scheduler.stop();
    }
    if let Some(mut locker) = s.vault_locker.take() {
        locker.stop();
    }
    crate::vault_flows::clear_clipboard_on_exit();
    s.frame.close(true);
}

/// Put a dialog up against the main window, making sure that window is on
/// screen first.
///
/// A modal parented to a frame that is hidden does not come to the foreground
/// on Windows — the app just looks like it ignored you. That happens both at
/// startup with `start_minimized` (or `-m`), where the frame is created but
/// never shown, and after any action that hides the window while it works (the
/// screenshot flows). Show the frame for as long as the dialog is up, then put
/// it back the way it was.
///
/// Deliberately quiet: no "show" sound and no focus move, because this is the
/// app interrupting the user, not the user invoking the app.
pub(crate) fn with_window_up<T>(shell: &SharedShell, ask: impl FnOnce(&Frame) -> T) -> T {
    let (frame, was_hidden) = {
        let s = shell.borrow();
        (s.frame, !s.frame.is_shown())
    };
    // Showing the frame is what gives the process a foreground window at all;
    // without one Windows will not let the dialog take the foreground either.
    if was_hidden {
        frame.show(true);
        frame.raise();
    }
    let answer = ask(&frame);
    if was_hidden {
        frame.show(false);
    }
    answer
}

/// Report a failure, surfacing the main window first so the message can take
/// the foreground even when that window is down — the app started minimized,
/// or an action hid it to get out of the way (the screenshot flows).
pub fn report_error(shell: &SharedShell, title: &str, text: &str) {
    with_window_up(shell, |frame| show_error(frame, title, text));
}

/// Look over the commands file in use the first time it is used in this run, at
/// startup or on switching to it. Once per file, so that going back and forth
/// between two does not bring up the same dialogs every time.
pub fn check_commands_file(shell: &SharedShell) {
    {
        let mut s = shell.borrow_mut();
        let file = s.controller.commands.name();
        if s.checked_files.contains(&file) {
            return;
        }
        s.checked_files.push(file);
    }
    // One after the other: each dialog is closed before the next can open.
    warn_shortcut_conflicts(shell);
    check_portability(shell);
}

/// Warn when a keyboard shortcut is shared by two or more commands. Only the first matching command ever runs, so the rest are dead;
/// listing them lets the user go fix the clash.
fn warn_shortcut_conflicts(shell: &SharedShell) {
    let conflicts = shell.borrow().controller.commands.file.shortcut_conflicts();
    if conflicts.is_empty() {
        return;
    }
    let mut body = tr(
        "The following keyboard shortcuts are each assigned to more than one command. Only the first matching command will run; please edit them so every shortcut is unique.",
    );
    body.push_str("\n\n");
    for (shortcut, names) in &conflicts {
        body.push_str(&format!("{}: {}\n", shortcut, names.join(", ")));
    }
    with_window_up(shell, |frame| {
        show_alert(frame, &tr("Shortcut conflicts"), body.trim_end())
    });
}

/// Offer to replace machine-specific paths (a hardcoded user
/// folder, a browser executable) with placeholders that each machine resolves
/// for itself.
///
/// Skipped once the user answers "never ask again". The scan is pure string
/// matching against this machine's placeholder values — it must never touch
/// the filesystem, because it runs before the event loop starts and one probe
/// of an offline network share once held startup hostage for seconds.
fn check_portability(shell: &SharedShell) {
    let report = {
        let s = shell.borrow();
        if !s.settings.settings.portability_check {
            return;
        }
        launchtype_core::portable::scan(
            &s.controller.commands.file,
            &s.settings.settings.machine_specific_paths(),
            &launchtype_services::portable::vars(),
        )
    };
    if report.fixes.is_empty() {
        return;
    }

    let choice =
        with_window_up(shell, |frame| crate::dialogs::portability_dialog(frame, &report));
    match choice {
        crate::dialogs::PortabilityChoice::NotNow => {}
        crate::dialogs::PortabilityChoice::NeverAsk => {
            let mut s = shell.borrow_mut();
            s.settings.settings.portability_check = false;
            let _ = s.settings.save();
        }
        crate::dialogs::PortabilityChoice::Fix(selected) => {
            if selected.is_empty() {
                return;
            }
            let changed = {
                let mut s = shell.borrow_mut();
                let vars = launchtype_services::portable::vars();
                let mut changed = launchtype_core::portable::apply(
                    &mut s.controller.commands.file,
                    &selected,
                    &vars,
                );
                s.controller.commands.sync();
                // Settings hold machine-specific paths too, and they were
                // counted in the same report. Borrow the struct once so the
                // fields are disjoint borrows rather than several of `s`.
                let settings = &mut s.settings.settings;
                for field in [
                    &mut settings.steam_library,
                    &mut settings.ssh_key_path,
                    &mut settings.ffmpeg_path,
                    &mut settings.whisper_path,
                ] {
                    if let Some(fixed) =
                        launchtype_core::portable::apply_to_setting(field, &selected, &vars)
                    {
                        *field = fixed;
                        changed += 1;
                    }
                }
                let _ = s.settings.save();
                changed
            };
            // The rows cache each command's path; rebuild so a run right after
            // the migration uses the rewritten one.
            update_list(shell);
            speak_now(
                &format_args(
                    &tr("{count} paths made portable"),
                    &[("count", Arg::Int(changed as i64))],
                ),
                true,
            );
        }
    }
}

pub fn show_alert(parent: &Frame, title: &str, text: &str) {
    let dialog = wxdragon::dialogs::message_dialog::MessageDialog::builder(parent, text, title)
        .with_style(wxdragon::dialogs::message_dialog::MessageDialogStyle::OK)
        .build();
    dialog.show_modal();
}

pub fn show_error(parent: &Frame, title: &str, text: &str) {
    let dialog = wxdragon::dialogs::message_dialog::MessageDialog::builder(parent, text, title)
        .with_style(
            wxdragon::dialogs::message_dialog::MessageDialogStyle::OK
                | wxdragon::dialogs::message_dialog::MessageDialogStyle::IconError,
        )
        .build();
    dialog.show_modal();
}
